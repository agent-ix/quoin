// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! The identity-addressed contract of FR-063, FR-064 and FR-065: records by
//! `(record_id, revision)`, attestations by `attestation_id`, decision events
//! by `sequence`, receipts re-derived and compared byte for byte.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

#[path = "../common/mod.rs"]
mod common;

use ix_trace_rs::trace;
use quoin_change_assurance::attestations::{attestation_bytes, read_attestation_json};
use quoin_change_assurance::error::{ChangeAssuranceError, Subject};
use quoin_change_assurance::ids::{AttestationId, RecordId, Revision};
use quoin_change_assurance::intake::memory::MemoryEvidenceStore;
use quoin_change_assurance::intake::{
    EvidenceStore, Published, intake_attestation, read_attestation, read_change_record,
    write_change_record,
};
use quoin_change_assurance::model::outcome::{Outcome, Reason};
use quoin_change_assurance::records::{prepare_change_record, record_bytes};
use quoin_store::JsonValue;

use self::common::{
    OUTPUT, attestation_text, base_input, event_text, history, json, record_text,
    verify_change_assurance, verify_receipt,
};

/// An undeclared member - a `digest` among them - is refused, on a record and
/// on an attestation.
#[trace("FR-063-AC-1")]
#[test]
fn tc_455_001_a_digest_member_is_refused() {
    let mut record = json(&record_text()).as_object().unwrap().clone();
    record.set("digest", JsonValue::string("a".repeat(64)));
    assert!(prepare_change_record(&JsonValue::Object(record)).is_err());

    let mut attestation = json(&attestation_text()).as_object().unwrap().clone();
    attestation.set("digest", JsonValue::string("a".repeat(64)));
    assert!(read_attestation_json(&JsonValue::Object(attestation)).is_err());
}

/// A record is retained at `(record_id, revision)` and read back from there;
/// rewriting the same bytes is idempotent, different bytes are a collision.
#[trace("FR-063-AC-1")]
#[test]
fn tc_455_002_records_are_addressed_by_identity_and_revision() {
    let record = prepare_change_record(&json(&record_text())).unwrap();
    let mut store = MemoryEvidenceStore::new();
    assert_eq!(
        write_change_record(&mut store, &record).unwrap(),
        Published::Retained
    );
    assert_eq!(
        write_change_record(&mut store, &record).unwrap(),
        Published::AlreadyRetained
    );
    let id = RecordId::parse("change-1", Subject::Record, "record_id").unwrap();
    let revision = Revision::new(1, Subject::Record, "revision").unwrap();
    assert_eq!(
        read_change_record(&store, &id, revision).unwrap(),
        Some(record.clone())
    );

    let mut changed = json(&record_text()).as_object().unwrap().clone();
    changed.set("impact_snapshot", {
        let mut impact = changed
            .get("impact_snapshot")
            .unwrap()
            .as_object()
            .unwrap()
            .clone();
        impact.set("revision", JsonValue::string("2"));
        JsonValue::Object(impact)
    });
    let changed = prepare_change_record(&JsonValue::Object(changed)).unwrap();
    assert!(matches!(
        write_change_record(&mut store, &changed),
        Err(ChangeAssuranceError::ContentCollision { .. })
    ));
}

/// A retained record and a retained attestation read back and re-serialize to
/// the bytes the store holds, under the identities they were retained by.
#[trace("NFR-025-AC-3", "NFR-025-M-2")]
#[test]
fn retained_records_and_attestations_reserialize_byte_identically() {
    let mut store = MemoryEvidenceStore::new();
    let record = prepare_change_record(&json(&record_text())).unwrap();
    write_change_record(&mut store, &record).unwrap();
    let id = RecordId::parse("change-1", Subject::Record, "record_id").unwrap();
    let revision = Revision::new(1, Subject::Record, "revision").unwrap();
    let stored = store.record(&id, revision).unwrap().unwrap();
    let read = read_change_record(&store, &id, revision).unwrap().unwrap();
    assert_eq!(record_bytes(&read).unwrap(), stored);

    intake_attestation(&mut store, attestation_text().as_bytes(), OUTPUT).unwrap();
    let id = AttestationId::parse("att-1", Subject::Attestation, "attestation_id").unwrap();
    let stored = store.attestation(&id).unwrap().unwrap();
    let (attestation, output) = read_attestation(&store, &id).unwrap().unwrap();
    assert_eq!(attestation_bytes(&attestation).unwrap(), stored.attestation);
    assert_eq!(output, OUTPUT);
}

/// Everything agreeing verifies `valid` with no reasons, and the receipt is
/// re-derived byte for byte; a receipt that differs is refused.
#[trace("FR-065-AC-1")]
#[test]
fn tc_455_003_a_receipt_is_re_derived_and_compared_byte_for_byte() {
    let input = base_input();
    let receipt = verify_change_assurance(&input).unwrap();
    assert_eq!(receipt.outcome, Outcome::Valid);
    assert_eq!(receipt.reasons, Vec::new());
    let stored = receipt.to_json().unwrap();
    assert_eq!(verify_receipt(&stored, &input).unwrap(), receipt);

    let mut tampered = stored.as_object().unwrap().clone();
    tampered.set("candidate_revision", JsonValue::string("candidate-2"));
    assert!(matches!(
        verify_receipt(&JsonValue::Object(tampered), &input),
        Err(ChangeAssuranceError::ReceiptMismatch)
    ));
}

/// Decision events are read in `sequence` order; a gap or a repeat is an
/// invalid history, and two matching decisions are a mismatch.
#[trace("FR-065-AC-1")]
#[test]
fn tc_455_004_decision_events_are_ordered_by_sequence() {
    let kind = "change_assurance.review_decided";
    let mut input = base_input();

    input.decision_history = Some(history(&[
        event_text("event-1", 1, "other"),
        event_text("event-2", 3, kind),
    ]));
    let receipt = verify_change_assurance(&input).unwrap();
    assert_eq!(receipt.reasons, vec![Reason::EventChainInvalid]);

    input.decision_history = Some(history(&[
        event_text("event-2", 2, kind),
        event_text("event-1", 1, "other"),
    ]));
    let receipt = verify_change_assurance(&input).unwrap();
    assert_eq!(receipt.outcome, Outcome::Valid);
    assert_eq!(receipt.decision_event.unwrap().sequence, 2);

    input.decision_history = Some(history(&[
        event_text("event-1", 1, kind),
        event_text("event-2", 2, kind),
    ]));
    let receipt = verify_change_assurance(&input).unwrap();
    assert_eq!(receipt.reasons, vec![Reason::DecisionMismatch]);
}

/// Retained output is checked by its declared size alone.
#[trace("FR-065-AC-1")]
#[test]
fn tc_455_005_retained_output_is_checked_by_size() {
    let mut input = base_input();
    input.attestations[0].output = Some(b"short".to_vec());
    let receipt = verify_change_assurance(&input).unwrap();
    assert_eq!(receipt.reasons, vec![Reason::OutputSizeMismatch]);
}

/// Revision 2 with no retained revision 1 has a gap in its lineage.
#[trace("FR-063-AC-1")]
#[test]
fn tc_455_006_a_later_revision_needs_its_predecessor() {
    let mut input = base_input();
    let mut record = json(&record_text()).as_object().unwrap().clone();
    record.set("revision", JsonValue::number(2.0).unwrap());
    input.record = common::retained_record(&JsonValue::Object(record));
    input.record_revision = Revision::new(2, Subject::Record, "revision").unwrap();
    let receipt = verify_change_assurance(&input).unwrap();
    assert!(receipt.reasons.contains(&Reason::RevisionGap));
}
