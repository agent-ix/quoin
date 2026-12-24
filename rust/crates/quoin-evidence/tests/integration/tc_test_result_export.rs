// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Test the pure in-toto Test Result mapping against FR-185.

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "the fixture is valid and assertions should identify malformed mapped fields"
)]

use std::collections::BTreeSet;

use ix_trace_rs::trace;
use quoin_evidence::export::test_result::{
    ExportError, ExportScope, TestResult, TestResultPredicate, TestResultStatement, build_statement,
};
use quoin_evidence::monitoring::{
    Claim, ClaimReport, Fault, Moment, MonitoringReport, SeriesReport, SessionFault, Stretch,
};
use quoin_evidence::origin::SourceState;
use quoin_evidence::types::{Binding, Outcome, RunEntry, RunRecord, SymbolOrigin};
use quoin_evidence::{ObligationId, SuiteId, SymbolId};
use serde_json::{Value, json};

const SHA: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

const REVISION: &str = "0123456789abcdef0123456789abcdef01234567";

fn subject() -> Value {
    json!([{ "name": "artifact", "digest": { "sha256": SHA }, "annotations": { "revision": REVISION } }])
}

/// `build_statement` over the population the bindings name (the shape every
/// older test here already assumed), at the subject's revision.
fn stmt(
    subject: Value,
    bindings: &[Binding],
    runs: &[RunRecord],
) -> Result<TestResultStatement, ExportError> {
    let mut required: BTreeSet<String> = bindings
        .iter()
        .map(|binding| binding.obligation.as_str().to_owned())
        .collect();
    if required.is_empty() {
        required.insert("FR-0-AC-1".to_owned());
    }
    build_statement(
        subject,
        bindings,
        runs,
        ExportScope {
            source_revision: REVISION,
            required: &required,
            source: &source_of(bindings),
            monitoring: None,
        },
    )
}

/// A signed Test Matrix that names every bound test.
fn source_of(bindings: &[Binding]) -> SourceState {
    let mut state = SourceState::default();
    for binding in bindings {
        for symbol in &binding.symbols {
            state.add_carrier(binding.obligation.as_str(), "tests/a.rs", symbol.as_str());
        }
    }
    state
}

fn required(ids: &[&str]) -> BTreeSet<String> {
    ids.iter().map(|id| (*id).to_owned()).collect()
}

fn binding(obligation: &str, suite: &str, symbols: &[&str]) -> Binding {
    Binding {
        obligation: ObligationId::new(obligation),
        suite: SuiteId::new(suite),
        symbols: symbols
            .iter()
            .map(|symbol| SymbolId::new(*symbol))
            .collect(),
        origins: std::collections::BTreeMap::new(),
        files: std::collections::BTreeMap::new(),
        skip_marked: std::collections::BTreeSet::new(),
        lineage: None,
    }
}

fn traced_entry(symbol: &str, outcome: Outcome, obligation: &str) -> RunEntry {
    let mut entry = RunEntry::new(symbol, outcome);
    entry.trace_ids = Some(vec![obligation.to_owned()]);
    entry
}

fn run(suite: &str, entries: Vec<RunEntry>) -> RunRecord {
    RunRecord {
        schema_version: 1,
        suite: SuiteId::new(suite),
        tool: "cargo test".to_owned(),
        evidence_kind: Some("test".to_owned()),
        timestamp: "2026-11-13T12:00:00Z".to_owned(),
        entries,
        source: None,
        measured_suite: None,
    }
}

#[trace("FR-185-AC-1", "FR-185-AC-8")]
#[test]
fn tc_185_failures_and_missing_runs_never_pass() {
    let bindings = vec![
        binding("FR-1-AC-1", "suite-pass", &["test_pass"]),
        binding("FR-1-AC-2", "suite-fail", &["test_fail"]),
        binding("FR-1-AC-3", "suite-missing", &["test_missing"]),
    ];
    let runs = vec![
        run(
            "suite-pass",
            vec![traced_entry("test_pass", Outcome::Pass, "FR-1-AC-1")],
        ),
        run(
            "suite-fail",
            vec![traced_entry("test_fail", Outcome::Fail, "FR-1-AC-2")],
        ),
    ];
    let statement = stmt(subject(), &bindings, &runs).expect("valid subject");
    assert_eq!(statement.predicate.result, TestResult::Failed);
    assert_eq!(statement.predicate.passed_tests, ["FR-1-AC-1"]);
    assert_eq!(statement.predicate.failed_tests, ["FR-1-AC-2", "FR-1-AC-3"]);
    assert_eq!(
        statement.predicate.warned_tests,
        [] as [std::string::String; 0]
    );
}

#[trace("FR-185-AC-1", "FR-185-AC-8")]
#[test]
fn tc_185_a_later_duplicate_failure_cannot_be_hidden_by_a_pass() {
    let statement = stmt(
        subject(),
        &[binding("FR-1-AC-1", "suite", &["test"])],
        &[run(
            "suite",
            vec![
                traced_entry("test", Outcome::Pass, "FR-1-AC-1"),
                traced_entry("test", Outcome::Fail, "FR-1-AC-1"),
            ],
        )],
    )
    .expect("valid subject");

    assert_eq!(statement.predicate.result, TestResult::Failed);
    assert_eq!(
        statement.predicate.passed_tests,
        [] as [std::string::String; 0]
    );
    assert_eq!(statement.predicate.failed_tests, ["FR-1-AC-1"]);
}

#[trace("FR-185-AC-2")]
#[test]
fn tc_185_skip_warns_and_all_pass_passes() {
    let skip = stmt(
        subject(),
        &[binding("FR-2-AC-1", "suite", &["skip"])],
        &[run(
            "suite",
            vec![traced_entry("skip", Outcome::Skip, "FR-2-AC-1")],
        )],
    )
    .expect("valid subject");
    assert_eq!(skip.predicate.result, TestResult::Warned);
    assert_eq!(skip.predicate.warned_tests, ["FR-2-AC-1"]);

    let pass = stmt(
        subject(),
        &[binding("FR-2-AC-2", "suite", &["pass"])],
        &[run(
            "suite",
            vec![traced_entry("pass", Outcome::Pass, "FR-2-AC-2")],
        )],
    )
    .expect("valid subject");
    assert_eq!(pass.predicate.result, TestResult::Passed);
    assert_eq!(pass.predicate.warned_tests, [] as [std::string::String; 0]);
    assert_eq!(pass.predicate.failed_tests, [] as [std::string::String; 0]);
}

#[trace("FR-185-AC-2")]
#[test]
fn tc_185_absent_symbol_remains_warned() {
    let statement = stmt(
        subject(),
        &[binding("FR-2-AC-3", "suite", &["missing"])],
        &[run(
            "suite",
            vec![traced_entry("other", Outcome::Pass, "FR-2-AC-4")],
        )],
    )
    .expect("valid subject");

    assert_eq!(statement.predicate.result, TestResult::Warned);
    assert_eq!(statement.predicate.warned_tests, ["FR-2-AC-3"]);
    assert_eq!(
        statement.predicate.passed_tests,
        [] as [std::string::String; 0]
    );
    assert_eq!(
        statement.predicate.failed_tests,
        [] as [std::string::String; 0]
    );
}

#[trace("FR-185-AC-2")]
#[test]
fn tc_185_a_later_duplicate_skip_is_not_hidden_by_a_pass() {
    let statement = stmt(
        subject(),
        &[binding("FR-2-AC-1", "suite", &["test"])],
        &[run(
            "suite",
            vec![
                traced_entry("test", Outcome::Pass, "FR-2-AC-1"),
                traced_entry("test", Outcome::Skip, "FR-2-AC-1"),
            ],
        )],
    )
    .expect("valid subject");

    assert_eq!(statement.predicate.result, TestResult::Warned);
    assert_eq!(
        statement.predicate.passed_tests,
        [] as [std::string::String; 0]
    );
    assert_eq!(statement.predicate.warned_tests, ["FR-2-AC-1"]);
    assert_eq!(
        statement.predicate.failed_tests,
        [] as [std::string::String; 0]
    );
}

#[trace("FR-185-AC-9")]
#[test]
fn tc_185_untraced_passing_symbol_is_stale() {
    let statement = stmt(
        subject(),
        &[binding("FR-9-AC-1", "suite", &["test"])],
        &[run("suite", vec![RunEntry::new("test", Outcome::Pass)])],
    )
    .expect("valid subject");

    assert_eq!(statement.predicate.result, TestResult::Failed);
    assert_eq!(
        statement.predicate.passed_tests,
        [] as [std::string::String; 0]
    );
    assert_eq!(
        statement.predicate.warned_tests,
        [] as [std::string::String; 0]
    );
    assert_eq!(statement.predicate.failed_tests, ["FR-9-AC-1"]);
}

#[trace("FR-185-AC-9")]
#[test]
fn tc_185_passing_symbol_traced_to_another_obligation_is_stale() {
    let mut entry = RunEntry::new("test", Outcome::Pass);
    entry.trace_ids = Some(vec!["FR-9-AC-2".to_owned()]);
    let statement = stmt(
        subject(),
        &[binding("FR-9-AC-1", "suite", &["test"])],
        &[run("suite", vec![entry])],
    )
    .expect("valid subject");

    assert_eq!(statement.predicate.result, TestResult::Failed);
    assert_eq!(
        statement.predicate.passed_tests,
        [] as [std::string::String; 0]
    );
    assert_eq!(
        statement.predicate.warned_tests,
        [] as [std::string::String; 0]
    );
    assert_eq!(statement.predicate.failed_tests, ["FR-9-AC-1"]);
}

#[trace("FR-185-AC-9")]
#[test]
fn tc_185_matching_trace_id_allows_passing_symbol() {
    let statement = stmt(
        subject(),
        &[binding("FR-9-AC-1", "suite", &["test"])],
        &[run(
            "suite",
            vec![traced_entry("test", Outcome::Pass, "FR-9-AC-1")],
        )],
    )
    .expect("valid subject");

    assert_eq!(statement.predicate.result, TestResult::Passed);
    assert_eq!(statement.predicate.passed_tests, ["FR-9-AC-1"]);
    assert_eq!(
        statement.predicate.warned_tests,
        [] as [std::string::String; 0]
    );
    assert_eq!(
        statement.predicate.failed_tests,
        [] as [std::string::String; 0]
    );
}

#[trace("FR-185-AC-3")]
#[test]
fn tc_185_subject_is_preserved_and_bad_subjects_are_refused() {
    let supplied = json!([{ "name": "artifact", "digest": { "sha256": SHA }, "annotations": { "revision": REVISION }, "extra": [1, "x"] }]);
    let statement = stmt(supplied.clone(), &[], &[]).expect("valid subject");
    assert_eq!(json!(statement.subject), supplied);
    assert!(stmt(json!([]), &[], &[]).is_err());
    assert!(stmt(json!({}), &[], &[]).is_err());
    assert!(stmt(json!([{ "digest": {} }]), &[], &[]).is_err());
    // A valid digest without a revision, or with inconsistent revisions, is refused.
    let no_revision = json!([{ "digest": { "sha256": SHA } }]);
    assert!(stmt(no_revision, &[], &[]).is_err());
    let split = json!([
        { "digest": { "sha256": SHA }, "annotations": { "revision": "a" } },
        { "digest": { "sha256": SHA }, "annotations": { "revision": "b" } }
    ]);
    assert!(stmt(split, &[], &[]).is_err());
    assert!(
        stmt(
            json!([{ "digest": { "sha256": "A".repeat(64) } }]),
            &[],
            &[]
        )
        .is_err()
    );
}

#[trace("FR-185-AC-4")]
#[test]
fn tc_185_lists_and_configuration_are_deterministic() {
    let bindings = vec![
        binding("FR-4-AC-2", "suite-b", &["b"]),
        binding("FR-4-AC-1", "suite-a", &["a"]),
        binding("FR-4-AC-1", "suite-a", &["a"]),
    ];
    let runs = vec![
        run(
            "suite-b",
            vec![traced_entry("b", Outcome::Pass, "FR-4-AC-2")],
        ),
        run(
            "suite-a",
            vec![traced_entry("a", Outcome::Pass, "FR-4-AC-1")],
        ),
    ];
    let first = stmt(subject(), &bindings, &runs).expect("valid");
    let second = stmt(
        subject(),
        &[
            bindings[2].clone(),
            bindings[1].clone(),
            bindings[0].clone(),
        ],
        &[runs[1].clone(), runs[0].clone()],
    )
    .expect("valid");
    assert_eq!(first, second);
    assert_eq!(first.predicate.passed_tests, ["FR-4-AC-1", "FR-4-AC-2"]);
    assert_eq!(
        first
            .predicate
            .configuration
            .iter()
            .map(|item| item.name.as_str())
            .collect::<Vec<_>>(),
        ["suite-a", "suite-b"]
    );
}

#[trace("FR-185-AC-5")]
#[test]
fn tc_185_predicate_type_is_closed_and_has_exact_members() {
    let statement = stmt(subject(), &[], &[]).expect("valid");
    let value = serde_json::to_value(&statement).expect("serializes");
    let mut members = value
        .get("predicate")
        .and_then(Value::as_object)
        .expect("predicate object")
        .keys()
        .map(String::as_str)
        .collect::<Vec<_>>();
    members.sort_unstable();
    assert_eq!(
        members,
        [
            "configuration",
            "failedTests",
            "passedTests",
            "result",
            "warnedTests"
        ]
    );
    serde_json::from_value::<TestResultStatement>(value.clone()).expect("closed statement reads");
    let mut invalid = value;
    invalid["predicate"]["unexpected"] = json!(true);
    assert!(serde_json::from_value::<TestResultStatement>(invalid).is_err());
    serde_json::from_value::<TestResultPredicate>(json!({
        "result": "PASSED",
        "configuration": [],
        "passedTests": [],
        "warnedTests": [],
        "failedTests": [],
        "unexpected": true
    }))
    .expect_err("predicate rejects unknown members");
}

fn scope<'a>(required: &'a BTreeSet<String>, source: &'a SourceState) -> ExportScope<'a> {
    ExportScope {
        source_revision: REVISION,
        required,
        source,
        monitoring: None,
    }
}

fn passing_pair() -> (Vec<Binding>, Vec<RunRecord>) {
    (
        vec![binding("FR-9-AC-1", "suite-ok", &["ok"])],
        vec![run(
            "suite-ok",
            vec![traced_entry("ok", Outcome::Pass, "FR-9-AC-1")],
        )],
    )
}

/// The signed Test Matrix can name no test for a monitoring session.
#[trace("FR-030-AC-52", "FR-185-AC-17")]
#[test]
fn a_bound_session_needs_no_test_in_the_signed_matrix() {
    let symbol = "fsl-monitor-session:ward-records:AccessIsAudited";
    let violation = format!("{symbol}@2026-03-02T12:00:00.000Z");
    let bindings = [binding("FR-1-AC-1", "WARD", &[symbol])];
    let required = required(&["FR-1-AC-1"]);
    let mut partial = SourceState::default();
    partial.set_partial("FR-1-AC-1");
    let mut elsewhere = SourceState::default();
    elsewhere.add_carrier("FR-1-AC-1", "tests/a.rs", "works");
    for source in [SourceState::default(), partial, elsewhere] {
        for (name, outcome, expected) in [
            (symbol, Outcome::Pass, TestResult::Passed),
            (symbol, Outcome::Skip, TestResult::Warned),
            (violation.as_str(), Outcome::Fail, TestResult::Failed),
        ] {
            let runs = [run("WARD", vec![traced_entry(name, outcome, "FR-1-AC-1")])];
            let statement = build_statement(subject(), &bindings, &runs, scope(&required, &source))
                .expect("a statement");
            assert_eq!(
                statement.predicate.result, expected,
                "{outcome:?} {source:?}"
            );
        }
    }
}

/// A complete PASSED needs the declared population: a genuine one passes, and
/// each way of shrinking, emptying or mis-scoping it cannot.
#[trace("FR-185-AC-10")]
#[test]
fn tc_1792_001_a_complete_pass_needs_the_declared_population() {
    let (bindings, runs) = passing_pair();
    let source = source_of(&bindings);
    let full = required(&["FR-9-AC-1"]);

    // Healthy control.
    let statement =
        build_statement(subject(), &bindings, &runs, scope(&full, &source)).expect("valid");
    assert_eq!(statement.predicate.result, TestResult::Passed);
    assert_eq!(statement.predicate.passed_tests, ["FR-9-AC-1"]);

    // Empty graph: the population is declared, the graph proves none of it.
    let wider = required(&["FR-9-AC-1", "FR-9-AC-2"]);
    let omitted = build_statement(subject(), &bindings, &runs, scope(&wider, &source)).unwrap();
    assert_eq!(omitted.predicate.result, TestResult::Failed);
    assert_eq!(omitted.predicate.passed_tests, ["FR-9-AC-1"]);
    assert_eq!(omitted.predicate.failed_tests, ["FR-9-AC-2"]);
    let empty_graph = build_statement(subject(), &[], &[], scope(&full, &source)).unwrap();
    assert_eq!(empty_graph.predicate.result, TestResult::Failed);
    assert_eq!(empty_graph.predicate.failed_tests, ["FR-9-AC-1"]);

    // An empty declared population is not a complete one.
    let none = BTreeSet::new();
    assert_eq!(
        build_statement(subject(), &bindings, &runs, scope(&none, &source)),
        Err(ExportError::EmptyPopulation)
    );
}

/// A binding with no symbols proves nothing; an unrelated binding adds nothing.
#[trace("FR-185-AC-10")]
#[test]
fn tc_1792_002_zero_symbol_and_unrelated_bindings() {
    let (mut bindings, runs) = passing_pair();
    let source = source_of(&bindings);
    let full = required(&["FR-9-AC-1"]);
    let scope = scope(&full, &source);
    bindings.push(binding("FR-OTHER-AC-1", "suite-ok", &["ok"]));
    let unrelated = build_statement(subject(), &bindings, &runs, scope).unwrap();
    assert_eq!(unrelated.predicate.result, TestResult::Passed);
    assert_eq!(unrelated.predicate.passed_tests, ["FR-9-AC-1"]);

    bindings.push(binding("FR-9-AC-1", "suite-ok", &[]));
    let zero = build_statement(subject(), &bindings, &runs, scope).unwrap();
    assert_eq!(zero.predicate.result, TestResult::Failed);
    assert_eq!(zero.predicate.failed_tests, ["FR-9-AC-1"]);
}

/// A missing run and a duplicate failed entry cannot pass; the subject must be
/// the provenance's revision.
#[trace("FR-185-AC-8", "FR-185-AC-12")]
#[test]
fn tc_1792_003_missing_run_duplicate_failure_and_revision_mismatch() {
    let (bindings, runs) = passing_pair();
    let source = source_of(&bindings);
    let full = required(&["FR-9-AC-1"]);
    let scope = scope(&full, &source);
    let missing = build_statement(subject(), &bindings, &[], scope).unwrap();
    assert_eq!(missing.predicate.failed_tests, ["FR-9-AC-1"]);

    let duplicate = vec![run(
        "suite-ok",
        vec![
            traced_entry("ok", Outcome::Pass, "FR-9-AC-1"),
            traced_entry("ok", Outcome::Fail, "FR-9-AC-1"),
        ],
    )];
    let failed = build_statement(subject(), &bindings, &duplicate, scope).unwrap();
    assert_eq!(failed.predicate.result, TestResult::Failed);

    // Unrelated subject / old run against a new subject.
    let other = ExportScope {
        source_revision: "fedcba9876543210fedcba9876543210fedcba98",
        ..scope
    };
    assert!(matches!(
        build_statement(subject(), &bindings, &runs, other),
        Err(ExportError::RevisionMismatch { .. })
    ));
}

/// A signed matrix that does not say which tests carry a test case id cannot
/// withdraw a tagged test; one that says so can.
#[trace("FR-185-AC-14", "FR-185-AC-16")]
#[test]
fn a_matrix_without_all_carriers_leaves_a_tagged_test_undecided() {
    let full = required(&["FR-9-AC-1"]);
    let (mut bindings, runs) = passing_pair();
    bindings[0].origins = [(SymbolId::new("ok"), SymbolOrigin::Tagged)].into();
    let mut partial = SourceState::default();
    partial.set_partial("FR-9-AC-1");
    let mut other = SourceState::default();
    other.set_partial("FR-9-AC-2");
    for (source, expected) in [(&partial, TestResult::Warned), (&other, TestResult::Failed)] {
        let statement = build_statement(subject(), &bindings, &runs, scope(&full, source)).unwrap();
        assert_eq!(statement.predicate.result, expected, "{source:?}");
    }
}

/// The signed matrix is the source of the export: a test it no longer names is
/// failed or warned by the origin that was stored, and a failure stays failed.
#[trace("FR-185-AC-14")]
#[test]
fn a_test_the_signed_matrix_does_not_name_never_passes() {
    let full = required(&["FR-9-AC-1"]);
    let origins = [
        (Some(SymbolOrigin::Tagged), TestResult::Failed),
        (Some(SymbolOrigin::Untagged), TestResult::Warned),
        (None, TestResult::Warned),
    ];
    for (origin, unnamed) in origins {
        let (mut bindings, runs) = passing_pair();
        let named = source_of(&bindings);
        bindings[0].origins = origin
            .map(|origin| (SymbolId::new("ok"), origin))
            .into_iter()
            .collect();
        let failing = [run(
            "suite-ok",
            vec![traced_entry("ok", Outcome::Fail, "FR-9-AC-1")],
        )];
        let nowhere = SourceState::default();
        for (runs, source, expected) in [
            (&runs[..], &named, TestResult::Passed),
            (&runs[..], &nowhere, unnamed),
            (&failing[..], &named, TestResult::Failed),
            (&failing[..], &nowhere, TestResult::Failed),
        ] {
            let statement =
                build_statement(subject(), &bindings, runs, scope(&full, source)).unwrap();
            assert_eq!(
                statement.predicate.result, expected,
                "{origin:?} {source:?}"
            );
        }
    }
}

/// What the sessions of a store say of one obligation.
fn sessions(obligation: &str, fault: Fault) -> MonitoringReport {
    MonitoringReport {
        faults: vec![SessionFault {
            obligation: obligation.to_owned(),
            suite: "WARD".to_owned(),
            timestamp: Some("2026-03-02T12:00:00.000Z".to_owned()),
            symbol: "fsl-monitor-session:ward-records:AccessIsAudited".to_owned(),
            fault,
            text: String::new(),
        }],
        ..MonitoringReport::default()
    }
}

/// The provenance names no session, so a session only takes a pass away.
#[trace("FR-185-AC-17", "FR-280-AC-29")]
#[test]
fn tc_1555_061_a_session_takes_a_pass_away_and_gives_none() {
    let (bindings, runs) = passing_pair();
    let full = required(&["FR-9-AC-1"]);
    let source = source_of(&bindings);
    let lists = |runs: &[RunRecord], monitoring: &MonitoringReport| {
        let scope = ExportScope {
            source_revision: REVISION,
            required: &full,
            source: &source,
            monitoring: Some(monitoring),
        };
        let predicate = build_statement(subject(), &bindings, runs, scope)
            .unwrap()
            .predicate;
        [
            predicate.passed_tests,
            predicate.warned_tests,
            predicate.failed_tests,
        ]
        .map(|list| list.len())
    };
    let good = MonitoringReport::default();
    assert_eq!(lists(&runs, &good), [1, 0, 0]);
    assert_eq!(lists(&[], &good), [0, 0, 1], "a session replaces no run");
    let other = sessions("FR-9-AC-2", Fault::OpenViolation);
    assert_eq!(lists(&runs, &other), [1, 0, 0]);
    for (fault, expected) in [
        (Fault::OpenViolation, [0, 0, 1]),
        (Fault::NotAccepted, [0, 0, 1]),
        (Fault::NotNamed, [0, 0, 1]),
        (Fault::NotAPass, [0, 1, 0]),
        (Fault::NoLaterPass, [0, 1, 0]),
        (Fault::Ahead, [0, 1, 0]),
        (Fault::BehindHole, [0, 1, 0]),
        (Fault::RuleNotStated, [0, 1, 0]),
        (Fault::OtherSubject, [0, 0, 1]),
    ] {
        let state = sessions("FR-9-AC-1", fault);
        assert_eq!(lists(&runs, &state), expected, "{fault:?}");
        assert_eq!(lists(&[], &state), [0, 0, 1], "{fault:?}");
    }
}

/// What the sessions of a suite in a good state say of what happened before.
fn series(obligation: &str, lost: &[&str], pauses: Vec<Stretch>) -> MonitoringReport {
    MonitoringReport {
        series: vec![SeriesReport {
            obligation: obligation.to_owned(),
            suite: "WARD".to_owned(),
            source: None,
            authority: None,
            identity: None,
            rules: Vec::new(),
            first_event: None,
            since: None,
            holes: Vec::new(),
            pauses,
            rule_changes: Vec::new(),
            lost: lost.iter().map(|&text| text.to_owned()).collect(),
            claim: ClaimReport {
                claim: Claim::NotComplete,
                lacks: Vec::new(),
            },
        }],
        ..MonitoringReport::default()
    }
}

/// A statement names no period, so a loss before counts. A pause is none.
#[trace("FR-185-AC-17")]
#[test]
fn tc_2610_030_a_loss_before_warns_and_a_pause_does_not() {
    let (bindings, runs) = passing_pair();
    let full = required(&["FR-9-AC-1"]);
    let source = source_of(&bindings);
    let at = |text: &str| Moment::parse(text).unwrap();
    let pause = Stretch {
        from: at("2026-03-02T09:00:00Z"),
        to: at("2026-03-02T10:00:00Z"),
    };
    for (monitoring, passed, warned) in [
        (series("FR-9-AC-1", &["events 10 to 499"], vec![]), 0, 1),
        (series("FR-9-AC-2", &["events 10 to 499"], vec![]), 1, 0),
        (series("FR-9-AC-1", &[], vec![pause]), 1, 0),
    ] {
        let scope = ExportScope {
            source_revision: REVISION,
            required: &full,
            source: &source,
            monitoring: Some(&monitoring),
        };
        let statement = build_statement(subject(), &bindings, &runs, scope).unwrap();
        let predicate = statement.predicate;
        let found = (predicate.passed_tests.len(), predicate.warned_tests.len());
        assert_eq!(found, (passed, warned), "{monitoring:?}");
        assert_eq!(predicate.failed_tests.len(), 0);
    }
}
