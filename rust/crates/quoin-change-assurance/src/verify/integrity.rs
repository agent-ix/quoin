// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! The FR-210 integrity premise of one selected proof (FR-065-AC-24).

use ix_trace_rs::implements;

use crate::model::outcome::Reason;
use crate::model::receipt::{CheckpointStatus, ProofIntegrity};
use crate::proof_integrity::{
    CheckpointFailure, ProofIntegritySource, ProofIntegrityStatement, ProofScope, Qualification,
    RetentionFailure, VerifiedCheckpoint, digest, qualify,
};

/// What the integrity premise found: the members the proof receipt reports, and
/// the reason it refused the proof, when it did.
pub(crate) struct IntegrityVerdict {
    /// The members the proof receipt reports.
    pub(crate) reported: ProofIntegrity,
    /// The refusal, or `None` when the retained objects and checkpoint agree.
    pub(crate) reason: Option<Reason>,
}

/// Check the stored statement and tag object against `expected`, the statement
/// built from the selected record and the exact retained bytes.
#[implements("FR-065-AC-24")]
pub(crate) fn judge_integrity(
    source: Option<&mut dyn ProofIntegritySource>,
    scope: &ProofScope,
    expected: &ProofIntegrityStatement,
    attestation: &[u8],
    output: &[u8],
) -> IntegrityVerdict {
    let mut reported = ProofIntegrity::default();
    let reason = refusal(source, scope, expected, attestation, output, &mut reported);
    IntegrityVerdict { reported, reason }
}

fn refusal(
    source: Option<&mut dyn ProofIntegritySource>,
    scope: &ProofScope,
    expected: &ProofIntegrityStatement,
    attestation: &[u8],
    output: &[u8],
    reported: &mut ProofIntegrity,
) -> Option<Reason> {
    let Some(source) = source else {
        return Some(Reason::ProofIntegrityUnavailable);
    };
    let objects = match source.checkpoint_objects(scope) {
        Ok(Some(objects)) => objects,
        Ok(None) => return Some(Reason::ProofIntegrityStatementMissing),
        Err(RetentionFailure::MissingConfiguration | RetentionFailure::Unavailable) => {
            return Some(Reason::ProofIntegrityUnavailable);
        }
        Err(
            RetentionFailure::DigestMismatch
            | RetentionFailure::ScopeMismatch
            | RetentionFailure::Immutable,
        ) => return Some(Reason::ProofIntegrityMismatch),
    };
    if objects.statement != expected.as_bytes() {
        return Some(Reason::ProofIntegrityMismatch);
    }
    let statement_digest = expected.statement_digest();
    reported.statement_digest = Some(statement_digest.to_owned());
    let Some(tag_object) = objects.tag_object else {
        return Some(Reason::ProofIntegrityUnavailable);
    };
    let checkpoint = source
        .fr080_checkpoint(&tag_object, statement_digest, scope)
        .and_then(|result| {
            // The id is reported only when it is a full object id of the
            // exact bytes handed to the verifier.
            if !is_full_object_id(&result.tag_object_id) {
                return Err(CheckpointFailure::BindingMismatch);
            }
            if result.verified_tag_bytes_sha256 == digest(&tag_object) {
                reported.tag_object_id = Some(result.tag_object_id.clone());
            }
            VerifiedCheckpoint::from_fr080_result(&tag_object, result, scope, statement_digest)
        });
    reported.checkpoint_status = match &checkpoint {
        Ok(_) => Some(CheckpointStatus::Verified),
        Err(CheckpointFailure::BindingMismatch | CheckpointFailure::ObjectBytesMismatch) => {
            Some(CheckpointStatus::WrongCheckpoint)
        }
        Err(CheckpointFailure::UntrustedSigner) => Some(CheckpointStatus::UntrustedSigner),
        Err(CheckpointFailure::BadSignature) => Some(CheckpointStatus::SignedBad),
        Err(CheckpointFailure::SignatureMissing) => Some(CheckpointStatus::Unsigned),
        Err(CheckpointFailure::SignatureUnverifiable) => Some(CheckpointStatus::Unverifiable),
        Err(CheckpointFailure::VerifierUnavailable) => None,
    };
    let qualification = qualify(
        Some(source),
        scope,
        expected,
        Some(&tag_object),
        checkpoint.as_ref().map(Some).map_err(|failure| *failure),
        attestation,
        output,
    );
    match qualification {
        Qualification::Verified { .. } => None,
        Qualification::Incomplete(_) => Some(Reason::ProofIntegrityUnavailable),
        Qualification::Invalid(_) => Some(match checkpoint {
            Err(CheckpointFailure::BadSignature) => Reason::ProofIntegrityCheckpointBad,
            Err(CheckpointFailure::UntrustedSigner) => Reason::ProofIntegrityCheckpointUntrusted,
            _ => Reason::ProofIntegrityMismatch,
        }),
    }
}

/// A full git object id: 40 or 64 lowercase hexadecimal digits.
pub(crate) fn is_full_object_id(value: &str) -> bool {
    matches!(value.len(), 40 | 64)
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}
