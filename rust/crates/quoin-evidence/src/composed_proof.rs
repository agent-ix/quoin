// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Producer-admitted QSL planner-pair retention and report projection (FR-030).

use ix_trace_rs::implements;
use serde::Deserialize;
use serde_json::{Map, Value};

use crate::error::EvidenceError;
use crate::paths::{COMPOSED_PROOFS_DIR, assurance_record_path};
use crate::source::EvidenceSource;
use crate::store::codec::{canonical_bytes_of, decode};
use crate::types::{
    ComposedProofDischarge, ComposedProofEvidenceRecord, ComposedProofViewRecord,
    CompositionAdmission, CompositionCurrentness, CompositionObligationMatch,
    StoredAssuranceRecord,
};

const LABEL: &str = "composed-proof record";
const MAX_ID_BYTES: usize = 4096;
const PAIR_FORMAT: &str = "quire.planner-result/v1";
const RECEIPT_FORMAT: &str = "quire.planner-admission/v1";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct RecordInput {
    producer_identity: String,
    source_claim_id: String,
    pair: Value,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AdmissionReceipt {
    format: String,
    pair: Value,
}

/// Publish one pair only after the configured producer admitted that exact pair.
///
/// # Errors
/// Invalid metadata, a malformed pair/receipt, a receipt for different bytes,
/// a conflicting assigned id, or the ordinary canonicalization/store failure.
pub fn write_composed_proof_record<S: EvidenceSource + ?Sized>(
    source: &mut S,
    input: &Value,
    receipt: &Value,
) -> Result<StoredAssuranceRecord<ComposedProofEvidenceRecord>, EvidenceError> {
    let (assigned, input) = split_record_id(input)?;
    let parsed: RecordInput = serde_json::from_value(input)
        .map_err(|error| EvidenceError::invalid(LABEL, error.to_string()))?;
    validate_metadata(&parsed.producer_identity, &parsed.source_claim_id)?;
    validate_pair_shape(&parsed.pair)?;
    validate_admission_receipt(&parsed.pair, receipt)?;
    let record_id = assigned.unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    if !crate::assurance_records::is_record_id(&record_id) {
        return Err(EvidenceError::invalid(LABEL, "recordId: must be a UUID"));
    }
    let record = ComposedProofEvidenceRecord {
        record_id: record_id.clone(),
        producer_identity: parsed.producer_identity,
        source_claim_id: parsed.source_claim_id,
        pair: parsed.pair,
    };
    let path = assurance_record_path(COMPOSED_PROOFS_DIR, &record_id);
    let bytes = canonical_bytes_of(LABEL, &record)?;
    let created = source.publish(&path, &bytes)?;
    Ok(StoredAssuranceRecord {
        record,
        path,
        created,
    })
}

/// Check the exact producer-admission receipt for one submitted pair.
///
/// # Errors
/// The receipt has unknown/missing fields, the wrong format, or a different pair.
#[implements("FR-030-AC-84")]
pub fn validate_admission_receipt(pair: &Value, value: &Value) -> Result<(), EvidenceError> {
    let receipt: AdmissionReceipt = serde_json::from_value(value.clone())
        .map_err(|error| EvidenceError::invalid(LABEL, format!("admission receipt: {error}")))?;
    if receipt.format != RECEIPT_FORMAT {
        return Err(EvidenceError::invalid(
            LABEL,
            "admission receipt has an unsupported format",
        ));
    }
    if canonical(&receipt.pair)? != canonical(pair)? {
        return Err(EvidenceError::invalid(
            LABEL,
            "admission receipt pair differs from the submitted pair",
        ));
    }
    Ok(())
}

/// Read retained pairs, rechecking every one with the currently configured producer.
///
/// Records remain visible if the verifier is absent or refuses them, but those
/// rows carry `unavailable` admission and cannot be presented as verified.
#[implements("FR-040-AC-22", "FR-040-AC-23", "FR-040-AC-24", "FR-040-AC-25")]
pub fn read_composed_proof_records<S, F>(
    source: &S,
    obligations: &[String],
    current_requests: &[(String, Value)],
    mut verify: F,
    unreadable: &mut Vec<String>,
) -> Result<Vec<ComposedProofViewRecord>, EvidenceError>
where
    S: EvidenceSource + ?Sized,
    F: FnMut(&Value) -> Result<Value, String>,
{
    let mut names = source.list_files(COMPOSED_PROOFS_DIR)?;
    names.sort();
    let mut rows = Vec::new();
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
        let record = match decode_record(&path, &text) {
            Ok(record) if record.record_id == record_id => record,
            Ok(_) | Err(_) => {
                unreadable.push(path);
                continue;
            }
        };
        let admission_detail = verify(&record.pair).err();
        let admission = if admission_detail.is_none() {
            CompositionAdmission::Verified
        } else {
            CompositionAdmission::Unavailable
        };
        let matching_requests = current_requests
            .iter()
            .filter(|(source_claim_id, _)| source_claim_id == &record.source_claim_id)
            .collect::<Vec<_>>();
        let currentness = match matching_requests.as_slice() {
            [(.., request)] => {
                if canonical(request)? == canonical(&record.pair["request"])? {
                    CompositionCurrentness::Current
                } else {
                    CompositionCurrentness::Stale
                }
            }
            _ => CompositionCurrentness::Unavailable,
        };
        let matching_obligations = obligations
            .iter()
            .filter(|id| *id == &record.source_claim_id)
            .count();
        let obligation_match = match matching_obligations {
            0 => CompositionObligationMatch::Unmatched,
            1 => CompositionObligationMatch::Matched,
            _ => CompositionObligationMatch::Ambiguous,
        };
        let discharges = if admission == CompositionAdmission::Verified {
            project_discharges(&record.pair)
        } else {
            Vec::new()
        };
        rows.push(ComposedProofViewRecord {
            record,
            admission,
            currentness,
            obligation_match,
            admission_detail,
            discharges,
        });
    }
    Ok(rows)
}

/// Resolve producer-emitted discharge rows for presentation only.
///
/// Admission is the producer's responsibility. This projection performs only
/// bounded array lookups and preserves referenced values without presenting a
/// request proposal as an emitted result discharge or judging its semantics.
#[implements("FR-040-AC-22", "FR-040-AC-27")]
fn project_discharges(pair: &Value) -> Vec<ComposedProofDischarge> {
    let request = &pair["request"];
    let result = &pair["result"];
    let actual = result["discharge"]["discharges"]
        .as_array()
        .map_or(&[][..], Vec::as_slice);
    let slots = request["slots"].as_array().map_or(&[][..], Vec::as_slice);
    let guarantees = request["guarantees"]
        .as_array()
        .map_or(&[][..], Vec::as_slice);
    let result_slots = result["slots"].as_array().map_or(&[][..], Vec::as_slice);
    let external_assumptions = result["discharge"]["environment"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let fairness = result["discharge"]["fairness"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    actual
        .iter()
        .filter_map(|discharge| {
            let slot = discharge.get("slot")?.as_u64()?;
            let by = discharge.get("by")?;
            let guarantee_index = by.get("guarantee")?.as_u64()?;
            let slot_index = usize::try_from(slot).ok()?;
            let guarantee_index_usize = usize::try_from(guarantee_index).ok()?;
            let slot_record = slots.get(slot_index)?.clone();
            let guarantee = guarantees.get(guarantee_index_usize)?;
            let guarantee_request = guarantee.get("request");
            let claim = guarantee_request.and_then(|value| value.get("claim"));
            let result_value = guarantee.get("result");
            Some(ComposedProofDischarge {
                slot,
                slot_record,
                guarantee_index,
                producer_request_index: guarantee_request
                    .and_then(|value| value.get("request_index"))
                    .and_then(Value::as_u64),
                producer_claim_identity: claim.and_then(|value| value.get("node")).cloned(),
                subject: guarantee_request
                    .and_then(|value| value.pointer("/temporal/subject"))
                    .or_else(|| guarantee_request.and_then(|value| value.get("subject")))
                    .or_else(|| guarantee_request.and_then(|value| value.get("item")))
                    .cloned(),
                conclusion: claim.cloned(),
                external_assumptions: external_assumptions.clone(),
                fairness: fairness.clone(),
                outcome: result_value
                    .and_then(|value| value.get("result"))
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                certification: result_value
                    .and_then(|value| value.get("certification"))
                    .cloned(),
                extent: guarantee_request
                    .and_then(|value| value.get("extent"))
                    .cloned(),
                slot_result: result_slots
                    .iter()
                    .find(|slot_result| {
                        slot_result.get("slot").and_then(Value::as_u64) == Some(slot)
                    })
                    .cloned(),
            })
        })
        .collect()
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
    validate_metadata(&record.producer_identity, &record.source_claim_id).map_err(|error| {
        EvidenceError::StoreRead {
            path: path.to_owned(),
            detail: error.to_string(),
        }
    })?;
    validate_pair_shape(&record.pair).map_err(|error| EvidenceError::StoreRead {
        path: path.to_owned(),
        detail: error.to_string(),
    })?;
    Ok(record)
}

fn validate_pair_shape(pair: &Value) -> Result<(), EvidenceError> {
    let Some(object) = pair.as_object() else {
        return Err(EvidenceError::invalid(LABEL, "pair: must be an object"));
    };
    exact_keys(object, &["format", "request", "result"], "pair")?;
    if object.get("format").and_then(Value::as_str) != Some(PAIR_FORMAT) {
        return Err(EvidenceError::invalid(LABEL, "pair: unsupported format"));
    }
    if !object.get("request").is_some_and(Value::is_object)
        || !object.get("result").is_some_and(Value::is_object)
    {
        return Err(EvidenceError::invalid(
            LABEL,
            "pair: request and result must be objects",
        ));
    }
    Ok(())
}

fn exact_keys(
    object: &Map<String, Value>,
    required: &[&str],
    label: &str,
) -> Result<(), EvidenceError> {
    if object.len() != required.len() || required.iter().any(|key| !object.contains_key(*key)) {
        return Err(EvidenceError::invalid(
            LABEL,
            format!("{label}: must contain exactly {}", required.join(", ")),
        ));
    }
    Ok(())
}

fn validate_metadata(producer: &str, source_claim: &str) -> Result<(), EvidenceError> {
    for (name, value) in [
        ("producerIdentity", producer),
        ("sourceClaimId", source_claim),
    ] {
        if value.is_empty() || value.len() > MAX_ID_BYTES {
            return Err(EvidenceError::invalid(
                LABEL,
                format!("{name}: must be 1 to {MAX_ID_BYTES} bytes"),
            ));
        }
    }
    Ok(())
}

fn split_record_id(input: &Value) -> Result<(Option<String>, Value), EvidenceError> {
    let Some(object) = input.as_object() else {
        return Err(EvidenceError::invalid(LABEL, "input: must be an object"));
    };
    let mut rest = object.clone();
    let assigned = match rest.remove("recordId") {
        None => None,
        Some(value) => match value.as_str() {
            Some(value) if crate::assurance_records::is_record_id(value) => Some(value.to_owned()),
            _ => return Err(EvidenceError::invalid(LABEL, "recordId: must be a UUID")),
        },
    };
    Ok((assigned, Value::Object(rest)))
}

fn canonical(value: &Value) -> Result<Vec<u8>, EvidenceError> {
    let text = serde_json::to_string(value)
        .map_err(|error| EvidenceError::invalid(LABEL, error.to_string()))?;
    let parsed = quoin_store::parse_strict_json_str(&text)
        .map_err(|error| EvidenceError::invalid(LABEL, error.to_string()))?;
    quoin_store::canonical_bytes(&parsed)
        .map_err(|error| EvidenceError::invalid(LABEL, error.to_string()))
}

#[cfg(test)]
#[allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "test fixtures may panic"
)]
mod tests {
    use super::{read_composed_proof_records, write_composed_proof_record};
    use crate::source::MemoryEvidence;
    use ix_trace_rs::trace;
    use serde_json::{Value, json};

    const RECORD_ID: &str = "123e4567-e89b-12d3-a456-426614174000";

    fn pair() -> Value {
        json!({
            "format":"quire.planner-result/v1",
            "request":{"package":"producer@1","format":"filament.planner-settlement/v1"},
            "result":{"format":"filament.planner-result/v1","value":"inconclusive"}
        })
    }

    fn pair_with_discharge() -> Value {
        let mut value = pair();
        value["request"]["discharges"] = json!([{"slot":0,"guarantee":0}]);
        value["request"]["slots"] = json!([{"role":"premise","identity":"external-slot"}]);
        value["request"]["guarantees"] = json!([{
            "request": {
                "request_index": 7,
                "claim": {"node":{"package":"producer@1","path":["claim","count"]}},
                "temporal":{"subject":{"identity":"producer subject"}},
                "extent":{"classification":"bounded"}
            },
            "result":{"result":"proved","certification":"certified"}
        }]);
        value["result"]["slots"] = json!([{"slot":0,"value":"proved"}]);
        value["result"]["discharge"] = json!({
            "environment":[{"assumption":"external premise"}],
            "fairness":[{"kind":"weak","operation":"send"}],
            "discharges":[{"slot":0,"by":{"guarantee":0,"slot":0}}]
        });
        value
    }

    #[trace("FR-040-AC-22", "FR-040-AC-27")]
    #[test]
    fn report_does_not_project_a_requested_but_unemitted_discharge() {
        let mut pair = pair_with_discharge();
        pair["result"]["discharge"]["discharges"] = json!([]);
        assert!(super::project_discharges(&pair).is_empty());
        pair["result"]["discharge"]["discharges"] = json!([{"slot":0,"by":{"slot":0}}]);
        assert!(super::project_discharges(&pair).is_empty());
    }

    fn input() -> Value {
        json!({
            "recordId":RECORD_ID,
            "producerIdentity":"qsl-producer",
            "sourceClaimId":"FR-1061-AC-1",
            "pair":pair()
        })
    }

    fn receipt(pair: Value) -> Value {
        json!({"format":"quire.planner-admission/v1","pair":pair})
    }

    #[trace("FR-030-AC-83", "FR-030-AC-84", "FR-030-AC-85", "FR-030-AC-86")]
    #[test]
    fn writes_only_a_pair_bound_to_the_exact_producer_receipt() {
        let mut store = MemoryEvidence::new();
        let original = input();
        let saved = write_composed_proof_record(&mut store, &original, &receipt(pair()))
            .expect("the exact producer receipt admits the pair");
        assert!(saved.created);
        assert_eq!(saved.path, format!("composed-proofs/{RECORD_ID}.json"));
        assert_eq!(saved.record.pair, original["pair"]);

        let replay = write_composed_proof_record(&mut store, &original, &receipt(pair()))
            .expect("an identical replay is idempotent");
        assert!(!replay.created);
        let mut changed = pair();
        changed["result"]["value"] = json!("refuted");
        assert!(write_composed_proof_record(&mut store, &original, &receipt(changed)).is_err());
        assert!(
            write_composed_proof_record(&mut store, &original, &json!({"format":"wrong"})).is_err()
        );
    }

    #[trace("FR-030-AC-87", "FR-040-AC-23", "FR-040-AC-24")]
    #[test]
    fn report_rechecks_admission_and_keeps_freshness_and_mapping_separate() {
        let mut store = MemoryEvidence::new();
        let original = input();
        let _saved = write_composed_proof_record(&mut store, &original, &receipt(pair()))
            .expect("pair is admitted");
        let mut unreadable = Vec::new();
        let rows = read_composed_proof_records(
            &store,
            &["FR-1061-AC-1".to_owned()],
            &[("FR-1061-AC-1".to_owned(), pair()["request"].clone())],
            |_| Ok(receipt(pair())),
            &mut unreadable,
        )
        .expect("report reads the store");
        assert_eq!(rows.len(), 1);
        assert_eq!(
            rows[0].admission,
            crate::types::CompositionAdmission::Verified
        );
        assert_eq!(
            rows[0].currentness,
            crate::types::CompositionCurrentness::Current
        );
        assert_eq!(
            rows[0].obligation_match,
            crate::types::CompositionObligationMatch::Matched
        );

        let mut changed_request = pair()["request"].clone();
        changed_request["package"] = json!("producer@2");
        let stale = read_composed_proof_records(
            &store,
            &["FR-1061-AC-1".to_owned(), "FR-1061-AC-1".to_owned()],
            &[("FR-1061-AC-1".to_owned(), changed_request)],
            |_| Ok(receipt(pair())),
            &mut unreadable,
        )
        .expect("changed request and duplicate obligation ids remain reportable");
        assert_eq!(
            stale[0].currentness,
            crate::types::CompositionCurrentness::Stale
        );
        assert_eq!(stale[0].record.pair["result"], original["pair"]["result"]);
        assert_eq!(
            stale[0].obligation_match,
            crate::types::CompositionObligationMatch::Ambiguous
        );

        let unavailable = read_composed_proof_records(
            &store,
            &[],
            &[],
            |_| Err("verifier unavailable".to_owned()),
            &mut unreadable,
        )
        .expect("a missing verifier leaves the record visible");
        assert_eq!(
            unavailable[0].admission,
            crate::types::CompositionAdmission::Unavailable
        );
        assert_eq!(
            unavailable[0].obligation_match,
            crate::types::CompositionObligationMatch::Unmatched
        );
    }

    #[trace("FR-040-AC-22", "FR-040-AC-27")]
    #[test]
    fn report_resolves_the_guarantee_and_preserves_discharge_facts() {
        let mut store = MemoryEvidence::new();
        let mut input = input();
        input["pair"] = pair_with_discharge();
        let exact_pair = input["pair"].clone();
        let _saved = write_composed_proof_record(&mut store, &input, &receipt(exact_pair.clone()))
            .expect("the producer receipt admits the exact fixture pair");
        let rows = read_composed_proof_records(
            &store,
            &["FR-1061-AC-1".to_owned()],
            &[],
            |_| Ok(receipt(exact_pair.clone())),
            &mut Vec::new(),
        )
        .expect("verified report projects its discharge");
        let discharge = &rows[0].discharges[0];
        assert_eq!(discharge.slot, 0);
        assert_eq!(discharge.slot_record["role"], "premise");
        assert_eq!(discharge.producer_request_index, Some(7));
        assert_eq!(
            discharge.subject.as_ref().expect("subject is retained")["identity"],
            "producer subject"
        );
        assert_eq!(
            discharge
                .producer_claim_identity
                .as_ref()
                .expect("claim identity is retained")["package"],
            "producer@1"
        );
        assert_eq!(discharge.outcome.as_deref(), Some("proved"));
        assert_eq!(
            discharge
                .certification
                .as_ref()
                .expect("certification is retained"),
            "certified"
        );
        assert_eq!(
            discharge.external_assumptions[0]["assumption"],
            "external premise"
        );
        assert_eq!(discharge.fairness[0]["kind"], "weak");
        assert_eq!(
            discharge
                .slot_result
                .as_ref()
                .expect("slot result is retained")["slot"],
            0
        );
    }
}
