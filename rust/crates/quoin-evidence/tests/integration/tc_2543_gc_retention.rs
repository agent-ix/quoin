// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Which superseded records `gc` keeps: for a failure that still stands
//! (FR-030-AC-53, FR-030-AC-54), for another record that names them (FR-030-AC-55)
//! and for what `quoin matrix` says (FR-030-AC-56).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::trace;
use quoin_evidence::adapters::parse_cargo_mutants;
use quoin_evidence::paths::{RUNS_DIR, record_path};
use quoin_evidence::store::{audit_runs, gc, list_runs, write_bindings, write_run, write_scan};
use quoin_evidence::types::{
    Binding, FindingRecord, Outcome, RunEntry, RunRecord, STORE_SCHEMA_VERSION,
};
use quoin_evidence::{EvidenceSource, MemoryEvidence, ObligationId, SuiteId, SymbolId};

fn record(store: &mut MemoryEvidence, at: usize, entries: Vec<RunEntry>) -> String {
    let run = RunRecord {
        schema_version: STORE_SCHEMA_VERSION,
        suite: SuiteId::new("SUITE-1"),
        tool: "runner 1.0.0".to_owned(),
        evidence_kind: None,
        timestamp: format!("2026-12-22T00:{:02}:{:02}Z", at / 60, at % 60),
        entries,
        source: None,
        measured_suite: None,
    };
    write_run(store, &run).unwrap()
}

fn fail(symbol: &str, ids: &[&str]) -> RunEntry {
    RunEntry {
        trace_ids: Some(ids.iter().map(|id| (*id).to_owned()).collect()),
        ..RunEntry::new(symbol, Outcome::Fail)
    }
}

fn collected(store: &mut MemoryEvidence) -> Vec<String> {
    gc(store, false, &mut Vec::new()).unwrap()
}

/// The number of kept runs follows the tests that still fail, not the runs.
#[trace("FR-030-AC-53")]
#[test]
fn a_test_that_keeps_failing_keeps_one_run() {
    let mut store = MemoryEvidence::new();
    let paths: Vec<String> = (0..100)
        .map(|at| record(&mut store, at, vec![fail("t::a", &["FR-1-AC-1"])]))
        .collect();
    let newest = record(&mut store, 100, vec![RunEntry::new("t::b", Outcome::Pass)]);
    let dry = gc(&mut store, true, &mut Vec::new()).unwrap();
    assert_eq!(dry, paths[..99], "a dry run names what gc deletes");
    assert_eq!(collected(&mut store), paths[..99]);
    assert!(store.read(&paths[99]).unwrap().is_some());
    assert!(store.read(&newest).unwrap().is_some());
}

/// One test failed for two criteria in two runs: each run is the only one that
/// names its criterion.
#[trace("FR-030-AC-53")]
#[test]
fn a_failure_is_kept_for_every_set_of_criteria_it_names() {
    let mut store = MemoryEvidence::new();
    let superseded = record(&mut store, 1, vec![fail("t::a", &["FR-1-AC-1"])]);
    record(&mut store, 2, vec![fail("t::a", &["FR-1-AC-1"])]);
    record(&mut store, 3, vec![fail("t::a", &["FR-1-AC-2"])]);
    record(&mut store, 4, vec![RunEntry::new("t::b", Outcome::Pass)]);
    assert_eq!(collected(&mut store), [superseded]);
}

/// A failure that names no criterion can be joined to one by the source, which
/// `gc` does not read, so it is kept as well.
#[trace("FR-030-AC-53")]
#[test]
fn a_failure_without_a_trace_id_is_kept() {
    let mut store = MemoryEvidence::new();
    record(&mut store, 1, vec![RunEntry::new("t::a", Outcome::Error)]);
    record(&mut store, 2, vec![RunEntry::new("t::b", Outcome::Pass)]);
    assert_eq!(collected(&mut store), [] as [String; 0]);
}

/// A skip is no failure and ends none.
#[trace("FR-030-AC-53")]
#[test]
fn a_skip_keeps_no_run_and_ends_no_failure() {
    let mut store = MemoryEvidence::new();
    record(&mut store, 1, vec![fail("t::a", &["FR-1-AC-1"])]);
    let skipped = record(&mut store, 2, vec![RunEntry::new("t::a", Outcome::Skip)]);
    record(&mut store, 3, vec![RunEntry::new("t::b", Outcome::Pass)]);
    assert_eq!(collected(&mut store), [skipped]);
}

/// A surviving mutant is no failed criterion (FR-032-AC-30). Nothing names it,
/// and a function that was renamed would keep its last mutation run for good.
#[trace("FR-030-AC-53")]
#[test]
fn a_surviving_mutant_keeps_no_run() {
    let survived = |function: &str| {
        let report = format!(
            r#"{{"outcomes":[{{"scenario":{{"Mutant":{{"file":"src/lib.rs","function":{{"function_name":"{function}"}}}}}},"summary":"MissedMutant"}}]}}"#
        );
        parse_cargo_mutants(&report).unwrap().entries
    };
    assert_eq!(survived("old_name")[0].outcome, Outcome::Fail);
    let mut store = MemoryEvidence::new();
    let old = record(&mut store, 1, survived("old_name"));
    record(&mut store, 2, survived("new_name"));
    assert_eq!(collected(&mut store), [old]);
}

/// The companion document stays with the run that is kept for its failure.
#[trace("FR-030-AC-53", "FR-030-AC-19")]
#[test]
fn a_kept_run_keeps_its_companion() {
    let mut store = MemoryEvidence::new();
    let companion = |run: &str| run.replacen("runs/", "analysis-reports/", 1);
    let passed = record(&mut store, 1, vec![RunEntry::new("t::b", Outcome::Pass)]);
    let failed = record(&mut store, 2, vec![fail("t::a", &["FR-1-AC-1"])]);
    for run in [&passed, &failed] {
        store.write(&companion(run), b"{}").unwrap();
    }
    record(&mut store, 3, vec![RunEntry::new("t::b", Outcome::Pass)]);
    assert_eq!(collected(&mut store), [companion(&passed), passed.clone()]);
    assert!(store.read(&companion(&failed)).unwrap().is_some());
    assert_eq!(
        list_runs(&store, &SuiteId::new("SUITE-1")).unwrap().len(),
        2
    );
}

fn pass(symbol: &str, id: &str) -> RunEntry {
    RunEntry {
        trace_ids: Some(vec![id.to_owned()]),
        ..RunEntry::new(symbol, Outcome::Pass)
    }
}

/// The matrix says that an earlier passing run is superseded, and names it.
#[trace("FR-030-AC-56")]
#[test]
fn the_pass_that_a_later_result_superseded_is_kept() {
    for outcome in [Outcome::Fail, Outcome::Error, Outcome::Skip] {
        let mut store = MemoryEvidence::new();
        let older = record(&mut store, 1, vec![pass("t::a", "FR-1-AC-1")]);
        let superseded = record(&mut store, 2, vec![pass("t::a", "FR-1-AC-1")]);
        let mut latest = pass("t::a", "FR-1-AC-1");
        latest.outcome = outcome;
        record(&mut store, 3, vec![latest]);
        assert_eq!(collected(&mut store), [older], "{outcome:?}");
        assert!(store.read(&superseded).unwrap().is_some());
        // Its test passes again.
        record(&mut store, 4, vec![pass("t::a", "FR-1-AC-1")]);
        assert_eq!(collected(&mut store).len(), 2, "{outcome:?}");
    }
}

/// A suite whose newest run names no test of a criterion had one: the matrix says
/// so, and does not say that no run ever named the criterion.
#[trace("FR-030-AC-56")]
#[test]
fn the_last_run_that_names_a_criterion_is_kept() {
    let mut store = MemoryEvidence::new();
    let older = record(&mut store, 1, vec![pass("t::a", "FR-1-AC-1")]);
    record(&mut store, 2, vec![pass("t::a", "FR-1-AC-1")]);
    record(&mut store, 3, vec![pass("t::b", "FR-1-AC-2")]);
    assert_eq!(collected(&mut store), [older]);
    assert_eq!(collected(&mut store), [] as [String; 0]);
}

/// The matrix names the newest run that holds a bound test as the run behind its
/// criterion, also when that run gives the test no trace id.
#[trace("FR-030-AC-56")]
#[test]
fn the_newest_run_of_a_bound_test_is_kept() {
    let mut store = MemoryEvidence::new();
    let binding = |suite: &str, symbol: &str| Binding {
        obligation: ObligationId::new("FR-1-AC-1"),
        suite: SuiteId::new(suite),
        symbols: vec![SymbolId::new(symbol)],
        origins: BTreeMap::new(),
        files: BTreeMap::new(),
        skip_marked: BTreeSet::new(),
        lineage: None,
    };
    let older = record(&mut store, 1, vec![RunEntry::new("t::a", Outcome::Pass)]);
    record(&mut store, 2, vec![RunEntry::new("t::a", Outcome::Skip)]);
    let other = record(&mut store, 3, vec![RunEntry::new("t::b", Outcome::Pass)]);
    record(&mut store, 4, vec![RunEntry::new("t::c", Outcome::Pass)]);
    let bindings = [binding("SUITE-1", "t::a"), binding("SUITE-2", "t::b")];
    write_bindings(&mut store, &bindings).unwrap();
    assert_eq!(collected(&mut store), [older, other]);
}

/// Two runs of one instant contradict each other. `gc` does not choose.
#[trace("FR-030-AC-56")]
#[test]
fn runs_of_one_instant_are_kept() {
    let mut store = MemoryEvidence::new();
    // An older version stored both spellings of one instant.
    let mut run = |timestamp: &str, outcome: Outcome| {
        let run = RunRecord {
            schema_version: STORE_SCHEMA_VERSION,
            suite: SuiteId::new("SUITE-1"),
            tool: "runner 1.0.0".to_owned(),
            evidence_kind: None,
            timestamp: timestamp.to_owned(),
            entries: vec![RunEntry::new("t::a", outcome)],
            source: None,
            measured_suite: None,
        };
        let path = record_path(RUNS_DIR, &run.suite, timestamp);
        let bytes = serde_json::to_vec(&run).unwrap();
        store.write(&path, &bytes).unwrap();
        path
    };
    let older = run("2026-12-22T00:00:01Z", Outcome::Pass);
    run("2026-12-22T00:00:02Z", Outcome::Skip);
    run("2026-12-22T00:00:02.000Z", Outcome::Pass);
    assert_eq!(collected(&mut store), [older]);
    record(&mut store, 3, vec![RunEntry::new("t::a", Outcome::Pass)]);
    assert_eq!(collected(&mut store), [] as [String; 0]);
}

/// `gc` does not delete an analysis that it cannot read, and it names it.
#[trace("FR-030-AC-56")]
#[test]
fn a_run_with_a_damaged_companion_is_kept() {
    let (mut store, old) = superseded();
    let companion = old.replacen("runs/", "analysis-reports/", 1);
    store.write(&companion, b"{ not json").unwrap();
    let mut skipped = Vec::new();
    let deleted = gc(&mut store, false, &mut skipped).unwrap();
    assert_eq!(deleted, [] as [String; 0]);
    assert_eq!(skipped, [companion.as_str()]);
    store.write(&companion, b"{}").unwrap();
    assert_eq!(collected(&mut store), [companion, old]);
}

/// Two passing runs, so that the first one is superseded.
fn superseded() -> (MemoryEvidence, String) {
    let mut store = MemoryEvidence::new();
    let old = record(&mut store, 1, vec![RunEntry::new("t::a", Outcome::Pass)]);
    record(&mut store, 2, vec![RunEntry::new("t::a", Outcome::Pass)]);
    (store, old)
}

/// A record that names the path of a run, of a scan or of the document beside a
/// run keeps it, wherever in the store it is and whatever stands before the path.
#[trace("FR-030-AC-55")]
#[test]
fn a_run_that_another_record_names_is_kept() {
    let (_, run) = superseded();
    let companion = run.replacen("runs/", "analysis-reports/", 1);
    let naming = [
        (
            "inspections/one.json",
            format!(r#"{{"targets":[{{"material":["spec/evidence/{run}"]}}]}}"#),
        ),
        (
            "inspections/escaped.json",
            format!(
                r#"{{"targets":[{{"material":["{}"]}}]}}"#,
                run.replace('/', r"\/")
            ),
        ),
        (
            "inspections/companion.json",
            format!(r#"{{"targets":[{{"material":["spec/evidence/{companion}"]}}]}}"#),
        ),
        (
            "release-provenance.json",
            format!(r#"{{"runs":[{{"suite":"SUITE-1","recordPath":"{run}"}}]}}"#),
        ),
        (
            "experiments/one.json",
            format!(r#"{{"result":{{"evidenceRefs":["./spec/evidence/{run}#t::a"]}}}}"#),
        ),
        (
            "discharge/one.json",
            format!(
                r#"{{"evidenceRefs":["evidence://{}"]}}"#,
                run.trim_end_matches(".json")
            ),
        ),
        (
            "change-assurance/records/c/1.json",
            format!(r#"{{"evidence":"see {run}, line 1"}}"#),
        ),
        (
            "inspections.md",
            format!("| I-1 | `spec/evidence/{run}` |\n"),
        ),
    ];
    for (file, text) in naming {
        let (mut store, old) = superseded();
        store.write(file, text.as_bytes()).unwrap();
        assert_eq!(collected(&mut store), [] as [String; 0], "{file}");
        // Nothing names it any more.
        store.remove(file).unwrap();
        assert_eq!(collected(&mut store), [old], "{file}");
    }
    // A retirement log names what is gone, and another path is another run.
    let (mut store, old) = superseded();
    let log = format!(r#"{{"retired":[{{"path":"{old}"}}]}}"#);
    store.write("retired/old.json", log.as_bytes()).unwrap();
    let other = run.replace("SUITE-1", "SUITE-12");
    let other = format!(r#"{{"material":["spec/evidence/{other}"]}}"#);
    store
        .write("inspections/other.json", other.as_bytes())
        .unwrap();
    assert_eq!(collected(&mut store), [old]);
}

/// Nobody can say what a damaged record names, so nothing is deleted.
#[trace("FR-030-AC-55")]
#[test]
fn a_record_that_cannot_be_read_stops_the_collection() {
    for (damaged, text) in [
        ("inspections/damaged.json", "{ not json"),
        ("bindings.json", "{ not json"),
        ("bindings.json", "{}"),
    ] {
        let (mut store, old) = superseded();
        store.write(damaged, text.as_bytes()).unwrap();
        let mut skipped = Vec::new();
        let deleted = gc(&mut store, false, &mut skipped).unwrap();
        assert_eq!(deleted, [] as [String; 0], "{damaged}: {text}");
        assert_eq!(skipped, [damaged], "{text}");
        store.remove(damaged).unwrap();
        assert_eq!(collected(&mut store), [old]);
    }
}

/// A failing run that is kept because it is named keeps the pass that ended its
/// failure, or the failure would stand again.
#[trace("FR-030-AC-54", "FR-030-AC-55")]
#[test]
fn a_named_run_does_not_bring_its_ended_failure_back() {
    let mut store = MemoryEvidence::new();
    let failed = record(&mut store, 1, vec![fail("t::a", &["FR-1-AC-1"])]);
    let earlier = record(&mut store, 2, vec![RunEntry::new("t::a", Outcome::Pass)]);
    let passed = record(&mut store, 3, vec![RunEntry::new("t::a", Outcome::Pass)]);
    record(&mut store, 4, vec![RunEntry::new("t::b", Outcome::Pass)]);
    let attestation = format!(r#"{{"targets":[{{"material":["spec/evidence/{failed}"]}}]}}"#);
    store
        .write("inspections/one.json", attestation.as_bytes())
        .unwrap();
    assert_eq!(collected(&mut store), [earlier]);
    assert!(store.read(&passed).unwrap().is_some());
}

/// The latest run that names the only file of a test stays while its failure does.
#[trace("FR-030-AC-53")]
#[test]
fn the_run_that_names_the_file_of_a_failing_test_is_kept() {
    let passed = |path: &str| RunEntry {
        path: Some(path.to_owned()),
        ..RunEntry::new("t::a", Outcome::Pass)
    };
    let mut store = MemoryEvidence::new();
    let earlier = record(&mut store, 1, vec![passed("tests/a.rs")]);
    let named = record(&mut store, 2, vec![passed("tests/a.rs")]);
    record(&mut store, 3, vec![fail("t::a", &["FR-1-AC-1"])]);
    record(&mut store, 4, vec![RunEntry::new("t::b", Outcome::Pass)]);
    assert_eq!(collected(&mut store), [earlier]);
    assert!(store.read(&named).unwrap().is_some());
}

/// Scans follow the same rule for a record that names them.
#[trace("FR-030-AC-55")]
#[test]
fn a_scan_that_another_record_names_is_kept() {
    let mut store = MemoryEvidence::new();
    let mut scan = |at: u8| {
        let scan = FindingRecord {
            schema_version: STORE_SCHEMA_VERSION,
            suite: SuiteId::new("SCAN"),
            tool: "scanner 1.0.0".to_owned(),
            evidence_kind: None,
            ruleset: None,
            timestamp: format!("2026-12-22T00:00:0{at}Z"),
            rules_evaluated: Some(1),
            findings: Vec::new(),
            notes: Vec::new(),
            evaluated: None,
            security_test: None,
            structural_coverage: None,
            source: None,
        };
        write_scan(&mut store, &scan).unwrap()
    };
    let named = scan(1);
    let plain = scan(2);
    scan(3);
    let attestation = format!(r#"{{"targets":[{{"material":["spec/evidence/{named}"]}}]}}"#);
    store
        .write("inspections/one.json", attestation.as_bytes())
        .unwrap();
    assert_eq!(collected(&mut store), [plain]);
}

fn at(symbol: &str, outcome: Outcome, path: &str) -> RunEntry {
    RunEntry {
        path: Some(path.to_owned()),
        ..RunEntry::new(symbol, outcome)
    }
}

/// What `gc` kept of the files of the tests of `SUITE-1`.
fn kept_files(store: &MemoryEvidence) -> Option<serde_json::Value> {
    let text = store.read("test-files/SUITE-1.json").unwrap()?;
    Some(serde_json::from_str(&text).unwrap())
}

/// The runs that a test named a new file in each of keep two of its files, two that
/// end with different file names, so the file grows with the tests and not the runs.
#[trace("FR-030-AC-79")]
#[test]
fn gc_keeps_two_files_of_each_test_of_the_runs_it_deletes() {
    let mut store = MemoryEvidence::new();
    record(&mut store, 0, vec![at("t::a", Outcome::Pass, "tests/c.rs")]);
    for run in 1..50 {
        let path = format!("/build/{run}/tests/a.rs");
        let entries = vec![
            at("t::a", Outcome::Pass, &path),
            RunEntry::new("t::b", Outcome::Pass),
        ];
        record(&mut store, run, entries);
    }
    record(
        &mut store,
        50,
        vec![at("t::b", Outcome::Skip, "tests/b.rs")],
    );
    assert_eq!(collected(&mut store).len(), 50);
    let expected = serde_json::json!({
        "schemaVersion": 1,
        "suite": "SUITE-1",
        "tests": [{"symbol": "t::a", "files": ["/build/1/tests/a.rs", "tests/c.rs"]}],
    });
    assert_eq!(kept_files(&store), Some(expected.clone()));
    for run in 51..100 {
        let path = format!("/build/{run}/tests/a.rs");
        record(&mut store, run, vec![at("t::a", Outcome::Pass, &path)]);
    }
    collected(&mut store);
    assert_eq!(kept_files(&store), Some(expected), "the file does not grow");
    let collected_once = store.clone();
    assert_eq!(collected(&mut store), [] as [String; 0]);
    assert_eq!(store, collected_once, "a second gc changes nothing");
}

/// A suite whose runs name no file gets no such file, and `--dry-run` writes none.
#[trace("FR-030-AC-79")]
#[test]
fn gc_writes_no_files_when_the_deleted_runs_name_none() {
    let mut store = MemoryEvidence::new();
    record(&mut store, 1, vec![RunEntry::new("t::a", Outcome::Pass)]);
    record(&mut store, 2, vec![RunEntry::new("t::a", Outcome::Pass)]);
    assert_eq!(collected(&mut store).len(), 1);
    assert_eq!(kept_files(&store), None);
    let mut store = MemoryEvidence::new();
    record(&mut store, 1, vec![at("t::a", Outcome::Pass, "tests/a.rs")]);
    record(&mut store, 2, vec![RunEntry::new("t::a", Outcome::Pass)]);
    assert_eq!(gc(&mut store, true, &mut Vec::new()).unwrap().len(), 1);
    assert_eq!(kept_files(&store), None);
}

/// A `gc` that wrote its log and the files and stopped before deleting the runs is
/// completed by the next one, which leaves what one whole `gc` leaves.
#[trace("FR-030-AC-79")]
#[test]
fn a_gc_stopped_before_it_deleted_the_runs_loses_nothing() {
    let mut store = MemoryEvidence::new();
    record(&mut store, 1, vec![at("t::a", Outcome::Pass, "tests/a.rs")]);
    record(&mut store, 2, vec![at("t::a", Outcome::Pass, "tests/b.rs")]);
    record(&mut store, 3, vec![RunEntry::new("t::a", Outcome::Pass)]);
    let mut stopped = store.clone();
    let deleted = collected(&mut store);
    assert_eq!(deleted.len(), 2);
    for written in store.list_files("retired").unwrap() {
        let path = format!("retired/{written}");
        stopped
            .publish(&path, store.read(&path).unwrap().unwrap().as_bytes())
            .unwrap();
    }
    let files = store.read("test-files/SUITE-1.json").unwrap().unwrap();
    stopped
        .write("test-files/SUITE-1.json", files.as_bytes())
        .unwrap();
    assert_eq!(collected(&mut stopped), deleted);
    assert_eq!(stopped, store);
}

/// A file of the kept files that `gc` does not write leaves every run of the suite,
/// and the audit reads no failure of it.
#[trace("FR-030-AC-79")]
#[test]
fn kept_files_that_gc_does_not_write_stop_the_collection_and_the_audit() {
    let test = |files: &str| format!(r#"{{"symbol":"t::a","files":{files}}}"#);
    let document = |version: u32, suite: &str, tests: &[String]| {
        format!(
            r#"{{"schemaVersion":{version},"suite":"{suite}","tests":[{}]}}"#,
            tests.join(",")
        )
    };
    let damaged = [
        r#"{"schemaVersion":1,"suite":"SUITE-1","tests":[{"symbol":"t::a","fi"#.to_owned(),
        document(1, "SUITE-1", &[test("[]")]),
        document(1, "SUITE-1", &[test(r#"["a.rs","b.rs","c.rs"]"#)]),
        document(1, "SUITE-1", &[test(r#"["a.rs","a.rs"]"#)]),
        document(1, "SUITE-1", &[test(r#"[""]"#)]),
        document(1, "SUITE-1", &[test(r#"["a.rs"]"#), test(r#"["b.rs"]"#)]),
        document(1, "SUITE-2", &[test(r#"["a.rs"]"#)]),
        document(2, "SUITE-1", &[test(r#"["a.rs"]"#)]),
        r#"{"schemaVersion":1,"suite":"SUITE-1","tests":[],"more":1}"#.to_owned(),
    ];
    for text in damaged {
        let mut store = MemoryEvidence::new();
        record(&mut store, 1, vec![RunEntry::new("t::a", Outcome::Fail)]);
        record(&mut store, 2, vec![at("t::a", Outcome::Pass, "tests/a.rs")]);
        record(&mut store, 3, vec![RunEntry::new("t::b", Outcome::Pass)]);
        store
            .write("test-files/SUITE-1.json", text.as_bytes())
            .unwrap();
        let mut skipped = Vec::new();
        let deleted = gc(&mut store, false, &mut skipped).unwrap();
        assert_eq!(deleted, [] as [String; 0], "{text}");
        assert_eq!(skipped, ["test-files/SUITE-1.json"], "{text}");
        let mut unread = Vec::new();
        let runs = audit_runs(&store, &mut unread).unwrap();
        assert_eq!(unread, ["test-files/SUITE-1.json"], "{text}");
        assert!(runs.failure_history.is_empty(), "{text}");
    }
}

/// The kept files of a test that failed after `gc` are files of the test: for the next
/// `gc`, whose failure without a path stands beside a pass in a second file, and for
/// the audit, which reads them first, in a run of the earliest instant whose passes end
/// nothing.
#[trace("FR-030-AC-79")]
#[test]
fn the_kept_files_of_a_test_that_failed_after_gc_are_its_files() {
    let mut store = MemoryEvidence::new();
    record(&mut store, 1, vec![at("t::a", Outcome::Pass, "tests/a.rs")]);
    let nameless = record(&mut store, 2, vec![RunEntry::new("t::a", Outcome::Pass)]);
    assert_eq!(collected(&mut store).len(), 1);
    let failed = record(&mut store, 3, vec![RunEntry::new("t::a", Outcome::Fail)]);
    record(&mut store, 4, vec![at("t::a", Outcome::Pass, "tests/b.rs")]);
    assert_eq!(collected(&mut store), [nameless]);
    assert!(store.read(&failed).unwrap().is_some());
    let runs = audit_runs(&store, &mut Vec::new()).unwrap();
    let earliest = &runs.failure_history[0];
    assert_eq!(earliest.timestamp, "0001-01-01T00:00:00Z");
    assert_eq!(earliest.entries, [at("t::a", Outcome::Pass, "tests/a.rs")]);
}
