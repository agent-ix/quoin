// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Policy-analysis results as run evidence: the adapter, the stored pair and
//! its reader (FR-276, FR-030).

#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "in an integration test, a panic is the failure report"
)]

use ix_trace_rs::trace;
use quoin_evidence::adapters::{
    AdapterResult, AdapterSelection, CEDAR_ANALYSIS, HOLDS_MEANING, HOLDS_SCOPE,
    check_cedar_selection, parse_cedar_analysis,
};
use quoin_evidence::paths::record_stem;
use quoin_evidence::record::{RecordOutcome, RecordRequest, record_run_with_analysis_projection};
use quoin_evidence::store::{read_policy_analyses, read_policy_analysis};
use quoin_evidence::{
    EvidenceError, EvidenceErrorCode, EvidenceSource, MemoryEvidence, Outcome, SuiteId,
};
use quoin_quire_types::Obligation;
use serde_json::{Value, json};

const SIX: &str = include_str!(
    "../../../../../tests/fixtures/evidence/policy-analysis-result-v1/six-verdicts.json"
);
const CHANGES: &str = include_str!(
    "../../../../../tests/fixtures/evidence/policy-analysis-result-v1/change-impact.json"
);
const TOOL: &str = "cedar 4.14.1";
const STAMP: &str = "2026-12-22T00:00:00Z";
const RUN: &str = "runs/SUITE-AUTHZ/2026-12-22T00~3A00~3A00Z.json";
const COMPANION: &str = "analysis-reports/SUITE-AUTHZ/2026-12-22T00~3A00~3A00Z.json";

fn document(text: &str) -> Value {
    serde_json::from_str(text).expect("fixture JSON")
}

fn read(document: &Value) -> Result<AdapterResult, EvidenceError> {
    parse_cedar_analysis(&document.to_string())
}

fn obligation(id: &str) -> Obligation {
    Obligation {
        id: id.to_owned(),
        identity: None,
        document: None,
        statement: "stated obligation".to_owned(),
        target_ids: None,
        method: Some("Test".to_owned()),
        criticality: None,
        parameters: None,
    }
}

fn record(
    source: &mut MemoryEvidence,
    document: &Value,
    tool: &str,
) -> Result<RecordOutcome, EvidenceError> {
    let obligations = ["FR-001-AC-1", "FR-001-AC-2", "FR-001-AC-3"].map(obligation);
    record_at(source, document, tool, ("SUITE-AUTHZ", STAMP), &obligations)
}

fn record_at(
    source: &mut MemoryEvidence,
    document: &Value,
    tool: &str,
    (suite, timestamp): (&str, &str),
    obligations: &[Obligation],
) -> Result<RecordOutcome, EvidenceError> {
    let result = read(document)?;
    let projection = result.analysis_projection.expect("the complete result");
    record_run_with_analysis_projection(
        source,
        &RecordRequest {
            suite: SuiteId::new(suite),
            tool: tool.to_owned(),
            evidence_kind: None,
            lineage: None,
            timestamp: timestamp.to_owned(),
            entries: result.entries,
            source: None,
            measured_suite: None,
        },
        obligations,
        &quoin_evidence::origin::SourceState::default(),
        &projection,
    )
}

fn reopened(
    source: &MemoryEvidence,
) -> Result<Option<quoin_evidence::store::PolicyAnalysisRecord>, EvidenceError> {
    read_policy_analysis(source, &SuiteId::new("SUITE-AUTHZ"), STAMP)
}

fn stored(source: &MemoryEvidence, path: &str) -> Option<String> {
    source.read(path).expect("the store reads")
}

#[trace("FR-276-AC-1", "FR-276-AC-2", "FR-276-AC-3", "NFR-045")]
#[test]
fn each_verdict_becomes_the_documented_entry() {
    let result = read(&document(SIX)).expect("the result reads");
    let entries: Vec<_> = result
        .entries
        .iter()
        .map(|entry| {
            (
                entry.symbol.as_str(),
                entry.outcome,
                entry.trace_ids.clone().unwrap_or_default(),
            )
        })
        .collect();
    let id = |role: &str| format!("cedar:never-permits:ROLE-{role}:view:ASSET-patient-record");
    assert_eq!(
        entries,
        [
            (
                id("billing").as_str(),
                Outcome::Pass,
                vec!["FR-001-AC-1".to_owned()]
            ),
            (
                id("auditor").as_str(),
                Outcome::Fail,
                vec!["FR-001-AC-2".to_owned()]
            ),
            (
                id("cleaner").as_str(),
                Outcome::Error,
                vec!["FR-001-AC-3".to_owned()]
            ),
            (id("courier").as_str(), Outcome::Error, Vec::new()),
            (id("guard").as_str(), Outcome::Error, Vec::new()),
            ("cedar:closed:delete", Outcome::Pass, Vec::new()),
        ]
    );
    let unrepresented = result.unrepresented.expect("one unreadable verdict");
    assert_eq!(unrepresented.len(), 1);
    assert_eq!(unrepresented[0].symbol, id("porter"));
    assert_eq!(unrepresented[0].state, "unrecognized_output");
}

/// The texts must hold for a set that a person wrote, whose own policy can
/// describe anything, so the role is named only for a generated set.
#[trace("FR-276-AC-19")]
#[test]
fn only_an_entry_that_holds_states_its_limits() {
    let scope = "Covers only requests and entities that conform to the supplied schema. It says nothing about a service that does not validate against that schema.";
    let never_permits = "In this environment, no request is permitted by both the application policy and the question's own policy. For a set written by quoin policy-analysis generate, this means that the role alone gives no access to a person who holds none of the granting roles separately.";
    let action_closed = "In this environment, the application policy permits no request.";
    let change_impact = "In this environment, the later policy permits no request that the earlier policy does not permit. It does not say that the earlier policy is correct.";
    for (text, expected) in [
        (
            SIX,
            vec![
                Some(never_permits),
                None,
                None,
                None,
                None,
                Some(action_closed),
            ],
        ),
        (
            CHANGES,
            vec![Some(change_impact), None, None, Some(change_impact)],
        ),
    ] {
        let entries = read(&document(text)).expect("the result reads").entries;
        let configs: Vec<_> = entries.into_iter().map(|entry| entry.config).collect();
        let expected: Vec<_> = expected
            .into_iter()
            .map(|meaning| {
                meaning.map(|meaning| {
                    std::collections::BTreeMap::from([
                        (HOLDS_SCOPE.to_owned(), scope.to_owned()),
                        (HOLDS_MEANING.to_owned(), meaning.to_owned()),
                    ])
                })
            })
            .collect();
        assert_eq!(configs, expected);
    }
}

/// Engineering Assurance FR-116-AC-5 and PLAT-1552 criterion 7 on Quoin's side:
/// a widening fails on the requirement its exact binding names.
#[trace("FR-276-AC-7", "FR-276-AC-18")]
#[test]
fn a_change_impact_question_is_one_entry_with_its_own_binding() {
    let mut source = MemoryEvidence::new();
    let changes = document(CHANGES);
    let outcome = record(&mut source, &changes, TOOL).expect("the result is recorded");
    let bound: Vec<_> = outcome.bound.iter().map(ToString::to_string).collect();
    assert_eq!(bound, ["FR-001-AC-1"]);
    let record = reopened(&source).expect("the pair agrees").expect("a pair");
    let entries: Vec<_> = record
        .run
        .entries
        .iter()
        .map(|entry| (entry.outcome, entry.trace_ids.clone()))
        .collect();
    assert_eq!(
        entries,
        [
            (Outcome::Pass, None),
            (Outcome::Fail, Some(vec!["FR-001-AC-2".to_owned()])),
            (Outcome::Fail, None),
            (Outcome::Pass, Some(vec!["FR-001-AC-1".to_owned()])),
        ]
    );
    assert_eq!(
        serde_json::to_value(&record.result).expect("the result serializes"),
        changes
    );
}

#[trace("FR-276-AC-9", "FR-276-AC-13", "NFR-045")]
#[test]
fn a_reopened_result_still_tells_all_six_verdicts_apart() {
    let mut source = MemoryEvidence::new();
    record(&mut source, &document(SIX), TOOL).expect("the result is recorded");
    let record = reopened(&source).expect("the pair agrees").expect("a pair");
    let result = serde_json::to_value(&record.result).expect("the result serializes");
    assert_eq!(result, document(SIX));
    let verdicts: std::collections::BTreeSet<_> = result["questions"]
        .as_array()
        .expect("questions")
        .iter()
        .filter_map(|question| question["verdict"].as_str())
        .collect();
    assert_eq!(verdicts.len(), 6);
}

#[trace("FR-276-AC-12")]
#[test]
fn only_the_bound_question_that_holds_can_discharge_a_criterion() {
    let mut source = MemoryEvidence::new();
    let mut six = document(SIX);
    six["questions"][1]["traces"] = json!([]);
    let outcome = record(&mut source, &six, TOOL).expect("the result is recorded");
    let bound: Vec<_> = outcome.bound.iter().map(ToString::to_string).collect();
    assert_eq!(bound, ["FR-001-AC-1"]);
}

/// One question that holds does not prove a criterion that another question of
/// the same result, whatever its verdict, leaves open.
#[trace("FR-276-AC-20")]
#[test]
fn a_criterion_needs_every_question_that_names_it() {
    let six = document(SIX);
    let questions = six["questions"].as_array().expect("questions");
    let mut by_test_case = obligation("FR-001-AC-1");
    by_test_case.target_ids = Some(vec!["TC-001".to_owned()]);
    let obligations = [by_test_case];
    let mut left_open = 0;
    for (index, question) in questions.iter().enumerate().skip(1) {
        let holds = question["verdict"] == "holds";
        left_open += usize::from(!holds);
        for name in ["FR-001-AC-1", "TC-001"] {
            let mut document = six.clone();
            document["questions"][index]["traces"] = json!([name]);
            let mut source = MemoryEvidence::new();
            let key = ("SUITE-AUTHZ", STAMP);
            let outcome = record_at(&mut source, &document, TOOL, key, &obligations)
                .expect("the result is recorded");
            let bound: Vec<_> = outcome.bound.iter().map(ToString::to_string).collect();
            let expected: &[&str] = if holds { &["FR-001-AC-1"] } else { &[] };
            assert_eq!(bound, expected, "{name} on {question}");
            let stored = reopened(&source).expect("the pair agrees").expect("a pair");
            let entries = read(&document).expect("the result reads").entries;
            assert_eq!(stored.run.entries, entries);
        }
    }
    assert_eq!(left_open, 5);
}

/// Replaces the value at `pointer`; `Value::Null` for a member removes it.
fn changed(text: &str, pointer: &str, value: Value) -> Value {
    let mut document = document(text);
    let (parent, member) = pointer.rsplit_once('/').expect("a member pointer");
    let parent = document.pointer_mut(parent).expect("the parent exists");
    match parent {
        Value::Object(members) if value.is_null() => {
            members.remove(member);
        }
        Value::Object(members) => {
            members.insert(member.to_owned(), value);
        }
        other => other[member.parse::<usize>().expect("an index")] = value,
    }
    document
}

/// A document, the member to change, its new value, and the refusal expected.
type Fault = (
    &'static str,
    &'static str,
    Value,
    EvidenceErrorCode,
    Vec<&'static str>,
);

const BILLING: &str = "never-permits:ROLE-billing:view:ASSET-patient-record";

/// Each fault is refused with its place and value, and nothing is written.
fn assert_refused(faults: Vec<Fault>) {
    for (text, pointer, value, code, expected) in faults {
        let mut source = MemoryEvidence::new();
        let error = record(&mut source, &changed(text, pointer, value), TOOL)
            .expect_err("the document is refused");
        let message = error.to_string();
        assert_eq!(error.code(), code, "{pointer}: {message}");
        for part in expected {
            assert!(message.contains(part), "{pointer}: {message}");
        }
        assert!(!message.contains("principal: "), "{message}");
        for path in [RUN, COMPANION, "bindings.json"] {
            assert_eq!(stored(&source, path), None);
        }
    }
}

#[trace("FR-276-AC-4", "FR-276-AC-8", "NFR-045")]
#[test]
fn a_document_without_the_shape_is_refused_at_its_first_fault() {
    assert_refused(vec![
        (
            SIX,
            "/schema",
            Value::Null,
            EvidenceErrorCode::AdapterInput,
            vec!["/schema", "absent"],
        ),
        (
            SIX,
            "/schema",
            json!("other/v1"),
            EvidenceErrorCode::AdapterInput,
            vec!["/schema", "other/v1"],
        ),
        (
            SIX,
            "/questions",
            json!([]),
            EvidenceErrorCode::AdapterInput,
            vec!["/questions"],
        ),
        (
            SIX,
            "/analysis_feature",
            json!("symcc"),
            EvidenceErrorCode::AdapterInput,
            vec!["/analysis_feature"],
        ),
        (
            SIX,
            "/cvc5_version",
            Value::Null,
            EvidenceErrorCode::AdapterInput,
            vec!["cvc5_version"],
        ),
        (
            SIX,
            "/note",
            json!("x"),
            EvidenceErrorCode::AdapterInput,
            vec!["note"],
        ),
        (
            SIX,
            "/questions/0/kind",
            json!("other"),
            EvidenceErrorCode::AdapterInput,
            vec!["/questions/0/kind", BILLING, "other"],
        ),
        (
            SIX,
            "/questions/0/verdict",
            json!("maybe"),
            EvidenceErrorCode::AdapterInput,
            vec!["/questions/0/verdict", BILLING, "maybe"],
        ),
        (
            SIX,
            "/questions/0/traces",
            Value::Null,
            EvidenceErrorCode::AdapterInput,
            vec!["/questions/0", "traces"],
        ),
        (
            SIX,
            "/questions/0/note",
            json!("x"),
            EvidenceErrorCode::AdapterInput,
            vec!["/questions/0"],
        ),
        (
            SIX,
            "/questions/0/steps/0/id",
            Value::Null,
            EvidenceErrorCode::AdapterInput,
            vec!["/questions/0/steps/0/id"],
        ),
        (
            SIX,
            "/questions/0/steps/0/verdict",
            json!("maybe"),
            EvidenceErrorCode::AdapterInput,
            vec!["/questions/0/steps/0/verdict"],
        ),
    ]);
    for text in [&SIX[..SIX.len() / 2], "", "{\"schema\":1,\"schema\":2}"] {
        let error = parse_cedar_analysis(text).expect_err("not one document");
        assert_eq!(error.code(), EvidenceErrorCode::AdapterInput);
    }
}

/// Duplicate ids are Quoin's half of Engineering Assurance FR-115-AC-11.
#[trace(
    "FR-276-AC-4",
    "FR-276-AC-10",
    "FR-276-AC-14",
    "FR-276-AC-16",
    "NFR-045"
)]
#[test]
fn a_document_that_contradicts_itself_is_refused() {
    let other_environment = json!({
        "principal_type": "ClinicApp::User",
        "action": "ClinicApp::Action::\"view\"",
        "resource_type": "ClinicApp::Document",
        "trace_ids": ["FR-001-AC-2"]
    });
    assert_refused(vec![
        (
            SIX,
            "/questions/1/id",
            json!(BILLING),
            EvidenceErrorCode::RecordIntegrity,
            vec!["/questions/1", BILLING, "twice"],
        ),
        (
            SIX,
            "/questions/1/steps/0/id",
            json!(format!("{BILLING}:run")),
            EvidenceErrorCode::RecordIntegrity,
            vec!["/questions/1/steps/0/id", "twice"],
        ),
        (
            SIX,
            "/questions/1/verdict",
            json!("holds"),
            EvidenceErrorCode::RecordIntegrity,
            vec!["/questions/1", "contradicts"],
        ),
        (
            CHANGES,
            "/questions/1/change_impact",
            json!("narrowed"),
            EvidenceErrorCode::RecordIntegrity,
            vec!["/questions/1", "contradicts"],
        ),
        (
            CHANGES,
            "/questions/1/verdict",
            json!("holds"),
            EvidenceErrorCode::RecordIntegrity,
            vec!["/questions/1", "contradicts"],
        ),
        (
            CHANGES,
            "/questions/1/trace_binding",
            other_environment,
            EvidenceErrorCode::RecordIntegrity,
            vec!["/questions/1", "trace binding"],
        ),
        (
            CHANGES,
            "/questions/1/trace_binding/trace_ids",
            json!(["FR-001-AC-1"]),
            EvidenceErrorCode::RecordIntegrity,
            vec!["/questions/1"],
        ),
        (
            CHANGES,
            "/questions/0/traces",
            json!(["FR-001-AC-1"]),
            EvidenceErrorCode::RecordIntegrity,
            vec!["/questions/0"],
        ),
        (
            SIX,
            "/questions/0/steps/0/stdout_excerpt",
            json!(""),
            EvidenceErrorCode::RecordIntegrity,
            vec!["contradicts"],
        ),
        (
            SIX,
            "/questions/0/steps/0/exit_code",
            json!(1),
            EvidenceErrorCode::RecordIntegrity,
            vec!["contradicts"],
        ),
        (
            SIX,
            "/questions/1/steps/0/counterexample",
            json!("no witness"),
            EvidenceErrorCode::RecordIntegrity,
            vec!["contradicts"],
        ),
        (
            SIX,
            "/questions/1/steps/0/stdout_excerpt",
            json!("DOES NOT HOLD"),
            EvidenceErrorCode::RecordIntegrity,
            vec!["contradicts"],
        ),
    ]);
}

#[trace("FR-276-AC-6")]
#[test]
fn cedar_analysis_needs_both_its_name_and_the_exact_tool() {
    let check = |adapter, tool| {
        check_cedar_selection(AdapterSelection {
            adapter,
            tool: Some(tool),
        })
    };
    check(Some(CEDAR_ANALYSIS), TOOL).expect("the one accepted selection");
    for tool in [
        "cedar",
        "cedar ",
        "cedar@4.14.1",
        "cedar 4.14.1 analyze",
        "cedar  4.14.1",
        "Cedar 4.14.1",
        "cedar-analysis 4.14.1",
        "cedar-policy-cli 4.14.1",
        "engineering-assurance 0.18.0",
        "my-cedar 4.14.1",
    ] {
        check(Some(CEDAR_ANALYSIS), tool).expect_err(tool);
    }
    for adapter in [
        None,
        Some(""),
        Some("entries"),
        Some("junit"),
        Some("sarif"),
    ] {
        for tool in [TOOL, "Cedar 4.14.1", "cedar@4.14.1", "cedar"] {
            check(adapter, tool).expect_err(tool);
        }
        check(adapter, "cedar-policy-cli 4.14.1").expect("another tool");
    }
}

#[trace("FR-276-AC-6", "FR-030-AC-45")]
#[test]
fn a_release_that_the_tool_does_not_name_is_refused_before_any_write() {
    let mut source = MemoryEvidence::new();
    let error = record(&mut source, &document(SIX), "cedar 4.14.0").expect_err("another release");
    assert_eq!(error.code(), EvidenceErrorCode::RecordIntegrity);
    assert!(error.to_string().contains("4.14.1"), "{error}");
    assert_eq!(stored(&source, RUN), None);
    assert_eq!(stored(&source, COMPANION), None);
}

#[trace("FR-276-AC-15", "FR-276-AC-17", "FR-276-AC-19")]
#[test]
fn a_stored_pair_that_was_changed_is_refused_on_reopening() {
    let widened_holds = json!([]);
    for (text, path, pointer, value) in [
        (SIX, COMPANION, "/cedar_version", json!("4.14.2")),
        (
            SIX,
            COMPANION,
            "/questions/0/traces",
            json!(["FR-001-AC-9"]),
        ),
        (SIX, COMPANION, "/questions/2/verdict", json!("timed_out")),
        (SIX, COMPANION, "/questions/6", Value::Null),
        (SIX, RUN, "/tool", json!("cedar 4.14.2")),
        (SIX, RUN, "/entries/1/outcome", json!("pass")),
        (SIX, RUN, "/entries/1/traceIds", json!(["FR-001-AC-1"])),
        (SIX, RUN, "/entries/0/config", Value::Null),
        (
            CHANGES,
            COMPANION,
            "/questions/1/trace_binding/trace_ids",
            json!(["FR-001-AC-1"]),
        ),
        (
            CHANGES,
            COMPANION,
            "/questions/1/trace_binding/action",
            json!("ClinicApp::Action::\"view\""),
        ),
        (CHANGES, COMPANION, "/questions/1/traces", widened_holds),
    ] {
        let mut source = MemoryEvidence::new();
        record(&mut source, &document(text), TOOL).expect("the result is recorded");
        let before = stored(&source, path).expect("the member is stored");
        let tampered = changed(&before, pointer, value);
        source
            .write(path, tampered.to_string().as_bytes())
            .expect("the member is changed");
        let error = reopened(&source).expect_err("the pair disagrees");
        assert_eq!(
            error.code(),
            EvidenceErrorCode::RecordIntegrity,
            "{path} {pointer}: {error}"
        );
        assert!(error.to_string().contains("SUITE-AUTHZ"), "{error}");
    }
}

#[trace("FR-030-AC-45")]
#[test]
fn the_identical_request_completes_an_interrupted_pair() {
    let six = document(SIX);
    let mut whole = MemoryEvidence::new();
    record(&mut whole, &six, TOOL).expect("the result is recorded");
    let paths = [RUN, COMPANION, "bindings.json"];
    let complete = paths.map(|path| stored(&whole, path));
    assert!(complete.iter().all(Option::is_some));
    for missing in [RUN, COMPANION] {
        let mut source = MemoryEvidence::new();
        record(&mut source, &six, TOOL).expect("the result is recorded");
        source.remove(missing).expect("the interruption");
        source.remove("bindings.json").expect("the interruption");
        let kept = if missing == RUN { COMPANION } else { RUN };
        let error = reopened(&source).expect_err("half a pair");
        assert!(error.to_string().contains("missing"), "{error}");

        let mut other = six.clone();
        other["questions"][0]["traces"] = json!(["FR-001-AC-2"]);
        record(&mut source, &other, TOOL).expect_err("another request");
        assert_eq!(stored(&source, missing), None);
        assert_eq!(stored(&source, kept), stored(&whole, kept));

        for _ in 0..2 {
            record(&mut source, &six, TOOL).expect("the replay completes the pair");
            assert_eq!(paths.map(|path| stored(&source, path)), complete);
        }
    }
}

#[test]
fn a_key_that_holds_no_policy_analysis_reads_as_none() {
    let mut source = MemoryEvidence::new();
    assert_eq!(reopened(&source), Ok(None));
    source
        .write(
            COMPANION,
            b"{\"protocol\":\"quoin.analysis-report-projection/v1\"}",
        )
        .expect("another analysis");
    assert_eq!(reopened(&source), Ok(None));
}

#[trace("FR-276-AC-21")]
#[test]
fn a_listing_names_every_policy_analysis_and_each_broken_pair() {
    let (early, late) = ("2026-12-21T00:00:00Z", STAMP);
    let path = |family: &str, suite: &str, day: &str| {
        format!("{family}/{suite}/2026-12-{day}T00~3A00~3A00Z.json")
    };
    let mut source = MemoryEvidence::new();
    let six = document(SIX);
    for (suite, timestamp) in [
        ("SUITE-B", late),
        ("SUITE-B", early),
        ("SUITE-A", late),
        ("SUITE-C", late),
        ("SUITE-D", late),
        ("SUITE-E", late),
        ("SUITE-F", late),
        ("SUITE-G", late),
        ("SUITE-H", late),
    ] {
        record_at(&mut source, &six, TOOL, (suite, timestamp), &[]).expect("recorded");
    }
    let damaged = b"<<<<<<< HEAD";
    let mut damage = |family, suite| {
        source
            .write(&path(family, suite, "22"), damaged)
            .expect("a damaged member");
    };
    damage("runs", "SUITE-C");
    damage("analysis-reports", "SUITE-D");
    damage("analysis-reports", "SUITE-E");
    // Nothing that can be read says what the next two are.
    damage("runs", "SUITE-F");
    damage("runs", "SUITE-G");
    damage("analysis-reports", "SUITE-G");
    for (family, suite) in [
        ("analysis-reports", "SUITE-A"),
        ("runs", "SUITE-E"),
        ("analysis-reports", "SUITE-F"),
    ] {
        source
            .remove(&path(family, suite, "22"))
            .expect("a missing member");
    }
    let run = path("runs", "SUITE-H", "22");
    let changed = changed(
        &stored(&source, &run).expect("the run"),
        "/entries/1/outcome",
        json!("pass"),
    );
    source
        .write(&run, changed.to_string().as_bytes())
        .expect("a changed run");
    // Another analysis, whose run cannot be read.
    source
        .write(
            &path("analysis-reports", "SUITE-I", "22"),
            b"{\"protocol\":\"quoin.analysis-report-projection/v1\"}",
        )
        .expect("another analysis");
    source
        .write(&path("runs", "SUITE-I", "22"), damaged)
        .expect("a damaged run");

    let listed: Vec<_> = read_policy_analyses(&source)
        .expect("the store lists")
        .into_iter()
        .map(|entry| {
            let error = entry.record.err().map(|error| error.to_string());
            (entry.suite.to_string(), entry.timestamp, error)
        })
        .collect();
    let keys: Vec<_> = listed
        .iter()
        .map(|(suite, timestamp, error)| (suite.as_str(), timestamp.as_str(), error.is_none()))
        .collect();
    assert_eq!(
        keys,
        [
            ("SUITE-A", late, false),
            ("SUITE-B", early, true),
            ("SUITE-B", late, true),
            ("SUITE-C", late, false),
            ("SUITE-D", late, false),
            ("SUITE-E", late, false),
            ("SUITE-H", late, false),
        ]
    );
    for (index, expected) in [
        (0, "missing"),
        (3, "runs/SUITE-C"),
        (4, "analysis-reports/SUITE-D"),
        (5, "could not be determined"),
        (6, "entries[1].outcome"),
    ] {
        let error = listed[index].2.as_deref().expect("an error");
        assert!(error.contains(expected), "{error}");
    }
}

/// As text, `.5Z` sorts before `Z` and an offset hides the hour.
#[trace("FR-276-AC-21")]
#[test]
fn a_listing_is_in_the_order_of_time() {
    let mut source = MemoryEvidence::new();
    for timestamp in ["2026-12-22T00:00:00.500Z", STAMP] {
        let key = ("SUITE-A", timestamp);
        record_at(&mut source, &document(SIX), TOOL, key, &[]).expect("recorded");
    }
    let expected = [
        "2026-12-22T01:00:00+02:00",
        "2026-12-22T00:00:00Z",
        "2026-12-22T00:00:00.5Z",
        "2026-12-22T00:30:00Z",
    ];
    for timestamp in expected {
        let stem = record_stem(timestamp);
        source
            .write(
                &format!("analysis-reports/SUITE-B/{stem}.json"),
                SIX.as_bytes(),
            )
            .expect("a result without its run");
    }
    let listed = read_policy_analyses(&source).expect("the store lists");
    let times = |suite: &str| {
        listed
            .iter()
            .filter(|entry| entry.suite.as_str() == suite)
            .map(|entry| entry.timestamp.as_str())
            .collect::<Vec<_>>()
    };
    assert_eq!(times("SUITE-A"), [STAMP, "2026-12-22T00:00:00.500Z"]);
    assert_eq!(times("SUITE-B"), expected);
}
