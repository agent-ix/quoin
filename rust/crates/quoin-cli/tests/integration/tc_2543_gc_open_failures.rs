// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `quoin evidence gc` changes nothing that `quoin evidence audit` says of a
//! failure (FR-030-AC-53, FR-030-AC-54), against the real binary and, for every
//! small store, against the auditor's own rule.

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use std::fs;

use ix_trace_rs::trace;
use quoin_auditor::audit::{AuditInput, audit};
use quoin_evidence::store::{audit_runs, gc, write_run};
use quoin_evidence::types::{Outcome, RunEntry, RunRecord, STORE_SCHEMA_VERSION};
use quoin_evidence::{MemoryEvidence, SuiteId};
use quoin_quire_types::Obligation;
use serde_json::{Value, json};

use super::tc_2512_recorded_failures::Fixture;

const ID: &str = "FR-001-AC-1";
const RUNNER: [&str; 2] = ["entries", "cargo test 1.90.0"];
const SOURCE: &str = "#[trace(\"FR-001-AC-1\")]\n#[test]\nfn unit_case() {}\n\n#[test]\nfn other_case() {}\n\n#[test]\nfn unrelated() {}\n";

/// A suite, and the results of one run of it.
type Run = (
    &'static str,
    &'static [(&'static str, &'static str, Option<&'static str>)],
);

fn results(entries: &[(&str, &str, Option<&str>)]) -> String {
    let entries: Vec<Value> = entries
        .iter()
        .map(|(symbol, outcome, id)| {
            let mut entry = json!({ "symbol": symbol, "outcome": outcome, "path": "tests/a.rs" });
            if let Some(id) = id {
                entry["traceIds"] = json!([id]);
            }
            entry
        })
        .collect();
    json!({ "entries": entries }).to_string()
}

fn store_with(runs: &[Run]) -> Fixture {
    let fixture = Fixture::new();
    fs::write(fixture.repo.path().join("tests/a.rs"), SOURCE).unwrap();
    for (at, (suite, entries)) in (1..).zip(runs) {
        fixture.record(suite, at, RUNNER, &results(entries), &[]);
        fixture.quoin(&["evidence", "inspect-mocks", "--suite", suite]);
    }
    fixture
}

/// The text and the JSON of the audit with their `--strict` exit codes, and the
/// matrix.
fn answers(fixture: &Fixture) -> Vec<(String, Option<i32>)> {
    let commands: [&[&str]; 4] = [
        &["evidence", "audit", "--module", ".", "--strict"],
        &["evidence", "audit", "--module", ".", "--strict", "--json"],
        &["matrix", "--module", "."],
        &["matrix", "--module", ".", "--json"],
    ];
    commands
        .iter()
        .map(|command| {
            let output = fixture.quoin(command);
            (
                String::from_utf8(output.stdout).unwrap(),
                output.status.code(),
            )
        })
        .collect()
}

/// What `gc` deleted, as file names of runs.
fn collected(fixture: &Fixture) -> Vec<String> {
    let output = fixture.quoin(&["evidence", "gc", "--json"]);
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    report["deleted"]
        .as_array()
        .unwrap()
        .iter()
        .map(|path| {
            let path = path.as_str().unwrap();
            let (_, run) = path.split_once("/runs/").unwrap();
            run.replace("~3A", ":").trim_end_matches(".json").to_owned()
        })
        .collect()
}

#[trace("FR-030-AC-53", "FR-032-AC-24", "FR-032-AC-25", "FR-032-AC-28")]
#[test]
fn a_failure_of_an_unbound_test_is_named_after_gc_as_before_it() {
    let cases: [(&str, &[Run], bool); 4] = [
        (
            "the same suite, in the run of a healthy bound test",
            &[
                (
                    "SUITE-1",
                    &[
                        ("unit_case", "pass", Some(ID)),
                        ("other_case", "fail", Some(ID)),
                    ],
                ),
                ("SUITE-1", &[("unit_case", "pass", Some(ID))]),
            ],
            true,
        ),
        (
            "a healthy bound test in another suite",
            &[
                ("SUITE-1", &[("other_case", "fail", Some(ID))]),
                ("SUITE-2", &[("unit_case", "pass", Some(ID))]),
                ("SUITE-1", &[("unrelated", "pass", None)]),
            ],
            true,
        ),
        (
            "no passing test of the criterion",
            &[
                ("SUITE-1", &[("other_case", "fail", Some(ID))]),
                ("SUITE-1", &[("unrelated", "pass", None)]),
            ],
            false,
        ),
        (
            "an error, named by the source tag only",
            &[
                ("SUITE-1", &[("unit_case", "error", None)]),
                ("SUITE-1", &[("unrelated", "pass", None)]),
            ],
            false,
        ),
    ];
    for (case, runs, healthy) in cases {
        let fixture = store_with(runs);
        let before = answers(&fixture);
        let listed = |report: &Value| report["recordedFailures"].as_array().map(Vec::len);
        let report = fixture.json();
        assert_eq!(listed(&report), Some(1), "{case}: {report}");
        assert_eq!(
            report["healthy"] == json!([ID]),
            healthy,
            "{case}: {report}"
        );

        let deleted = collected(&fixture);
        assert_eq!(deleted, [String::new(); 0], "{case}");
        assert_eq!(answers(&fixture), before, "{case}");
    }
}

/// A failure ends with the pass of its own test. The run of that pass stays for
/// as long as a kept run still holds the failure, or the failure would return.
#[trace("FR-030-AC-53", "FR-030-AC-54", "FR-032-AC-25")]
#[test]
fn a_failure_that_a_later_run_passed_is_collected_and_does_not_return() {
    let fixture = store_with(&[
        (
            "SUITE-1",
            &[
                ("unit_case", "fail", Some(ID)),
                ("other_case", "fail", Some(ID)),
            ],
        ),
        ("SUITE-1", &[("unit_case", "pass", Some(ID))]),
        ("SUITE-1", &[("unrelated", "pass", None)]),
        ("SUITE-1", &[("unrelated", "pass", None)]),
    ]);
    let before = answers(&fixture);
    let symbols = |report: &Value| report["recordedFailures"][0]["symbol"].clone();
    assert_eq!(symbols(&fixture.json()), "other_case");
    assert_eq!(collected(&fixture), ["SUITE-1/2026-12-22T00:00:03Z"]);
    assert_eq!(answers(&fixture), before);
    assert_eq!(
        fixture.json()["recordedFailures"].as_array().unwrap().len(),
        1
    );

    // The other test passes as well: only the newest run is needed.
    let passed = results(&[
        ("unit_case", "pass", Some(ID)),
        ("other_case", "pass", Some(ID)),
    ]);
    fixture.record("SUITE-1", 5, RUNNER, &passed, &[]);
    assert!(fixture.json().get("recordedFailures").is_none());
    assert_eq!(
        collected(&fixture),
        [1, 2, 4].map(|at| format!("SUITE-1/2026-12-22T00:00:0{at}Z"))
    );
    assert!(fixture.json().get("recordedFailures").is_none());
}

fn obligation() -> Obligation {
    Obligation {
        id: ID.to_owned(),
        identity: None,
        document: None,
        statement: "the system SHALL do the thing".to_owned(),
        target_ids: None,
        method: None,
        criticality: None,
        parameters: None,
    }
}

/// The failures that the auditor lists over the store, as `audit_inputs` gives
/// it the runs.
fn listed(store: &MemoryEvidence) -> Value {
    let runs = audit_runs(store, &mut Vec::new()).unwrap();
    let report = audit(&AuditInput {
        obligations: vec![obligation()],
        runs: runs.newest,
        run_history: Some(runs.failure_history),
        ..AuditInput::default()
    });
    serde_json::to_value(report.unwrap().recorded_failures).unwrap()
}

/// Every suite of three runs of two tests and an unrelated newest run: `gc`
/// changes nothing that the auditor lists, and a second `gc` deletes nothing.
///
/// The first test is absent, passes or fails, each with one of two paths or with
/// none; the second is absent, passes or fails.
#[trace("FR-030-AC-53", "FR-030-AC-54")]
#[test]
fn gc_and_the_auditor_agree_on_which_failures_stand() {
    let entry = |symbol: &str, outcome: Outcome, path: Option<&str>| RunEntry {
        path: path.map(str::to_owned),
        trace_ids: Some(vec![ID.to_owned()]),
        ..RunEntry::new(symbol, outcome)
    };
    let mut runs: Vec<Vec<RunEntry>> = Vec::new();
    let mut first = vec![None];
    for outcome in [Outcome::Pass, Outcome::Fail] {
        first.extend([None, Some("a"), Some("b")].map(|path| Some(entry("first", outcome, path))));
    }
    let second = [
        None,
        Some(entry("second", Outcome::Pass, None)),
        Some(entry("second", Outcome::Error, None)),
    ];
    for one in &first {
        for other in &second {
            runs.push(one.iter().chain(other).cloned().collect());
        }
    }
    let record = |at: usize, entries: &[RunEntry]| RunRecord {
        schema_version: STORE_SCHEMA_VERSION,
        suite: SuiteId::new("SUITE-1"),
        tool: "some-tool 1.0.0".to_owned(),
        evidence_kind: None,
        timestamp: format!("2026-12-22T00:00:0{at}Z"),
        entries: entries.to_vec(),
    };
    let newest = [entry("unrelated", Outcome::Pass, None)];
    let (mut stores, mut collecting) = (0, 0);
    for one in &runs {
        for two in &runs {
            for three in &runs {
                let mut store = MemoryEvidence::new();
                for (at, entries) in [one, two, three].into_iter().enumerate() {
                    write_run(&mut store, &record(at, entries)).unwrap();
                }
                write_run(&mut store, &record(3, &newest)).unwrap();
                let before = listed(&store);
                let deleted = gc(&mut store, false, &mut Vec::new()).unwrap();
                assert_eq!(listed(&store), before, "{one:?}\n{two:?}\n{three:?}");
                let again = gc(&mut store, false, &mut Vec::new()).unwrap();
                assert_eq!(again, [String::new(); 0], "{one:?}\n{two:?}\n{three:?}");
                stores += 1;
                collecting += usize::from(!deleted.is_empty());
            }
        }
    }
    assert_eq!(stores, 9261);
    assert!(
        collecting > 1000,
        "{collecting} stores had a run to collect"
    );
}
