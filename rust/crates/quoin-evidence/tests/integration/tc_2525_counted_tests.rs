// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Which recorded tests still count, over exactly the case table that
//! FR-030 states, and what a recording stores and removes.

#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "test fixtures deliberately panic to report a failed store contract"
)]

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::trace;
use quoin_evidence::monitoring::{Fault, SessionKey, judge_sessions};
use quoin_evidence::origin::{SourceState, StoredTest, count};
use quoin_evidence::record::{
    RecordRequest, record_run_with_analysis_projection, record_run_with_coverage_matrix,
};
use quoin_evidence::store::{
    audit_runs, read_bindings, read_sessions, write_bindings, write_run, write_session,
};
use quoin_evidence::types::{Binding, Outcome, RunEntry, RunRecord, SymbolOrigin};
use quoin_evidence::{MemoryEvidence, ObligationId, SuiteId, SymbolId};
use quoin_finding_types::UnbackedReason;
use quoin_quire_types::{
    CoverageMatrixBinder, CoverageMatrixRequirement, Obligation, UnreadableSource,
};
use serde_json::json;

use crate::monitoring_support::{about, document};

const SPEC: &str = include_str!("../../../../../spec/functional/FR-030-evidence-store.md");
const ID: &str = "FR-001-AC-1";
const SUITE: &str = "SUITE-1";
const HERE: &str = "tests/a.rs";

const ORIGINS: [&str; 7] = [
    "tagged",
    "untagged",
    "absent-criterion-tagged",
    "absent",
    "lost",
    "lost-tagged",
    "nothing",
];
const NOW: [&str; 3] = ["tagged", "untagged", "gone"];
const YES_NO: [&str; 2] = ["yes", "no"];
const NEWEST: [&str; 3] = ["no record", "failed", "not failed"];

/// The rows of the requirement's case table, without the case number.
fn case_table() -> Vec<Vec<String>> {
    let section = SPEC
        .split_once("| Case | Stored origin |")
        .expect("the case table")
        .1;
    section
        .lines()
        .skip(2)
        .take_while(|line| line.starts_with('|'))
        .map(|line| {
            let cells = line.trim_matches('|').split('|').skip(1);
            cells.map(|cell| cell.trim().to_owned()).collect()
        })
        .collect()
}

fn origin(name: &str) -> Option<SymbolOrigin> {
    (name != "nothing").then(|| serde_json::from_value(json!(name)).expect("an origin"))
}

/// An unread file that holds the ids of `criteria`, or every id.
fn unread(path: &str, criteria: Option<&[&str]>) -> UnreadableSource {
    UnreadableSource {
        path: path.to_owned(),
        names: BTreeSet::new(),
        criteria: criteria.map(|ids| ids.iter().map(|id| (*id).to_owned()).collect()),
    }
}

/// `is_unread` says that an unread file holds the criterion's id.
fn source(now: &str, elsewhere: &str, is_unread: bool) -> SourceState {
    let mut state = SourceState::default();
    match now {
        "tagged" => state.add_carrier(ID, HERE, "works"),
        "untagged" => state.add_test(HERE, "works"),
        _ => {}
    }
    if elsewhere == "yes" {
        state.add_carrier(ID, HERE, "other");
    }
    let held = [ID];
    let ids: &[&str] = if is_unread { &held } else { &["FR-002-AC-1"] };
    state.set_scanned(&[unread("tests/unread.rs", Some(ids))]);
    state
}

fn run(entries: Vec<RunEntry>) -> RunRecord {
    RunRecord {
        schema_version: 1,
        suite: SuiteId::new(SUITE),
        tool: "t 1.0.0".to_owned(),
        evidence_kind: None,
        timestamp: "2026-01-01T00:00:00Z".to_owned(),
        entries,
        source: None,
        measured_suite: None,
    }
}

fn bound(origin: Option<SymbolOrigin>) -> Binding {
    Binding {
        obligation: ObligationId::new(ID),
        suite: SuiteId::new(SUITE),
        symbols: vec![SymbolId::new("works")],
        origins: origin
            .map(|origin| (SymbolId::new("works"), origin))
            .into_iter()
            .collect(),
        files: BTreeMap::new(),
        skip_marked: BTreeSet::new(),
        lineage: None,
    }
}

/// The same binding, with the files in which the last recording found the test.
fn found_in(mut binding: Binding, files: &[&str]) -> Binding {
    let files = files.iter().map(|file| (*file).to_owned()).collect();
    binding.files.insert(SymbolId::new("works"), files);
    binding
}

/// What the rule says, in the words of the table's last column. A failed test
/// gives the words of the reason it is listed with, when it is.
fn verdict(binding: Binding, runs: &[RunRecord], state: &SourceState) -> (bool, Option<String>) {
    let counted = count(vec![binding], runs, state);
    assert!(counted.unbacked.len() <= 1);
    let listed = counted.unbacked.first().map(|test| {
        let reason = serde_json::to_value(test.reason).expect("a reason");
        let word = if test.reason.is_withdrawn() {
            "withdrawn"
        } else {
            "not evaluated"
        };
        format!("{word}: {}", reason.as_str().expect("a word"))
    });
    (!counted.bindings.is_empty(), listed)
}

/// The result names an unread file, and what `cells` say of the test is true of a
/// namesake in another file only: the row is that of a test that is gone.
fn beside_a_namesake(
    [stored, now, elsewhere, unreadable, newest]: [&str; 5],
    runs: &[RunRecord],
    state: &SourceState,
    result: &impl Fn([&str; 5]) -> (usize, String),
) {
    let mut runs = runs.to_vec();
    for entry in runs.iter_mut().flat_map(|run| &mut run.entries) {
        entry.path = Some("tests/unread.rs".to_owned());
    }
    let is_found_before = ["tagged", "untagged"].contains(&stored);
    let row = |newest| {
        let elsewhere = if now == "tagged" { "yes" } else { elsewhere };
        let matters = if is_found_before { "yes" } else { unreadable };
        result([stored, "gone", elsewhere, matters, newest]).1
    };
    let expected = match row(newest).as_str() {
        "counts" => (true, None),
        "stays" => (
            true,
            Some(row("not failed")).filter(|quiet| quiet != "counts"),
        ),
        reason => (false, Some(reason.to_owned())),
    };
    let label = format!("{stored}, namesake {now}, {elsewhere}, {unreadable}, {newest}");
    let by_path = verdict(bound(origin(stored)), &runs, state);
    assert_eq!(by_path, expected, "{label}");
    // Without a path the stored file decides.
    if is_found_before && newest != "no record" {
        for entry in runs.iter_mut().flat_map(|run| &mut run.entries) {
            entry.path = None;
        }
        let binding = found_in(bound(origin(stored)), &["tests/unread.rs"]);
        assert_eq!(verdict(binding, &runs, state), expected, "{label}, no path");
    }
}

/// Every combination of the table's columns is one row, and the code gives that
/// row's result. A failed test stays, listed as the row without the failure says.
#[trace("FR-030-AC-46", "FR-032-AC-34")]
#[test]
fn the_rule_gives_the_result_of_the_one_row_that_fits() {
    let table = case_table();
    assert_eq!(table.len(), 19);
    let mut hits = vec![0; table.len()];
    let result = |cells: [&str; 5]| -> (usize, String) {
        let fits = |row: &&Vec<String>| {
            cells.iter().zip(row.iter()).all(|(cell, words)| {
                words == "any" || words.split(" or ").any(|word| word == *cell)
            })
        };
        let rows: Vec<usize> = (0..table.len()).filter(|at| fits(&&table[*at])).collect();
        assert_eq!(rows.len(), 1, "{cells:?} fits rows {rows:?}");
        (rows[0], table[rows[0]][5].clone())
    };
    let mut cases = 0;
    for stored in ORIGINS {
        for now in NOW {
            for elsewhere in YES_NO {
                for unreadable in YES_NO {
                    let state = source(now, elsewhere, unreadable == "yes");
                    for newest in NEWEST {
                        let cells = [stored, now, elsewhere, unreadable, newest];
                        let (row, expected) = result(cells);
                        hits[row] += 1;
                        cases += 1;
                        let runs: Vec<RunRecord> = match newest {
                            "no record" => Vec::new(),
                            "failed" => vec![run(vec![RunEntry::new("works", Outcome::Fail)])],
                            _ => vec![run(vec![RunEntry::new("works", Outcome::Pass)])],
                        };
                        let (is_counted, listed) = verdict(bound(origin(stored)), &runs, &state);
                        let expected = match expected.as_str() {
                            "counts" => (true, None),
                            "stays" => {
                                let quiet =
                                    result([stored, now, elsewhere, unreadable, "not failed"]);
                                (true, Some(quiet.1).filter(|quiet| quiet != "counts"))
                            }
                            reason => (false, Some(reason.to_owned())),
                        };
                        assert_eq!((is_counted, listed), expected, "{cells:?}");
                        beside_a_namesake(cells, &runs, &state, &result);
                    }
                }
            }
        }
    }
    assert_eq!(cases, 252);
    assert!(hits.iter().all(|hit| *hit > 0), "{hits:?}");
}

/// A skip and a suite's run without the test are "not failed", an error is
/// "failed", and a binding that names no test always counts.
#[trace("FR-030-AC-46")]
#[test]
fn each_outcome_reads_as_failed_or_not() {
    let state = source("gone", "no", false);
    let tagged = Some(SymbolOrigin::Tagged);
    for (entries, stays) in [
        (vec![RunEntry::new("works", Outcome::Skip)], false),
        (vec![RunEntry::new("other", Outcome::Fail)], false),
        (vec![RunEntry::new("works", Outcome::Error)], true),
    ] {
        let label = format!("{entries:?}");
        let (is_counted, listed) = verdict(bound(tagged), &[run(entries)], &state);
        assert_eq!(is_counted, stays, "{label}");
        assert_eq!(listed.as_deref(), Some("withdrawn: test-removed"));
    }
    let mut scan = bound(None);
    scan.symbols.clear();
    assert_eq!(verdict(scan, &[run(Vec::new())], &state), (true, None));
}

/// The file decides while it holds the test, and the name does otherwise.
#[trace("FR-030-AC-46")]
#[test]
fn a_moved_test_counts_and_a_namesake_does_not_stand_in() {
    let mut entry = RunEntry::new("works", Outcome::Pass);
    entry.path = Some(HERE.to_owned());
    let runs = [run(vec![entry])];
    let tagged = Some(SymbolOrigin::Tagged);

    let mut moved = SourceState::default();
    moved.add_carrier(ID, "tests/b.rs", "works");
    moved.set_scanned(&[]);
    assert_eq!(verdict(bound(tagged), &runs, &moved), (true, None));

    let mut namesake = moved;
    namesake.add_test(HERE, "works");
    let withdrawn = (false, Some("withdrawn: tag-removed".to_owned()));
    assert_eq!(verdict(bound(tagged), &runs, &namesake), withdrawn);
}

/// A file that lost the test is the old file of the one test that has the name now, and
/// of neither of two, in two files or twice in one.
#[trace("FR-030-AC-57")]
#[test]
fn a_pass_of_an_old_file_counts_for_one_test_and_not_for_two_in_one_file() {
    let at = |path: &str, line: u64| CoverageMatrixBinder {
        path: path.to_owned(),
        line,
        column: 1,
        qualified_name: "works".to_owned(),
        kind: "function".to_owned(),
        ignored: false,
        gated: false,
    };
    let mut entry = RunEntry::new("works", Outcome::Pass);
    entry.path = Some("tests/b.rs".to_owned());
    let runs = [run(vec![entry])];
    let several = (false, Some("not evaluated: several-tests".to_owned()));
    let cases = [
        (vec![at(HERE, 1)], (true, None)),
        (vec![at(HERE, 1), at("tests/c.rs", 1)], several.clone()),
        (vec![at(HERE, 1), at(HERE, 9)], several),
    ];
    for (tests, expected) in cases {
        let state = SourceState::scanned(&[], &tests, &[]);
        let binding = found_in(bound(Some(SymbolOrigin::Untagged)), &["tests/b.rs"]);
        assert_eq!(verdict(binding, &runs, &state), expected, "{tests:?}");
    }
}

/// A tagged test takes the pass of a deleted file, unless a file without a result
/// holds two tests of the name of which one has no tag.
#[trace("FR-030-AC-57")]
#[test]
fn a_tagged_test_takes_no_pass_beside_an_untagged_one_of_its_file() {
    let at = |line: u64| CoverageMatrixBinder {
        path: HERE.to_owned(),
        line,
        column: 1,
        qualified_name: "works".to_owned(),
        kind: "function".to_owned(),
        ignored: false,
        gated: false,
    };
    let mut entry = RunEntry::new("works", Outcome::Pass);
    entry.path = Some("tests/old.rs".to_owned());
    let runs = [run(vec![entry])];
    let several = (false, Some("not evaluated: several-tests".to_owned()));
    for (lines, tagged, expected) in [
        (vec![1], vec![1], (true, None)),
        (vec![1, 9], vec![1, 9], (true, None)),
        (vec![1, 9], vec![1], several),
    ] {
        let binders: Vec<_> = tagged.iter().map(|&line| at(line)).collect();
        let matrix: Vec<CoverageMatrixRequirement> = serde_json::from_value(json!([{
            "document": "spec.md",
            "criteria": [{"id": ID, "binders": binders, "status": "tagged"}],
        }]))
        .expect("a matrix");
        let tests: Vec<_> = lines.iter().map(|&line| at(line)).collect();
        let state = SourceState::scanned(&matrix, &tests, &[]);
        let binding = bound(Some(SymbolOrigin::Tagged));
        let found = verdict(binding, &runs, &state);
        assert_eq!(found, expected, "{tagged:?} of {lines:?}");
    }
}

/// Two suites and two tests of one suite are judged one by one, in order.
#[trace("FR-030-AC-46", "FR-032-AC-32")]
#[test]
fn tests_are_judged_one_by_one_and_listed_in_order() {
    let mut both = bound(Some(SymbolOrigin::Tagged));
    both.symbols = vec![SymbolId::new("other"), SymbolId::new("works")];
    both.origins = both
        .symbols
        .iter()
        .map(|symbol| (symbol.clone(), SymbolOrigin::Tagged))
        .collect();
    let mut second = both.clone();
    second.suite = SuiteId::new("SUITE-0");
    let mut second_run = run(Vec::new());
    second_run.suite = SuiteId::new("SUITE-0");
    let state = source("tagged", "no", false);

    let counted = count(vec![both, second], &[run(Vec::new()), second_run], &state);

    let kept: Vec<_> = counted.bindings.iter().map(|b| b.symbols.clone()).collect();
    assert_eq!(kept, vec![vec![SymbolId::new("works")]; 2]);
    let listed: Vec<_> = counted
        .unbacked
        .iter()
        .map(|test| (test.suite.as_str(), test.symbol.as_str()))
        .collect();
    assert_eq!(listed, [("SUITE-0", "other"), (SUITE, "other")]);
}

/// Record a session of March that ends on `day`.
fn session(store: &mut MemoryEvidence, name: &str, day: u8) {
    let key = SessionKey {
        suite: SuiteId::new(SUITE),
        timestamp: format!("2026-03-{day:02}T12:00:00.000Z"),
        criterion: ID.to_owned(),
    };
    let result = about(document(name, (day - 1, day)), ID);
    write_session(store, &key, &result, None).expect("a session");
}

/// No source test backs a session, so nothing the source says takes a binding to
/// its suite away, and the state of the sessions is judged on what is counted.
#[trace("FR-030-AC-52", "FR-280-AC-18", "FR-280-AC-29")]
#[test]
fn a_session_counts_whatever_the_source_says() {
    const OTHER: &str = "FR-001-AC-2";
    let mut passed = MemoryEvidence::new();
    session(&mut passed, "pass", 2);
    let bound = read_bindings(&passed).expect("the store reads").bindings;
    let [binding] = bound.as_slice() else {
        panic!("the pass binds: {bound:?}");
    };
    assert!(binding.origins.is_empty(), "{binding:?}");

    // As a signed Test Matrix without a tagged test, and as a scanned source.
    let mut states = vec![SourceState::default()];
    for now in NOW {
        for elsewhere in YES_NO {
            states.extend([false, true].map(|unreadable| source(now, elsewhere, unreadable)));
        }
    }
    // A test of the same name that does not carry the criterion.
    let mut namesake = source("gone", "yes", false);
    namesake.add_test(HERE, binding.symbols[0].as_str());
    states.push(namesake);

    let mut open = passed.clone();
    session(&mut open, "violation", 3);
    // Bound by hand to a suite whose sessions are about the first criterion.
    let mut by_hand = passed.clone();
    let mut other = binding.clone();
    other.obligation = ObligationId::new(OTHER);
    other.symbols = vec![SymbolId::new("works")];
    write_bindings(&mut by_hand, &[binding.clone(), other]).expect("the bindings are written");

    // An ordinary run in the place of the only session.
    let mut replaced = MemoryEvidence::new();
    write_bindings(&mut replaced, &bound).expect("the binding is written");
    let ordinary = run(vec![RunEntry::new("works".to_owned(), Outcome::Pass)]);
    write_run(&mut replaced, &ordinary).expect("the run is written");

    for (store, expected) in [
        (replaced, vec![(ID, Fault::NotNamed)]),
        (passed, vec![]),
        (open, vec![(ID, Fault::OpenViolation)]),
        (by_hand, vec![(OTHER, Fault::NotNamed)]),
    ] {
        let stored = read_bindings(&store).expect("the store reads").bindings;
        let runs = audit_runs(&store, &mut Vec::new()).expect("the store reads");
        let sessions = read_sessions(&store).expect("the store reads");
        for state in &states {
            let counted = count(stored.clone(), &runs.newest, state);
            assert!(counted.unbacked.is_empty(), "{state:?}: {counted:?}");
            assert_eq!(counted.bindings, stored, "{state:?}");
            let known = BTreeSet::from([ID, OTHER]);
            let report = judge_sessions(&sessions, &counted.bindings, &[], &known)
                .expect("the sessions are judged");
            let faults: Vec<_> = report
                .faults
                .iter()
                .map(|fault| (fault.obligation.as_str(), fault.fault))
                .collect();
            assert_eq!(faults, expected, "{state:?}");
        }
    }
}

fn obligation() -> Obligation {
    Obligation {
        id: ID.to_owned(),
        identity: None,
        document: None,
        statement: "it works".to_owned(),
        target_ids: None,
        method: Some("Test".to_owned()),
        criticality: None,
        parameters: None,
    }
}

fn request(second: u32, entries: &[(&str, Outcome)]) -> RecordRequest {
    RecordRequest {
        suite: SuiteId::new(SUITE),
        tool: "t 1.0.0".to_owned(),
        evidence_kind: None,
        lineage: None,
        timestamp: format!("2026-01-01T00:00:0{second}Z"),
        entries: entries
            .iter()
            .map(|(symbol, outcome)| {
                let mut entry = RunEntry::new(*symbol, *outcome);
                entry.trace_ids = Some(vec![ID.to_owned()]);
                entry
            })
            .collect(),
        source: None,
        measured_suite: None,
    }
}

/// Record passing `tests` that all name the criterion, as run `second`.
fn record(store: &mut MemoryEvidence, second: u32, tests: &[&str], state: &SourceState) {
    let entries: Vec<_> = tests.iter().map(|test| (*test, Outcome::Pass)).collect();
    let request = request(second, &entries);
    record_run_with_coverage_matrix(store, &request, &[obligation()], &[], state)
        .expect("the run is recorded");
}

/// The stored tests and their origins.
fn stored(store: &MemoryEvidence) -> BTreeMap<String, Option<SymbolOrigin>> {
    let bindings = read_bindings(store).expect("the store reads").bindings;
    bindings
        .iter()
        .flat_map(|binding| binding.symbols.iter().map(move |symbol| (binding, symbol)))
        .map(|(binding, symbol)| {
            let origin = binding.origins.get(symbol).copied();
            (symbol.as_str().to_owned(), origin)
        })
        .collect()
}

/// The stored origin of `works` after one recording, for every stored origin and
/// source state. The expected column is FR-030's table of stored origins.
#[trace("FR-030-AC-47", "FR-030-AC-49")]
#[test]
fn a_recording_stores_the_origin_of_each_state() {
    use SymbolOrigin::{Absent, AbsentCriterionTagged, Lost, LostTagged, Tagged, Untagged};
    let results = [RunEntry::new("works", Outcome::Pass)];
    for before in ORIGINS.map(origin) {
        for elsewhere in YES_NO {
            let next = |now, unreadable| {
                let state = source(now, elsewhere, unreadable);
                let before = StoredTest {
                    origin: before,
                    files: BTreeSet::new(),
                };
                let works = SymbolId::new("works");
                state
                    .at_recording(ID, &works, &results, before, false)
                    .origin
            };
            let gone = match (before, elsewhere) {
                (Some(Tagged | LostTagged), _) => LostTagged,
                (Some(Untagged | Lost), _) => Lost,
                (_, "yes") => AbsentCriterionTagged,
                _ => Absent,
            };
            let untagged = match before {
                Some(Tagged | LostTagged) => Some(Tagged),
                _ => Some(Untagged),
            };
            for unreadable in [false, true] {
                assert_eq!(next("tagged", unreadable), Some(Tagged), "{before:?}");
                assert_eq!(next("untagged", unreadable), untagged, "{before:?}");
            }
            assert_eq!(next("gone", false), Some(gone), "{before:?} {elsewhere}");
            assert_eq!(next("gone", true), before, "{before:?}");
        }
    }
}

/// Two tests of one binding have their own origins, and the file stays version 1.
#[trace("FR-030-AC-47")]
#[test]
fn each_test_of_a_binding_has_its_own_origin() {
    let mut store = MemoryEvidence::new();
    let state = source("tagged", "no", false);
    record(&mut store, 1, &["works", "generated"], &state);
    assert_eq!(
        serde_json::to_value(read_bindings(&store).expect("the store reads")).expect("JSON"),
        json!({"schemaVersion": 1, "bindings": [{
            "obligation": ID, "suite": SUITE, "symbols": ["generated", "works"],
            "origins": {"generated": "absent-criterion-tagged", "works": "tagged"},
            "files": {"works": [HERE]}
        }]})
    );
}

/// A new run that holds a part of the suite removes the withdrawn test only.
#[trace("FR-030-AC-46")]
#[test]
fn a_partly_recorded_suite_loses_the_withdrawn_test_only() {
    let mut store = MemoryEvidence::new();
    let mut state = source("tagged", "yes", false);
    state.add_carrier(ID, HERE, "third");
    record(&mut store, 1, &["works", "other", "third"], &state);

    let mut later = source("gone", "yes", false);
    later.add_carrier(ID, HERE, "third");
    record(&mut store, 2, &["third"], &later);

    let kept: Vec<String> = stored(&store).into_keys().collect();
    assert_eq!(kept, ["other", "third"]);
}

/// A run older than the suite's newest removes nothing, and neither does one
/// recorded beside an unread file that holds the criterion's id.
#[trace("FR-030-AC-46", "FR-030-AC-49")]
#[test]
fn an_older_run_and_an_unreadable_file_remove_nothing() {
    for (second, has_unreadable) in [(1, false), (3, true)] {
        let mut store = MemoryEvidence::new();
        record(&mut store, 2, &["works"], &source("tagged", "no", false));
        let gone = source("gone", "yes", has_unreadable);
        record(&mut store, second, &["other"], &gone);
        assert!(stored(&store).contains_key("works"), "{second}");
    }
}

/// A test that fails in the new run keeps its binding, so the failure is reported.
#[trace("FR-030-AC-46", "FR-032-AC-34")]
#[test]
fn a_withdrawn_test_that_fails_in_the_new_run_stays_bound() {
    for (outcome, stays) in [(Outcome::Fail, true), (Outcome::Skip, false)] {
        let mut store = MemoryEvidence::new();
        record(&mut store, 1, &["works"], &source("tagged", "no", false));
        let request = request(2, &[("works", outcome)]);
        let untagged = source("untagged", "no", false);
        record_run_with_coverage_matrix(&mut store, &request, &[obligation()], &[], &untagged)
            .expect("the run is recorded");
        assert_eq!(stored(&store).contains_key("works"), stays, "{outcome:?}");
    }
}

/// Old results recorded as a new run bind a test that is gone, and the store
/// says that it was gone.
#[trace("FR-030-AC-47")]
#[test]
fn old_results_recorded_as_a_new_run_leave_the_test_lost() {
    let mut store = MemoryEvidence::new();
    record(&mut store, 1, &["works"], &source("tagged", "no", false));
    record(&mut store, 2, &["works"], &source("gone", "yes", false));
    assert_eq!(stored(&store)["works"], Some(SymbolOrigin::LostTagged));

    let mut never_tagged = MemoryEvidence::new();
    record(
        &mut never_tagged,
        1,
        &["works"],
        &source("untagged", "yes", false),
    );
    record(
        &mut never_tagged,
        2,
        &["works"],
        &source("gone", "yes", false),
    );
    assert_eq!(stored(&never_tagged)["works"], Some(SymbolOrigin::Lost));
}

/// A newer run decides again for a stored test it does not hold: what counts
/// stays, and the rest leaves, unless a file could not be read or the run was
/// stored before.
#[trace("FR-030-AC-46", "FR-030-AC-48", "FR-030-AC-49")]
#[test]
fn a_newer_run_decides_again_for_the_tests_it_does_not_hold() {
    let old_store = || {
        let mut store = MemoryEvidence::new();
        record(&mut store, 1, &["works"], &SourceState::default());
        assert_eq!(stored(&store)["works"], None);
        store
    };
    for (now, has_unreadable, stays) in [
        ("tagged", false, true),
        ("untagged", false, false),
        ("gone", false, false),
        ("untagged", true, true),
        ("gone", true, true),
    ] {
        let mut store = old_store();
        let state = source(now, "yes", has_unreadable);
        record(&mut store, 2, &["other"], &state);
        let label = format!("{now}, unreadable {has_unreadable}");
        assert_eq!(stored(&store).contains_key("works"), stays, "{label}");
        assert!(stored(&store).contains_key("other"), "{label}");
    }
}

/// A criterion whose test leaves and is bound again by the same recording is not
/// named as newly bound.
#[trace("FR-030-AC-46")]
#[test]
fn a_recording_names_only_the_criteria_it_binds_for_the_first_time() {
    let mut store = MemoryEvidence::new();
    let mut bound = Vec::new();
    for second in [1, 2] {
        let request = request(second, &[("works", Outcome::Pass)]);
        let state = if second == 1 {
            SourceState::default()
        } else {
            source("gone", "yes", false)
        };
        let outcome =
            record_run_with_coverage_matrix(&mut store, &request, &[obligation()], &[], &state)
                .expect("the run is recorded");
        bound.push(outcome.bound);
    }
    assert_eq!(bound, [vec![ObligationId::new(ID)], Vec::new()]);
    assert!(stored(&store).contains_key("works"));
}

/// The two tests of one stored binding are read by their own origins.
#[trace("FR-030-AC-46", "FR-030-AC-47")]
#[test]
fn one_binding_is_read_by_the_origin_of_each_test() {
    let mut store = MemoryEvidence::new();
    let at_first = source("tagged", "no", false);
    record(&mut store, 1, &["works", "generated"], &at_first);
    let bindings = read_bindings(&store).expect("the store reads").bindings;
    let newest = request(1, &[("generated", Outcome::Pass), ("works", Outcome::Pass)]);

    let counted = count(
        bindings,
        &[run(newest.entries)],
        &source("gone", "yes", false),
    );

    assert_eq!(counted.bindings[0].symbols, [SymbolId::new("generated")]);
    assert_eq!(counted.unbacked.len(), 1);
    assert_eq!(counted.unbacked[0].symbol, "works");
}

/// Recording a stored run again changes no origin and removes nothing; a test
/// without an origin gets one only while it carries the tag.
#[trace("FR-030-AC-48")]
#[test]
fn a_replay_changes_no_origin_and_removes_nothing() {
    let mut store = MemoryEvidence::new();
    record(&mut store, 1, &["works"], &source("tagged", "no", false));
    let before = stored(&store);
    record(&mut store, 1, &["works"], &source("gone", "no", false));
    assert_eq!(stored(&store), before);

    // The newest run holds a part of the suite, and is recorded a second time.
    let both = source("tagged", "yes", false);
    let mut partial = MemoryEvidence::new();
    record(&mut partial, 1, &["works", "other"], &both);
    record(&mut partial, 2, &["other"], &both);
    let before = stored(&partial);
    record(&mut partial, 2, &["other"], &source("gone", "yes", false));
    assert_eq!(stored(&partial), before);
    assert!(before.contains_key("works"));

    for (now, expected) in [("tagged", Some(SymbolOrigin::Tagged)), ("untagged", None)] {
        let mut old = MemoryEvidence::new();
        record(&mut old, 1, &["works"], &SourceState::default());
        assert_eq!(stored(&old)["works"], None);
        record(&mut old, 1, &["works"], &source(now, "no", false));
        assert_eq!(stored(&old)["works"], expected, "{now}");
    }
}

/// A policy analysis goes through its own recording path and stores the origin
/// of its questions too.
#[trace("FR-030-AC-47")]
#[test]
fn an_analysis_recording_stores_origins() {
    let mut store = MemoryEvidence::new();
    let projection =
        json!({"protocol": "quoin.analysis-report-projection/v1", "disposition": "agreement"});
    record_run_with_analysis_projection(
        &mut store,
        &request(1, &[("consistency", Outcome::Pass)]),
        &[obligation()],
        &source("gone", "yes", false),
        &projection,
    )
    .expect("the pair is recorded");
    let origin = Some(SymbolOrigin::AbsentCriterionTagged);
    assert_eq!(stored(&store)["consistency"], origin);
}

/// Record a pass of `works` in `suite` as run `second`, with the file it names.
fn record_in(
    store: &mut MemoryEvidence,
    (suite, second): (&str, u32),
    path: Option<&str>,
    state: &SourceState,
) -> Option<SymbolOrigin> {
    let mut request = request(second, &[("works", Outcome::Pass)]);
    request.suite = SuiteId::new(suite);
    for entry in &mut request.entries {
        entry.path = path.map(str::to_owned);
    }
    record_run_with_coverage_matrix(store, &request, &[obligation()], &[], state)
        .expect("the run is recorded");
    let bindings = read_bindings(store).expect("the store reads").bindings;
    let own = bindings.iter().find(|it| it.suite.as_str() == suite);
    own.and_then(|it| it.origins.get(&SymbolId::new("works")).copied())
}

/// A second suite gets the origin that follows from the strictest stored one, and
/// one that was never in the source says nothing for another suite.
#[trace("FR-030-AC-47")]
#[test]
fn a_recording_looks_up_the_stored_origin_in_every_suite() {
    use SymbolOrigin::{Absent, AbsentCriterionTagged, Lost, LostTagged, Tagged, Untagged};
    let untagged = source("untagged", "no", false);
    let gone = source("gone", "no", false);
    for (first, when_untagged, when_gone) in [
        (Some(Tagged), Tagged, LostTagged),
        (Some(LostTagged), Tagged, LostTagged),
        (Some(Untagged), Untagged, Lost),
        (Some(Lost), Untagged, Lost),
        (Some(AbsentCriterionTagged), Untagged, Absent),
        (Some(Absent), Untagged, Absent),
        (None, Untagged, Absent),
    ] {
        for (state, expected) in [(&untagged, when_untagged), (&gone, when_gone)] {
            let mut store = MemoryEvidence::new();
            write_bindings(&mut store, &[bound(first)]).expect("the store is written");
            let origin = record_in(&mut store, ("SUITE-2", 2), None, state);
            assert_eq!(origin, Some(expected), "{first:?}");
        }
    }

    // Beside an unread file that holds the id, the origin stays as it was, but one
    // that was never in the source is not taken from another suite.
    let hidden = source("gone", "no", true);
    for (first, expected) in [
        (Some(Tagged), Some(Tagged)),
        (Some(Untagged), Some(Untagged)),
        (Some(AbsentCriterionTagged), None),
        (Some(Absent), None),
        (None, None),
    ] {
        let mut store = MemoryEvidence::new();
        write_bindings(&mut store, &[bound(first)]).expect("the store is written");
        let origin = record_in(&mut store, ("SUITE-2", 2), None, &hidden);
        assert_eq!(origin, expected, "{first:?}");
    }

    // The strictest of three, and the suite's own when no other is stricter.
    let mut store = MemoryEvidence::new();
    let mut third = bound(Some(Tagged));
    third.suite = SuiteId::new("SUITE-3");
    write_bindings(&mut store, &[bound(Some(Untagged)), third]).expect("the store is written");
    let origin = record_in(&mut store, (SUITE, 2), None, &gone);
    assert_eq!(origin, Some(LostTagged));

    // A stored run of the first suite, recorded again, does not ask the second.
    let mut store = MemoryEvidence::new();
    let first = record_in(&mut store, (SUITE, 1), None, &untagged);
    let tagged = source("tagged", "no", false);
    assert_eq!(
        record_in(&mut store, ("SUITE-2", 2), None, &tagged),
        Some(Tagged)
    );
    let again = record_in(&mut store, (SUITE, 1), None, &untagged);
    assert_eq!((first, again), (Some(Untagged), Some(Untagged)));
}

/// Two tests of one name stay apart while the source holds both and the files are
/// known. Otherwise they count as one, which is the stricter answer.
#[trace("FR-030-AC-47")]
#[test]
fn the_stored_origin_of_a_namesake_in_another_file_does_not_apply() {
    use SymbolOrigin::{Tagged, Untagged};
    const THERE: &str = "tests/b.rs";
    let both = |carrier: Option<&str>| {
        let mut state = SourceState::default();
        state.add_test(HERE, "works");
        state.add_test(THERE, "works");
        if let Some(path) = carrier {
            state.add_carrier(ID, path, "works");
        }
        state.set_scanned(&[]);
        state
    };
    let mut moved = SourceState::default();
    moved.add_test(THERE, "works");
    moved.set_scanned(&[]);
    for (label, first, second, now, expected) in [
        (
            "both name a file",
            Some(HERE),
            Some(THERE),
            both(None),
            Untagged,
        ),
        ("the same file", Some(HERE), Some(HERE), both(None), Tagged),
        (
            "only the result, the tag is there",
            None,
            Some(THERE),
            both(Some(HERE)),
            Untagged,
        ),
        (
            "only the result, the tag is gone",
            None,
            Some(THERE),
            both(None),
            Tagged,
        ),
        ("only the stored one", Some(HERE), None, both(None), Tagged),
        ("neither", None, None, both(None), Tagged),
        (
            "the first file is gone",
            Some(HERE),
            Some(THERE),
            moved,
            Tagged,
        ),
    ] {
        let mut store = MemoryEvidence::new();
        let at_first = both(Some(HERE));
        assert_eq!(
            record_in(&mut store, (SUITE, 1), first, &at_first),
            Some(Tagged)
        );
        let origin = record_in(&mut store, ("SUITE-2", 2), second, &now);
        assert_eq!(origin, Some(expected), "{label}");
    }
}

/// A result of the recorded name that belongs to no bound test, and names no file,
/// does not hide which file the test being recorded is in.
#[trace("FR-030-AC-47")]
#[test]
fn a_namesake_result_without_a_path_leaves_the_recorded_file_known() {
    const THERE: &str = "tests/b.rs";
    let mut state = SourceState::default();
    state.add_test(HERE, "works");
    state.add_carrier(ID, THERE, "works");
    state.set_scanned(&[]);
    let mut store = MemoryEvidence::new();
    assert_eq!(
        record_in(&mut store, (SUITE, 1), None, &state),
        Some(SymbolOrigin::Tagged)
    );

    let mut second = request(2, &[("works", Outcome::Pass), ("works", Outcome::Pass)]);
    second.suite = SuiteId::new("SUITE-2");
    second.entries[0].path = Some(HERE.to_owned());
    second.entries[1].trace_ids = Some(vec!["TC-001".to_owned()]);
    record_run_with_coverage_matrix(&mut store, &second, &[obligation()], &[], &state)
        .expect("the run is recorded");
    let bindings = read_bindings(&store).expect("the store reads").bindings;
    let own = bindings.iter().find(|it| it.suite.as_str() == "SUITE-2");
    let origin = own.and_then(|it| it.origins.get(&SymbolId::new("works")).copied());
    assert_eq!(origin, Some(SymbolOrigin::Untagged));
}

/// A newer run that does not report a test leaves it while one of its stored files
/// is unread, also when that file holds no id and another one lost the tag.
#[trace("FR-030-AC-46")]
#[test]
fn a_test_with_an_unread_stored_file_stays_when_another_one_lost_the_tag() {
    const THERE: &str = "tests/c.rs";
    let mut both = SourceState::default();
    both.add_carrier(ID, HERE, "works");
    both.add_carrier(ID, THERE, "works");
    both.set_scanned(&[]);
    let mut store = MemoryEvidence::new();
    record(&mut store, 1, &["works"], &both);

    let mut now = SourceState::default();
    now.add_test(HERE, "works");
    now.set_scanned(&[unread(THERE, Some(&[]))]);
    record(&mut store, 2, &[], &now);
    assert!(stored(&store).contains_key("works"));
}

/// An unread file matters for the criteria whose id it holds, or for all when its
/// bytes say nothing. The listed test names at most ten files, and the number left.
#[trace("FR-030-AC-46", "FR-030-AC-49", "FR-032-AC-32")]
#[test]
fn an_unread_file_matters_for_the_criteria_it_may_hold() {
    let files = |count: usize, criteria: Option<&[&str]>| -> Vec<UnreadableSource> {
        let names = (1..=count).map(|at| format!("tests/{at:02}.rs"));
        names.map(|name| unread(&name, criteria)).collect()
    };
    let ten = "tests/01.rs, tests/02.rs, tests/03.rs, tests/04.rs, tests/05.rs, \
               tests/06.rs, tests/07.rs, tests/08.rs, tests/09.rs, tests/10.rs";
    for (unread, named) in [
        (files(30, Some(&["FR-001-AC-12", "FR-002-AC-1"])), None),
        (
            files(1, Some(&[ID, "FR-002-AC-1"])),
            Some("tests/01.rs".to_owned()),
        ),
        (files(1, None), Some("tests/01.rs".to_owned())),
        (files(10, Some(&[ID])), Some(ten.to_owned())),
        (files(13, None), Some(format!("{ten} and 3 more"))),
    ] {
        let mut state = SourceState::default();
        state.set_scanned(&unread);
        let runs = [run(vec![RunEntry::new("works", Outcome::Pass)])];
        let counted = count(vec![bound(Some(SymbolOrigin::Tagged))], &runs, &state);
        let listed = &counted.unbacked[0];
        assert_eq!(listed.unread, named.clone().unwrap_or_default());
        let text = listed.to_string();
        match named {
            None => assert!(
                text.contains("is withdrawn: the test is no longer"),
                "{text}"
            ),
            Some(files) => {
                let end = format!(
                    "({files}); make each file readable, or exclude one that holds neither"
                );
                assert!(text.ends_with(&end), "{text}");
            }
        }
    }
}

/// A source that holds `works` in `files` and could not read `hidden`, none of
/// which holds the criterion's id.
fn holding(files: &[&str], hidden: &[&str]) -> SourceState {
    let mut state = SourceState::default();
    for file in files {
        state.add_test(file, "works");
    }
    let hidden: Vec<_> = hidden.iter().map(|file| unread(file, Some(&[]))).collect();
    state.set_scanned(&hidden);
    state
}

/// The origin and the files of `works` that the store holds for `suite`.
fn held(store: &MemoryEvidence, suite: &str) -> (Option<SymbolOrigin>, Vec<String>) {
    let bindings = read_bindings(store).expect("the store reads").bindings;
    let binding = bindings.iter().find(|it| it.suite.as_str() == suite);
    let binding = binding.expect("the suite is bound");
    let works = SymbolId::new("works");
    let files = binding.files.get(&works).into_iter().flatten().cloned();
    (binding.origins.get(&works).copied(), files.collect())
}

/// A recording stores the files that hold the test. While one of them is unread
/// and nothing holds the test, a recording keeps the origin and the files.
#[trace("FR-030-AC-47", "FR-030-AC-49")]
#[test]
fn a_recording_stores_the_files_in_which_it_found_a_test() {
    use SymbolOrigin::{Lost, Untagged};
    const THERE: &str = "tests/b.rs";
    for (label, at_first, later, expected) in [
        (
            "its file is unread",
            holding(&[HERE], &[]),
            holding(&[], &[HERE]),
            (Untagged, &[HERE][..]),
        ),
        (
            "another file is unread",
            holding(&[HERE], &[]),
            holding(&[], &[THERE]),
            (Lost, &[]),
        ),
        (
            "moved between two readable files",
            holding(&[HERE], &[]),
            holding(&[THERE], &[]),
            (Untagged, &[THERE]),
        ),
        (
            "one of two files is unread, and the other holds the test",
            holding(&[HERE, THERE], &[]),
            holding(&[THERE], &[HERE]),
            (Untagged, &[THERE]),
        ),
    ] {
        for suite in [SUITE, "SUITE-2"] {
            let mut store = MemoryEvidence::new();
            record_in(&mut store, (SUITE, 1), None, &at_first);
            record_in(&mut store, (suite, 2), None, &later);
            let (origin, files) = held(&store, suite);
            assert_eq!(origin, Some(expected.0), "{label}, {suite}");
            assert_eq!(files, expected.1, "{label}, {suite}");
        }
    }

    // The result names the file of the test that ran.
    let mut store = MemoryEvidence::new();
    let both = holding(&[HERE, THERE], &[]);
    record_in(&mut store, (SUITE, 1), Some(THERE), &both);
    assert_eq!(held(&store, SUITE).1, [THERE]);
    record_in(&mut store, (SUITE, 2), Some("tests/old.rs"), &both);
    assert_eq!(held(&store, SUITE).1, [HERE, THERE]);

    // A run older than the newest removes no test, and the lost one has no files.
    let mut store = MemoryEvidence::new();
    record_in(&mut store, (SUITE, 2), None, &holding(&[HERE], &[]));
    record_in(&mut store, (SUITE, 1), None, &holding(&[], &[]));
    assert_eq!(held(&store, SUITE), (Some(Lost), Vec::new()));

    // A later run without the test does not remove it while its file is unread.
    let mut store = MemoryEvidence::new();
    record_in(&mut store, (SUITE, 1), None, &holding(&[HERE], &[]));
    let before = held(&store, SUITE);
    record(&mut store, 2, &["other"], &holding(&[], &[HERE]));
    assert_eq!(held(&store, SUITE), before);
    record(&mut store, 3, &["other"], &holding(&[], &[]));
    assert!(!stored(&store).contains_key("works"));
}

/// A namesake in another file does not take the place of a test whose file is unread:
/// not at a first recording, not for a stored test, and not when the test is left out.
#[trace("FR-030-AC-46", "FR-030-AC-47", "FR-030-AC-49")]
#[test]
fn a_recording_does_not_take_a_namesake_for_a_test_in_an_unread_file() {
    use SymbolOrigin::{Absent, AbsentCriterionTagged, Tagged};
    const THERE: &str = "tests/b.rs";
    let beside = |is_tagged: bool, ids: &[&str]| {
        let mut state = SourceState::default();
        if is_tagged {
            state.add_carrier(ID, THERE, "works");
        } else {
            state.add_test(THERE, "works");
        }
        state.set_scanned(&[unread(HERE, Some(ids))]);
        state
    };
    for (is_tagged, first) in [(false, Absent), (true, AbsentCriterionTagged)] {
        let plain = beside(is_tagged, &[]);
        let mut store = MemoryEvidence::new();
        let origin = record_in(&mut store, (SUITE, 1), Some(HERE), &plain);
        assert_eq!(origin, Some(first), "namesake tagged: {is_tagged}");
        assert_eq!(held(&store, SUITE).1, Vec::<String>::new());

        let mut store = MemoryEvidence::new();
        let with_id = beside(is_tagged, &[ID]);
        let origin = record_in(&mut store, (SUITE, 1), Some(HERE), &with_id);
        assert_eq!(origin, None, "namesake tagged: {is_tagged}");

        for path in [Some(HERE), None] {
            let mut store = MemoryEvidence::new();
            let at_first = source("tagged", "no", false);
            record_in(&mut store, (SUITE, 1), path, &at_first);
            let before = (Some(Tagged), vec![HERE.to_owned()]);
            assert_eq!(held(&store, SUITE), before);
            record(&mut store, 2, &["other"], &plain);
            assert_eq!(held(&store, SUITE), before, "left out, {path:?}");
            record_in(&mut store, (SUITE, 3), path, &plain);
            assert_eq!(held(&store, SUITE), before, "recorded, {path:?}");
        }
    }
}

/// The suites of the tests that do not count, each with the reason, read with the
/// newest runs of `store`.
fn not_counted(store: &MemoryEvidence, state: &SourceState) -> Vec<(String, UnbackedReason)> {
    let bindings = read_bindings(store).expect("the store reads").bindings;
    let runs = audit_runs(store, &mut Vec::new()).expect("the store reads");
    let unbacked = count(bindings, &runs.newest, state).unbacked;
    let named = unbacked.into_iter().map(|test| (test.suite, test.reason));
    named.collect()
}

/// A result that names an unread file takes neither the origin nor the files of a
/// namesake that another suite recorded, whichever of the two is recorded first.
#[trace("FR-030-AC-46", "FR-030-AC-47", "FR-030-AC-49")]
#[test]
fn an_unread_file_keeps_a_test_apart_from_the_namesake_of_another_suite() {
    use SymbolOrigin::{Absent, AbsentCriterionTagged, Tagged, Untagged};
    const THERE: &str = "tests/b.rs";
    const OTHER: &str = "SUITE-2";
    let nothing = Vec::<String>::new();
    for (is_tagged, own, namesake) in [
        (false, Absent, Untagged),
        (true, AbsentCriterionTagged, Tagged),
    ] {
        for order in [
            [(SUITE, HERE), (OTHER, THERE)],
            [(OTHER, THERE), (SUITE, HERE)],
        ] {
            let mut state = holding(&[THERE], &[HERE]);
            if is_tagged {
                state.add_carrier(ID, THERE, "works");
            }
            let mut store = MemoryEvidence::new();
            for (second, (suite, path)) in (1..).zip(order) {
                record_in(&mut store, (suite, second), Some(path), &state);
            }
            let label = format!("{order:?}, namesake tagged: {is_tagged}");
            let expected = (Some(own), nothing.clone());
            assert_eq!(held(&store, SUITE), expected, "{label}");
            let expected = (Some(namesake), vec![THERE.to_owned()]);
            assert_eq!(held(&store, OTHER), expected, "{label}");
            assert_eq!(not_counted(&store, &state), [], "{label}");
            if !is_tagged {
                // The namesake is deleted, and only its own evidence goes with it.
                let gone = [(OTHER.to_owned(), UnbackedReason::TestRemoved)];
                let deleted = holding(&[], &[HERE]);
                assert_eq!(not_counted(&store, &deleted), gone, "{label}");
            }
        }
    }

    // The file of the namesake is the unread one. The recorded test never had a tag,
    // so nothing says that it lost one.
    let mut store = MemoryEvidence::new();
    let mut at_first = holding(&[HERE], &[]);
    at_first.add_carrier(ID, THERE, "works");
    record_in(&mut store, (OTHER, 1), Some(THERE), &at_first);
    let later = holding(&[HERE], &[THERE]);
    record_in(&mut store, (SUITE, 2), Some(HERE), &later);
    let expected = (Some(Untagged), vec![HERE.to_owned()]);
    assert_eq!(held(&store, SUITE), expected);
    let unread = [(OTHER.to_owned(), UnbackedReason::SourceUnreadable)];
    assert_eq!(not_counted(&store, &later), unread);
}

/// A result names a file without the test, and the stored file is unread.
#[trace("FR-030-AC-46", "FR-030-AC-49")]
#[test]
fn a_result_from_elsewhere_does_not_lose_a_test_whose_stored_file_is_unread() {
    let mut store = MemoryEvidence::new();
    record_in(&mut store, (SUITE, 1), Some(HERE), &holding(&[HERE], &[]));
    let before = held(&store, SUITE);
    let expected = (Some(SymbolOrigin::Untagged), vec![HERE.to_owned()]);
    assert_eq!(before, expected);
    let hidden = holding(&[], &[HERE]);
    record_in(&mut store, (SUITE, 2), Some("tests/c.rs"), &hidden);
    assert_eq!(held(&store, SUITE), before);
    let unread = [(SUITE.to_owned(), UnbackedReason::SourceUnreadable)];
    assert_eq!(not_counted(&store, &hidden), unread);
}

/// Two results of one test name two files. The one that holds it decides, although
/// the other is unread.
#[trace("FR-030-AC-46", "FR-030-AC-47")]
#[test]
fn a_named_file_that_holds_the_test_decides_beside_an_unread_one() {
    const THERE: &str = "tests/b.rs";
    let mut request = request(1, &[("works", Outcome::Pass), ("works", Outcome::Pass)]);
    for (entry, path) in request.entries.iter_mut().zip([HERE, THERE]) {
        entry.path = Some(path.to_owned());
    }
    let state = holding(&[THERE], &[HERE]);
    let mut store = MemoryEvidence::new();
    record_run_with_coverage_matrix(&mut store, &request, &[obligation()], &[], &state)
        .expect("the run is recorded");
    let expected = (Some(SymbolOrigin::Untagged), vec![THERE.to_owned()]);
    assert_eq!(held(&store, SUITE), expected);
    assert_eq!(not_counted(&store, &state), []);
}

/// The message names the unread file that only the result names.
#[trace("FR-030-AC-49", "FR-032-AC-32")]
#[test]
fn the_unread_file_of_the_result_is_named() {
    let mut entry = RunEntry::new("works", Outcome::Pass);
    entry.path = Some(HERE.to_owned());
    let runs = [run(vec![entry])];
    let binding = bound(Some(SymbolOrigin::Untagged));
    let counted = count(vec![binding], &runs, &holding(&["tests/b.rs"], &[HERE]));
    let [test] = counted.unbacked.as_slice() else {
        panic!("one test does not count: {counted:?}");
    };
    assert_eq!(test.unread, HERE);
}

/// Recording a stored run again leaves the files as they are, also when the store
/// has none.
#[trace("FR-030-AC-48")]
#[test]
fn a_replay_changes_no_files() {
    let mut store = MemoryEvidence::new();
    record_in(&mut store, (SUITE, 1), None, &holding(&[HERE], &[]));
    let before = held(&store, SUITE);
    assert_eq!(before.1, [HERE]);
    for state in [
        holding(&["tests/b.rs"], &[]),
        holding(&[], &[HERE]),
        holding(&[], &[]),
    ] {
        record_in(&mut store, (SUITE, 1), None, &state);
        assert_eq!(held(&store, SUITE), before);
    }

    let mut old = MemoryEvidence::new();
    record_in(&mut old, (SUITE, 1), None, &SourceState::default());
    record_in(&mut old, (SUITE, 1), None, &source("tagged", "no", false));
    let expected = (Some(SymbolOrigin::Tagged), Vec::new());
    assert_eq!(held(&old, SUITE), expected);
}

/// The unread file is named when the stored test was last found in it. A store
/// without files, or a test that another file still holds, reads as without it.
#[trace("FR-030-AC-46", "FR-030-AC-49", "FR-032-AC-32")]
#[test]
fn an_unread_file_matters_for_the_test_last_found_in_it() {
    const THERE: &str = "tests/b.rs";
    let untagged = || bound(Some(SymbolOrigin::Untagged));
    let removed = Some("withdrawn: test-removed".to_owned());
    let unreadable = Some("not evaluated: source-unreadable".to_owned());
    let runs = [run(vec![RunEntry::new("works", Outcome::Pass)])];
    for (label, binding, state, expected) in [
        (
            "its file",
            found_in(untagged(), &[HERE]),
            holding(&[], &[HERE, THERE]),
            (false, unreadable),
        ),
        (
            "a store without files",
            untagged(),
            holding(&[], &[HERE]),
            (false, removed.clone()),
        ),
        (
            "its file is deleted",
            found_in(untagged(), &[HERE]),
            holding(&[], &[THERE]),
            (false, removed),
        ),
        (
            "another of its files holds it",
            found_in(untagged(), &[HERE, THERE]),
            holding(&[THERE], &[HERE]),
            (true, None),
        ),
    ] {
        if label == "its file" {
            let counted = count(vec![binding.clone()], &runs, &state);
            assert_eq!(counted.unbacked[0].unread, HERE);
        }
        assert_eq!(verdict(binding, &runs, &state), expected, "{label}");
    }
}
