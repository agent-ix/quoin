// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! Preparing, reading and chaining change-assurance records (FR-063).
//!
//! A record is addressed by `(record_id, revision)` and carries no self digest;
//! [`record_digest`] hashes the stored bytes for the reader that needs it.
//! Preparing normalizes the input's collections into identity order, validates
//! the result against the v2 schema, and returns the typed record - the bytes
//! written are those of [`record_bytes`], so two runs over the same input write
//! the same bytes.

use ix_trace_rs::implements;
use quoin_store::{JsonValue, canonical_bytes, parse_strict_json};

use crate::error::{ChangeAssuranceError, LineageFailure};
use crate::ids::ProofId;
use crate::model::decision::{DecisionHistory, ReviewDecision, read_review_event};
use crate::model::outcome::{Outcome, Reason};
use crate::model::receipt::ReceiptDecisionEvent;
use crate::model::record::{
    ChangeAssuranceRecord, DECISION_EVENT_KIND, SignedApprovalPolicy, normalize_record,
};

/// Derive the versioned external-authorization subject bytes for one item/proof.
///
/// The committed value is the canonical JSON object containing protocol
/// `quoin.external-authorization-subject/v1`, the entire canonical change
/// record with every `authorization_id` member omitted, and the selected
/// `item_id` and `proof_id`. Removing all authorization references avoids a
/// circular dependency while retaining the record identity, revision,
/// baseline references, governed scope, and every other change field.
///
/// The item/proof pair must occur in the record's external configuration. The
/// subject can be derived before `authorization_id` is written; Dossier checks
/// that the reference is present and matches the signed request separately.
///
/// Returns `None` when the record has no matching external item/proof pair.
///
/// # Errors
///
/// As [`ChangeAssuranceRecord::to_json`] and [`quoin_store::canonical_bytes`].
#[implements("FR-273-AC-8")]
pub fn external_authorization_subject_bytes(
    record: &ChangeAssuranceRecord,
    item_id: &str,
    proof_id: &ProofId,
) -> Result<Option<Vec<u8>>, ChangeAssuranceError> {
    let Some(configuration) = record.external_configuration.as_ref() else {
        return Ok(None);
    };
    let linked = configuration
        .changes()
        .iter()
        .any(|change| change.item_id() == item_id && change.proof_id() == proof_id);
    if !linked {
        return Ok(None);
    }

    let mut unsigned_record = record.clone();
    unsigned_record.external_configuration = Some(configuration.without_authorization_references());
    let binding = crate::model::json::object(vec![
        (
            "protocol",
            JsonValue::string(crate::external::EXTERNAL_AUTHORIZATION_SUBJECT_PROTOCOL),
        ),
        ("record", unsigned_record.to_json()?),
        ("item_id", JsonValue::string(item_id)),
        ("proof_id", JsonValue::string(proof_id.as_str())),
    ]);
    let bytes = canonical_bytes(&binding)?;
    Ok(Some(bytes))
}

/// Derive the versioned Signet subject digest for one external item/proof pair.
///
/// # Errors
///
/// As [`external_authorization_subject_bytes`].
#[implements("FR-273-AC-8")]
pub fn external_authorization_subject_digest(
    record: &ChangeAssuranceRecord,
    item_id: &str,
    proof_id: &ProofId,
) -> Result<Option<String>, ChangeAssuranceError> {
    Ok(
        external_authorization_subject_bytes(record, item_id, proof_id)?
            .as_deref()
            .map(record_digest),
    )
}
use crate::verify::approval::judge_approval;

/// Normalize a record body's collections and validate it.
///
/// # Errors
///
/// Returns an error for a v2 schema violation or repeated change request.
pub fn prepare_change_record(
    input: &JsonValue,
) -> Result<ChangeAssuranceRecord, ChangeAssuranceError> {
    ChangeAssuranceRecord::from_json(&normalize_record(input))
}

/// Validate a stored record.
///
/// # Errors
///
/// Returns an error for a v2 schema violation, repeated change request, or
/// change request out of canonical order.
pub fn read_change_record_json(
    value: &JsonValue,
) -> Result<ChangeAssuranceRecord, ChangeAssuranceError> {
    ChangeAssuranceRecord::from_json(value)
}

/// The canonical bytes a record is retained as.
///
/// # Errors
///
/// As [`quoin_store::canonical_bytes`].
pub fn record_bytes(record: &ChangeAssuranceRecord) -> Result<Vec<u8>, ChangeAssuranceError> {
    Ok(canonical_bytes(&record.to_json()?)?)
}

/// The record digest of a stored revision: `sha256:` and the lowercase
/// hexadecimal SHA-256 of its exact stored bytes (FR-063).
///
/// A local computation over the bytes as read, with no newline, end-of-line or
/// encoding normalization. It is computed at verification time and never stored
/// in the record.
#[must_use]
pub fn record_digest(stored_bytes: &[u8]) -> String {
    format!(
        "sha256:{}",
        quoin_store::attachment::sha256_hex(stored_bytes)
    )
}

/// One retained change record document and the digest of its exact bytes.
///
/// Both values come from one read. Callers can inspect them but can only
/// replace them together by supplying another byte buffer.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RetainedChangeRecord {
    document: JsonValue,
    digest: String,
}

impl RetainedChangeRecord {
    /// Parse the retained bytes and compute their digest without normalizing them.
    ///
    /// # Errors
    ///
    /// Refuses input that is not strict JSON. The verifier checks the record
    /// schema after reading the document.
    #[implements("FR-273-AC-5")]
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, ChangeAssuranceError> {
        Ok(Self {
            document: parse_strict_json(bytes)?,
            digest: record_digest(bytes),
        })
    }

    /// The parsed document from the retained bytes.
    #[must_use]
    pub const fn document(&self) -> &JsonValue {
        &self.document
    }

    /// SHA-256 of the exact bytes the document was read from.
    #[must_use]
    pub fn digest(&self) -> &str {
        &self.digest
    }
}

/// Check a record's parent chain.
///
/// The rule is strict N-1: revision `n` has exactly `n - 1` parents, at
/// revisions 1 through `n - 1`, all carrying the same `record_id`. Revision 1
/// has none.
///
/// # Why the parents arrive as JSON
///
/// A parent that fails to read is a distinct verdict (`parent_invalid`) from
/// one that is absent or mislinked, so each is read where the walk reaches it.
///
/// # Errors
///
/// [`ChangeAssuranceError::Lineage`] for each rule the chain breaks, and
/// [`ChangeAssuranceError::LineageParent`] when a parent is not a valid record.
pub fn verify_lineage(
    record: &ChangeAssuranceRecord,
    parents: &[JsonValue],
) -> Result<(), ChangeAssuranceError> {
    predecessor_policies(record, parents).map(drop)
}

/// Verify the same-record chain and return its policies in revision order.
pub(crate) fn predecessor_policies(
    record: &ChangeAssuranceRecord,
    parents: &[JsonValue],
) -> Result<Vec<SignedApprovalPolicy>, ChangeAssuranceError> {
    let mut ordered: Vec<&JsonValue> = parents.iter().collect();
    // A parent whose `revision` is not a number has no place in the order. It
    // sorts to the front here; see `DIVERGENCE.md` for why the verdict does
    // not depend on where it lands.
    ordered.sort_by(|left, right| declared_revision(left).total_cmp(&declared_revision(right)));

    if record.revision.is_genesis() {
        if ordered.is_empty() {
            return Ok(Vec::new());
        }
        return Err(ChangeAssuranceError::Lineage {
            failure: LineageFailure::GenesisHasAParent,
        });
    }
    let expected_length = record.revision.get().saturating_sub(1);
    if u64::try_from(ordered.len()).unwrap_or(u64::MAX) != expected_length {
        return Err(ChangeAssuranceError::Lineage {
            failure: LineageFailure::RevisionGap,
        });
    }
    let mut policies = Vec::with_capacity(ordered.len());
    for (index, raw) in ordered.iter().enumerate() {
        let parent =
            read_change_record_json(raw).map_err(|source| ChangeAssuranceError::LineageParent {
                index,
                source: Box::new(source),
            })?;
        if parent.record_id != record.record_id {
            return Err(ChangeAssuranceError::Lineage {
                failure: LineageFailure::CrossRecordParent,
            });
        }
        if u64::try_from(index).unwrap_or(u64::MAX).saturating_add(1) != parent.revision.get() {
            return Err(ChangeAssuranceError::Lineage {
                failure: LineageFailure::RevisionGap,
            });
        }
        policies.push(parent.review_workflow.signed_approval);
    }
    Ok(policies)
}

/// The `revision` a retained parent declares, or zero when it declares none.
fn declared_revision(parent: &JsonValue) -> f64 {
    parent
        .as_object()
        .ok()
        .and_then(|fields| fields.get("revision"))
        .and_then(JsonValue::as_f64)
        .unwrap_or(0.0)
}

/// The verdict a decision history produces, and the event it cites.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DecisionCheck {
    /// The verdict.
    pub outcome: Outcome,
    /// The premises it refused.
    pub reasons: Vec<Reason>,
    /// The event the receipt cites, when exactly one qualified.
    pub event: Option<ReceiptDecisionEvent>,
}

impl DecisionCheck {
    fn refusing(outcome: Outcome, reason: Reason) -> Self {
        Self {
            outcome,
            reasons: vec![reason],
            event: None,
        }
    }
}

/// Check the retained decision history against a single record revision.
///
/// Use [`crate::verify::verify_change_assurance`] to also check its lineage and
/// compare the policies successive revisions record; it does not perform signing or verification.
///
/// Takes the history as JSON rather than as a parsed value because
/// verification distinguishes *absent* (`event_chain_missing`, incomplete) from *present
/// and unreadable* (`event_chain_invalid`, invalid), and a signature taking a
/// parsed history could not express the second.
///
/// Never fails: every refusal is a reason on the verdict, because a decision
/// that cannot be read is a verification result rather than an error.
#[must_use]
pub fn validate_decision(
    record: &ChangeAssuranceRecord,
    record_digest: &str,
    history: Option<&JsonValue>,
) -> DecisionCheck {
    validate_decision_with_policy_check(record, record_digest, history, false)
}

pub(crate) fn validate_decision_with_policy_check(
    record: &ChangeAssuranceRecord,
    record_digest: &str,
    history: Option<&JsonValue>,
    policy_weakened: bool,
) -> DecisionCheck {
    let Some(history) = history else {
        return DecisionCheck::refusing(Outcome::Incomplete, Reason::EventChainMissing);
    };
    let Ok(history) = DecisionHistory::from_json(history) else {
        return DecisionCheck::refusing(Outcome::Invalid, Reason::EventChainInvalid);
    };
    // Events are read in `sequence` order, which must run 1..n with no gap and
    // no repeat.
    if history.in_sequence_order().is_none() {
        return DecisionCheck::refusing(Outcome::Invalid, Reason::EventChainInvalid);
    }
    if history.run_id != record.review_workflow.run_id {
        return DecisionCheck::refusing(Outcome::Invalid, Reason::DecisionMismatch);
    }
    if history.events.is_empty() {
        return DecisionCheck::refusing(Outcome::Incomplete, Reason::DecisionMissing);
    }
    let candidates: Vec<_> = history
        .events
        .iter()
        .filter(|event| event.kind() == Some(DECISION_EVENT_KIND))
        .collect();
    if candidates.is_empty() {
        return DecisionCheck::refusing(Outcome::Incomplete, Reason::DecisionMissing);
    }
    let matching: Vec<_> = candidates
        .iter()
        .filter_map(|event| read_review_event(event))
        .filter(|review| {
            review.payload.record_id.as_str() == record.record_id.as_str()
                && review.payload.revision == record.revision.get()
        })
        .collect();
    // Exactly one candidate, and every candidate qualifying. Two review events
    // on one run is an ambiguity rather than a decision, and the oracle refuses
    // it in both directions.
    let [review] = matching.as_slice() else {
        return DecisionCheck::refusing(Outcome::Invalid, Reason::DecisionMismatch);
    };
    if matching.len() != candidates.len() {
        return DecisionCheck::refusing(Outcome::Invalid, Reason::DecisionMismatch);
    }
    let event = ReceiptDecisionEvent {
        run_id: history.run_id.clone(),
        event_id: review.event_id.clone(),
        sequence: review.sequence,
        recorded_actor: review.recorded_actor.clone(),
        decision: review.payload.decision,
        claimed_approval: None,
    };
    match review.payload.decision {
        ReviewDecision::Rejected => DecisionCheck {
            outcome: Outcome::Invalid,
            reasons: vec![Reason::ReviewRejected],
            event: Some(event),
        },
        ReviewDecision::Revise => DecisionCheck {
            outcome: Outcome::Invalid,
            reasons: vec![Reason::ReviewRevisionRequested],
            event: Some(event),
        },
        ReviewDecision::Approved if policy_weakened => DecisionCheck {
            outcome: Outcome::Invalid,
            reasons: vec![Reason::PolicyWeakened],
            event: Some(event),
        },
        ReviewDecision::Approved => {
            let judged = judge_approval(
                record,
                record_digest,
                review.payload.verified_approval.as_ref(),
            );
            DecisionCheck {
                outcome: judged.outcome,
                reasons: judged.reasons,
                event: Some(ReceiptDecisionEvent {
                    claimed_approval: judged.claimed,
                    ..event
                }),
            }
        }
    }
}
