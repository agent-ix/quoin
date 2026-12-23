// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! What a reader of a customer's file does with it: it reads all of it, or it
//! refuses it.
//!
//! The rules are in the modules, one for each format. A test here fails when a
//! reader breaks its rule on a document that no open ticket is about. For each
//! open ticket an ignored test requires the rule on the documents that the
//! ticket is about; who fixes the ticket removes the `ignore`.

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "a test fails by a panic"
)]

mod choices;
mod fsl_log;
mod fuzz_log;
mod junit;
mod own_json;
mod sarif;
mod sbom;
mod session_files;

use std::collections::BTreeSet;

use ix_trace_rs::trace;
use proptest::prelude::{any, prop};
use proptest::strategy::Strategy;
use proptest::test_runner::{Config, TestCaseError, TestRunner};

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

/// The rule holds on every document that no open ticket is about, and the
/// documents have all of these.
fn holds(check: Check, reached: &[&str]) {
    run(check, |checked| checked.tickets.is_empty());
    let mut runner = TestRunner::deterministic();
    let mut has = BTreeSet::new();
    for _ in 0..2_000 {
        let tree = documents().new_tree(&mut runner).expect("bytes");
        has.extend(check(&proptest::strategy::ValueTree::current(&tree)).has);
    }
    let missing: Vec<_> = reached.iter().filter(|&what| !has.contains(what)).collect();
    assert!(missing.is_empty(), "no document has {missing:?}");
}

/// The rule holds on the documents that have this, and no other ticket's shape.
fn holds_with(check: Check, what: &'static str) {
    run(check, move |checked| {
        checked.has.contains(what) && checked.tickets.len() < 2
    });
}

#[trace("FR-033-AC-4", "FR-033-AC-5")]
#[test]
fn a_junit_report_is_read_whole_or_refused() {
    holds(
        junit::check,
        &[
            "nested suite",
            "cut off",
            "states more tests",
            "case in a comment",
            "markup in CDATA",
            "single quotes",
            "character reference",
            "plain > in an attribute",
            "sound",
            "to refuse",
        ],
    );
}

macro_rules! open {
    ($($(#[$attribute:meta])* $name:ident: $check:path, $what:literal;)*) => {$(
        $(#[$attribute])*
        #[test]
        fn $name() {
            holds_with($check, $what);
        }
    )*};
}

open! {
    #[trace("FR-033-AC-4")]
    #[ignore = "PLAT-2548: cases of a report that is cut off are lost"]
    a_junit_report_that_is_cut_off_is_refused: junit::check, "cut off";

    #[trace("FR-033-AC-4")]
    #[ignore = "PLAT-2548: the stated number of tests is not compared"]
    a_junit_report_that_states_more_tests_is_refused: junit::check, "states more tests";

    #[trace("FR-033-AC-4")]
    #[ignore = "PLAT-2548: a case in a comment is read"]
    a_case_in_a_comment_is_no_case: junit::check, "case in a comment";

    #[trace("FR-033-AC-4")]
    #[ignore = "PLAT-2548: a test's output is read as markup"]
    output_in_cdata_is_no_markup: junit::check, "markup in CDATA";

    #[trace("FR-033-AC-4")]
    #[ignore = "PLAT-2548: an attribute in single quotes is not read"]
    an_attribute_in_single_quotes_is_read: junit::check, "single quotes";

    #[trace("FR-033-AC-4")]
    #[ignore = "PLAT-2548: a character reference is not decoded"]
    a_character_reference_is_decoded: junit::check, "character reference";

    #[trace("FR-033-AC-4")]
    #[ignore = "PLAT-2548: a plain > in an attribute ends the tag"]
    a_plain_greater_than_sign_does_not_end_the_tag: junit::check, "plain > in an attribute";

    #[trace("FR-034-AC-3")]
    #[ignore = "PLAT-2576: a run that states no results is read as clean"]
    a_run_that_states_no_results_is_refused: sarif::check, "no results stated";

    #[trace("FR-034-AC-4")]
    #[ignore = "PLAT-2576: a result that names its rule by index is lost"]
    a_result_that_names_its_rule_by_index_is_a_finding: sarif::check, "rule by its index";

    #[trace("FR-034-AC-4")]
    #[ignore = "PLAT-2576: a result without a rule is lost"]
    a_result_that_names_no_rule_is_a_finding: sarif::check, "no rule named";

    #[trace("FR-034-AC-3")]
    #[ignore = "PLAT-2597: a scan that says it failed is stored as clean"]
    a_scan_that_says_it_failed_is_refused: sarif::check, "failed run";

    #[trace("FR-041-AC-1")]
    #[ignore = "PLAT-2559: a component inside a component is lost"]
    a_component_inside_a_component_is_in_the_inventory: sbom::check, "nested component";

    #[trace("FR-278-AC-2")]
    #[ignore = "PLAT-2572: a crash that saved no input is stored as clean"]
    a_crash_that_saved_no_input_is_not_clean: fuzz_log::check, "crash without an input";

    #[trace("FR-278-AC-2")]
    #[ignore = "PLAT-2572: a log that lacks its end is stored as clean"]
    a_campaign_whose_end_is_missing_is_not_clean: fuzz_log::check, "log without an end";

    #[trace("FR-030-AC-13")]
    #[ignore = "PLAT-2568: a graph of another version is read as version 1"]
    a_graph_of_another_version_is_refused: own_json::check_bindings, "another version";

    #[trace("FR-030-AC-13")]
    #[ignore = "PLAT-2568: a member that this version does not know is dropped"]
    a_member_that_is_not_known_is_not_dropped: own_json::check_bindings, "unknown member";
}

#[trace("FR-034-AC-1", "FR-034-AC-3", "FR-034-AC-4")]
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
    let reached = ["empty inventory", "nested component", "unreadable licence"];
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
        "log without an end",
    ];
    holds(fuzz_log::check, &reached);
}

#[trace(
    "FR-277-AC-1",
    "FR-277-AC-3",
    "FR-277-AC-4",
    "FR-277-AC-5",
    "FR-277-AC-8"
)]
#[test]
fn a_monitor_log_is_read_whole_or_refused() {
    holds(fsl_log::check, &["sound", "to refuse"]);
}

#[trace("FR-033-AC-14")]
#[test]
fn normalized_entries_are_read_whole_or_refused() {
    holds(own_json::check_entries, &["sound", "to refuse"]);
}

#[trace("FR-030-AC-13", "FR-030-AC-47")]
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
