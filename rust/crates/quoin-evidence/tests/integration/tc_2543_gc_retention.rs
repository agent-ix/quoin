// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Which superseded runs `gc` keeps for a failure that still stands
//! (FR-030-AC-53, FR-030-AC-54).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use ix_trace_rs::trace;
use quoin_evidence::adapters::parse_cargo_mutants;
use quoin_evidence::store::{gc, list_runs, write_run, write_scan};
use quoin_evidence::types::{FindingRecord, Outcome, RunEntry, RunRecord, STORE_SCHEMA_VERSION};
use quoin_evidence::{EvidenceSource, MemoryEvidence, SuiteId};

fn record(store: &mut MemoryEvidence, at: usize, entries: Vec<RunEntry>) -> String {
    let run = RunRecord {
        schema_version: STORE_SCHEMA_VERSION,
        suite: SuiteId::new("SUITE-1"),
        tool: "runner 1.0.0".to_owned(),
        evidence_kind: None,
        timestamp: format!("2026-12-22T00:{:02}:{:02}Z", at / 60, at % 60),
        entries,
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
    assert_eq!(collected(&mut store), [String::new(); 0]);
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
        assert_eq!(collected(&mut store), [String::new(); 0], "{file}");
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
    let (mut store, old) = superseded();
    let damaged = "inspections/damaged.json";
    store.write(damaged, b"{ not json").unwrap();
    let mut skipped = Vec::new();
    let deleted = gc(&mut store, false, &mut skipped).unwrap();
    assert_eq!(deleted, [String::new(); 0]);
    assert_eq!(skipped, [damaged]);
    store.remove(damaged).unwrap();
    assert_eq!(collected(&mut store), [old]);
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
            evaluated: None,
            security_test: None,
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
