// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Adapter behaviour (FR-033, FR-034, FR-036), asserted against inputs built in
//! each test. Nothing here replays a captured report or compares to a recorded
//! value: each case states what the adapter does with a small document of its own.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "in a test, a panic IS the failure report"
)]

use ix_trace_rs::trace;
use quoin_evidence::EvidenceError;
use quoin_evidence::Outcome;
#[cfg(feature = "differential-report")]
use quoin_evidence::adapters::parse_differential_report;
use quoin_evidence::adapters::{
    ADAPTERS, AdapterResult, AdapterSelection, CEDAR_ANALYSIS, adapter_names, parse_agent_eval,
    parse_audit_script, parse_cargo_audit, parse_cargo_mutants, parse_cedar_analysis,
    parse_contract_conformance, parse_entries, parse_gremlins, parse_junit, parse_mutmut,
    parse_sbom, parse_session_without_store, parse_stryker, parse_summary_without_log,
    select_adapter,
};
use quoin_evidence::record::{RecordRequest, record_run};
use quoin_evidence::store::read_bindings;
use quoin_evidence::{MemoryEvidence, SuiteId};
use quoin_quire_types::Obligation;

type AdapterCheck = (
    &'static str,
    fn(&str) -> Result<AdapterResult, EvidenceError>,
);

#[trace("FR-033-AC-3")]
#[test]
fn tc_1915_each_run_adapter_is_registered_with_its_summary_and_parser() {
    let expected: &[AdapterCheck] = &[
        ("entries", parse_entries),
        ("junit", parse_junit),
        ("cargo-mutants", parse_cargo_mutants),
        ("stryker", parse_stryker),
        ("mutmut", parse_mutmut),
        ("gremlins", parse_gremlins),
        ("sbom", parse_sbom),
        ("agent-eval", parse_agent_eval),
        ("contract-conformance", parse_contract_conformance),
        #[cfg(feature = "differential-report")]
        ("differential-report", parse_differential_report),
        (CEDAR_ANALYSIS, parse_cedar_analysis),
        ("fsl-monitor", parse_summary_without_log),
        ("fsl-monitor-session", parse_session_without_store),
    ];
    assert_eq!(ADAPTERS.len(), expected.len());
    for (name, parser) in expected {
        let adapter = ADAPTERS
            .iter()
            .find(|adapter| adapter.name == *name)
            .expect("the declared adapter is registered");
        assert_ne!(adapter.name.trim(), "");
        assert!(!adapter.summary.trim().is_empty(), "{name}");
        assert!(std::ptr::fn_addr_eq(adapter.parse, *parser), "{name}");
    }
}

fn chosen(adapter: Option<&str>, tool: Option<&str>) -> &'static str {
    select_adapter(AdapterSelection { adapter, tool })
        .unwrap()
        .name
}

#[trace("FR-033-AC-1")]
#[test]
fn tc_151_the_adapter_is_the_flag_then_the_tool_then_the_entries_shape() {
    assert_eq!(
        chosen(Some("cargo-mutants"), Some("pytest")),
        "cargo-mutants"
    );
    assert_eq!(chosen(None, Some("pytest 8")), "junit");
    assert_eq!(chosen(None, Some("something nobody claims")), "entries");
    assert_eq!(chosen(None, None), "entries");
}

#[trace("FR-033-AC-2")]
#[test]
fn tc_152_an_unknown_adapter_names_the_available_ones() {
    let error = select_adapter(AdapterSelection {
        adapter: Some("junut"),
        tool: Some("pytest"),
    })
    .unwrap_err()
    .to_string();
    assert!(error.contains("unknown adapter 'junut'"), "{error}");
    for name in adapter_names() {
        assert!(error.contains(name), "{name} missing from {error}");
    }
}

#[trace("FR-033-AC-4")]
#[test]
fn tc_154_classname_and_name_join_without_doubling_the_member() {
    let xml = concat!(
        r#"<testsuite><testcase classname="mod.sub" name="case"/>"#,
        r#"<testcase classname="mod.case" name="case"/>"#,
        r#"<testcase classname="" name="bare"/></testsuite>"#,
    );
    let symbols: Vec<String> = parse_junit(xml)
        .unwrap()
        .entries
        .iter()
        .map(|entry| entry.symbol.to_string())
        .collect();
    assert_eq!(symbols, ["mod::sub::case", "mod::case", "bare"]);
}

#[trace("FR-033-AC-5")]
#[test]
fn tc_155_every_outcome_class_and_declared_trace_ids_are_read() {
    let xml = concat!(
        r#"<testsuite><testcase classname="t" name="a"><error/><failure/></testcase>"#,
        r#"<testcase classname="t" name="b"><failure/><skipped/></testcase>"#,
        r#"<testcase classname="t" name="c"><skipped/></testcase>"#,
        r#"<testcase classname="t" name="d"><properties>"#,
        r#"<property name="trace" value="FR-1-AC-1, FR-1-AC-2"/></properties></testcase></testsuite>"#,
    );
    let entries = parse_junit(xml).unwrap().entries;
    let outcomes: Vec<Outcome> = entries.iter().map(|entry| entry.outcome).collect();
    assert_eq!(
        outcomes,
        [Outcome::Error, Outcome::Fail, Outcome::Skip, Outcome::Pass]
    );
    assert_eq!(
        entries[3].trace_ids.as_deref(),
        Some(["FR-1-AC-1".to_owned(), "FR-1-AC-2".to_owned()].as_slice())
    );
}

#[trace("FR-120-AC-1")]
#[test]
fn repeated_trace_properties_accumulate_ids_and_split_on_whitespace_and_commas() {
    let xml = concat!(
        r#"<testsuite><testcase classname="t" name="case"><properties>"#,
        r#"<property name="trace" value="FR-120-AC-1, FR-120-AC-2"/>"#,
        r#"<property name="trace" value="FR-120-AC-8"/>"#,
        r#"<property name="traceIds" value="FR-120-AC-5 FR-120-AC-6"/>"#,
        r#"<property name="trace_ids" value="FR-120-AC-7"/>"#,
        r#"</properties></testcase></testsuite>"#,
    );
    let entry = &parse_junit(xml).expect("JUnit result parses").entries[0];
    assert_eq!(
        entry.trace_ids.as_deref(),
        Some(
            [
                "FR-120-AC-1",
                "FR-120-AC-2",
                "FR-120-AC-8",
                "FR-120-AC-5",
                "FR-120-AC-6",
                "FR-120-AC-7",
            ]
            .map(str::to_owned)
            .as_slice()
        )
    );
}

#[trace("FR-120-AC-2")]
#[test]
fn equal_classname_and_name_preserves_dots_and_spaces() {
    let xml = r#"<testsuite><testcase classname="module.with spaces" name="module.with spaces"/></testsuite>"#;
    let entry = &parse_junit(xml).expect("JUnit result parses").entries[0];
    assert_eq!(entry.symbol.as_str(), "module.with spaces");
}

#[trace("FR-120-AC-5")]
#[test]
fn nonpassing_tagged_junit_cases_keep_ids_without_discharging_them() {
    let xml = concat!(
        r#"<testsuite><testcase classname="t" name="error"><properties><property name="trace" value="FR-120-AC-5"/></properties><error/></testcase>"#,
        r#"<testcase classname="t" name="fail"><properties><property name="trace" value="FR-120-AC-5"/></properties><failure/></testcase>"#,
        r#"<testcase classname="t" name="skip"><properties><property name="trace" value="FR-120-AC-5"/></properties><skipped/></testcase>"#,
        r#"<testcase classname="t" name="untagged"/>"#,
        r#"</testsuite>"#,
    );
    let parsed = parse_junit(xml).expect("JUnit result parses");
    assert_eq!(
        parsed
            .entries
            .iter()
            .map(|entry| entry.outcome)
            .collect::<Vec<_>>(),
        [Outcome::Error, Outcome::Fail, Outcome::Skip, Outcome::Pass]
    );
    for entry in &parsed.entries[..3] {
        assert_eq!(
            entry.trace_ids.as_deref(),
            Some(["FR-120-AC-5".to_owned()].as_slice())
        );
    }
    assert_eq!(parsed.entries[3].trace_ids, None);

    let obligations = ["FR-120-AC-5"]
        .into_iter()
        .map(|id| Obligation {
            id: id.to_owned(),
            identity: None,
            document: None,
            statement: "JUnit nonpassing results do not discharge".to_owned(),
            target_ids: None,
            method: Some("Test".to_owned()),
            criticality: None,
            parameters: None,
        })
        .collect::<Vec<_>>();
    let mut store = MemoryEvidence::new();
    let recorded = record_run(
        &mut store,
        &RecordRequest {
            suite: SuiteId::new("junit-fr120"),
            tool: "junit".to_owned(),
            evidence_kind: Some("test".to_owned()),
            lineage: None,
            timestamp: "2026-11-27T00:00:00Z".to_owned(),
            entries: parsed.entries,
            source: None,
            measured_suite: None,
        },
        &obligations,
    )
    .expect("the parsed run is recorded");
    assert_eq!(recorded.bound, []);
    assert_eq!(read_bindings(&store).expect("bindings read").bindings, []);
}

#[trace("FR-033-AC-6", "FR-033-CON-3")]
#[test]
fn tc_156_no_shipped_run_adapter_names_an_evidence_kind() {
    let xml = r#"<testsuite><testcase classname="t" name="a"/></testsuite>"#;
    assert_eq!(parse_junit(xml).unwrap().evidence_kind, None);
    let mutants = r#"{"outcomes":[{"scenario":{"Mutant":{"file":"a.rs","function":{"function_name":"f"}}},"summary":"CaughtMutant"}]}"#;
    assert_eq!(parse_cargo_mutants(mutants).unwrap().evidence_kind, None);
    let entries = r#"{"entries":[{"symbol":"a","outcome":"pass"}]}"#;
    let by_name = ADAPTERS.iter().find(|a| a.name == "entries").unwrap();
    assert_eq!((by_name.parse)(entries).unwrap().evidence_kind, None);
}

#[trace("FR-033-AC-7")]
#[test]
fn tc_157_no_testcase_is_an_error_and_an_unnamed_case_is_kept_unless_it_failed() {
    assert!(parse_junit("<testsuite/>").is_err());
    let xml = r#"<testsuite><testcase time="1"/><testcase classname="t" name="kept"/></testsuite>"#;
    let entries = parse_junit(xml).unwrap().entries;
    let symbols: Vec<String> = entries
        .iter()
        .map(|entry| entry.symbol.to_string())
        .collect();
    assert_eq!(symbols, ["(unnamed test case)", "t::kept"]);
    let failed = r#"<testsuite><testcase time="1"><failure/></testcase></testsuite>"#;
    assert!(parse_junit(failed).is_err());
}

fn mutant(file: &str, function: &str, summary: &str) -> String {
    format!(
        r#"{{"scenario":{{"Mutant":{{"file":"{file}","function":{{"function_name":"{function}"}}}}}},"summary":"{summary}"}}"#
    )
}

fn report(items: &[String]) -> String {
    format!(r#"{{"outcomes":[{}]}}"#, items.join(","))
}

#[trace("FR-033-AC-8")]
#[test]
fn tc_158_the_score_is_per_function_and_leaves_unviable_mutants_out() {
    let raw = report(&[
        mutant("a.rs", "f", "CaughtMutant"),
        mutant("a.rs", "f", "CaughtMutant"),
        mutant("a.rs", "f", "MissedMutant"),
        mutant("a.rs", "f", "Unviable"),
        mutant("b.rs", "g", "CaughtMutant"),
    ]);
    let entries = parse_cargo_mutants(&raw).unwrap().entries;
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].symbol.to_string(), "a.rs::f");
    // 2 caught of 3 viable; the unviable mutant is on neither side.
    assert!((entries[0].score.unwrap() - 2.0 / 3.0).abs() < 1e-12);
    assert!((entries[1].score.unwrap() - 1.0).abs() < f64::EPSILON);
}

#[trace("FR-033-AC-9")]
#[test]
fn tc_159_the_outcome_is_the_tools_classification_not_a_threshold() {
    // 99 caught and 1 missed scores 0.99, far above any plausible threshold,
    // and is still a failure because the tool found a surviving mutant.
    let mut items: Vec<String> = (0..99)
        .map(|_| mutant("a.rs", "f", "CaughtMutant"))
        .collect();
    items.push(mutant("a.rs", "f", "MissedMutant"));
    items.push(mutant("b.rs", "g", "CaughtMutant"));
    let entries = parse_cargo_mutants(&report(&items)).unwrap().entries;
    assert!(entries[0].score.unwrap() > 0.98);
    assert_eq!(entries[0].outcome, Outcome::Fail);
    assert_eq!(entries[1].outcome, Outcome::Pass);
}

#[trace("FR-033-AC-10")]
#[test]
fn tc_160_bad_mutation_reports_are_rejected_and_a_timeout_survives() {
    assert!(parse_cargo_mutants("not json").is_err());
    assert!(parse_cargo_mutants("{}").is_err());
    assert!(parse_cargo_mutants(r#"{"outcomes":[]}"#).is_err());
    // A mutant with no file to attribute it to measures nothing.
    let unattributable =
        r#"{"outcomes":[{"scenario":{"Mutant":{"name":"m"}},"summary":"CaughtMutant"}]}"#;
    assert!(parse_cargo_mutants(unattributable).is_err());
    let timed_out = parse_cargo_mutants(&report(&[mutant("a.rs", "f", "Timeout")]))
        .unwrap()
        .entries;
    assert_eq!(timed_out[0].outcome, Outcome::Fail);
    assert!(timed_out[0].score.unwrap().abs() < f64::EPSILON);
}

#[trace("FR-033-AC-14", "FR-033-CON-4")]
#[test]
fn tc_164_the_normalized_entries_shape_is_accepted_with_no_adapter() {
    let selected = select_adapter(AdapterSelection::default()).unwrap();
    assert_eq!(selected.name, "entries");
    let result = (selected.parse)(
        r#"{"entries":[{"symbol":"a::b","outcome":"fail","traceIds":["FR-1-AC-1"]}]}"#,
    )
    .unwrap();
    assert_eq!(result.entries[0].outcome, Outcome::Fail);
    assert_eq!(
        result.entries[0].trace_ids.as_deref(),
        Some(["FR-1-AC-1".to_owned()].as_slice())
    );
}

#[trace("FR-034-AC-6")]
#[test]
fn tc_170_cargo_audit_reads_the_database_size_as_the_rule_count() {
    let raw = r#"{
        "database": {"advisory-count": 1234},
        "vulnerabilities": {"found": true, "count": 1, "list": [
            {"advisory": {"id": "RUSTSEC-2000-0001", "title": "bad"},
             "package": {"name": "left", "version": "1.0.0"}}]},
        "warnings": {"unmaintained": [
            {"advisory": {"id": "RUSTSEC-2000-0002", "title": "old"},
             "package": {"name": "right", "version": "2.0.0"}}]}
    }"#;
    let result = parse_cargo_audit(raw).unwrap();
    assert_eq!(result.rules_evaluated, Some(1234));
    let ids: Vec<&str> = result.findings.iter().map(|f| f.rule_id.as_str()).collect();
    assert_eq!(ids, ["RUSTSEC-2000-0001", "RUSTSEC-2000-0002"]);
    assert_eq!(result.findings[1].severity.as_deref(), Some("unmaintained"));
}

#[trace("FR-036-AC-1")]
#[test]
fn tc_197_an_all_passing_audit_run_is_rules_that_ran_and_found_nothing() {
    let result = parse_audit_script("check_a: OK\ncheck_b: OK\ncheck_c: OK\n").unwrap();
    assert_eq!(result.rules_evaluated, Some(3));
    assert_eq!(result.findings.len(), 0);
    // An absent scan is an error, not a clean run.
    assert!(parse_audit_script("nothing recognisable\n").is_err());
}

const REAL_MUTANTS: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../tests/fixtures/evidence/cargo-mutants-real.json"
));

/// A real cargo-mutants 27.1.0 report: the missed mutants of each function are
/// kept with the line from the span and the description without its locus
/// prefix; caught mutants are not.
#[trace("FR-039-AC-13")]
#[test]
fn tc_3100_a_real_report_keeps_each_missed_mutant_with_line_and_description() {
    let entries = parse_cargo_mutants(REAL_MUTANTS).unwrap().entries;
    let by_symbol = |symbol: &str| {
        entries
            .iter()
            .find(|e| e.symbol.as_str() == symbol)
            .unwrap()
    };

    let add = by_symbol("src/lib.rs::add").survivors.as_ref().unwrap();
    let described: Vec<(Option<u64>, &str)> = add
        .iter()
        .map(|survivor| (survivor.line, survivor.mutation.as_str()))
        .collect();
    assert_eq!(
        described,
        [
            (Some(2), "replace add -> i32 with 0"),
            (Some(2), "replace + with - in add"),
            (Some(2), "replace + with * in add"),
        ]
    );
    let is_big = by_symbol("src/lib.rs::is_big").survivors.as_ref().unwrap();
    assert_eq!(is_big.len(), 1);
    assert_eq!(is_big[0].mutation, "replace > with >= in is_big");
    assert_eq!(
        by_symbol("src/lib.rs::label")
            .survivors
            .as_ref()
            .unwrap()
            .len(),
        2
    );
}

/// A description over the cap is cut in the middle: the head and the
/// `with <replacement>` tail both survive.
#[trace("FR-039-AC-13")]
#[test]
fn tc_3100_an_over_long_description_keeps_its_replacement_and_the_cap() {
    use quoin_evidence::types::{MAX_SURVIVOR_CHARS, MAX_SURVIVORS_PER_ENTRY};

    let path = "a::".repeat(120);
    let one = format!(
        r#"{{"scenario":{{"Mutant":{{"file":"src/a.rs","name":"src/a.rs:3:4: replace {path}f -> bool with true","span":{{"start":{{"line":3}}}},"function":{{"function_name":"f"}}}}}},"summary":"MissedMutant"}}"#
    );
    let all = vec![one; MAX_SURVIVORS_PER_ENTRY + 10].join(",");
    let entries = parse_cargo_mutants(&format!(r#"{{"outcomes":[{all}]}}"#))
        .unwrap()
        .entries;
    let kept = entries[0].survivors.as_ref().unwrap();
    assert_eq!(kept.len(), MAX_SURVIVORS_PER_ENTRY);
    assert_eq!(kept[0].mutation.chars().count(), MAX_SURVIVOR_CHARS);
    assert!(kept[0].mutation.starts_with("replace a::a::"));
    assert!(kept[0].mutation.ends_with("f -> bool with true"));
    assert!(
        entries[0].score.unwrap().abs() < f64::EPSILON,
        "every miss still counts"
    );
}

/// The bounds hold for every adapter, not only cargo-mutants: the generic
/// `entries` adapter cannot record unbounded or multi-line survivors.
#[trace("FR-039-AC-13")]
#[test]
fn tc_3100_the_entries_adapter_bounds_survivors_too() {
    use quoin_evidence::adapters::parse_entries;
    use quoin_evidence::types::{MAX_SURVIVOR_CHARS, MAX_SURVIVORS_PER_ENTRY};

    let survivors: Vec<serde_json::Value> = (0..MAX_SURVIVORS_PER_ENTRY + 5)
        .map(|n| serde_json::json!({"line": n, "mutation": format!("first\nsecond\u{0007}{}", "x".repeat(500))}))
        .collect();
    let raw = serde_json::json!({"entries": [
        {"symbol": "t::a", "outcome": "pass", "survivors": survivors},
        {"symbol": "t::b", "outcome": "pass", "survivors": []},
    ]})
    .to_string();
    let entries = parse_entries(&raw).unwrap().entries;
    let kept = entries[0].survivors.as_ref().unwrap();
    assert_eq!(kept.len(), MAX_SURVIVORS_PER_ENTRY);
    assert_eq!(kept[0].mutation.chars().count(), MAX_SURVIVOR_CHARS);
    assert!(kept[0].mutation.starts_with("first second "));
    assert!(
        kept.iter()
            .all(|s| !s.mutation.chars().any(char::is_control))
    );
    assert!(entries[1].survivors.is_none());
}
