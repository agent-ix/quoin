// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `quoin evidence audit`, `quoin matrix` and `quoin advise` say the same before and
//! after `quoin evidence gc` (FR-030-AC-53 to FR-030-AC-56), against the real binary
//! and, for every small store, against the auditor's and the matrix's own rules.

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;

use ix_trace_rs::trace;
use quoin_assurance::matrix::{MatrixRun, bounded_runs};
use quoin_auditor::audit::{AuditInput, audit};
use quoin_evidence::qualify::{
    AuditOutcome, HostObservations, Qualification, Request, RetainedRun, RunObservation, qualify,
};
use quoin_evidence::store::{audit_runs, gc, read_bindings, write_bindings, write_run};
use quoin_evidence::types::{Binding, Outcome, RunEntry, RunRecord, STORE_SCHEMA_VERSION};
use quoin_evidence::{EvidenceSource, MemoryEvidence, ObligationId, SuiteId};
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

/// The text and the JSON of the audit with their `--strict` exit codes, of the
/// matrix and of the advice.
fn answers(fixture: &Fixture) -> Vec<(String, Option<i32>)> {
    let commands: [&[&str]; 6] = [
        &["evidence", "audit", "--module", ".", "--strict"],
        &["evidence", "audit", "--module", ".", "--strict", "--json"],
        &["matrix", "--module", "."],
        &["matrix", "--module", ".", "--json"],
        &["advise", "--module", "."],
        &["advise", "--module", ".", "--json"],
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
    let cases: [(&str, &[Run]); 5] = [
        (
            "the bound test is in no later run, and the failure names its criterion",
            &[
                ("SUITE-1", &[("unit_case", "pass", Some(ID))]),
                ("SUITE-1", &[("other_case", "fail", Some(ID))]),
            ],
        ),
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
        ),
        (
            "a healthy bound test in another suite",
            &[
                ("SUITE-1", &[("other_case", "fail", Some(ID))]),
                ("SUITE-2", &[("unit_case", "pass", Some(ID))]),
                ("SUITE-1", &[("unrelated", "pass", None)]),
            ],
        ),
        (
            "no passing test of the criterion",
            &[
                ("SUITE-1", &[("other_case", "fail", Some(ID))]),
                ("SUITE-1", &[("unrelated", "pass", None)]),
            ],
        ),
        (
            "an error, named by the source tag only",
            &[
                ("SUITE-1", &[("unit_case", "error", None)]),
                ("SUITE-1", &[("unrelated", "pass", None)]),
            ],
        ),
    ];
    for (case, runs) in cases {
        let fixture = store_with(runs);
        let before = answers(&fixture);
        let listed = |report: &Value| report["recordedFailures"].as_array().map(Vec::len);
        let report = fixture.json();
        assert_eq!(listed(&report), Some(1), "{case}: {report}");

        let deleted = collected(&fixture);
        assert_eq!(deleted, [] as [String; 0], "{case}");
        assert_eq!(answers(&fixture), before, "{case}");
    }
}

/// The matrix names an earlier pass that a later result superseded, and says when
/// only an older run of the suite names the criterion.
#[trace("FR-030-AC-56")]
#[test]
fn the_matrix_says_the_same_of_a_superseded_run_after_gc() {
    let passed: Run = ("SUITE-1", &[("unit_case", "pass", Some(ID))]);
    let last: [Run; 4] = [
        ("SUITE-1", &[("unit_case", "fail", Some(ID))]),
        ("SUITE-1", &[("unit_case", "skip", Some(ID))]),
        ("SUITE-1", &[("unrelated", "pass", None)]),
        ("SUITE-1", &[("unit_case", "pass", Some(ID))]),
    ];
    for (last, oldest_only) in last.into_iter().zip([true, true, true, false]) {
        let fixture = store_with(&[passed, passed, last]);
        let before = answers(&fixture);
        let expected = if oldest_only { 1..=1 } else { 1..=2 };
        let expected: Vec<String> = expected
            .map(|at| format!("SUITE-1/2026-12-22T00:00:0{at}Z"))
            .collect();
        assert_eq!(collected(&fixture), expected, "{last:?}");
        assert_eq!(answers(&fixture), before, "{last:?}");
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

/// Answers every signature request with a valid owner signature.
#[cfg(unix)]
pub(super) const VERIFIER: &str = r#"#!/bin/sh
if [ "$1" = --version ]; then echo 'engineering-assurance 0.10.1'; exit 0; fi
rev=$(sed -n 's/.*"revision":"\([0-9a-f]*\)".*/\1/p')
printf '{"protocol":"engineering-assurance.signature-verify-result/v1","kind":"commit","status":"signed_valid","verified_commit_id":"%s","signer":{"mapping":"mapped","principal":"owner@example.invalid"}}\n' "$rev"
"#;

/// Record the decision to rely on a hand-written inspection attestation.
#[cfg(unix)]
pub(super) fn rely_on_hand_written(fixture: &Fixture, tools: &std::path::Path) {
    let context = json!({
        "name": "hand-written", "version": "1", "configuration": "none",
        "validationCorpus": "checklist", "inputContract": "quoin.inspection-attestation/v1",
        "environment": "workstation",
    });
    let trust = json!({
        "schemaVersion": 1, "id": "ETD-1", "decision": "relied-upon",
        "use": {
            "id": "qualify-inspection-act", "intendedFunction": "record findings",
            "permittedDecisions": ["qualify-inspection-act"],
        },
        "acceptedContext": context, "observedContext": context,
        "revalidateOn": [
            "producer-version", "configuration", "validation-corpus", "input-contract",
            "environment",
        ],
        "validationEvidence": [{ "id": "review-1", "reference": "docs/checklist.md" }],
        "limitations": [], "owner": "owner@example.invalid",
        "decidedAt": "2026-12-01T00:00:00Z",
    });
    let decision = tools.join("trust.json");
    fs::write(&decision, trust.to_string()).unwrap();
    let relied = fixture.quoin(&[
        "evidence",
        "trust",
        "--decision",
        decision.to_str().unwrap(),
    ]);
    assert!(relied.status.success(), "{relied:?}");
}

/// A signed attestation of an ordinary run qualifies its criterion only while the
/// run is there, so `gc` keeps the run.
#[cfg(unix)]
#[trace("FR-030-AC-55", "FR-030-AC-8")]
#[test]
fn a_signed_inspection_of_a_run_qualifies_after_gc_as_before_it() {
    let fixture = Fixture::new();
    let repo = fixture.repo.path();
    let tools = tempfile::tempdir().unwrap();
    let (verifier, signers) = (tools.path().join("verify"), tools.path().join("signers"));
    quoin_test_support::write_script(&verifier, VERIFIER.as_bytes()).unwrap();
    fs::write(&signers, "fixture\n").unwrap();
    let spec = fs::read_to_string(repo.join("spec/FR-001.md")).unwrap();
    let spec = spec.replace("| It works. |  |", "| It works. | Inspection |");
    fs::write(repo.join("spec/FR-001.md"), spec).unwrap();

    let git = |arguments: &[&str]| {
        let mut command = std::process::Command::new("git");
        command.arg("-C").arg(repo);
        command.env("GIT_CONFIG_GLOBAL", "/dev/null");
        for setting in [
            "user.name=t",
            "user.email=t@example.invalid",
            "commit.gpgsign=false",
        ] {
            command.args(["-c", setting]);
        }
        assert!(command.args(arguments).status().unwrap().success());
    };
    let commit = |subject: &str| {
        git(&["add", "-A"]);
        git(&["commit", "-q", "-m", subject]);
    };
    let run = |at: u8| format!("spec/evidence/runs/SUITE-1/2026-12-22T00~3A00~3A0{at}Z.json");
    let passed = results(&[("review", "pass", None)]);
    git(&["init", "-q"]);
    for at in [1, 2] {
        fixture.record("SUITE-1", at, RUNNER, &passed, &[]);
    }
    rely_on_hand_written(&fixture, tools.path());
    commit("record");
    let attestation = json!({
        "protocol": "quoin.inspection-attestation/v1",
        "targets": [{
            "target": {
                "source": "acceptance-criterion", "document": "spec/FR-001.md", "id": ID,
                "origin": "authored-row",
            },
            "material": [run(1)],
            "questions": [{ "id": "Q1", "text": "Complete?", "finding": "pass", "note": "yes" }],
        }],
        "procedure": "read",
        "recording_tool": { "name": "hand-written", "version": "1" },
        "ci_not_applicable_reason": "requires-human-judgement",
    });
    fs::create_dir_all(repo.join("spec/evidence/inspections")).unwrap();
    fs::write(
        repo.join("spec/evidence/inspections/one.json"),
        attestation.to_string(),
    )
    .unwrap();
    commit("attest");
    fixture.record("SUITE-1", 3, RUNNER, &passed, &[]);
    commit("record again");

    let status = || {
        let output = fixture.quoin(&[
            "matrix",
            "--module",
            ".",
            "--json",
            "--engineering-assurance",
            verifier.to_str().unwrap(),
            "--allowed-signers",
            signers.to_str().unwrap(),
        ]);
        let matrix: Value = serde_json::from_slice(&output.stdout).unwrap();
        let criterion = &matrix["requirements"][0]["criteria"][0];
        criterion["analysis_evidence"][0]["status"].clone()
    };
    assert_eq!(status(), "qualified-record");
    assert_eq!(collected(&fixture), ["SUITE-1/2026-12-22T00:00:02Z"]);
    commit("collect");
    assert_eq!(status(), "qualified-record");

    // The run is what qualifies it.
    fs::remove_file(repo.join(run(1))).unwrap();
    assert_eq!(status(), "wrong-revision");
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

/// The binding that recording the runs of the store makes: each test that passed.
fn binding(store: &MemoryEvidence) -> Vec<Binding> {
    let runs = retained(store);
    let entries = runs.iter().flat_map(|run| &run.record.entries);
    let bound = entries.filter(|entry| entry.outcome == Outcome::Pass && entry.trace_ids.is_some());
    let symbols: BTreeSet<_> = bound.map(|entry| entry.symbol.clone()).collect();
    let binding = Binding {
        obligation: ObligationId::new(ID),
        suite: SuiteId::new("SUITE-1"),
        symbols: symbols.into_iter().collect(),
        origins: BTreeMap::new(),
        files: BTreeMap::new(),
        skip_marked: BTreeSet::new(),
        lineage: None,
    };
    (!binding.symbols.is_empty())
        .then_some(binding)
        .into_iter()
        .collect()
}

fn retained(store: &MemoryEvidence) -> Vec<RetainedRun> {
    let files = store.list_files("runs/SUITE-1").unwrap();
    let read = |file: String| {
        let file = format!("runs/SUITE-1/{file}");
        let text = store.read(&file).unwrap().unwrap();
        RetainedRun {
            record: serde_json::from_str(&text).unwrap(),
            file,
            report: None,
            observation: RunObservation::default(),
        }
    };
    files.into_iter().map(read).collect()
}

/// What the matrix says of the criterion, from all the runs of the store: how they
/// qualify it, and which run backs its binding.
fn qualified(store: &MemoryEvidence) -> (Qualification, Vec<MatrixRun>) {
    let runs = retained(store);
    let bindings = read_bindings(store).unwrap().bindings;
    let backing = bounded_runs(&bindings, &runs);
    let qualification = qualify(&Request {
        obligation: ID,
        declared_method: Some("Analysis"),
        runs: &runs,
        audit: Some(&AuditOutcome {
            healthy: true,
            details: Vec::new(),
        }),
        target: None,
        host: &HostObservations::default(),
    });
    (qualification, backing)
}

/// The runs of `all` after one more, `last`. The runs that `kept` no longer has name
/// their files still, but their failures, which had ended, name no criterion.
fn as_without_gc(all: &MemoryEvidence, kept: &MemoryEvidence, last: &RunRecord) -> Value {
    let kept: BTreeSet<_> = retained(kept).into_iter().map(|run| run.file).collect();
    let mut store = MemoryEvidence::new();
    for mut run in retained(all) {
        if !kept.contains(&run.file) {
            let entries = run.record.entries.iter_mut();
            let failed = entries.filter(|entry| entry.outcome != Outcome::Pass);
            failed.for_each(|entry| entry.trace_ids = None);
        }
        write_run(&mut store, &run.record).unwrap();
    }
    write_run(&mut store, last).unwrap();
    listed(&store)
}

/// Every suite of three runs of two tests and a newest run: `gc` changes nothing
/// that the auditor lists or that the matrix says, and a second `gc` deletes
/// nothing. A pass of the first test after `gc`, in each file and in none, ends and
/// lists the failures of the kept runs as without `gc`.
///
/// The first test is absent, passes or fails, each with one of two paths or with
/// none; the second is absent, passes or fails. The newest run holds a test of the
/// same criterion or one of none, or the first test, which failed or was skipped.
#[trace("FR-030-AC-53", "FR-030-AC-54", "FR-030-AC-56")]
#[test]
fn audit_and_matrix_say_the_same_of_every_small_store_after_gc() {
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
        source: None,
        measured_suite: None,
    };
    let newest = [
        entry("unrelated", Outcome::Pass, None),
        RunEntry::new("unrelated", Outcome::Pass),
        entry("first", Outcome::Fail, None),
        entry("first", Outcome::Skip, None),
    ];
    let later =
        [None, Some("a"), Some("b")].map(|path| record(4, &[entry("first", Outcome::Pass, path)]));
    let (mut stores, mut collecting) = (0, 0);
    for one in &runs {
        for two in &runs {
            for three in &runs {
                for newest in &newest {
                    let mut store = MemoryEvidence::new();
                    for (at, entries) in [one, two, three].into_iter().enumerate() {
                        write_run(&mut store, &record(at, entries)).unwrap();
                    }
                    write_run(&mut store, &record(3, std::slice::from_ref(newest))).unwrap();
                    let bindings = binding(&store);
                    write_bindings(&mut store, &bindings).unwrap();
                    let case = || format!("{one:?}\n{two:?}\n{three:?}\n{newest:?}");
                    let before = (listed(&store), qualified(&store));
                    let all = store.clone();
                    let deleted = gc(&mut store, false, &mut Vec::new()).unwrap();
                    assert_eq!((listed(&store), qualified(&store)), before, "{}", case());
                    let again = gc(&mut store, false, &mut Vec::new()).unwrap();
                    assert_eq!(again, [] as [String; 0], "{}", case());
                    for last in later.iter().filter(|_| !deleted.is_empty()) {
                        let expected = as_without_gc(&all, &store, last);
                        let mut after = store.clone();
                        write_run(&mut after, last).unwrap();
                        assert_eq!(listed(&after), expected, "{}\n{last:?}", case());
                    }
                    stores += 1;
                    collecting += usize::from(!deleted.is_empty());
                }
            }
        }
    }
    assert_eq!(stores, 37044);
    assert!(
        collecting > 1000,
        "{collecting} stores had a run to collect"
    );
}

/// A step of a history: a run of a suite, or a `gc`.
enum Act<'a> {
    Run(&'a str, Vec<RunEntry>),
    Gc,
}

/// The failures that the auditor lists after `acts`, and after them without a `gc`.
fn listed_with_gc_and_without(acts: &[Act<'_>]) -> [Value; 2] {
    [true, false].map(|is_collected| {
        let mut store = MemoryEvidence::new();
        let mut at = 0;
        for act in acts {
            match act {
                Act::Run(suite, entries) => {
                    at += 1;
                    let run = RunRecord {
                        schema_version: STORE_SCHEMA_VERSION,
                        suite: SuiteId::new(*suite),
                        tool: "some-tool 1.0.0".to_owned(),
                        evidence_kind: None,
                        timestamp: format!("2026-12-22T00:00:{at:02}Z"),
                        entries: entries.clone(),
                        source: None,
                        measured_suite: None,
                    };
                    write_run(&mut store, &run).unwrap();
                }
                Act::Gc if is_collected => {
                    gc(&mut store, false, &mut Vec::new()).unwrap();
                }
                Act::Gc => {}
            }
        }
        listed(&store)
    })
}

/// The test of the criterion, at `path` or without one.
fn first(outcome: Outcome, path: Option<&str>) -> RunEntry {
    RunEntry {
        path: path.map(str::to_owned),
        trace_ids: Some(vec![ID.to_owned()]),
        ..RunEntry::new("first", outcome)
    }
}

/// A test passes at one file, then without a path, then `gc` runs, then it fails
/// without a path and passes at a second file: the failure stands, as without `gc`.
/// So it does when `gc` runs after each run, when the test failed at a file before
/// `gc`, and when it moved to the second file before `gc`.
#[trace("FR-030-AC-79", "FR-030-AC-53", "FR-032-AC-25")]
#[test]
fn a_pass_in_a_second_file_ends_no_failure_without_a_path_after_gc() {
    let run = |entry| Act::Run("SUITE-1", vec![entry]);
    let tail = || {
        [
            run(first(Outcome::Fail, None)),
            run(first(Outcome::Pass, Some("b"))),
        ]
    };
    let mut ticket = vec![
        run(first(Outcome::Pass, Some("a"))),
        run(first(Outcome::Pass, None)),
        Act::Gc,
    ];
    ticket.extend(tail());
    let mut repeated = vec![
        run(first(Outcome::Pass, Some("a"))),
        Act::Gc,
        run(first(Outcome::Pass, None)),
        Act::Gc,
        run(first(Outcome::Fail, None)),
        Act::Gc,
        run(first(Outcome::Pass, Some("b"))),
        Act::Gc,
    ];
    repeated.push(Act::Gc);
    let mut failed_before = vec![
        run(first(Outcome::Fail, Some("a"))),
        run(first(Outcome::Pass, Some("a"))),
        run(first(Outcome::Pass, None)),
        Act::Gc,
    ];
    failed_before.extend(tail());
    let mut moved = vec![
        run(first(Outcome::Pass, Some("a"))),
        run(first(Outcome::Pass, Some("b"))),
        run(first(Outcome::Pass, None)),
        Act::Gc,
    ];
    moved.extend(tail());
    for acts in [ticket, repeated, failed_before, moved] {
        let [collected, all] = listed_with_gc_and_without(&acts);
        assert_eq!(collected, all);
        assert_eq!(collected.as_array().map(Vec::len), Some(1), "{collected}");
    }
}

/// A test whose runs name one file, or none, does not become stale through `gc`: its
/// failure ends with a later pass as without `gc`. Another suite with a test of the same
/// name at another file does not give the test that file.
#[trace("FR-030-AC-79", "FR-032-AC-25")]
#[test]
fn a_test_of_one_file_ends_its_failure_after_gc_as_without_it() {
    let run = |suite, entry| Act::Run(suite, vec![entry]);
    let histories = [
        [None, None, Some("a")],
        [Some("a"), None, Some("a")],
        [Some("a"), Some("a"), Some("a")],
        [Some("a"), Some("a"), None],
        [None, None, None],
    ];
    for [before, failed, passed] in histories {
        let acts = [
            run("SUITE-1", first(Outcome::Pass, before)),
            run("SUITE-2", first(Outcome::Pass, Some("b"))),
            run("SUITE-1", first(Outcome::Pass, None)),
            run("SUITE-2", first(Outcome::Pass, None)),
            Act::Gc,
            run("SUITE-1", first(Outcome::Fail, failed)),
            run("SUITE-1", first(Outcome::Pass, passed)),
        ];
        let [collected, all] = listed_with_gc_and_without(&acts);
        assert_eq!(collected, all, "{before:?} {failed:?} {passed:?}");
        assert_eq!(collected, json!([]), "{before:?} {failed:?} {passed:?}");
    }
}
