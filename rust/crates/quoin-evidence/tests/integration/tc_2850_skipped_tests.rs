// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! A test that the source marks as skipped after its pass was recorded no longer
//! counts (FR-030-AC-71).

#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use ix_trace_rs::trace;
use quoin_evidence::origin::{Counted, SourceState, count};
use quoin_evidence::record::{RecordRequest, record_run_with_coverage_matrix};
use quoin_evidence::store::{audit_runs, read_bindings};
use quoin_evidence::types::{Binding, Outcome, RunEntry, RunRecord};
use quoin_evidence::{MemoryEvidence, SuiteId, SymbolId};
use quoin_finding_types::UnbackedReason;
use quoin_quire_types::{CoverageMatrixBinder, CoverageMatrixRequirement, Obligation};
use serde_json::{Value, json};

const ID: &str = "FR-001-AC-1";
const SUITE: &str = "SUITE-1";
const A: &str = "tests/a.rs";
const B: &str = "tests/b.rs";

/// One test in the source: its file, its name, whether it carries the criterion and
/// whether it is marked as skipped.
type Test = (&'static str, &'static str, bool, bool);

const TAGGED: &[Test] = &[(A, "works", true, false)];
const TAGGED_MARKED: &[Test] = &[(A, "works", true, true)];
const UNTAGGED: &[Test] = &[(A, "works", false, false)];
const UNTAGGED_MARKED: &[Test] = &[(A, "works", false, true)];
const GONE: &[Test] = &[];

fn binder(&(path, name, _, ignored): &Test) -> Value {
    json!({
        "path": path, "line": 3, "column": 1, "qualified_name": name,
        "kind": "test_function", "ignored": ignored
    })
}

/// What a coverage run reports for these tests.
fn source(tests: &[Test]) -> SourceState {
    let tagged: Vec<Value> = tests.iter().filter(|test| test.2).map(binder).collect();
    let matrix: Vec<CoverageMatrixRequirement> = serde_json::from_value(json!([{
        "document": "spec/FR-001.md",
        "criteria": [{ "id": ID, "binders": tagged, "test_case_binders": [], "status": "tagged" }]
    }]))
    .expect("a coverage matrix");
    let all: Vec<CoverageMatrixBinder> =
        serde_json::from_value(tests.iter().map(binder).collect()).expect("source tests");
    SourceState::scanned(&matrix, &all, &[])
}

/// Record these results at this second, each of them naming the criterion.
fn record(
    store: &mut MemoryEvidence,
    second: u32,
    results: &[(&str, Outcome, Option<&str>)],
    tests: &[Test],
) {
    let entries = results.iter().map(|(symbol, outcome, path)| {
        let mut entry = RunEntry::new(*symbol, *outcome);
        entry.trace_ids = Some(vec![ID.to_owned()]);
        entry.path = path.map(str::to_owned);
        entry
    });
    let request = RecordRequest {
        suite: SuiteId::new(SUITE),
        tool: "t 1.0.0".to_owned(),
        evidence_kind: None,
        lineage: None,
        timestamp: format!("2026-01-01T00:00:0{second}Z"),
        entries: entries.collect(),
        source: None,
        measured_suite: None,
    };
    let obligation = Obligation {
        id: ID.to_owned(),
        identity: None,
        document: None,
        statement: "it works".to_owned(),
        target_ids: None,
        method: Some("Test".to_owned()),
        criticality: None,
        parameters: None,
    };
    record_run_with_coverage_matrix(store, &request, &[obligation], &[], &source(tests))
        .expect("the run is recorded");
}

fn stored(store: &MemoryEvidence) -> Vec<Binding> {
    read_bindings(store).expect("the store reads").bindings
}

fn runs(store: &MemoryEvidence) -> Vec<RunRecord> {
    audit_runs(store, &mut Vec::new())
        .expect("the runs read")
        .newest
}

/// What a reader counts while the source holds these tests.
fn read(store: &MemoryEvidence, tests: &[Test]) -> Counted {
    count(stored(store), &runs(store), &source(tests))
}

fn reasons(counted: &Counted) -> Vec<UnbackedReason> {
    counted.unbacked.iter().map(|test| test.reason).collect()
}

fn passed(path: Option<&'static str>) -> [(&'static str, Outcome, Option<&'static str>); 1] {
    [("works", Outcome::Pass, path)]
}

/// The table of marks in FR-030, for a tagged and for an untagged test.
#[trace("FR-030-AC-71")]
#[test]
fn a_mark_counts_only_when_it_was_there_at_the_recording() {
    for (free, marked) in [(TAGGED, TAGGED_MARKED), (UNTAGGED, UNTAGGED_MARKED)] {
        for (then, now, expected) in [
            (free, free, None),
            (free, marked, Some(UnbackedReason::TestSkipped)),
            (marked, marked, None),
            (marked, free, None),
        ] {
            let mut store = MemoryEvidence::new();
            record(&mut store, 1, &passed(None), then);
            let counted = read(&store, now);
            let label = format!("{then:?} then {now:?}");
            assert_eq!(reasons(&counted), expected.as_slice(), "{label}");
            assert_eq!(counted.bindings.is_empty(), expected.is_some(), "{label}");
        }
    }
}

/// The reason is a withdrawal: nothing about it is unknown.
#[trace("FR-030-AC-71")]
#[test]
fn a_test_marked_after_its_pass_is_named_as_withdrawn() {
    let mut store = MemoryEvidence::new();
    record(&mut store, 1, &passed(None), TAGGED);
    let counted = read(&store, TAGGED_MARKED);
    assert!(!counted.unbacked[0].is_not_evaluated());
    assert_eq!(
        counted.unbacked[0].to_string(),
        "SUITE-1:works is withdrawn: the source marks the test as skipped, and did not when \
         its result was recorded"
    );
    assert_eq!(
        serde_json::to_value(counted.unbacked[0].reason).expect("a reason"),
        "test-skipped"
    );
}

/// A store of an earlier version says nothing about the mark.
#[trace("FR-030-AC-71")]
#[test]
fn a_marked_test_without_a_stored_origin_is_not_evaluated() {
    let mut store = MemoryEvidence::new();
    record(&mut store, 1, &passed(None), TAGGED_MARKED);
    let mut bindings = stored(&store);
    bindings[0].origins.clear();
    bindings[0].files.clear();
    bindings[0].skip_marked.clear();
    let runs = runs(&store);

    let counted = count(bindings.clone(), &runs, &source(TAGGED_MARKED));
    assert_eq!(reasons(&counted), [UnbackedReason::SkipNotRecorded]);
    assert!(counted.unbacked[0].is_not_evaluated());
    let line = counted.unbacked[0].to_string();
    assert!(
        line.ends_with("; run the suite again and record it"),
        "{line}"
    );
    assert_eq!(
        serde_json::to_value(counted.unbacked[0].reason).expect("a reason"),
        "skip-not-recorded"
    );

    let counted = count(bindings, &runs, &source(TAGGED));
    assert!(counted.unbacked.is_empty(), "the tag alone still counts");
}

/// The member is there only for a marked test, and the file stays version 1.
#[trace("FR-030-AC-71")]
#[test]
fn a_recording_stores_the_mark_of_each_test() {
    let mut store = MemoryEvidence::new();
    let tests = [(A, "other", true, false), (A, "works", true, true)];
    let results = [
        ("other", Outcome::Pass, None),
        ("works", Outcome::Pass, None),
    ];
    record(&mut store, 1, &results, &tests);
    let file = read_bindings(&store).expect("the store reads");
    let file = serde_json::to_value(file).expect("JSON");
    assert_eq!(file["schemaVersion"], 1);
    assert_eq!(file["bindings"][0]["skipMarked"], json!(["works"]));

    // A new pass without the mark takes the note away.
    record(&mut store, 2, &results, &[(A, "works", true, false)]);
    let file = read_bindings(&store).expect("the store reads");
    let file = serde_json::to_value(file).expect("JSON");
    assert_eq!(file["bindings"][0].get("skipMarked"), None);
}

/// Recording a stored run again changes no mark, in either direction.
#[trace("FR-030-AC-71", "FR-030-AC-48")]
#[test]
fn a_stored_run_recorded_again_changes_no_mark() {
    for (then, now) in [(TAGGED, TAGGED_MARKED), (TAGGED_MARKED, TAGGED)] {
        let mut store = MemoryEvidence::new();
        record(&mut store, 1, &passed(None), then);
        let before = stored(&store);
        record(&mut store, 1, &passed(None), now);
        assert_eq!(stored(&store), before, "{then:?} then {now:?}");
    }
}

/// Without the mark the earlier result counts again, until a new run decides.
#[trace("FR-030-AC-71")]
#[test]
fn a_new_recording_removes_a_marked_test_unless_it_ran() {
    let other = ("other", Outcome::Pass, None);
    let tests = [(A, "other", true, false), (A, "works", true, true)];
    for (result, stays) in [
        (None, false),
        (Some(Outcome::Skip), false),
        (Some(Outcome::Fail), true),
        (Some(Outcome::Pass), true),
    ] {
        let mut store = MemoryEvidence::new();
        record(&mut store, 1, &passed(None), TAGGED);
        assert_eq!(reasons(&read(&store, TAGGED)), Vec::<UnbackedReason>::new());

        let own = result.map(|outcome| ("works", outcome, None));
        let results: Vec<_> = std::iter::once(other).chain(own).collect();
        record(&mut store, 2, &results, &tests);
        let works = SymbolId::new("works");
        assert_eq!(
            stored(&store)[0].symbols.contains(&works),
            stays,
            "{result:?}"
        );
        // Only the run that passed it counts for the criterion. A failure is kept
        // so that it stays visible.
        let counted = read(&store, &tests);
        let expected = (result == Some(Outcome::Fail)).then_some(UnbackedReason::TestSkipped);
        assert_eq!(reasons(&counted), expected.as_slice(), "{result:?}");
        assert!(counted.unbacked.iter().all(|test| test.failed));
    }
}

/// Two tests of one name: the file of the result decides, then the stored files,
/// then the test with the tag, and a test counts as marked only when every one is.
#[trace("FR-030-AC-71")]
#[test]
fn the_mark_is_that_of_the_test_which_ran() {
    let free = [(A, "works", true, false), (B, "works", true, false)];
    let b_marked = [(A, "works", true, false), (B, "works", true, true)];
    for (path, expected) in [
        (Some(A), None),
        (Some(B), Some(UnbackedReason::TestSkipped)),
        (None, None),
    ] {
        let mut store = MemoryEvidence::new();
        record(&mut store, 1, &passed(path), &free);
        let counted = read(&store, &b_marked);
        assert_eq!(reasons(&counted), expected.as_slice(), "{path:?}");
    }

    // The namesake without the tag says nothing about the test with the tag.
    let mut store = MemoryEvidence::new();
    record(&mut store, 1, &passed(None), TAGGED);
    let beside = [(A, "works", true, true), (B, "works", false, false)];
    let mut bindings = stored(&store);
    bindings[0].files.clear();
    let counted = count(bindings, &runs(&store), &source(&beside));
    assert_eq!(reasons(&counted), [UnbackedReason::TestSkipped]);
}

/// Two declarations of one name in one file, for example under opposite conditions.
#[trace("FR-030-AC-71")]
#[test]
fn one_unmarked_declaration_in_the_file_keeps_the_test_counting() {
    let mut store = MemoryEvidence::new();
    record(&mut store, 1, &passed(None), TAGGED);
    let twice = [(A, "works", true, true), (A, "works", true, false)];
    assert_eq!(reasons(&read(&store, &twice)), Vec::<UnbackedReason>::new());
}

/// A reason that the first table gives stays the reason.
#[trace("FR-030-AC-71", "FR-030-AC-46")]
#[test]
fn a_test_that_is_gone_or_untagged_keeps_that_reason() {
    for (now, expected) in [
        (UNTAGGED_MARKED, UnbackedReason::TagRemoved),
        (GONE, UnbackedReason::TestRemoved),
    ] {
        let mut store = MemoryEvidence::new();
        record(&mut store, 1, &passed(None), TAGGED);
        assert_eq!(reasons(&read(&store, now)), [expected]);
    }
}
