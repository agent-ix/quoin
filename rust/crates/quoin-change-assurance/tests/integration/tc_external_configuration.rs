// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! External baseline, sealed delta and selected proof scenarios.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "the test inputs are owned fixtures and a panic identifies a failed premise"
)]

use crate::common;

use std::path::Path;

use ix_trace_rs::trace;
use quoin_change_assurance::external::BaselineManifest;
use quoin_change_assurance::records::record_bytes;
use quoin_change_assurance::schemas::{CHANGE_ASSURANCE_RECORD_V2, VERIFICATION_RECEIPT_V2};
use quoin_change_assurance::{
    Outcome, ProofId, Reason, RetainedChangeRecord, Subject, VerificationInput,
    VerificationReceipt, external_authorization_subject_bytes,
    external_authorization_subject_digest, prepare_change_record, read_change_record_json,
    record_digest, verify_change_assurance, verify_receipt,
};
use quoin_jsonschema::SchemaValidator;
use quoin_store::{JsonValue, canonical_bytes, parse_strict_json};
use serde_json::{Value, json};

pub(crate) fn native(value: &Value) -> JsonValue {
    parse_strict_json(&serde_json::to_vec(value).unwrap()).unwrap()
}

pub(crate) fn wire(value: &JsonValue) -> Value {
    serde_json::from_slice(&canonical_bytes(value).unwrap()).unwrap()
}

fn item(id: &str, kind: &str, bytes: &[u8]) -> Value {
    json!({"item_id": id, "kind": kind, "digest": record_digest(bytes)})
}

pub(crate) fn manifest(revision: u64, scope: &str, items: &[Value]) -> Value {
    json!({"schema_version": 1, "baseline_id": "operator:inventory",
        "revision": revision, "coverage_scope_id": scope, "items": items})
}

fn manifest_bytes(revision: u64, scope: &str, items: &[Value]) -> Vec<u8> {
    BaselineManifest::from_json(&native(&manifest(revision, scope, items)))
        .unwrap()
        .canonical_bytes()
        .unwrap()
}

pub(crate) fn reference(revision: u64, bytes: &[u8]) -> Value {
    json!({"baseline_id": "operator:inventory", "revision": revision, "digest": record_digest(bytes)})
}

pub(crate) fn check(input: &VerificationInput) -> VerificationReceipt {
    verify_change_assurance(input, None).unwrap()
}

fn validate_asset(asset: &str, instance: &Value) {
    assert!(asset_is_valid(asset, instance), "{instance}");
}

pub(crate) fn asset_is_valid(asset: &str, instance: &Value) -> bool {
    let schema = serde_json::from_str(asset).unwrap();
    let validator =
        SchemaValidator::compile_vendored(Path::new("external.json"), &schema, &[]).unwrap();
    validator.is_valid(instance)
}

const SCOPE: &str = "operator:equipment-a";
const DEVICE: &str = "operator:device-a";
const OTHER: &str = "operator:device-b";

#[trace("FR-273-AC-1")]
#[test]
fn canonical_baseline_preserves_kinds_and_distinct_ids_with_identical_bytes() {
    let mut parts = vec![
        item("operator:patch", "patch", b"same"),
        item("operator:firmware", "firmware", b"same"),
        item(DEVICE, "device_configuration", b"original"),
    ];
    let first = manifest_bytes(1, SCOPE, &parts);
    parts.reverse();
    assert_eq!(manifest_bytes(1, SCOPE, &parts), first);
    let prepared = BaselineManifest::from_bytes(&first).unwrap();
    let entries: Vec<_> = prepared
        .items()
        .iter()
        .map(|item| (item.id(), item.kind().as_str(), item.digest().to_owned()))
        .collect();
    assert_eq!(
        entries,
        vec![
            (DEVICE, "device_configuration", record_digest(b"original")),
            ("operator:firmware", "firmware", record_digest(b"same")),
            ("operator:patch", "patch", record_digest(b"same")),
        ]
    );
    assert_eq!(
        prepared.reference().unwrap().digest(),
        record_digest(&first)
    );

    let mut duplicate = parts.clone();
    duplicate.push(duplicate[0].clone());
    assert!(BaselineManifest::from_json(&native(&manifest(1, SCOPE, &duplicate))).is_err());
    for (key, value) in [
        ("item_id", json!("unqualified")),
        ("digest", json!("sha256:123")),
        ("locator", json!("file.example.invalid")),
    ] {
        let mut altered = parts.clone();
        altered[0][key] = value;
        assert!(
            BaselineManifest::from_json(&native(&manifest(1, SCOPE, &altered))).is_err(),
            "{key}"
        );
    }
}

pub(crate) fn change(
    id: &str,
    kind: &str,
    before: Option<&[u8]>,
    after: Option<&[u8]>,
    proof: &str,
) -> Value {
    json!({"item_id": id, "kind": kind, "before_digest": before.map(record_digest),
        "after_digest": after.map(record_digest), "proof_id": proof})
}

pub(crate) fn set_record(input: &mut VerificationInput, record: &Value) {
    let prepared = prepare_change_record(&native(record)).unwrap();
    let bytes = record_bytes(&prepared).unwrap();
    input.record = RetainedChangeRecord::from_bytes(&bytes).unwrap();
}

pub(crate) fn set_observation(input: &mut VerificationInput, observation: &Value) {
    let bytes = serde_json::to_vec(observation).unwrap();
    let mut attestation = wire(&input.attestations[0].attestation);
    attestation["retained_output"]["size_bytes"] = json!(bytes.len());
    input.attestations[0].attestation = common::sealed(&native(&attestation), &bytes);
    input.attestations[0].output = Some(bytes);
}

pub(crate) fn approve(input: &mut VerificationInput, digest: &str) {
    let mut history = wire(input.decision_history.as_ref().unwrap());
    history["events"][0]["payload"]["verified_approval"] = json!({
        "protocol": "engineering-assurance.approval-verify-result/v1",
        "status": "approved",
        "tag": "approval/change-1/1",
        "record_id": "change-1",
        "record_digest": digest,
        "trust": {"allowed_signers": "fictional-signers"},
        "approver": "reviewer@example.invalid",
        "meaning": ["reviewed the external change"],
        "signature_kind": "ssh",
        "signed_at": "2026-08-31T10:20:30Z",
        "signed_at_source": "tagger_date",
    });
    input.decision_history = Some(native(&history));
}

pub(crate) fn with_item(removal: bool) -> (VerificationInput, Value) {
    with_item_from(removal, None)
}

/// [`with_item`] with a prior manifest that states the given source.
pub(crate) fn with_item_from(removal: bool, source: Option<Value>) -> (VerificationInput, Value) {
    let mut input = common::base_input();
    let retained = item(OTHER, "device_configuration", b"fixed");
    let mut prior = manifest(
        1,
        SCOPE,
        &[
            item(DEVICE, "device_configuration", b"before"),
            retained.clone(),
        ],
    );
    if let Some(source) = source {
        prior["source"] = source;
    }
    let before = BaselineManifest::from_json(&native(&prior))
        .unwrap()
        .canonical_bytes()
        .unwrap();
    let mut after_rows = vec![retained];
    if !removal {
        after_rows.push(item(DEVICE, "device_configuration", b"after"));
    }
    let after = manifest_bytes(2, SCOPE, &after_rows);
    let candidate = reference(2, &after);
    let mut record = wire(input.record.document());
    record["review_workflow"]["signed_approval"] = json!({
        "required": true, "signature_kinds": ["ssh"], "approvers": [],
    });
    record["external_configuration"] = json!({
        "prior": reference(1, &before), "candidate": candidate,
        "changes": [change(DEVICE, "device_configuration", Some(b"before"),
            (!removal).then_some(b"after".as_slice()), "proof-1")],
    });
    set_record(&mut input, &record);
    input.external_baselines.prior = Some(before);
    input.external_baselines.candidate = Some(after);
    let mut observation = json!({
        "schema_version": 1, "candidate": candidate, "record_digest": input.record.digest(),
        "coverage_scope_id": SCOPE, "item_id": DEVICE,
    });
    if removal {
        observation["presence"] = json!("absent");
        observation["coverage"] = json!("complete");
        observation["observed_item_ids"] = json!([OTHER]);
    } else {
        observation["presence"] = json!("present");
        observation["observed_digest"] = json!(record_digest(b"after"));
    }
    set_observation(&mut input, &observation);
    let digest = input.record.digest().to_owned();
    approve(&mut input, &digest);
    (input, observation)
}

/// A selection whose record adds, changes and removes one item each, with
/// proof evidence for every row, and the record body it was built from.
fn with_three_changes() -> (VerificationInput, Value) {
    let (mut input, _) = with_item(false);
    let before = manifest_bytes(
        1,
        SCOPE,
        &[
            item(DEVICE, "device_configuration", b"before"),
            item("operator:patch", "patch", b"remove"),
        ],
    );
    let after = manifest_bytes(
        2,
        SCOPE,
        &[
            item(DEVICE, "device_configuration", b"after"),
            item("operator:firmware", "firmware", b"add"),
        ],
    );
    let mut record = wire(input.record.document());
    let mut proof = record["definition"]["proof_obligations"][0].clone();
    for proof_id in ["proof-2", "proof-3"] {
        proof["proof_id"] = json!(proof_id);
        record["definition"]["proof_obligations"]
            .as_array_mut()
            .unwrap()
            .push(proof.clone());
    }
    record["external_configuration"] = json!({
        "prior": reference(1, &before), "candidate": reference(2, &after),
        "changes": [
            change("operator:patch", "patch", Some(b"remove"), None, "proof-3"),
            change(DEVICE, "device_configuration", Some(b"before"), Some(b"after"), "proof-1"),
            change("operator:firmware", "firmware", None, Some(b"add"), "proof-2"),
        ],
    });
    set_record(&mut input, &record);
    let mut observation = json!({
        "schema_version": 1, "candidate": reference(2, &after), "record_digest": input.record.digest(),
        "coverage_scope_id": SCOPE, "item_id": DEVICE, "presence": "present", "observed_digest": record_digest(b"after"),
    });
    set_observation(&mut input, &observation);
    for (proof, name, after) in [
        ("proof-2", "operator:firmware", Some(b"add".as_slice())),
        ("proof-3", "operator:patch", None),
    ] {
        observation["item_id"] = json!(name);
        if let Some(after) = after {
            observation["observed_digest"] = json!(record_digest(after));
        } else {
            observation
                .as_object_mut()
                .unwrap()
                .remove("observed_digest");
            observation["presence"] = json!("absent");
            observation["coverage"] = json!("complete");
            observation["observed_item_ids"] = json!([DEVICE, "operator:firmware"]);
        }
        add_proof_evidence(&mut input, proof, &observation);
    }
    input.external_baselines.prior = Some(before);
    input.external_baselines.candidate = Some(after);
    let digest = input.record.digest().to_owned();
    approve(&mut input, &digest);
    (input, record)
}

#[trace("FR-273-AC-2")]
#[test]
fn delta_lists_every_net_change_and_preserves_ordinary_records() {
    let plain = common::base_input().record;
    let plain_record = prepare_change_record(plain.document()).unwrap();
    assert_eq!(
        record_bytes(&plain_record).unwrap(),
        canonical_bytes(plain.document()).unwrap()
    );
    let (mut input, mut record) = with_three_changes();
    assert_eq!(check(&input).outcome, Outcome::Valid);
    validate_asset(CHANGE_ASSURANCE_RECORD_V2, &wire(input.record.document()));
    let mut unsigned = wire(input.record.document());
    unsigned["review_workflow"]["signed_approval"] =
        json!({"required": false, "signature_kinds": [], "approvers": []});
    let schema = serde_json::from_str(CHANGE_ASSURANCE_RECORD_V2).unwrap();
    let validator =
        SchemaValidator::compile_vendored(Path::new("record-v2.json"), &schema, &[]).unwrap();
    assert!(!validator.is_valid(&unsigned));
    assert!(prepare_change_record(&native(&unsigned)).is_err());

    let mut omitted = record.clone();
    omitted["external_configuration"]["changes"]
        .as_array_mut()
        .unwrap()
        .remove(0);
    set_record(&mut input, &omitted);
    assert!(
        check(&input)
            .reasons
            .contains(&Reason::ExternalDeltaMismatch)
    );

    set_record(&mut input, &record);
    let different = manifest_bytes(
        2,
        SCOPE,
        &[
            item(DEVICE, "firmware", b"after"),
            item("operator:firmware", "firmware", b"add"),
        ],
    );
    input.external_baselines.candidate = Some(different.clone());
    assert!(
        check(&input)
            .reasons
            .contains(&Reason::ExternalBaselineMismatch)
    );
    record["external_configuration"]["candidate"] = reference(2, &different);
    let device = record["external_configuration"]["changes"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|row| row["item_id"] == DEVICE)
        .unwrap();
    device["kind"] = json!("firmware");
    set_record(&mut input, &record);
    assert!(
        check(&input)
            .reasons
            .contains(&Reason::ExternalDeltaMismatch)
    );
    assert!(
        !check(&input)
            .reasons
            .contains(&Reason::ExternalBaselineMismatch)
    );
    let wrong_scope = manifest_bytes(
        2,
        "operator:elsewhere",
        &[item(DEVICE, "device_configuration", b"after")],
    );
    record["external_configuration"]["candidate"] = reference(2, &wrong_scope);
    set_record(&mut input, &record);
    input.external_baselines.candidate = Some(wrong_scope);
    assert!(
        check(&input)
            .reasons
            .contains(&Reason::ExternalScopeMismatch)
    );
    for key in ["item_id", "proof_id"] {
        let mut duplicate = record.clone();
        duplicate["external_configuration"]["changes"][1][key] =
            duplicate["external_configuration"]["changes"][0][key].clone();
        assert!(prepare_change_record(&native(&duplicate)).is_err(), "{key}");
    }
}

#[trace("FR-273-AC-7", "FR-273-AC-8")]
#[test]
fn authorization_reference_is_retained_and_subject_binds_record_item_and_proof() {
    let (mut input, mut observation) = with_item(false);
    let mut body = wire(input.record.document());
    let unreferenced_record = prepare_change_record(&native(&body)).unwrap();
    let proof_id = ProofId::parse("proof-1", Subject::Record, "proof_id").unwrap();
    let subject_before_reference =
        external_authorization_subject_bytes(&unreferenced_record, DEVICE, &proof_id)
            .unwrap()
            .unwrap();
    body["external_configuration"]["changes"][0]["authorization_id"] = json!("request-ot-42");
    let record = prepare_change_record(&native(&body)).unwrap();
    let bytes = record_bytes(&record).unwrap();
    let round_trip = read_change_record_json(&parse_strict_json(&bytes).unwrap()).unwrap();
    let retained_authorization = round_trip
        .external_configuration
        .as_ref()
        .and_then(|configuration| configuration.changes().first())
        .and_then(|change| change.authorization_id());
    assert_eq!(retained_authorization, Some("request-ot-42"));
    assert_eq!(record_bytes(&round_trip).unwrap(), bytes);
    assert_eq!(
        external_authorization_subject_bytes(&record, DEVICE, &proof_id)
            .unwrap()
            .as_deref(),
        Some(subject_before_reference.as_slice())
    );
    assert!(asset_is_valid(CHANGE_ASSURANCE_RECORD_V2, &body));
    input.record = RetainedChangeRecord::from_bytes(&bytes).unwrap();
    observation["record_digest"] = json!(input.record.digest());
    set_observation(&mut input, &observation);
    let current_digest = input.record.digest().to_owned();
    approve(&mut input, &current_digest);
    assert_eq!(
        check(&input).external_configuration.unwrap().check.outcome,
        Outcome::Valid
    );
    let too_long = "r".repeat(257);
    for invalid_id in ["", "request with spaces", too_long.as_str()] {
        let mut invalid = body.clone();
        invalid["external_configuration"]["changes"][0]["authorization_id"] = json!(invalid_id);
        assert!(
            prepare_change_record(&native(&invalid)).is_err(),
            "{invalid_id:?}"
        );
        assert!(
            !asset_is_valid(CHANGE_ASSURANCE_RECORD_V2, &invalid),
            "{invalid_id:?}"
        );
    }

    let subject = external_authorization_subject_digest(&record, DEVICE, &proof_id)
        .unwrap()
        .unwrap();
    let mut changed_authorization = wire(&record.to_json().unwrap());
    changed_authorization["external_configuration"]["changes"][0]["authorization_id"] =
        json!("request-ot-43");
    let changed_authorization = prepare_change_record(&native(&changed_authorization)).unwrap();
    assert_eq!(
        Some(subject.as_str()),
        external_authorization_subject_digest(&changed_authorization, DEVICE, &proof_id)
            .unwrap()
            .as_deref()
    );

    let mut changed_reference = wire(&record.to_json().unwrap());
    changed_reference["external_configuration"]["candidate"]["revision"] = json!(3);
    let changed = prepare_change_record(&native(&changed_reference)).unwrap();
    let changed_subject = external_authorization_subject_digest(&changed, DEVICE, &proof_id)
        .unwrap()
        .unwrap();
    assert_ne!(subject, changed_subject);

    assert!(
        external_authorization_subject_digest(&record, OTHER, &proof_id)
            .unwrap()
            .is_none()
    );
    let other_proof = ProofId::parse("proof-other", Subject::Record, "proof_id").unwrap();
    assert!(
        external_authorization_subject_digest(&record, DEVICE, &other_proof)
            .unwrap()
            .is_none()
    );
}

#[trace("FR-273-AC-8")]
#[test]
fn authorization_subject_canonical_bytes_match_the_versioned_envelope() {
    const EXPECTED: &str = r#"{"item_id":"operator:device-a","proof_id":"proof-1","protocol":"quoin.external-authorization-subject/v1","record":{"definition":{"preservation_constraints":[],"proof_obligations":[{"command":{"argv":["cargo","test"],"working_directory":"."},"configuration_ref":"config/test.toml","evidence_kind":"Unit","obligation_ids":["FR-063-AC-1"],"proof_id":"proof-1","statement":"tests pass","tool_identity":"cargo"}],"requirements":[{"id":"FR-063","source_ids":["FR-063"],"statement":"record it"}],"unknowns":[]},"external_configuration":{"candidate":{"baseline_id":"operator:inventory","digest":"sha256:1111111111111111111111111111111111111111111111111111111111111111","revision":2},"changes":[{"after_digest":"sha256:3333333333333333333333333333333333333333333333333333333333333333","before_digest":"sha256:2222222222222222222222222222222222222222222222222222222222222222","item_id":"operator:device-a","kind":"device_configuration","proof_id":"proof-1"}],"prior":{"baseline_id":"operator:inventory","digest":"sha256:0000000000000000000000000000000000000000000000000000000000000000","revision":1}},"impact_snapshot":{"completeness":"complete","gaps":[],"identity":"impact-1","revision":"1","truncated":false},"record_id":"change-1","record_type":"change_assurance","review_workflow":{"decision_event_kind":"change_assurance.review_decided","run_id":"run-1","signed_approval":{"approvers":[],"required":true,"signature_kinds":["ssh"]}},"revision":1,"schema_version":2,"source_connections":[{"kind":"requirement","path":"spec/functional/FR-063-change-assurance-record-integrity.md","revision":"1","source_id":"FR-063"}],"subject":{"base_revision":"abc123","repository":"agent-ix/quoin","scope":["src/evidence"]}}}"#;
    let mut body = wire(common::base_input().record.document());
    body["review_workflow"]["signed_approval"] = json!({
        "required": true,
        "signature_kinds": ["ssh"],
        "approvers": [],
    });
    body["external_configuration"] = json!({
        "prior": {
            "baseline_id": "operator:inventory",
            "revision": 1,
            "digest": format!("sha256:{}", "0".repeat(64)),
        },
        "candidate": {
            "baseline_id": "operator:inventory",
            "revision": 2,
            "digest": format!("sha256:{}", "1".repeat(64)),
        },
        "changes": [{
            "item_id": DEVICE,
            "kind": "device_configuration",
            "before_digest": format!("sha256:{}", "2".repeat(64)),
            "after_digest": format!("sha256:{}", "3".repeat(64)),
            "proof_id": "proof-1",
        }],
    });
    let record = prepare_change_record(&native(&body)).unwrap();
    let proof_id = ProofId::parse("proof-1", Subject::Record, "proof_id").unwrap();
    let actual = external_authorization_subject_bytes(&record, DEVICE, &proof_id)
        .unwrap()
        .unwrap();
    assert_eq!(actual, EXPECTED.as_bytes());
}

#[trace("FR-273-AC-8")]
#[test]
fn two_authorization_selections_in_one_record_have_distinct_subjects() {
    let mut body = wire(common::base_input().record.document());
    body["review_workflow"]["signed_approval"] = json!({
        "required": true,
        "signature_kinds": ["ssh"],
        "approvers": [],
    });
    let mut second_proof = body["definition"]["proof_obligations"][0].clone();
    second_proof["proof_id"] = json!("proof-2");
    second_proof["statement"] = json!("verify a second item");
    body["definition"]["proof_obligations"]
        .as_array_mut()
        .unwrap()
        .push(second_proof);
    body["external_configuration"] = json!({
        "prior": {
            "baseline_id": "operator:inventory",
            "revision": 1,
            "digest": format!("sha256:{}", "0".repeat(64)),
        },
        "candidate": {
            "baseline_id": "operator:inventory",
            "revision": 2,
            "digest": format!("sha256:{}", "1".repeat(64)),
        },
        "changes": [
            {
                "item_id": DEVICE,
                "kind": "device_configuration",
                "before_digest": format!("sha256:{}", "2".repeat(64)),
                "after_digest": format!("sha256:{}", "3".repeat(64)),
                "proof_id": "proof-1",
                "authorization_id": "request-1",
            },
            {
                "item_id": OTHER,
                "kind": "device_configuration",
                "before_digest": format!("sha256:{}", "4".repeat(64)),
                "after_digest": format!("sha256:{}", "5".repeat(64)),
                "proof_id": "proof-2",
                "authorization_id": "request-2",
            },
        ],
    });
    let record = prepare_change_record(&native(&body)).unwrap();
    let first_proof = ProofId::parse("proof-1", Subject::Record, "proof_id").unwrap();
    let second_proof = ProofId::parse("proof-2", Subject::Record, "proof_id").unwrap();
    let first = external_authorization_subject_digest(&record, DEVICE, &first_proof)
        .unwrap()
        .unwrap();
    let second = external_authorization_subject_digest(&record, OTHER, &second_proof)
        .unwrap()
        .unwrap();
    assert_ne!(first, second);
}

fn add_proof_evidence(input: &mut VerificationInput, proof: &str, observation: &Value) {
    let mut pair = input.attestations[0].clone();
    let mut attestation = wire(&pair.attestation);
    let body = serde_json::to_vec(observation).unwrap();
    pair.filed_as = format!("att-{proof}");
    attestation["proof_id"] = json!(proof);
    attestation["attestation_id"] = json!(pair.filed_as);
    attestation["retained_output"]["size_bytes"] = json!(body.len());
    pair.attestation = common::sealed(&native(&attestation), &body);
    pair.output = Some(body);
    input
        .selections
        .push(quoin_change_assurance::verify::Selection {
            proof_id: proof.to_owned(),
            attestation_id: pair.filed_as.clone(),
        });
    input.attestations.push(pair);
    let mut audit = input.audits[0].clone();
    proof.clone_into(&mut audit.proof_id);
    input.audits.push(audit);
}

#[trace("FR-273-AC-3", "FR-273-AC-6")]
#[test]
fn selected_observation_is_bound_to_item_manifest_and_record_bytes() {
    let (input, observation) = with_item(false);
    let valid = check(&input);
    assert_eq!(valid.outcome, Outcome::Valid);
    let stored = valid.to_json().unwrap();
    let typed = valid.external_configuration.unwrap();
    assert_eq!(typed.record_digest, input.record.digest());
    assert_eq!(
        typed.candidate.digest(),
        record_digest(input.external_baselines.candidate.as_ref().unwrap())
    );
    assert_eq!(
        typed.prior.digest(),
        record_digest(input.external_baselines.prior.as_ref().unwrap())
    );
    validate_asset(VERIFICATION_RECEIPT_V2, &wire(&stored));
    assert!(verify_receipt(&stored, &input, None).is_ok());
    for (field, bad) in [
        ("item_id", json!(OTHER)),
        ("observed_digest", json!(record_digest(b"other bytes"))),
        ("candidate", reference(2, b"another baseline")),
        ("record_digest", json!(record_digest(b"another record"))),
    ] {
        let mut input = input.clone();
        let mut altered = observation.clone();
        altered[field] = bad;
        set_observation(&mut input, &altered);
        let receipt = check(&input);
        assert_eq!(
            receipt.reasons,
            vec![Reason::ExternalObservationMismatch],
            "{field}"
        );
        assert_eq!(receipt.outcome, Outcome::Invalid);
        assert!(verify_receipt(&stored, &input, None).is_err(), "{field}");
    }

    let mut unbound = input.clone();
    let mut raw = observation.clone();
    raw["item_id"] = json!(OTHER);
    assert_eq!(
        serde_json::to_vec(&raw).unwrap().len(),
        unbound.attestations[0].output.as_ref().unwrap().len()
    );
    unbound.attestations[0].output = Some(serde_json::to_vec(&raw).unwrap());
    let verdict = check(&unbound);
    assert_eq!(verdict.reasons, vec![Reason::OutputIntegrityMismatch]);

    let mut absent_manifest = input.clone();
    absent_manifest.external_baselines.prior = None;
    assert_eq!(
        check(&absent_manifest).reasons,
        vec![Reason::ExternalBaselineMissing]
    );
    assert_eq!(check(&absent_manifest).outcome, Outcome::Incomplete);
    assert!(verify_receipt(&stored, &absent_manifest, None).is_err());
    let mut absent_observation = input;
    absent_observation.attestations[0].output = None;
    assert_eq!(
        check(&absent_observation).reasons,
        vec![Reason::OutputMissing]
    );
    assert_eq!(check(&absent_observation).outcome, Outcome::Incomplete);
}

#[trace("FR-273-AC-3")]
#[test]
fn committed_observation_conflicts_are_invalid_with_incomplete_inputs() {
    let (input, mut observation) = with_item(false);
    observation["record_digest"] = json!(record_digest(b"a different record"));
    for (missing_manifests, missing_audit) in [(true, false), (false, true), (true, true)] {
        let mut input = input.clone();
        let mut incomplete = Vec::new();
        if missing_manifests {
            input.external_baselines.prior = None;
            input.external_baselines.candidate = None;
            incomplete.push(Reason::ExternalBaselineMissing);
        }
        if missing_audit {
            input.audits.clear();
            incomplete.push(Reason::AuditNotEvaluated);
        }
        let receipt = check(&input);
        assert_eq!(receipt.outcome, Outcome::Incomplete);
        assert!(
            incomplete
                .iter()
                .all(|reason| receipt.reasons.contains(reason))
        );

        set_observation(&mut input, &observation);
        let receipt = check(&input);
        assert_eq!(receipt.outcome, Outcome::Invalid);
        assert!(
            incomplete
                .iter()
                .all(|reason| receipt.reasons.contains(reason))
        );
        assert!(
            receipt
                .reasons
                .contains(&Reason::ExternalObservationMismatch)
        );
        assert_eq!(receipt.proofs[0].outcome, Outcome::Invalid);
        assert_eq!(
            receipt.external_configuration.unwrap().check.outcome,
            Outcome::Invalid
        );
    }
}

#[trace("FR-273-AC-4")]
#[test]
fn removal_needs_explicit_absence_from_complete_matching_coverage() {
    let (input, observation) = with_item(true);
    assert_eq!(check(&input).outcome, Outcome::Valid);
    for (field, value, reason, outcome) in [
        (
            "coverage",
            json!("partial"),
            Reason::ExternalCoverageIncomplete,
            Outcome::Incomplete,
        ),
        (
            "coverage_scope_id",
            json!("operator:equipment-z"),
            Reason::ExternalScopeMismatch,
            Outcome::Invalid,
        ),
        (
            "observed_item_ids",
            json!([OTHER, DEVICE]),
            Reason::ExternalObservationMismatch,
            Outcome::Invalid,
        ),
        (
            "observed_item_ids",
            json!([OTHER, OTHER]),
            Reason::ExternalObservationInvalid,
            Outcome::Invalid,
        ),
    ] {
        let mut input = input.clone();
        let mut altered = observation.clone();
        altered[field] = value;
        set_observation(&mut input, &altered);
        let receipt = check(&input);
        assert_eq!(receipt.reasons, vec![reason], "{field}");
        assert_eq!(receipt.outcome, outcome);
    }
}

#[trace("FR-273-AC-5")]
#[test]
fn approval_of_exact_record_bytes_is_separate_from_observation() {
    let (mut input, _) = with_item(false);
    let approved = check(&input);
    assert!(approved.decision_event.unwrap().claimed_approval.is_some());
    let mut history = wire(input.decision_history.as_ref().unwrap());
    history["events"][0]["payload"]
        .as_object_mut()
        .unwrap()
        .remove("verified_approval");
    input.decision_history = Some(native(&history));
    let bare = check(&input);
    assert_eq!(bare.reasons, vec![Reason::ApprovalMissing]);
    assert_eq!(
        bare.external_configuration.unwrap().check.outcome,
        Outcome::Valid
    );
    assert!(bare.decision_event.unwrap().claimed_approval.is_none());

    let old_digest = input.record.digest().to_owned();
    let mut swapped = wire(input.record.document());
    let alternate = manifest_bytes(
        2,
        SCOPE,
        &[item(DEVICE, "device_configuration", b"substitute")],
    );
    swapped["external_configuration"]["candidate"] = reference(2, &alternate);
    swapped["external_configuration"]["changes"][0]["after_digest"] =
        json!(record_digest(b"substitute"));
    set_record(&mut input, &swapped);
    assert_ne!(input.record.digest(), old_digest);
    approve(&mut input, &old_digest);
    let rejected = check(&input);
    assert_eq!(
        rejected.checks.review.reasons,
        vec![Reason::ApprovalRecordMismatch]
    );
    assert_eq!(
        rejected.external_configuration.unwrap().record_digest,
        input.record.digest()
    );
    assert!(rejected.decision_event.unwrap().claimed_approval.is_none());
}

pub(crate) const SETTING_SCOPE: &str = "client:finance-production";
pub(crate) const ENVIRONMENT: &str = "tenant 100, production";

/// The item identity of `setting`, written out from its definition.
pub(crate) fn setting_id(setting: &str) -> String {
    let named = json!({"environment": ENVIRONMENT, "setting": setting});
    let digest = record_digest(&canonical_bytes(&native(&named)).unwrap());
    format!("erp:{}", &digest["sha256:".len()..][..32])
}

pub(crate) fn setting(name: &str, state: &Value) -> Value {
    json!({
        "item_id": setting_id(name), "kind": "system_setting",
        "digest": record_digest(&canonical_bytes(&native(state)).unwrap()),
        "setting": name, "state": state,
        "changed_by": "ana", "approved_by": "ben", "changed_at": "2026-01-10T08:00:00Z",
    })
}

pub(crate) fn settings_manifest(revision: u64, captured_at: &str, items: &[Value]) -> Value {
    let mut manifest = manifest(revision, SETTING_SCOPE, items);
    manifest["source"] = json!({
        "system": "erp", "environment": ENVIRONMENT, "captured_at": captured_at,
        "fresh_until": "2026-03-31T00:00:00Z", "completeness": "complete",
        "export_digest": record_digest(b"the export"),
    });
    manifest
}

#[trace("FR-294-AC-1")]
#[test]
fn a_system_setting_keeps_its_state_and_who_changed_it() {
    let written = settings_manifest(
        1,
        "2026-01-31T10:00:00+01:00",
        &[
            setting("posting.limit", &json!({"value": "1000", "version": "4"})),
            setting(
                "posting.rules",
                &json!({"export_digest": record_digest(b"rules")}),
            ),
        ],
    );
    let retained = BaselineManifest::from_json(&native(&written))
        .expect("a manifest holds system settings")
        .canonical_bytes()
        .unwrap();
    let read = BaselineManifest::from_bytes(&retained).unwrap();
    assert_eq!(read.canonical_bytes().unwrap(), retained);
    let mut expected = written;
    expected["items"]
        .as_array_mut()
        .unwrap()
        .sort_by_key(|item| item["item_id"].as_str().unwrap().to_owned());
    assert_eq!(
        serde_json::from_slice::<Value>(&retained).unwrap(),
        expected
    );
}

/// The bytes and digest are written out: this manifest was formed before a
/// manifest could state its source.
#[trace("FR-294-AC-2")]
#[test]
fn a_manifest_without_the_new_members_keeps_its_exact_bytes() {
    let digest = |digit: &str| format!("sha256:{}", digit.repeat(64));
    let items = [
        json!({"item_id": "operator:patch", "kind": "patch", "digest": digest("3")}),
        json!({"item_id": "operator:device-a", "kind": "device_configuration", "digest": digest("1")}),
        json!({"item_id": "operator:firmware", "kind": "firmware", "digest": digest("2")}),
    ];
    let expected = concat!(
        r#"{"baseline_id":"operator:inventory","coverage_scope_id":"operator:equipment-a","items":["#,
        r#"{"digest":"sha256:1111111111111111111111111111111111111111111111111111111111111111","item_id":"operator:device-a","kind":"device_configuration"},"#,
        r#"{"digest":"sha256:2222222222222222222222222222222222222222222222222222222222222222","item_id":"operator:firmware","kind":"firmware"},"#,
        r#"{"digest":"sha256:3333333333333333333333333333333333333333333333333333333333333333","item_id":"operator:patch","kind":"patch"}"#,
        r#"],"revision":7,"schema_version":1}"#,
    );
    let bytes = manifest_bytes(7, SCOPE, &items);
    assert_eq!(String::from_utf8(bytes.clone()).unwrap(), expected);
    assert_eq!(
        BaselineManifest::from_bytes(&bytes)
            .unwrap()
            .reference()
            .unwrap()
            .digest(),
        "sha256:134c31c8bae7ef3856b6056a948932426219181446dc73f1a24157a1c9ce0761"
    );
}
