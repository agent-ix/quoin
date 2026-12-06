// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! A receipt's proof-integrity premise, over an in-memory retention store,
//! signed tag objects and FR-080 verifier (FR-065-AC-24, FR-210-AC-4).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

#[path = "../common/mod.rs"]
mod common;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use ix_trace_rs::trace;
use quoin_change_assurance::model::receipt::{CheckpointStatus, ProofIntegrity, ProofResult};
use quoin_change_assurance::proof_integrity::{
    CheckpointFailure, CheckpointSignature, Fr080CheckpointResult, ProofRetention, ProofScope,
    Qualification, RetainedObject, RetentionFailure, STATEMENT_PURPOSE, VerifiedCheckpoint,
    qualify,
};
use quoin_change_assurance::{Outcome, Reason, verify_change_assurance, verify_receipt};

use self::common::{MockIntegrity, base_input, object_bytes, sha256, statement_for};

/// The one proof's receipt when verified against `source`.
fn proof_with(source: &mut MockIntegrity) -> ProofResult {
    let receipt = verify_change_assurance(&base_input(), Some(source)).unwrap();
    receipt.proofs[0].clone()
}

fn agreeing() -> MockIntegrity {
    MockIntegrity::agreeing(&base_input())
}

/// A valid proof's four objects are retained byte for byte, and its receipt
/// reports the statement digest, the full tag object id and the status; the
/// receipt re-derives.
#[trace("FR-065-AC-24")]
#[test]
fn a_verified_proof_reports_the_statement_the_tag_object_and_the_status() {
    let input = base_input();
    let statement = statement_for(&input.attestations[0]).unwrap();
    let mut source = agreeing();
    let tag = source.tag_for(statement.statement_digest());

    let receipt = verify_change_assurance(&input, Some(&mut source)).unwrap();
    let proof = &receipt.proofs[0];
    assert_eq!(
        (proof.outcome, receipt.outcome),
        (Outcome::Valid, Outcome::Valid)
    );
    assert_eq!(
        proof.integrity.statement_digest.as_deref(),
        Some(statement.statement_digest())
    );
    assert_eq!(
        proof.integrity.tag_object_id,
        Some(MockIntegrity::tag_id(&tag))
    );
    assert_eq!(
        proof.integrity.checkpoint_status,
        Some(CheckpointStatus::Verified)
    );

    let output = input.attestations[0].output.clone().unwrap();
    let attestation = quoin_store::canonical_bytes(&input.attestations[0].attestation).unwrap();
    for object in [statement.as_bytes().to_vec(), tag, attestation, output] {
        assert_eq!(source.objects.get(&sha256(&object)), Some(&object));
    }

    let stored = receipt.to_json().unwrap();
    assert_eq!(
        verify_receipt(&stored, &input, Some(&mut source)).unwrap(),
        receipt
    );
}

/// A second tag over the same statement verifies as a distinct checkpoint
/// with its own object id.
#[trace("FR-065-AC-24")]
#[test]
fn a_second_tag_over_the_same_statement_is_a_distinct_checkpoint() {
    let first = proof_with(&mut agreeing());
    let mut source = agreeing();
    source.tag_serial = 1;
    let second = proof_with(&mut source);
    assert_eq!(second.outcome, Outcome::Valid);
    assert_eq!(
        first.integrity.statement_digest,
        second.integrity.statement_digest
    );
    assert_ne!(
        first.integrity.tag_object_id,
        second.integrity.tag_object_id
    );
}

/// With no source configured, integrity is not part of the verdict and the
/// proof receipt says it was not checked; the receipt re-derives.
#[trace("FR-065-AC-24")]
#[test]
fn without_a_source_integrity_is_reported_not_configured() {
    let input = base_input();
    let receipt = verify_change_assurance(&input, None).unwrap();
    let proof = &receipt.proofs[0];
    assert_eq!(
        (proof.outcome, receipt.outcome),
        (Outcome::Valid, Outcome::Valid)
    );
    assert_eq!(
        proof.integrity,
        ProofIntegrity {
            statement_digest: None,
            tag_object_id: None,
            checkpoint_status: Some(CheckpointStatus::NotConfigured),
        }
    );
    let stored = receipt.to_json().unwrap();
    assert_eq!(verify_receipt(&stored, &input, None).unwrap(), receipt);
}

/// One way to break the source, and the reason it must produce.
type Break = (fn(&mut MockIntegrity), Reason);

/// Missing or unavailable objects or verifier evidence leaves the proof
/// incomplete.
#[trace("FR-065-AC-24")]
#[test]
fn missing_or_unavailable_integrity_evidence_is_incomplete() {
    let cases: [Break; 8] = [
        (
            |source| source.statements.clear(),
            Reason::ProofIntegrityStatementMissing,
        ),
        (
            |source| source.lookup_failure = Some(RetentionFailure::Unavailable),
            Reason::ProofIntegrityUnavailable,
        ),
        (
            |source| source.tag_missing = true,
            Reason::ProofIntegrityUnavailable,
        ),
        (
            |source| source.retain_failure = Some(RetentionFailure::MissingConfiguration),
            Reason::ProofIntegrityUnavailable,
        ),
        (
            |source| source.lose_objects = true,
            Reason::ProofIntegrityUnavailable,
        ),
        (
            |source| source.verifier_failure = Some(CheckpointFailure::VerifierUnavailable),
            Reason::ProofIntegrityUnavailable,
        ),
        (
            |source| {
                source.alter = Some(|result| result.signature = CheckpointSignature::Unsigned);
            },
            Reason::ProofIntegrityUnavailable,
        ),
        (
            |source| {
                source.alter = Some(|result| result.signature = CheckpointSignature::Unverifiable);
            },
            Reason::ProofIntegrityUnavailable,
        ),
    ];
    for (index, (break_it, reason)) in cases.into_iter().enumerate() {
        let mut source = agreeing();
        break_it(&mut source);
        let proof = proof_with(&mut source);
        assert_eq!(proof.outcome, Outcome::Incomplete, "case {index}");
        assert_eq!(proof.reasons, [reason], "case {index}");
    }
}

/// Changed content, a wrong scope or purpose, an untrusted signer or a bad
/// signature makes the proof invalid, and the receipt reports the status.
#[trace("FR-065-AC-24")]
#[test]
fn contradicting_integrity_evidence_is_invalid() {
    use CheckpointStatus::{SignedBad, UntrustedSigner, Verified, WrongCheckpoint};
    use Reason::{
        ProofIntegrityCheckpointBad, ProofIntegrityCheckpointUntrusted, ProofIntegrityMismatch,
    };
    type Case = (fn(&mut Fr080CheckpointResult), Reason, CheckpointStatus);
    let cases: [Case; 7] = [
        (
            |result| result.purpose = "release/v1".to_owned(),
            ProofIntegrityMismatch,
            WrongCheckpoint,
        ),
        (
            |result| result.scope.proof_id = "proof-2".to_owned(),
            ProofIntegrityMismatch,
            WrongCheckpoint,
        ),
        (
            |result| result.statement_digest = format!("sha256:{}", "0".repeat(64)),
            ProofIntegrityMismatch,
            WrongCheckpoint,
        ),
        (
            |result| result.verified_tag_bytes_sha256 = format!("sha256:{}", "0".repeat(64)),
            ProofIntegrityMismatch,
            WrongCheckpoint,
        ),
        (
            |result| result.tag_object_id = "abc123".to_owned(),
            ProofIntegrityMismatch,
            WrongCheckpoint,
        ),
        (
            |result| result.signature = CheckpointSignature::UntrustedSigner,
            ProofIntegrityCheckpointUntrusted,
            UntrustedSigner,
        ),
        (
            |result| result.signature = CheckpointSignature::BadSignature,
            ProofIntegrityCheckpointBad,
            SignedBad,
        ),
    ];
    for (index, (alter, reason, status)) in cases.into_iter().enumerate() {
        let mut source = agreeing();
        source.alter = Some(alter);
        let proof = proof_with(&mut source);
        assert_eq!(proof.outcome, Outcome::Invalid, "case {index}");
        assert_eq!(proof.reasons, [reason], "case {index}");
        assert_eq!(
            proof.integrity.checkpoint_status,
            Some(status),
            "case {index}"
        );
        assert!(source.objects.is_empty(), "case {index} retained objects");
    }

    // A stored statement differing in one byte.
    let mut source = agreeing();
    for statement in source.statements.values_mut() {
        let last = statement.len() - 2;
        statement[last] ^= 1;
    }
    let proof = proof_with(&mut source);
    assert_eq!(proof.outcome, Outcome::Invalid);
    assert_eq!(proof.reasons, [ProofIntegrityMismatch]);
    assert_eq!(proof.integrity.statement_digest, None);

    // Retained bytes that read back changed.
    let mut source = agreeing();
    source.corrupt_objects = true;
    let proof = proof_with(&mut source);
    assert_eq!(proof.outcome, Outcome::Invalid);
    assert_eq!(proof.reasons, [ProofIntegrityMismatch]);
    assert_eq!(proof.integrity.checkpoint_status, Some(Verified));

    // The statement signed over the original bytes no longer matches an
    // attestation and output replaced together.
    let mut replaced = base_input();
    let output = b"all tests PASSED\n";
    replaced.attestations[0].attestation =
        common::sealed(&replaced.attestations[0].attestation, output);
    replaced.attestations[0].output = Some(output.to_vec());
    let receipt = verify_change_assurance(&replaced, Some(&mut agreeing())).unwrap();
    assert_eq!(receipt.proofs[0].reasons, [ProofIntegrityMismatch]);
    assert_eq!(receipt.outcome, Outcome::Invalid);
}

type Objects = Arc<Mutex<BTreeMap<String, Vec<u8>>>>;

/// A client of an in-memory retention service that keeps what it is given:
/// closing the client leaves the service's objects, and update and deletion
/// are refused.
struct Client(Objects);

impl ProofRetention for Client {
    fn retain(
        &mut self,
        _scope: &ProofScope,
        object: &RetainedObject<'_>,
    ) -> Result<String, RetentionFailure> {
        let bytes = object_bytes(object);
        let id = sha256(bytes);
        self.0
            .lock()
            .unwrap()
            .entry(id.clone())
            .or_insert_with(|| bytes.to_vec());
        Ok(id)
    }

    fn retrieve(&self, object_id: &str) -> Result<Option<Vec<u8>>, RetentionFailure> {
        Ok(self.0.lock().unwrap().get(object_id).cloned())
    }

    fn attempt_replace(&mut self, _object_id: &str, _bytes: &[u8]) -> Result<(), RetentionFailure> {
        Err(RetentionFailure::Immutable)
    }

    fn attempt_delete(&mut self, _object_id: &str) -> Result<(), RetentionFailure> {
        Err(RetentionFailure::Immutable)
    }
}

/// The four retained objects survive closing and reopening the client and are
/// copied out byte for byte; update and deletion of each are refused and the
/// exact bytes stay retrievable.
#[trace("FR-210-AC-4")]
#[test]
fn retained_objects_survive_a_reopened_client_and_refuse_update_and_deletion() {
    let input = base_input();
    let statement = statement_for(&input.attestations[0]).unwrap();
    let scope = ProofScope {
        record_id: statement.record_id().to_owned(),
        record_revision: statement.record_revision(),
        candidate_revision: statement.candidate_revision().to_owned(),
        proof_id: statement.proof_id().to_owned(),
        attestation_id: statement.attestation_id().to_owned(),
    };
    let attestation = quoin_store::canonical_bytes(&input.attestations[0].attestation).unwrap();
    let output = input.attestations[0].output.clone().unwrap();
    let tag = b"signed tag object".to_vec();
    let checkpoint = VerifiedCheckpoint::from_fr080_result(
        &tag,
        Fr080CheckpointResult {
            purpose: STATEMENT_PURPOSE.to_owned(),
            statement_digest: statement.statement_digest().to_owned(),
            scope: scope.clone(),
            tag_object_id: MockIntegrity::tag_id(&tag),
            verified_tag_bytes_sha256: sha256(&tag),
            signature: CheckpointSignature::Verified,
        },
        &scope,
        statement.statement_digest(),
    )
    .unwrap();

    let service = Objects::default();
    let mut client = Client(Arc::clone(&service));
    let qualification = qualify(
        Some(&mut client),
        &scope,
        &statement,
        Some(&tag),
        Ok(Some(&checkpoint)),
        &attestation,
        &output,
    );
    let Qualification::Verified { object_ids, .. } = qualification else {
        panic!("{qualification:?}");
    };
    drop(client);

    let mut reopened = Client(Arc::clone(&service));
    let exact = [statement.as_bytes(), &tag, &attestation, &output];
    assert_eq!(object_ids.len(), exact.len());
    for (id, bytes) in object_ids.iter().zip(exact) {
        let copy = reopened.retrieve(id).unwrap().unwrap();
        assert_eq!(copy, bytes);
        assert_eq!(
            reopened.attempt_replace(id, b"changed"),
            Err(RetentionFailure::Immutable)
        );
        assert_eq!(
            reopened.attempt_delete(id),
            Err(RetentionFailure::Immutable)
        );
        assert_eq!(reopened.retrieve(id).unwrap().as_deref(), Some(bytes));
    }
}
