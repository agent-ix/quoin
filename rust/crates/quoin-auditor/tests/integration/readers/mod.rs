// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! What a reader of a customer's file does with it: it reads all of it, or it
//! refuses it.
//!
//! The rules are in the modules, one for each format. A test here fails when a
//! reader breaks its rule on a generated document. The tests at the end require
//! the rule on the documents of one shape, so that each shape is judged often.

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "a test fails by a panic"
)]

mod afl;
mod cargo_audit;
mod cargo_deny;
mod choices;
mod cobertura;
mod fsl_log;
mod fuzz_log;
mod junit;
mod junit_scan;
mod lcov;
mod mutation;
mod osv_scanner;
mod own_json;
mod pen_test;
mod records;
mod sarif;
mod sbom;
mod session_files;
mod spdx;

use std::collections::BTreeSet;

use ix_trace_rs::trace;
use proptest::prelude::{any, prop};
use proptest::strategy::Strategy;
use proptest::test_runner::{Config, TestCaseError, TestRunner};
use proptest::{prop_assert, prop_assert_eq};

use choices::Checked;

type Check = fn(&[u8]) -> Checked;

fn documents() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(any::<u8>(), 0..160)
}

fn run(check: Check, judged: impl Fn(&Checked) -> bool) {
    let mut runner = TestRunner::new(Config {
        cases: 2_000,
        max_global_rejects: 200_000,
        failure_persistence: None,
        ..Config::default()
    });
    let outcome = runner.run(&documents(), |bytes| {
        let checked = check(&bytes);
        if !judged(&checked) {
            return Err(TestCaseError::reject("not about this"));
        }
        checked
            .broken
            .map_or(Ok(()), |broken| Err(TestCaseError::fail(broken)))
    });
    if let Err(error) = outcome {
        panic!("{error}");
    }
}

/// The rule holds on every document, and the documents have all of these.
fn holds(check: Check, reached: &[&str]) {
    run(check, |_| true);
    let mut runner = TestRunner::deterministic();
    let mut has = BTreeSet::new();
    for _ in 0..2_000 {
        let tree = documents().new_tree(&mut runner).expect("bytes");
        has.extend(check(&proptest::strategy::ValueTree::current(&tree)).has);
    }
    let missing: Vec<_> = reached.iter().filter(|&what| !has.contains(what)).collect();
    assert!(missing.is_empty(), "no document has {missing:?}");
}

/// The rule holds on the documents that have this.
fn holds_with(check: Check, what: &'static str) {
    run(check, move |checked| checked.has.contains(what));
}

#[trace(
    "FR-033-AC-16",
    "FR-033-AC-18",
    "FR-033-AC-19",
    "FR-033-AC-20",
    "FR-033-AC-21"
)]
#[test]
fn a_junit_report_is_read_whole_or_refused() {
    holds(
        junit::check,
        &[
            "nested suite",
            "cut off",
            "too deep",
            "no case",
            "prefix",
            "CRLF",
            "byte order mark",
            "case without a name",
            "failure that no case shows",
            "unknown word",
            "property with text",
            "self-closing with a space",
            "did not run or failed again",
            "sound",
            "to refuse",
        ],
    );
}

/// The scan that counts the cases for the fuzz target finds what was written.
/// Checks the scan, not the product, so it is evidence for no criterion.
#[test]
fn the_scan_of_a_junit_report_finds_the_cases_that_were_written() {
    let mut runner = TestRunner::new(Config {
        cases: 2_000,
        failure_persistence: None,
        ..Config::default()
    });
    let outcome = runner.run(&documents(), |bytes| {
        let report = junit::report(&bytes);
        let seen = junit_scan::scan(&report.text);
        let Some(cases) = report.cases else {
            return Ok(());
        };
        let found: Vec<_> = seen.iter().map(junit_scan::Seen::outcome).collect();
        let written: Vec<_> = cases.iter().map(|case| Some(case.outcome)).collect();
        prop_assert_eq!(found, written, "{}", report.text);
        for (seen, case) in seen.iter().zip(&cases) {
            prop_assert!(case.symbol.ends_with(&seen.name), "{:?} {:?}", seen, case);
        }
        Ok(())
    });
    if let Err(error) = outcome {
        panic!("{error}");
    }
}

/// The reports that real tools wrote, whole and cut at many places.
#[trace("FR-033-AC-18", "FR-033-AC-19")]
#[test]
fn the_reports_of_real_tools_hold_against_the_scan() {
    let folder = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../quoin-evidence/tests/fixtures/junit"
    );
    let mut count = 0;
    for file in std::fs::read_dir(folder).expect("the reports of the adapter tests") {
        let path = file.expect("a file").path();
        if path.extension().is_none_or(|it| it != "xml") {
            continue;
        }
        count += 1;
        let text = std::fs::read_to_string(&path).expect("UTF-8");
        // Its failure is in a case that no entry could name.
        let is_refused = path.ends_with("googletest-outside-a-test.xml");
        for part in 0..64 {
            for tool in ["pytest 9.2.0", "another 1.0"] {
                let checked = junit_scan::check(&text, tool, text.len() * part / 64);
                let outcome = if is_refused { "refused" } else { "accepted" };
                assert!(checked.has.contains(outcome), "{}", path.display());
                assert_eq!(checked.broken, None, "{}", path.display());
            }
        }
    }
    assert!(count >= 6, "only {count} reports");
}

/// The same reports, judged by the scan as the fuzz target judges any text.
#[trace("FR-033-AC-18", "FR-033-AC-19", "FR-033-AC-20")]
#[test]
fn a_junit_report_holds_against_the_scan_of_its_text() {
    let check: Check = |bytes| {
        let report = junit::report(bytes);
        junit_scan::check(&report.text, report.tool, report.text.len() / 2)
    };
    holds(check, &["accepted", "refused"]);
}

macro_rules! shapes {
    ($($(#[$attribute:meta])* $name:ident: $check:path, $what:literal;)*) => {$(
        $(#[$attribute])*
        #[test]
        fn $name() {
            holds_with($check, $what);
        }
    )*};
}

shapes! {
    #[trace("FR-033-AC-20")]
    a_case_that_did_not_run_or_failed_again_is_no_pass: junit::check, "did not run or failed again";

    #[trace("FR-034-AC-28")]
    a_run_that_states_no_results_is_refused: sarif::check, "no results stated";

    #[trace("FR-034-AC-4")]
    a_result_that_names_its_rule_by_index_is_a_finding: sarif::check, "rule by its index";

    #[trace("FR-034-AC-4")]
    a_result_that_names_no_rule_is_a_finding: sarif::check, "no rule named";

    #[trace("FR-034-AC-28")]
    a_scan_that_says_it_failed_is_refused: sarif::check, "failed run";

    #[trace("FR-041-AC-1")]
    a_component_inside_a_component_is_in_the_inventory: sbom::check, "nested component";

    #[trace("FR-278-AC-2")]
    a_crash_that_saved_no_input_is_not_clean: fuzz_log::check, "crash without an input";

    #[trace("FR-278-AC-2")]
    a_campaign_whose_end_is_missing_is_not_clean: fuzz_log::check, "log without an end";

    #[trace("FR-278-AC-2")]
    a_link_without_a_crash_is_refused: fuzz_log::check, "link without a crash";

    #[trace("FR-278-AC-3")]
    an_afl_link_without_a_crash_is_refused: afl::check, "link without a crash";

    #[trace("FR-278-AC-3")]
    an_afl_crash_without_a_link_is_refused: afl::check, "crash without a link";

    #[trace("FR-030-AC-70")]
    a_graph_of_another_version_is_refused: own_json::check_bindings, "another version";

    #[trace("FR-030-AC-70")]
    a_member_that_is_not_known_is_not_dropped: own_json::check_bindings, "unknown member";
}

#[trace("FR-034-AC-1", "FR-034-AC-3", "FR-034-AC-4", "FR-034-AC-28")]
#[test]
fn a_sarif_report_is_read_whole_or_refused() {
    let reached = [
        "clean scan",
        "no results stated",
        "failed run",
        "rule by its index",
        "no rule named",
    ];
    holds(sarif::check, &reached);
}

#[trace("FR-041-AC-1", "FR-041-AC-5", "FR-041-AC-10")]
#[test]
fn an_inventory_is_read_whole() {
    let reached = [
        "empty inventory",
        "nested component",
        "unreadable licence",
        "component without an identity",
    ];
    holds(sbom::check, &reached);
}

#[trace("FR-278-AC-2")]
#[test]
fn a_fuzz_campaign_that_crashed_is_never_clean() {
    let reached = [
        "clean campaign",
        "slow unit",
        "crash with its input",
        "crash without a link",
        "crash without an input",
        "link without a crash",
        "log without an end",
    ];
    holds(fuzz_log::check, &reached);
}

#[trace(
    "FR-277-AC-1",
    "FR-277-AC-3",
    "FR-277-AC-4",
    "FR-277-AC-5",
    "FR-277-AC-8",
    "FR-277-AC-9"
)]
#[test]
fn a_monitor_log_is_read_whole_or_refused() {
    holds(fsl_log::check, &["sound", "to refuse"]);
}

#[trace("FR-033-AC-14")]
#[test]
fn normalized_entries_are_read_whole_or_refused() {
    holds(
        own_json::check_entries,
        &["sound", "to refuse", "repeated member"],
    );
}

#[trace("FR-030-AC-13", "FR-030-AC-47", "FR-030-AC-70")]
#[test]
fn a_binding_graph_is_read_whole_or_refused() {
    let reached = [
        "origins",
        "another version",
        "unknown member",
        "no graph",
        "sound",
    ];
    holds(own_json::check_bindings, &reached);
}

#[trace("FR-280-AC-16")]
#[test]
fn a_stored_session_with_a_changed_byte_is_not_accepted() {
    holds(
        session_files::check,
        &["the run", "the document", "changed", "unchanged"],
    );
}

#[trace("FR-041-AC-2", "FR-041-AC-10")]
#[test]
fn an_spdx_inventory_is_read_whole_or_refused() {
    let reached = [
        "SPDX 2.3",
        "SPDX 3",
        "further purl",
        "package without an identity",
        "names another document",
        "not a list",
        "to refuse",
    ];
    holds(spdx::check, &reached);
}

#[trace("FR-278-AC-3", "FR-278-AC-10")]
#[test]
fn an_afl_campaign_is_read_whole_or_refused() {
    let reached = [
        "hang",
        "link without a crash",
        "crash without a link",
        "missing count",
        "repeated key",
        "no execution",
        "no key and value",
        "no hang count",
        "sound",
    ];
    holds(afl::check, &reached);
}

#[trace("FR-030-AC-13", "FR-030-AC-29")]
#[test]
fn a_stored_run_or_scan_is_read_whole_or_named_as_skipped() {
    let reached = [
        "run",
        "scan",
        "another version",
        "unknown member",
        "another suite",
        "another time",
        "member missing",
        "sound",
    ];
    holds(records::check, &reached);
}

#[trace(
    "FR-290-AC-4",
    "FR-290-AC-5",
    "FR-290-AC-7",
    "FR-290-AC-8",
    "FR-290-AC-9",
    "FR-290-AC-10"
)]
#[test]
fn an_lcov_tracefile_is_read_whole_or_refused() {
    let reached = [
        "line totals differ",
        "branch total differs",
        "one total of a pair",
        "repeated SF",
        "repeated line",
        "unknown record",
        "no end_of_record",
        "llvm-cov line totals kept",
        "sound",
        "to refuse",
    ];
    holds(lcov::check, &reached);
}

#[trace(
    "FR-290-AC-4",
    "FR-290-AC-5",
    "FR-290-AC-6",
    "FR-290-AC-7",
    "FR-290-AC-8",
    "FR-290-AC-9",
    "FR-290-AC-11"
)]
#[test]
fn a_cobertura_report_is_read_whole_or_refused() {
    let reached = [
        "line totals differ",
        "branch totals below the listed",
        "one total of a pair",
        "repeated line",
        "another root",
        "cut off",
        "internal subset",
        "unknown entity",
        "too deep",
        "two sources",
        "external DTD",
        "unreadable line",
        "sound",
        "to refuse",
    ];
    holds(cobertura::check, &reached);
}

#[trace("FR-290-AC-3", "FR-290-AC-4")]
#[test]
fn a_cobertura_file_with_an_empty_duplicate_class_keeps_its_lines() {
    let crash_input = [
        65, 61, 61, 43, 65, 61, 61, 255, 255, 255, 61, 37, 11, 53, 0, 0, 0, 179,
    ];
    let checked = cobertura::check(&crash_input);
    assert!(checked.broken.is_none(), "{:?}", checked.broken);
}

#[trace(
    "FR-033-AC-8",
    "FR-033-AC-30",
    "FR-033-AC-31",
    "FR-033-AC-32",
    "FR-033-AC-40"
)]
#[test]
fn a_mutation_report_is_scored_whole_or_refused() {
    let reached = [
        "unknown status word",
        "run not complete",
        "mutant listed twice",
        "count above the list",
        "cut off",
        "nothing in the ratio",
        "more survivors than an entry keeps",
        "repeated member",
        "sound",
        "to refuse",
    ];
    holds(mutation::check, &reached);
}

#[trace(
    "FR-034-AC-21",
    "FR-034-AC-22",
    "FR-034-AC-23",
    "FR-034-AC-25",
    "FR-034-AC-26",
    "FR-034-AC-31",
    "FR-034-AC-40"
)]
#[test]
fn cargo_deny_output_is_read_whole_or_refused() {
    let reached = [
        "no summary",
        "more errors than diagnostics",
        "line after the summary",
        "summary twice",
        "diagnostic without fields",
        "count that is no number",
        "not JSON",
        "cut off",
        "summary without a check",
        "sound",
        "to refuse",
    ];
    holds(cargo_deny::check, &reached);
}

#[trace("FR-034-AC-6", "FR-034-AC-8", "FR-034-AC-29", "FR-034-AC-34")]
#[test]
fn a_cargo_audit_report_is_read_whole_or_refused() {
    let reached = [
        "found without a list",
        "count above the list",
        "no list",
        "no vulnerabilities",
        "no dependency",
        "kind that holds no list",
        "entry that is no object",
        "cut off",
        "sound",
        "to refuse",
    ];
    holds(cargo_audit::check, &reached);
}

#[trace(
    "FR-034-AC-32",
    "FR-149-AC-1",
    "FR-149-AC-2",
    "FR-149-AC-3",
    "FR-149-AC-4",
    "FR-149-AC-5",
    "FR-149-AC-7",
    "FR-149-AC-12",
    "FR-149-AC-14",
    "FR-149-AC-15",
    "FR-149-AC-16"
)]
#[test]
fn an_osv_scanner_run_is_read_whole_or_refused() {
    let reached = [
        "vulnerability without an id",
        "source without packages",
        "empty results",
        "package without identity",
        "vulnerabilities not a list",
        "cut off",
        "another length",
        "run did not complete",
        "another producer",
        "path that is not relative",
        "another exit status",
        "nothing to count",
        "sound",
        "to refuse",
    ];
    holds(osv_scanner::check, &reached);
}

#[trace("FR-278-AC-1", "FR-278-AC-5", "FR-278-AC-13")]
#[test]
fn a_penetration_test_report_is_read_whole_or_refused() {
    let reached = [
        "no finding",
        "empty scope",
        "scope twice",
        "blank tester",
        "blank scope entry",
        "end not after start",
        "no instant",
        "another version",
        "unknown field",
        "member missing",
        "wrong type",
        "cut off",
        "broken finding",
        "finding that is no object",
        "sound",
        "to refuse",
    ];
    holds(pen_test::check, &reached);
}
