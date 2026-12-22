// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! A hand-built scenario in which everything agrees.
//!
//! One record, one attestation and its output, one approving decision and one
//! audit report - all addressed by identity - so that a verification of them
//! is `valid` with no reasons. Tests vary one thing at a time.

#![allow(
    dead_code,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

use std::collections::BTreeMap;

use quoin_change_assurance::attestations::{attestation_bytes, read_attestation_json};
use quoin_change_assurance::error::Subject;
use quoin_change_assurance::ids::{RecordId, Revision};
use quoin_change_assurance::proof_integrity::{
    CheckpointFailure, CheckpointObjects, CheckpointSignature, Fr080CheckpointResult,
    ProofIntegritySource, ProofIntegrityStatement, ProofRetention, ProofScope, RetainedObject,
    RetentionFailure, STATEMENT_PURPOSE,
};
use quoin_change_assurance::record_digest;
use quoin_change_assurance::verify::input::{
    AuditReport, RetainedAttestation, RetainedAudit, RetainedExternalBaselines, Selection,
    VerificationInput,
};
use quoin_change_assurance::{
    ChangeAssuranceError, ProofAttestation, RetainedChangeRecord, VerificationReceipt,
};
use quoin_store::{JsonValue, canonical_bytes, parse_strict_json_str};

/// SHA-256 of `bytes` in the stored spelling.
pub(crate) fn sha256(bytes: &[u8]) -> String {
    format!("sha256:{}", quoin_store::attachment::sha256_hex(bytes))
}

/// The statement a signing workflow would have produced for one retained
/// attestation, bound to what the attestation itself names.
pub(crate) fn statement_for(retained: &RetainedAttestation) -> Option<ProofIntegrityStatement> {
    let attestation = read_attestation_json(&retained.attestation).ok()?;
    let bytes = attestation_bytes(&attestation).ok()?;
    ProofIntegrityStatement::create(
        &attestation.record_id,
        attestation.record_revision,
        attestation.candidate_revision.as_str(),
        &attestation.proof_id,
        &attestation,
        &bytes,
        retained.output.as_deref()?,
    )
    .ok()
}

/// The exact bytes of one stored object, borrowed from the port's wrapper.
pub(crate) fn object_bytes<'a>(object: &RetainedObject<'a>) -> &'a [u8] {
    match object {
        RetainedObject::Statement(bytes)
        | RetainedObject::TagObject(bytes)
        | RetainedObject::Attestation(bytes)
        | RetainedObject::Output(bytes) => bytes,
    }
}

/// An in-memory retention store, signed tag objects and FR-080 verifier.
///
/// Each tag object is text naming the statement digest it signs. The verifier
/// answers for the proof scope it is asked about, unless a test changes the
/// answer through `alter`.
#[derive(Default)]
pub(crate) struct MockIntegrity {
    /// Stored statements, by attestation id.
    pub(crate) statements: BTreeMap<String, Vec<u8>>,
    /// Retained objects, by content digest.
    pub(crate) objects: BTreeMap<String, Vec<u8>>,
    /// Distinguishes two tags signed over the same statement.
    pub(crate) tag_serial: u8,
    /// No tag object is held.
    pub(crate) tag_missing: bool,
    /// The statement lookup is refused.
    pub(crate) lookup_failure: Option<RetentionFailure>,
    /// Retention writes are refused.
    pub(crate) retain_failure: Option<RetentionFailure>,
    /// Read-back returns nothing.
    pub(crate) lose_objects: bool,
    /// Read-back returns other bytes.
    pub(crate) corrupt_objects: bool,
    /// FR-080 gives no result.
    pub(crate) verifier_failure: Option<CheckpointFailure>,
    /// Change FR-080's result.
    pub(crate) alter: Option<fn(&mut Fr080CheckpointResult)>,
}

impl MockIntegrity {
    /// A store holding a statement for every attestation `input` retains.
    pub(crate) fn agreeing(input: &VerificationInput) -> Self {
        let statements = input
            .attestations
            .iter()
            .filter_map(|retained| {
                let statement = statement_for(retained)?;
                Some((
                    statement.attestation_id().to_owned(),
                    statement.as_bytes().to_vec(),
                ))
            })
            .collect();
        Self {
            statements,
            ..Self::default()
        }
    }

    /// The tag object signed over `statement_digest`.
    pub(crate) fn tag_for(&self, statement_digest: &str) -> Vec<u8> {
        format!("tag {} over {statement_digest}", self.tag_serial).into_bytes()
    }

    /// The full object id of a tag object.
    pub(crate) fn tag_id(tag_object: &[u8]) -> String {
        quoin_store::attachment::sha256_hex(tag_object)
    }
}

impl ProofRetention for MockIntegrity {
    fn retain(
        &mut self,
        _scope: &ProofScope,
        object: &RetainedObject<'_>,
    ) -> Result<String, RetentionFailure> {
        if let Some(failure) = self.retain_failure {
            return Err(failure);
        }
        let bytes = object_bytes(object);
        let id = sha256(bytes);
        self.objects.insert(id.clone(), bytes.to_vec());
        Ok(id)
    }

    fn retrieve(&self, object_id: &str) -> Result<Option<Vec<u8>>, RetentionFailure> {
        if self.lose_objects {
            return Ok(None);
        }
        if self.corrupt_objects {
            return Ok(Some(b"other bytes".to_vec()));
        }
        Ok(self.objects.get(object_id).cloned())
    }

    fn attempt_replace(&mut self, _object_id: &str, _bytes: &[u8]) -> Result<(), RetentionFailure> {
        Err(RetentionFailure::Immutable)
    }

    fn attempt_delete(&mut self, _object_id: &str) -> Result<(), RetentionFailure> {
        Err(RetentionFailure::Immutable)
    }
}

impl ProofIntegritySource for MockIntegrity {
    fn checkpoint_objects(
        &self,
        scope: &ProofScope,
    ) -> Result<Option<CheckpointObjects>, RetentionFailure> {
        if let Some(failure) = self.lookup_failure {
            return Err(failure);
        }
        Ok(self.statements.get(&scope.attestation_id).map(|statement| {
            // A tampered statement does not parse; its tag then names nothing.
            let digest = match ProofIntegrityStatement::from_canonical_bytes(statement) {
                Ok(read) => read.statement_digest().to_owned(),
                Err(_) => String::new(),
            };
            CheckpointObjects {
                statement: statement.clone(),
                tag_object: (!self.tag_missing).then(|| self.tag_for(&digest)),
            }
        }))
    }

    fn fr080_checkpoint(
        &self,
        tag_object: &[u8],
        statement_digest: &str,
        scope: &ProofScope,
    ) -> Result<Fr080CheckpointResult, CheckpointFailure> {
        if let Some(failure) = self.verifier_failure {
            return Err(failure);
        }
        let mut result = Fr080CheckpointResult {
            purpose: STATEMENT_PURPOSE.to_owned(),
            statement_digest: statement_digest.to_owned(),
            scope: scope.clone(),
            tag_object_id: Self::tag_id(tag_object),
            verified_tag_bytes_sha256: sha256(tag_object),
            signature: CheckpointSignature::Verified,
        };
        if let Some(alter) = self.alter {
            alter(&mut result);
        }
        Ok(result)
    }
}

/// Verify with a store and verifier that agree with whatever `input` retains.
pub(crate) fn verify_change_assurance(
    input: &VerificationInput,
) -> Result<VerificationReceipt, ChangeAssuranceError> {
    quoin_change_assurance::verify_change_assurance(
        input,
        Some(&mut MockIntegrity::agreeing(input)),
    )
}

/// [`verify_change_assurance`]'s counterpart for a stored receipt.
pub(crate) fn verify_receipt(
    stored: &JsonValue,
    input: &VerificationInput,
) -> Result<VerificationReceipt, ChangeAssuranceError> {
    quoin_change_assurance::verify_receipt(stored, input, Some(&mut MockIntegrity::agreeing(input)))
}

/// The bytes the attestation's retained output holds.
pub(crate) const OUTPUT: &[u8] = b"all tests passed\n";

/// Parse strict JSON.
pub(crate) fn json(text: &str) -> JsonValue {
    parse_strict_json_str(text).expect("the scenario is strict JSON")
}

/// The record body, as a producer would hand it in.
pub(crate) fn record_text() -> String {
    r#"{
      "schema_version": 2,
      "record_type": "change_assurance",
      "record_id": "change-1",
      "revision": 1,
      "subject": {"repository": "agent-ix/quoin", "base_revision": "abc123", "scope": ["src/evidence"]},
      "source_connections": [{"source_id": "FR-063", "kind": "requirement", "revision": "1", "path": "spec/functional/FR-063-change-assurance-record-integrity.md"}],
      "impact_snapshot": {"identity": "impact-1", "revision": "1", "completeness": "complete", "truncated": false, "gaps": []},
      "definition": {
        "requirements": [{"id": "FR-063", "statement": "record it", "source_ids": ["FR-063"]}],
        "preservation_constraints": [],
        "proof_obligations": [{
          "proof_id": "proof-1",
          "statement": "tests pass",
          "obligation_ids": ["FR-063-AC-1"],
          "evidence_kind": "Unit",
          "command": {"argv": ["cargo", "test"], "working_directory": "."},
          "tool_identity": "cargo",
          "configuration_ref": "config/test.toml"
        }],
        "unknowns": []
      },
      "review_workflow": {"run_id": "run-1", "decision_event_kind": "change_assurance.review_decided", "signed_approval": {"required": false, "signature_kinds": [], "approvers": []}}
    }"#
    .to_owned()
}

/// The attestation body.
pub(crate) fn attestation_text() -> String {
    let unsealed = unsealed_attestation_text();
    String::from_utf8(canonical_bytes(&sealed(&json(&unsealed), OUTPUT)).unwrap()).unwrap()
}

/// `attestation` with its content commitment recomputed over `output`, as the
/// producer would seal an attestation after changing it.
pub(crate) fn sealed(attestation: &JsonValue, output: &[u8]) -> JsonValue {
    let mut read = ProofAttestation::from_json(attestation).unwrap();
    read.content_commitment = read.commitment_over(output).unwrap();
    read.to_json().unwrap()
}

/// The attestation body with a placeholder commitment.
fn unsealed_attestation_text() -> String {
    format!(
        r#"{{
      "schema_version": 2,
      "record_type": "proof_attestation",
      "attestation_id": "att-1",
      "record_id": "change-1",
      "record_revision": 1,
      "candidate_revision": "candidate-1",
      "proof_id": "proof-1",
      "command": {{"argv": ["cargo", "test"], "working_directory": "."}},
      "tool": {{"identity": "cargo", "version": "1.90.0", "configuration_ref": "config/test.toml"}},
      "environment": {{"os": "test", "workers": 4}},
      "observed_at": "2026-08-31T00:00:00Z",
      "result": "passed",
      "strength": "tested",
      "retained_output": {{"media_type": "text/plain", "size_bytes": {}}},
      "content_commitment": {{"algorithm": "sha-256", "digest": "sha256:{}"}}
    }}"#,
        OUTPUT.len(),
        "0".repeat(64)
    )
}

/// One ix-flow event of the decision history.
pub(crate) fn event_text(id: &str, sequence: u64, kind: &str) -> String {
    format!(
        r#"{{
      "id": "{id}", "ts": "2026-08-31T00:00:00.000Z", "sequence": {sequence},
      "actor": {{"id": "reviewer-1", "kind": "human"}},
      "kind": "{kind}",
      "payload": {{"schema_version": 2, "record_id": "change-1", "revision": 1, "decision": "approved"}}
    }}"#
    )
}

/// A decision history of the given events.
pub(crate) fn history(events: &[String]) -> JsonValue {
    json(&format!(
        r#"{{"run_id": "run-1", "events": [{}]}}"#,
        events.join(",")
    ))
}

/// The record digest of the bytes a store would retain for `record`: the
/// canonical serialization of the record the way `write-record` stores it.
pub(crate) fn digest_of(record: &JsonValue) -> String {
    let prepared = quoin_change_assurance::prepare_change_record(record).unwrap();
    record_digest(&quoin_change_assurance::records::record_bytes(&prepared).unwrap())
}

/// Pair a fixture document with the digest of its serialized bytes.
pub(crate) fn retained_record(record: &JsonValue) -> RetainedChangeRecord {
    RetainedChangeRecord::from_bytes(&canonical_bytes(record).unwrap()).unwrap()
}

/// The scenario in which everything agrees.
pub(crate) fn base_input() -> VerificationInput {
    VerificationInput {
        record_id: RecordId::parse("change-1", Subject::Record, "record_id").unwrap(),
        record_revision: Revision::new(1, Subject::Record, "revision").unwrap(),
        record: retained_record(&json(&record_text())),
        external_baselines: RetainedExternalBaselines::default(),
        parents: Vec::new(),
        candidate_revision: "candidate-1".to_owned(),
        selections: vec![Selection {
            proof_id: "proof-1".to_owned(),
            attestation_id: "att-1".to_owned(),
        }],
        attestations: vec![RetainedAttestation {
            filed_as: "att-1".to_owned(),
            attestation: json(&attestation_text()),
            output: Some(OUTPUT.to_vec()),
        }],
        decision_history: Some(history(&[event_text(
            "event-1",
            1,
            "change_assurance.review_decided",
        )])),
        audits: vec![RetainedAudit {
            proof_id: "proof-1".to_owned(),
            report: AuditReport {
                findings: Vec::new(),
                healthy: vec!["FR-063-AC-1".to_owned()],
                unevaluated: Vec::new(),
            },
        }],
        diff_paths: None,
        governing_plan: None,
    }
}

/// `value` with the member `name` set to `replacement`.
pub(crate) fn replacing(value: &JsonValue, name: &str, replacement: JsonValue) -> JsonValue {
    let mut members = value.as_object().unwrap().clone();
    members.set(name, replacement);
    JsonValue::Object(members)
}

/// `value` without the member `name`.
pub(crate) fn without(value: &JsonValue, name: &str) -> JsonValue {
    let mut members = value.as_object().unwrap().clone();
    members.remove(name);
    JsonValue::Object(members)
}

/// The member `name` of an object.
pub(crate) fn member<'a>(value: &'a JsonValue, name: &str) -> &'a JsonValue {
    value
        .as_object()
        .unwrap_or_else(|_| panic!("expected an object to read {name} from"))
        .get(name)
        .unwrap_or_else(|| panic!("no member {name}"))
}

/// The names of an object's members.
pub(crate) fn names(value: &JsonValue) -> Vec<String> {
    value
        .as_object()
        .unwrap()
        .names()
        .map(str::to_owned)
        .collect()
}
