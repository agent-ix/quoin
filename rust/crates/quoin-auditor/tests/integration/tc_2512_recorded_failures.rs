// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The standing-failure rule (FR-032-AC-22..29) on live `audit` calls over runs
//! built in the test.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

use ix_trace_rs::trace;
use quoin_auditor::audit::{AuditInput, audit};
use quoin_evidence::types::{Binding, Outcome, RunEntry, RunRecord, STORE_SCHEMA_VERSION};
use quoin_evidence::{ObligationId, SuiteId, SymbolId};
use quoin_finding_types::{AuditReport, Severity};
use quoin_quire_types::{
    CoverageMatrixBinder, CoverageMatrixCriterion, CoverageMatrixRequirement, Obligation,
};

const ID: &str = "FR-9-AC-1";
const T1: &str = "2026-12-22T00:00:01Z";
const T2: &str = "2026-12-22T00:00:02Z";
const T3: &str = "2026-12-22T00:00:03Z";

fn ob(id: &str, targets: &[&str]) -> Obligation {
    Obligation {
        id: id.to_owned(),
        identity: None,
        document: None,
        statement: "the system SHALL do the thing".to_owned(),
        target_ids: Some(targets.iter().map(|id| (*id).to_owned()).collect()),
        method: None,
        criticality: None,
        parameters: None,
    }
}

fn traced(symbol: &str, outcome: Outcome, id: &str) -> RunEntry {
    RunEntry {
        trace_ids: Some(vec![id.to_owned()]),
        ..RunEntry::new(symbol, outcome)
    }
}

/// One run whose entries all name [`ID`].
fn run(suite: &str, timestamp: &str, entries: &[(&str, Outcome)]) -> RunRecord {
    let entries = entries
        .iter()
        .map(|(symbol, outcome)| traced(symbol, *outcome, ID))
        .collect();
    raw_run(suite, timestamp, entries)
}

fn raw_run(suite: &str, timestamp: &str, entries: Vec<RunEntry>) -> RunRecord {
    RunRecord {
        schema_version: STORE_SCHEMA_VERSION,
        suite: SuiteId::new(suite),
        tool: "some-tool".to_owned(),
        evidence_kind: None,
        timestamp: timestamp.to_owned(),
        entries,
    }
}

fn bind(suite: &str, symbol: &str) -> Binding {
    Binding {
        obligation: ObligationId::new(ID),
        suite: SuiteId::new(suite),
        symbols: vec![SymbolId::new(symbol)],
        lineage: None,
    }
}

/// An audit of [`ID`] over a whole history; the newest runs are its last per
/// suite, and every suite is already inspected for mocks.
fn input(bindings: Vec<Binding>, history: Vec<RunRecord>) -> AuditInput {
    let mut runs: Vec<RunRecord> = Vec::new();
    for run in &history {
        runs.retain(|kept| kept.suite != run.suite);
        runs.push(run.clone());
    }
    AuditInput {
        obligations: vec![ob(ID, &[])],
        bindings,
        mock_inspection_suites: Some(runs.iter().map(|r| r.suite.as_str().to_owned()).collect()),
        runs,
        run_history: Some(history),
        ..AuditInput::default()
    }
}

fn report(input: &AuditInput) -> AuditReport {
    audit(input).expect("a well-formed input is never refused")
}

/// `suite:symbol outcome timestamp` of each listed failure.
fn listed(report: &AuditReport) -> Vec<String> {
    report
        .recorded_failures
        .iter()
        .map(|f| {
            assert_eq!(f.obligation, ID);
            format!("{}:{} {} {}", f.suite, f.symbol, f.outcome, f.timestamp)
        })
        .collect()
}

#[trace("FR-032-AC-22")]
#[test]
fn a_criterion_that_never_ran_keeps_its_summary_and_adds_no_member() {
    let out = report(&input(vec![], vec![]));
    assert_eq!(
        serde_json::to_string(&out).unwrap(),
        r#"{"findings":[{"kind":"undischarged","obligation":"FR-9-AC-1","severity":"medium","summary":"no evidence is bound to FR-9-AC-1"}],"healthy":[],"unevaluated":[]}"#
    );
}

#[trace("FR-032-AC-23")]
#[test]
fn a_criterion_whose_runs_all_failed_says_so_and_names_each_failure() {
    let history = vec![
        run("smoke", T1, &[("t::b", Outcome::Error)]),
        run("unit", T1, &[("t::a", Outcome::Fail)]),
        // The suite's newest run does not mention the criterion at all.
        raw_run("unit", T2, vec![RunEntry::new("t::other", Outcome::Pass)]),
    ];
    let out = report(&input(vec![], history));
    assert_eq!(out.findings.len(), 1);
    assert_eq!(out.findings[0].kind, "undischarged");
    assert_eq!(out.findings[0].severity, Some(Severity::medium()));
    assert_eq!(
        out.findings[0].summary,
        "FR-9-AC-1 ran and failed, and no passing run is bound: \
         smoke:t::b errored in the run of 2026-12-22T00:00:01Z; \
         unit:t::a failed in the run of 2026-12-22T00:00:01Z"
    );
    assert_eq!(out.healthy, Vec::<String>::new());
    assert_eq!(out.recorded_failures.len(), 2);
}

/// Beside a pass a failure is listed and nothing else moves.
#[trace("FR-032-AC-24")]
#[test]
fn a_failure_beside_a_pass_is_listed_and_changes_nothing_else() {
    let pass = ("t::a", Outcome::Pass);
    let fail = ("t::b", Outcome::Fail);
    let cases = [
        ("same run", vec![run("unit", T1, &[pass, fail])], "unit"),
        (
            "earlier run of the suite",
            vec![run("unit", T1, &[fail]), run("unit", T2, &[pass])],
            "unit",
        ),
        (
            "another suite",
            vec![run("smoke", T1, &[fail]), run("unit", T1, &[pass])],
            "smoke",
        ),
    ];
    let clean = report(&input(
        vec![bind("unit", "t::a")],
        vec![run("unit", T1, &[pass])],
    ));
    assert_eq!(clean.healthy, [ID]);
    for (name, history, suite) in cases {
        let mut out = report(&input(vec![bind("unit", "t::a")], history));
        assert_eq!(
            listed(&out),
            [format!("{suite}:t::b fail 2026-12-22T00:00:01Z")],
            "{name}"
        );
        out.recorded_failures.clear();
        assert_eq!(out, clean, "{name}");
    }
}

#[trace("FR-032-AC-25")]
#[test]
fn only_a_strictly_later_pass_of_the_symbol_in_its_suite_ends_a_failure() {
    let fail = |at| run("unit", at, &[("t::a", Outcome::Fail)]);
    let pass = |suite, at, symbol| run(suite, at, &[(symbol, Outcome::Pass)]);
    let first = "unit:t::a fail 2026-12-22T00:00:01Z";
    let cases: [(&str, Vec<RunRecord>, &[&str]); 9] = [
        ("later pass", vec![fail(T1), pass("unit", T2, "t::a")], &[]),
        (
            "failed again",
            vec![fail(T1), pass("unit", T2, "t::a"), fail(T3)],
            &["unit:t::a fail 2026-12-22T00:00:03Z"],
        ),
        (
            "earlier pass",
            vec![pass("unit", T1, "t::a"), fail(T2)],
            &["unit:t::a fail 2026-12-22T00:00:02Z"],
        ),
        (
            "equal instant, pass supplied last",
            vec![fail(T1), pass("unit", "2026-12-22T00:00:01.000Z", "t::a")],
            &[first],
        ),
        (
            "equal instant, pass supplied first",
            vec![pass("unit", "2026-12-22T00:00:01.000Z", "t::a"), fail(T1)],
            &[first],
        ),
        (
            "same run",
            vec![run(
                "unit",
                T1,
                &[("t::a", Outcome::Fail), ("t::a", Outcome::Pass)],
            )],
            &[first],
        ),
        (
            "another symbol",
            vec![fail(T1), pass("unit", T2, "t::b")],
            &[first],
        ),
        (
            "another suite",
            vec![fail(T1), pass("smoke", T2, "t::a")],
            &[first],
        ),
        (
            "a later skip",
            vec![fail(T1), run("unit", T2, &[("t::a", Outcome::Skip)])],
            &[first],
        ),
    ];
    for (name, history, expected) in cases {
        assert_eq!(listed(&report(&input(vec![], history))), expected, "{name}");
    }
}

#[trace("FR-032-AC-26")]
#[test]
fn each_symbol_is_listed_once_per_suite_in_one_order() {
    let mut history = vec![
        run("unit", T1, &[("t::b", Outcome::Error)]),
        run(
            "unit",
            T2,
            &[
                ("t::b", Outcome::Fail),
                ("t::a", Outcome::Error),
                ("t::a", Outcome::Fail),
            ],
        ),
        run("smoke", T3, &[("t::b", Outcome::Fail)]),
    ];
    let expected = [
        "smoke:t::b fail 2026-12-22T00:00:03Z",
        "unit:t::a error 2026-12-22T00:00:02Z",
        "unit:t::b fail 2026-12-22T00:00:02Z",
    ];
    assert_eq!(listed(&report(&input(vec![], history.clone()))), expected);
    history.reverse();
    for run in &mut history {
        run.entries.reverse();
    }
    assert_eq!(listed(&report(&input(vec![], history))), expected);
}

#[trace("FR-032-AC-28")]
#[test]
fn without_a_history_the_newest_runs_are_the_history() {
    let mut audited = input(
        vec![],
        vec![
            run("smoke", T1, &[("t::a", Outcome::Fail)]),
            run("unit", T1, &[("t::a", Outcome::Fail)]),
            raw_run("unit", T2, vec![]),
        ],
    );
    assert_eq!(listed(&report(&audited)).len(), 2);
    audited.run_history = None;
    assert_eq!(
        listed(&report(&audited)),
        ["smoke:t::a fail 2026-12-22T00:00:01Z"]
    );
}

fn matrix(id: &str, binders: &[(&str, &str)]) -> CoverageMatrixRequirement {
    CoverageMatrixRequirement {
        document: "spec/FR-9.md".to_owned(),
        carried: None,
        criteria: vec![CoverageMatrixCriterion {
            id: id.to_owned(),
            method: None,
            binders: binders
                .iter()
                .map(|(path, name)| CoverageMatrixBinder {
                    path: (*path).to_owned(),
                    line: 1,
                    column: 1,
                    qualified_name: (*name).to_owned(),
                    kind: "test_function".to_owned(),
                    ignored: false,
                })
                .collect(),
            identity: None,
            unbacked_claims: Vec::new(),
            status: "tagged".to_owned(),
        }],
    }
}

/// The join a passing entry binds through: a named test case, and the matrix's
/// symbol unless its file is unknown and more than one file has it.
#[trace("FR-032-AC-29")]
#[test]
fn a_failure_is_joined_the_way_a_pass_is() {
    let mut audited = input(
        vec![],
        vec![raw_run(
            "unit",
            T1,
            vec![
                traced("scenario", Outcome::Fail, "TC-EV-1"),
                traced("elsewhere", Outcome::Fail, "FR-404-AC-1"),
                RunEntry::new("once", Outcome::Fail),
                RunEntry::new("twice", Outcome::Fail),
                RunEntry {
                    path: Some("b.rs".to_owned()),
                    ..RunEntry::new("placed", Outcome::Fail)
                },
            ],
        )],
    );
    audited.obligations = vec![ob(ID, &["TC-EV-1"])];
    audited.coverage_matrix = Some(vec![matrix(
        ID,
        &[
            ("a.rs", "once"),
            ("a.rs", "twice"),
            ("b.rs", "twice"),
            ("a.rs", "placed"),
            ("b.rs", "placed"),
        ],
    )]);
    let symbols: Vec<String> = report(&audited)
        .recorded_failures
        .into_iter()
        .map(|failure| failure.symbol)
        .collect();
    assert_eq!(symbols, ["once", "placed", "scenario"]);
}

/// One store with a healthy, a stale and an unbound criterion.
#[trace("FR-032-AC-29")]
#[test]
fn the_coverage_matrix_changes_only_the_failures_and_the_unbound_summary() {
    let ids = ["FR-9-AC-1", "FR-9-AC-2", "FR-9-AC-3"];
    let on = |id: &str, symbol| Binding {
        obligation: ObligationId::new(id),
        ..bind("unit", symbol)
    };
    let mut audited = input(
        vec![on(ids[0], "healthy"), on(ids[1], "stale")],
        vec![raw_run(
            "unit",
            T1,
            vec![
                traced("healthy", Outcome::Pass, ids[0]),
                RunEntry::new("stale", Outcome::Fail),
                RunEntry::new("untraced", Outcome::Fail),
            ],
        )],
    );
    audited.obligations = ids.iter().map(|id| ob(id, &[])).collect();
    let mut without = report(&audited);
    audited.coverage_matrix = Some(vec![
        matrix(ids[0], &[("a.rs", "healthy"), ("a.rs", "untraced")]),
        matrix(ids[1], &[("a.rs", "stale")]),
        matrix(ids[2], &[("a.rs", "untraced")]),
    ]);
    let mut with = report(&audited);

    assert_eq!(without.healthy, [ids[0]]);
    let kinds: Vec<&str> = without.findings.iter().map(|f| f.kind.as_str()).collect();
    assert_eq!(kinds, ["stale-evidence", "undischarged"]);
    assert_eq!(without.recorded_failures.len(), 0);
    assert_eq!(with.recorded_failures.len(), 3);
    assert_ne!(with.findings[1].summary, without.findings[1].summary);

    with.recorded_failures.clear();
    with.findings[1].summary = String::new();
    without.findings[1].summary = String::new();
    assert_eq!(with, without);
}
