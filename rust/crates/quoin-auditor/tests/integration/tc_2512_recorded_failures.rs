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
use proptest::prelude::*;
use quoin_auditor::audit::{AuditInput, audit};
use quoin_evidence::monitoring::{Fault, MonitoringReport, SessionFault};
use quoin_evidence::store::{TestFiles, failure_history};
use quoin_evidence::types::{
    Binding, GoneTest, Outcome, RunEntry, RunRecord, STORE_SCHEMA_VERSION,
};
use quoin_evidence::{ObligationId, SuiteId, SymbolId};
use quoin_finding_types::{AuditReport, Severity, StaleCause, UnevaluatedCheck};
use quoin_quire_types::Obligation;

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
        source: None,
        measured_suite: None,
    }
}

fn bind(suite: &str, symbol: &str) -> Binding {
    Binding {
        obligation: ObligationId::new(ID),
        suite: SuiteId::new(suite),
        symbols: vec![SymbolId::new(symbol)],
        origins: std::collections::BTreeMap::new(),
        files: std::collections::BTreeMap::new(),
        skip_marked: std::collections::BTreeSet::new(),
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

/// Beside a pass a failure takes the criterion out of the healthy set.
#[trace("FR-032-AC-24")]
#[test]
fn a_failure_beside_a_pass_is_a_finding() {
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
        let out = report(&input(vec![bind("unit", "t::a")], history));
        assert_eq!(
            listed(&out),
            [format!("{suite}:t::b fail 2026-12-22T00:00:01Z")],
            "{name}"
        );
        assert_eq!(out.healthy, Vec::<String>::new(), "{name}");
        assert_eq!(out.findings.len(), 1, "{name}");
        assert_eq!(out.findings[0].kind, "stale-evidence", "{name}");
        assert_eq!(out.findings[0].cause, Some(StaleCause::FailedRun), "{name}");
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

/// Two tests of one name in two files are told apart when both paths are known.
#[trace("FR-032-AC-25")]
#[test]
fn a_pass_at_another_path_does_not_end_a_failure() {
    let at = |path: Option<&str>, outcome| RunEntry {
        path: path.map(str::to_owned),
        ..traced("works", outcome, ID)
    };
    let (a, b) = (Some("tests/a.rs"), Some("tests/b.rs"));
    for (failed, passed, stands) in [
        (b, a, true),
        (b, b, false),
        (b, None, false),
        (None, a, false),
        (None, None, false),
    ] {
        let history = vec![
            raw_run("unit", T1, vec![at(failed, Outcome::Fail)]),
            raw_run("unit", T2, vec![at(passed, Outcome::Pass)]),
        ];
        assert_eq!(
            listed(&report(&input(vec![], history))).len(),
            usize::from(stands),
            "failed at {failed:?}, passed at {passed:?}"
        );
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

/// Supplying the history moves the list, the unbound summary and the finding of a test
/// that failed last, nothing else.
#[trace("FR-032-AC-29")]
#[test]
fn the_history_changes_only_what_names_a_failure() {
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
                traced("stale", Outcome::Fail, ids[1]),
                traced("beside", Outcome::Fail, ids[0]),
                traced("unbound", Outcome::Fail, "TC-3"),
            ],
        )],
    );
    audited.obligations = vec![ob(ids[0], &[]), ob(ids[1], &[]), ob(ids[2], &["TC-3"])];
    let mut with = report(&audited);
    audited.run_history = Some(vec![]);
    let without = report(&audited);

    assert_eq!(without.healthy, [ids[0]]);
    let kinds: Vec<&str> = without.findings.iter().map(|f| f.kind.as_str()).collect();
    assert_eq!(kinds, ["stale-evidence", "undischarged"]);
    assert_eq!(without.recorded_failures.len(), 0);
    let symbols: Vec<&str> = with.recorded_failures.iter().map(|f| &*f.symbol).collect();
    assert_eq!(symbols, ["beside", "stale", "unbound"]);
    assert_eq!(with.healthy, Vec::<String>::new());
    let beside = with.findings.remove(0);
    assert_eq!(
        (beside.obligation.as_str(), beside.kind.as_str()),
        (ids[0], "stale-evidence")
    );
    assert_ne!(with.findings[1].summary, without.findings[1].summary);

    with.recorded_failures.clear();
    with.findings[1]
        .summary
        .clone_from(&without.findings[1].summary);
    with.healthy.clone_from(&without.healthy);
    assert_eq!(with, without);
}

/// An open violation of a monitoring session is no part of the run history, so
/// it is listed without one. A session that is only no pass is no failure.
#[trace("FR-032-AC-31", "FR-032-AC-52")]
#[test]
fn tc_1555_062_an_open_violation_is_listed_when_the_history_was_left_out() {
    let fault = |timestamp: &str, fault: Fault| SessionFault {
        obligation: ID.to_owned(),
        suite: "ward".to_owned(),
        timestamp: Some(timestamp.to_owned()),
        symbol: "session".to_owned(),
        fault,
        text: "is what the session says".to_owned(),
    };
    let mut audited = input(
        vec![bind("unit", "t::a")],
        vec![run(
            "unit",
            T1,
            &[("t::a", Outcome::Pass), ("t::b", Outcome::Fail)],
        )],
    );
    audited.monitoring = Some(MonitoringReport {
        faults: vec![
            fault(T1, Fault::OpenViolation),
            fault(T2, Fault::OpenViolation),
            fault(T3, Fault::NotAPass),
        ],
        ..MonitoringReport::default()
    });
    let open = [T1, T2].map(|at| format!("ward:session fail {at}"));
    let with = report(&audited);
    assert_eq!(listed(&with)[..1], [format!("unit:t::b fail {T1}")]);
    assert_eq!(listed(&with)[1..], open);
    audited.run_history = Some(vec![]);
    let without = report(&audited);
    assert_eq!(listed(&without), open);
    assert_eq!(without.findings, with.findings);
    assert_eq!(without.healthy, Vec::<String>::new());
}

const SECOND: &str = "FR-9-AC-2";

/// Few symbols, paths, ids and instants, so ties, re-tagging and repeated
/// symbols in one run are common. Two of the timestamps are one instant.
fn entries() -> impl Strategy<Value = Vec<RunEntry>> {
    let outcome = prop::sample::select(vec![
        Outcome::Pass,
        Outcome::Pass,
        Outcome::Fail,
        Outcome::Error,
        Outcome::Skip,
    ]);
    let path = prop::sample::select(vec![None, Some("a.rs"), Some("b.rs")]);
    let ids = prop::sample::subsequence(vec![ID, SECOND, "TC-1", "FR-404-AC-1"], 0..=2);
    let symbol = prop::sample::select(vec!["t::a", "t::b"]);
    let entry = (symbol, outcome, path, ids).prop_map(|(symbol, outcome, path, ids)| RunEntry {
        path: path.map(str::to_owned),
        trace_ids: Some(ids.into_iter().map(str::to_owned).collect()),
        ..RunEntry::new(symbol, outcome)
    });
    prop::collection::vec(entry, 0..5)
}

fn suite_runs(suite: &'static str) -> impl Strategy<Value = Vec<RunRecord>> {
    let at = prop::sample::select(vec![T1, "2026-12-22T00:00:01.000Z", T2, T3]);
    let run = (at, entries()).prop_map(move |(at, entries)| raw_run(suite, at, entries));
    prop::collection::vec(run, 0..7)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4096))]

    /// The reduced history names exactly what every run would.
    #[trace("FR-032-AC-28")]
    #[test]
    fn the_reduced_history_names_what_the_full_one_does(
        smoke in suite_runs("smoke"),
        unit in suite_runs("unit"),
    ) {
        let mut audited = input(vec![], [smoke.clone(), unit.clone()].concat());
        audited.obligations = vec![ob(ID, &[]), ob(SECOND, &["TC-1"])];
        let full = report(&audited);
        audited.run_history = Some([failure_history(&smoke, &TestFiles::default()), failure_history(&unit, &TestFiles::default())].concat());
        prop_assert_eq!(report(&audited), full);
    }
}

/// Many green runs after one bad one add nothing to what the audit reads.
#[trace("FR-032-AC-28")]
#[test]
fn the_reduced_history_does_not_grow_with_the_number_of_runs() {
    let size = |green: usize| {
        let mut runs = vec![run("unit", T1, &[("t::a", Outcome::Error)])];
        runs.extend((0..green).map(|n| {
            let at = format!("2026-12-23T{:02}:{:02}:00Z", n / 60, n % 60);
            run(
                "unit",
                &at,
                &[("t::a", Outcome::Pass), ("t::b", Outcome::Pass)],
            )
        }));
        let reduced = failure_history(&runs, &TestFiles::default());
        assert_eq!(listed(&report(&input(vec![], reduced.clone()))).len(), 0);
        serde_json::to_string(&reduced).unwrap().len()
    };
    assert_eq!(size(1), size(1000));
}

#[trace("FR-032-AC-61")]
#[test]
fn a_failure_of_a_test_that_is_gone_is_listed_and_changes_nothing() {
    let history = vec![run(
        "unit",
        T1,
        &[("t::a", Outcome::Pass), ("t::b", Outcome::Fail)],
    )];
    let mut given = input(vec![bind("unit", "t::a")], history);
    given.gone_tests = vec![GoneTest {
        suite: SuiteId::new("unit"),
        symbol: SymbolId::new("t::b"),
    }];
    let out = report(&given);
    assert_eq!(out.healthy, [ID]);
    assert_eq!(out.findings, vec![]);
    assert!(out.recorded_failures[0].no_longer_in_source);
}

#[trace("FR-032-AC-31")]
#[test]
fn an_audit_without_its_history_calls_no_criterion_healthy() {
    let history = vec![run("unit", T1, &[("t::a", Outcome::Pass)])];
    let mut given = input(vec![bind("unit", "t::a")], history);
    given.run_history = Some(Vec::new());
    given.history_left_out = true;
    let out = report(&given);
    assert_eq!(out.healthy, Vec::<String>::new());
    assert_eq!(
        out.unevaluated[0].check,
        UnevaluatedCheck::RECORDED_FAILURES
    );
}
