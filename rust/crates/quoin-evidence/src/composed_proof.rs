// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! QSL planner-pair intake and projection (FR-030).

use ix_trace_rs::implements;
use serde::Deserialize;
use serde_json::Value;

use crate::error::EvidenceError;
use crate::paths::{COMPOSED_PROOFS_DIR, assurance_record_path};
use crate::source::EvidenceSource;
use crate::store::codec::{canonical_bytes_of, decode};
use crate::types::{
    ComposedProofEvidenceRecord, CompositionCurrentness, NativeCompositionEvidence,
};
use fsl_replay::planner::{PairFreshness, PlannerResultPair};

const RECORD_LABEL: &str = "composed-proof record";
const MAX_ID_BYTES: usize = 4096;

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct ComposedProofRecordInput {
    producer_identity: String,
    source_claim_id: String,
    pair: Value,
}

/// Validate and append one QSL planner pair to the existing evidence store.
///
/// `recordId` is optional metadata used to make a retry idempotent. It is not
/// added to the QSL-owned pair, whose three members remain unchanged.
///
/// # Errors
///
/// `InvalidRecord` for malformed metadata or a pair rejected by FSL's reader,
/// `RecordIntegrity` when an assigned id already holds different bytes, and
/// the ordinary store or canonicalization errors for publication failures.
#[implements("FR-030-AC-43", "FR-030-AC-44", "FR-030-AC-45", "FR-030-AC-46")]
pub fn write_composed_proof_record<S: EvidenceSource + ?Sized>(
    source: &mut S,
    input: &Value,
) -> Result<crate::types::StoredAssuranceRecord<ComposedProofEvidenceRecord>, EvidenceError> {
    let (assigned, input) = split_record_id(input)?;
    let parsed: ComposedProofRecordInput = serde_json::from_value(input)
        .map_err(|error| EvidenceError::invalid(RECORD_LABEL, error.to_string()))?;
    validate_metadata(&parsed)?;
    let pair = PlannerResultPair::read(parsed.pair)
        .map_err(|error| EvidenceError::invalid(RECORD_LABEL, error.to_string()))?;
    let record_id = assigned.unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    if !crate::assurance_records::is_record_id(&record_id) {
        return Err(EvidenceError::invalid(
            RECORD_LABEL,
            "recordId: must be a UUID",
        ));
    }
    let record = ComposedProofEvidenceRecord {
        record_id: record_id.clone(),
        producer_identity: parsed.producer_identity,
        source_claim_id: parsed.source_claim_id,
        pair: pair.to_wire(),
    };
    let path = assurance_record_path(COMPOSED_PROOFS_DIR, &record_id);
    let bytes = canonical_bytes_of(RECORD_LABEL, &record)?;
    let created = source.publish(&path, &bytes)?;
    Ok(crate::types::StoredAssuranceRecord {
        record,
        path,
        created,
    })
}

/// Read all retained pairs in record-id order, naming records that cannot be
/// decoded or that no longer satisfy the FSL pair contract.
#[implements("FR-030-AC-43", "FR-030-AC-45", "FR-030-AC-47")]
pub fn read_composed_proof_records<S: EvidenceSource + ?Sized>(
    source: &S,
    unreadable: &mut Vec<String>,
) -> Result<Vec<ComposedProofEvidenceRecord>, EvidenceError> {
    let mut names = source.list_files(COMPOSED_PROOFS_DIR)?;
    names.sort();
    let mut records = Vec::new();
    for name in names {
        let Some(record_id) = name.strip_suffix(".json") else {
            continue;
        };
        if !crate::assurance_records::is_record_id(record_id) {
            continue;
        }
        let path = assurance_record_path(COMPOSED_PROOFS_DIR, record_id);
        let Some(text) = source.read(&path)? else {
            unreadable.push(path);
            continue;
        };
        let record = decode_record(&path, &text);
        match record {
            Ok(record) if record.record_id == record_id => records.push(record),
            Ok(_) | Err(_) => unreadable.push(path),
        }
    }
    Ok(records)
}

/// Project a retained record into the native case model using FSL's exact
/// request comparison. No settlement or theorem evaluation occurs here.
#[implements("FR-040-AC-22", "FR-040-AC-23")]
pub fn project_native_composition_evidence(
    record: ComposedProofEvidenceRecord,
    current_request: Option<&Value>,
) -> Result<NativeCompositionEvidence, EvidenceError> {
    let pair = PlannerResultPair::read(record.pair.clone())
        .map_err(|error| EvidenceError::invalid(RECORD_LABEL, error.to_string()))?;
    let currentness = match pair
        .freshness(current_request)
        .map_err(|error| EvidenceError::invalid(RECORD_LABEL, error.to_string()))?
    {
        PairFreshness::Current => CompositionCurrentness::Current,
        PairFreshness::Stale => CompositionCurrentness::Stale,
        PairFreshness::Unavailable => CompositionCurrentness::Unavailable,
    };
    Ok(NativeCompositionEvidence {
        record,
        currentness,
    })
}

fn validate_metadata(input: &ComposedProofRecordInput) -> Result<(), EvidenceError> {
    for (name, value) in [
        ("producerIdentity", input.producer_identity.as_str()),
        ("sourceClaimId", input.source_claim_id.as_str()),
    ] {
        if value.is_empty() || value.len() > MAX_ID_BYTES {
            return Err(EvidenceError::invalid(
                RECORD_LABEL,
                format!("{name}: must be 1 to {MAX_ID_BYTES} bytes"),
            ));
        }
    }
    Ok(())
}

fn split_record_id(input: &Value) -> Result<(Option<String>, Value), EvidenceError> {
    let Some(object) = input.as_object() else {
        return Err(EvidenceError::invalid(
            RECORD_LABEL,
            "input: must be an object",
        ));
    };
    let mut rest = object.clone();
    let assigned = match rest.remove("recordId") {
        None => None,
        Some(value) => match value.as_str() {
            Some(value) if crate::assurance_records::is_record_id(value) => Some(value.to_owned()),
            _ => {
                return Err(EvidenceError::invalid(
                    RECORD_LABEL,
                    "recordId: must be a UUID",
                ));
            }
        },
    };
    Ok((assigned, Value::Object(rest)))
}

fn decode_record(path: &str, text: &str) -> Result<ComposedProofEvidenceRecord, EvidenceError> {
    let strict =
        quoin_store::parse_strict_json_str(text).map_err(|error| EvidenceError::StoreRead {
            path: path.to_owned(),
            detail: error.to_string(),
        })?;
    let normalized =
        quoin_store::canonical_json(&strict).map_err(|error| EvidenceError::StoreRead {
            path: path.to_owned(),
            detail: error.to_string(),
        })?;
    let record: ComposedProofEvidenceRecord = decode(path, &normalized)?;
    validate_metadata(&ComposedProofRecordInput {
        producer_identity: record.producer_identity.clone(),
        source_claim_id: record.source_claim_id.clone(),
        pair: record.pair.clone(),
    })
    .map_err(|error| EvidenceError::StoreRead {
        path: path.to_owned(),
        detail: error.to_string(),
    })?;
    PlannerResultPair::read(record.pair.clone()).map_err(|error| EvidenceError::StoreRead {
        path: path.to_owned(),
        detail: error.to_string(),
    })?;
    Ok(record)
}

#[cfg(test)]
#[allow(clippy::expect_used, reason = "test fixtures may panic")]
mod tests {
    use super::{read_composed_proof_records, write_composed_proof_record};
    use crate::source::{EvidenceSource, MemoryEvidence};
    use ix_trace_rs::trace;
    use serde_json::{Value, json};

    const RECORD_ID: &str = "123e4567-e89b-12d3-a456-426614174000";

    fn input() -> Value {
        json!({
            "recordId":RECORD_ID,
            "producerIdentity":"qsl-producer",
            "sourceClaimId":"FR-1061-AC-1",
            "pair":{
                "format":"quire.planner-result/v1",
                "request":{
                    "format":"filament.planner-settlement/v1",
                    "package":"producer@1",
                    "item":{"role":"unit","node":{}},
                    "slots":[]
                },
                "result":{
                    "format":"filament.planner-result/v1",
                    "item":{"role":"unit","node":{}},
                    "value":"inconclusive",
                    "basis":"unsettled",
                    "cause":{"type":"undecided-successor"},
                    "slots":[]
                }
            }
        })
    }

    #[trace("FR-030-AC-43", "FR-030-AC-45", "FR-030-AC-46", "FR-030-AC-47")]
    #[test]
    fn retains_the_exact_pair_in_the_existing_append_only_store() {
        let mut store = MemoryEvidence::new();
        let original = input();
        let first = write_composed_proof_record(&mut store, &original).expect("pair is readable");
        assert!(first.created);
        assert_eq!(first.path, format!("composed-proofs/{RECORD_ID}.json"));
        assert_eq!(first.record.pair, original["pair"]);

        let replay =
            write_composed_proof_record(&mut store, &original).expect("replay is accepted");
        assert!(!replay.created);
        let mut changed_identity = original.clone();
        changed_identity["producerIdentity"] = json!("another-producer");
        assert!(write_composed_proof_record(&mut store, &changed_identity).is_err());

        let unreadable_path = "composed-proofs/123e4567-e89b-12d3-a456-426614174001.json";
        store
            .write(unreadable_path, b"not json")
            .expect("unreadable record is seeded");
        let deleted = crate::store::gc(&mut store, false, &mut Vec::new()).expect("gc completes");
        assert!(
            !deleted
                .iter()
                .any(|path| path.starts_with("composed-proofs/"))
        );
        assert!(
            store
                .read(unreadable_path)
                .expect("record remains")
                .is_some()
        );

        let mut unreadable = Vec::new();
        let records = read_composed_proof_records(&store, &mut unreadable).expect("store reads");
        assert_eq!(unreadable, [unreadable_path.to_owned()]);
        assert_eq!(records, [first.record]);
        assert_eq!(
            store
                .paths()
                .into_iter()
                .map(str::to_owned)
                .collect::<Vec<_>>(),
            [
                format!("composed-proofs/{RECORD_ID}.json"),
                unreadable_path.to_owned()
            ]
        );
    }

    #[trace("FR-030-AC-44")]
    #[test]
    fn rejects_an_envelope_outside_the_three_member_qsl_contract_without_publishing() {
        let mut store = MemoryEvidence::new();
        let mut forged = input();
        forged["pair"]["digest"] = json!("invented");
        assert!(write_composed_proof_record(&mut store, &forged).is_err());
        assert!(store.paths().is_empty());
    }
}
