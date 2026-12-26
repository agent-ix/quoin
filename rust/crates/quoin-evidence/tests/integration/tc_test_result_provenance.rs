// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Read execution provenance for the Test Result export (FR-185-AC-10/11/12).

#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::unwrap_used,
    reason = "the fixture is valid and assertions should identify the failed step"
)]

use base64::Engine as _;
use ix_trace_rs::trace;
use quoin_evidence::export::provenance::{
    DSSE_TYPE, PAYLOAD_TYPE, ProvenanceError, STATEMENT_TYPE, build_release_predicate,
    check_signed_subjects, read_provenance,
};
use quoin_evidence::origin::count;
use quoin_evidence::types::{Binding, Outcome, RunEntry, RunRecord, SymbolOrigin};
use quoin_evidence::{ObligationId, SuiteId, SymbolId};
use serde_json::{Value, json};

const SUITES: &[u8] = b"# suites\n";

fn envelope(payload: &Value) -> Vec<u8> {
    json!({
        "dsseEnvelope": {
            "payloadType": DSSE_TYPE,
            "payload": base64::engine::general_purpose::STANDARD.encode(json!({
                "_type": STATEMENT_TYPE,
                "subject": [{"name":"artifact","digest":{"sha256":"a".repeat(64)}}],
                "predicateType": PAYLOAD_TYPE,
                "predicate": payload,
            }).to_string()),
            "signatures": [{ "sig": "AAAA" }]
        },
        "verificationMaterial": {}
    })
    .to_string()
    .into_bytes()
}

fn payload() -> Value {
    json!({
        "version": 2,
        "sourceRevision": "0123456789abcdef0123456789abcdef01234567",
        "suiteDeclarationsSha256": quoin_store::attachment::sha256_hex(SUITES),
        "testMatrix": [
            { "id": "FR-1", "criteria": [
                { "id": "FR-1-AC-1", "static_status": "tagged", "method": "Test" },
                { "id": "FR-1-AC-2", "static_status": "untagged", "method": "Test" },
                { "id": "FR-1-AC-3", "static_status": "untagged", "method": "Inspection" },
                { "id": "FR-1-AC-4", "static_status": "retired", "method": "Test" }
            ] }
        ],
        "runs": [
            { "suite": "SUITE-001", "recordPath": "runs/SUITE-001/a.json", "sha256": "a".repeat(64) },
            { "suite": "SUITE-002", "recordPath": "runs/SUITE-002/a.json", "sha256": null }
        ]
    })
}

#[trace("FR-185-AC-10", "FR-185-AC-12", "FR-186-AC-6")]
#[test]
fn tc_1792_010_valid_provenance_yields_population_and_runs() {
    let provenance = read_provenance(&envelope(&payload()), SUITES).expect("valid");
    assert_eq!(
        provenance
            .required
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        ["FR-1-AC-1", "FR-1-AC-2"]
    );
    assert!(
        !provenance.required.contains("FR-1-AC-3"),
        "an active Inspection criterion remains outside the Test Result population"
    );
    assert_eq!(provenance.runs.len(), 2);
    assert!(provenance.runs[1].sha256.is_none());
    check_signed_subjects(
        &json!([{"name":"artifact","digest":{"sha256":"a".repeat(64)}}]),
        &provenance,
    )
    .expect("caller subject is bound by the signed bundle");
}

#[trace("FR-185-AC-10", "FR-185-AC-11", "FR-185-AC-12", "FR-186-AC-6")]
#[test]
fn tc_1792_011_each_defect_refuses() {
    let mutate = |edit: &dyn Fn(&mut Value)| {
        let mut changed = payload();
        edit(&mut changed);
        read_provenance(&envelope(&changed), SUITES)
    };
    assert!(matches!(
        read_provenance(&envelope(&payload()), b"changed"),
        Err(ProvenanceError::SuiteDeclarationsMismatch)
    ));
    assert!(matches!(
        mutate(&|p| p["testMatrix"] = json!([])),
        Err(ProvenanceError::EmptyMatrix)
    ));
    assert!(mutate(&|p| p["version"] = json!(1)).is_err());
    assert!(mutate(&|p| p["extra"] = json!(1)).is_err());
    assert!(mutate(&|p| p["testMatrix"] = json!([{ "id": "x" }])).is_err());
    assert!(mutate(&|p| p["testMatrix"] = json!([{ "criteria": [{ "id": "x" }] }])).is_err());
    assert!(matches!(
        mutate(
            &|p| p["testMatrix"] = json!([{ "criteria": [{ "id": "x", "static_status": "retired", "method": "Test" }] }])
        ),
        Err(ProvenanceError::EmptyMatrix)
    ));
    assert!(matches!(
        mutate(
            &|p| p["testMatrix"] = json!([{ "criteria": [{ "id": "x", "static_status": "tagged", "method": "Inspection" }] }])
        ),
        Err(ProvenanceError::EmptyMatrix)
    ));
    assert!(
        mutate(&|p| {
            p["testMatrix"][0]["criteria"][0]
                .as_object_mut()
                .unwrap()
                .remove("method");
        })
        .is_err()
    );
    assert!(mutate(&|p| p["sourceRevision"] = json!("main")).is_err());
    assert!(
        mutate(&|p| p["sourceRevision"] = json!("0123456789ABCDEF0123456789ABCDEF01234567"))
            .is_err()
    );
    assert!(mutate(&|p| p["runs"][0]["recordPath"] = json!("../escape.json")).is_err());
    assert!(mutate(&|p| p["runs"][0]["recordPath"] = json!("/abs.json")).is_err());
    assert!(mutate(&|p| p["runs"][0]["sha256"] = json!("ABC")).is_err());
    assert!(mutate(&|p| p["runs"][1]["suite"] = json!("SUITE-001")).is_err());

    assert!(read_provenance(b"not json", SUITES).is_err());
    // Each envelope defect alone, over an otherwise valid payload.
    let valid: Value = serde_json::from_slice(&envelope(&payload())).unwrap();
    let mut wrong_type = valid.clone();
    wrong_type["dsseEnvelope"]["payloadType"] = json!("application/json");
    assert!(read_provenance(wrong_type.to_string().as_bytes(), SUITES).is_err());
    let mut not_base64 = valid.clone();
    not_base64["dsseEnvelope"]["payload"] = json!("%%%");
    assert!(read_provenance(not_base64.to_string().as_bytes(), SUITES).is_err());
    let mut no_signatures = valid;
    no_signatures["dsseEnvelope"]
        .as_object_mut()
        .unwrap()
        .remove("signatures");
    assert!(read_provenance(no_signatures.to_string().as_bytes(), SUITES).is_err());
}

fn matrix_output(method: &str) -> Value {
    json!({ "requirements": [{ "id": "FR-1", "criteria": [
        { "id": "FR-1-AC-1", "static_status": "tagged", "method": method }
    ] }] })
}

#[trace("FR-186-AC-7", "FR-186-AC-8")]
#[test]
fn a_release_predicate_states_a_present_record_by_digest_and_an_absent_one_as_null() {
    let revision = "0123456789abcdef0123456789abcdef01234567";
    let matrix = matrix_output("Test");
    let present = build_release_predicate(
        &matrix,
        SUITES,
        revision,
        Some(("runs/SUITE-001/a.json", b"record")),
    )
    .expect("predicate");
    let read = read_provenance(&envelope(&present), SUITES).expect("readable by the export");
    assert_eq!(present["testMatrix"], matrix["requirements"]);
    assert_eq!(read.source_revision, revision);
    assert_eq!(
        read.runs[0].sha256.as_deref(),
        Some(quoin_store::attachment::sha256_hex(b"record").as_str())
    );

    let absent = build_release_predicate(&matrix, SUITES, revision, None).expect("predicate");
    assert_eq!(
        absent["runs"],
        json!([{ "suite": "SUITE-001", "recordPath": "runs/SUITE-001/absent.json", "sha256": null }])
    );

    assert_eq!(
        build_release_predicate(&matrix_output("Inspection"), SUITES, revision, None),
        Err(ProvenanceError::EmptyMatrix)
    );
    assert!(build_release_predicate(&json!([]), SUITES, revision, None).is_err());
    assert!(build_release_predicate(&matrix, SUITES, "main", None).is_err());
    assert!(build_release_predicate(&matrix, SUITES, revision, Some(("../a.json", b"r"))).is_err());
}

#[trace("FR-185-AC-11", "FR-186-AC-7")]
#[test]
fn tc_1792_012_signed_subject_mismatch_is_refused() {
    let provenance = read_provenance(&envelope(&payload()), SUITES).expect("valid");
    assert_eq!(
        check_signed_subjects(
            &json!([{"name":"artifact","digest":{"sha256":"b".repeat(64)}}]),
            &provenance,
        ),
        Err(ProvenanceError::SubjectMismatch)
    );
}

/// The export judges by the signed Test Matrix, so its mark decides, not the one in
/// the working tree.
#[trace("FR-030-AC-71")]
#[test]
fn a_test_that_the_signed_matrix_marks_as_skipped_counts_only_with_a_stored_mark() {
    let works = SymbolId::new("works");
    let run = RunRecord {
        schema_version: 1,
        suite: SuiteId::new("SUITE-001"),
        tool: "t 1.0.0".to_owned(),
        evidence_kind: None,
        timestamp: "2026-01-01T00:00:00Z".to_owned(),
        entries: vec![RunEntry::new("works", Outcome::Pass)],
        source: None,
        measured_suite: None,
    };
    for (signed_mark, stored_mark, counts) in [
        (true, false, false),
        (true, true, true),
        (false, false, true),
    ] {
        let mut payload = payload();
        payload["testMatrix"][0]["criteria"][0]["binders"] = json!([{
            "path": "tests/a.rs", "line": 1, "column": 1, "qualified_name": "works",
            "kind": "test_function", "ignored": signed_mark
        }]);
        payload["testMatrix"][0]["criteria"][0]["test_case_binders"] = json!([]);
        let source = read_provenance(&envelope(&payload), SUITES)
            .expect("valid")
            .source;
        let binding = Binding {
            obligation: ObligationId::new("FR-1-AC-1"),
            suite: SuiteId::new("SUITE-001"),
            symbols: vec![works.clone()],
            origins: [(works.clone(), SymbolOrigin::Tagged)].into(),
            files: std::collections::BTreeMap::new(),
            skip_marked: stored_mark.then(|| works.clone()).into_iter().collect(),
            lineage: None,
        };
        let counted = count(vec![binding], std::slice::from_ref(&run), &source);
        let label = format!("signed {signed_mark}, stored {stored_mark}");
        assert_eq!(counted.unbacked.is_empty(), counts, "{label}");
    }
}
