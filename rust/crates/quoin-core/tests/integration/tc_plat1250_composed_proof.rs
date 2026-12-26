// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Opt-in cross-repository proof of a real QSL producer pair through Quoin.

use std::path::PathBuf;
use std::process::Command;

use ix_trace_rs::trace;
use quoin_core::runtime::{RuntimeSettings, dispatch};
use serde_json::Value;

/// Invoke the real producer only in this explicitly selected ignored test.
#[trace(
    "FR-030-AC-83",
    "FR-030-AC-84",
    "FR-030-AC-85",
    "FR-040-AC-22",
    "FR-040-AC-23",
    "FR-040-AC-24",
    "FR-040-AC-27"
)]
#[test]
#[ignore = "requires the staged FSL producer verifier"]
fn tc_plat1250_real_producer_pair_is_admitted_retained_and_projected() {
    let verifier = std::env::var_os("PLAT_1250_PRODUCER_VERIFIER")
        .expect("ignored integration requires PLAT_1250_PRODUCER_VERIFIER");
    let verifier = PathBuf::from(verifier);
    assert!(
        verifier.is_file(),
        "PLAT_1250_PRODUCER_VERIFIER selected a missing executable: {}",
        verifier.display()
    );
    let emitted = Command::new(&verifier)
        .output()
        .expect("the selected producer emits its reference pair");
    assert!(
        emitted.status.success(),
        "producer fixture failed: {}",
        String::from_utf8_lossy(&emitted.stderr)
    );
    let pair: Value =
        serde_json::from_slice(&emitted.stdout).expect("the producer emits a JSON planner pair");
    let request = pair.get("request").expect("pair has its request").clone();
    let repo = tempfile::tempdir().expect("the test owns its evidence store");
    let settings = RuntimeSettings {
        composed_proof_verifier: Some(verifier),
        ..RuntimeSettings::default()
    };

    let links = pair["request"]["discharges"]
        .as_array()
        .expect("producer request carries discharge links");
    let guarantees = pair["request"]["guarantees"]
        .as_array()
        .expect("producer request carries guarantee records");
    assert!(!links.is_empty(), "reference pair has a discharge link");
    assert!(
        guarantees.len() >= 2,
        "reference has an in-range alternate guarantee"
    );
    let original_index = links[0]["guarantee"]
        .as_u64()
        .expect("guarantee index is an integer");
    let guarantee_count =
        u64::try_from(guarantees.len()).expect("guarantee count fits the wire index");
    let substitute_index = (original_index + 1) % guarantee_count;
    let mut forged = pair.clone();
    forged["request"]["discharges"][0]["guarantee"] = substitute_index.into();
    let refused = dispatch(
        "evidence.record_composed_proof",
        &serde_json::json!({
            "repo": repo.path(),
            "producer_identity": "fsl-producer-reference",
            "source_claim_id": "FR-030-AC-84",
            "pair": forged,
            "record_id": "123e4567-e89b-12d3-a456-426614174001"
        }),
        &settings,
    );
    assert!(
        refused.is_err(),
        "producer rejects the in-range substitution against the original result"
    );
    assert!(
        !repo
            .path()
            .join("spec/evidence/composed-proofs/123e4567-e89b-12d3-a456-426614174001.json")
            .exists(),
        "in-range substitution publishes no record"
    );

    let result_discharges = pair["result"]["discharge"]["discharges"]
        .as_array()
        .expect("producer result carries discharge rows");
    let guarantee_row = result_discharges
        .iter()
        .position(|row| row.pointer("/by/guarantee").is_some())
        .expect("producer result carries an emitted guarantee reference");
    let result_guarantee_index = result_discharges[guarantee_row]["by"]["guarantee"]
        .as_u64()
        .expect("result guarantee reference is an integer");
    let alternate_guarantee_index = (result_guarantee_index + 1) % guarantee_count;
    let mut wrong_result_reference = pair.clone();
    wrong_result_reference["result"]["discharge"]["discharges"][guarantee_row]["by"]["guarantee"] =
        alternate_guarantee_index.into();
    assert_eq!(wrong_result_reference["request"], pair["request"]);
    assert_eq!(
        wrong_result_reference["result"]["request"],
        pair["result"]["request"]
    );
    let refused_result_reference = dispatch(
        "evidence.record_composed_proof",
        &serde_json::json!({
            "repo": repo.path(),
            "producer_identity": "fsl-producer-reference",
            "source_claim_id": "FR-030-AC-84",
            "pair": wrong_result_reference,
            "record_id": "123e4567-e89b-12d3-a456-426614174002"
        }),
        &settings,
    )
    .expect_err("producer rejects an in-range emitted result guarantee substitution");
    assert_eq!(
        refused_result_reference.code,
        quoin_core::error::CoreErrorCode::Refused
    );
    assert!(
        refused_result_reference.message.contains("guarantee"),
        "refusal reports the producer's guarantee-reference rejection: {}",
        refused_result_reference.message
    );
    assert!(
        !repo
            .path()
            .join("spec/evidence/composed-proofs/123e4567-e89b-12d3-a456-426614174002.json")
            .exists(),
        "in-range result reference substitution publishes no record"
    );

    let recorded = dispatch(
        "evidence.record_composed_proof",
        &serde_json::json!({
            "repo": repo.path(),
            "producer_identity": "fsl-producer-reference",
            "source_claim_id": "FR-030-AC-83",
            "pair": pair,
            "record_id": "123e4567-e89b-12d3-a456-426614174000"
        }),
        &settings,
    )
    .expect("producer-admitted pair is retained");
    assert!(recorded.outcome.carries_payload());
    let record = recorded.payload.get("record").expect("record is returned");
    assert_eq!(record.get("pair"), Some(&pair));

    let viewed = dispatch(
        "evidence.composed_proofs",
        &serde_json::json!({
            "repo": repo.path(),
            "obligation_ids": ["FR-030-AC-83"],
            "current_requests": [{"source_claim_id":"FR-030-AC-83","request":request}]
        }),
        &settings,
    )
    .expect("inspection rechecks producer admission");
    assert!(viewed.outcome.carries_payload());
    let rows = viewed.payload["records"]
        .as_array()
        .expect("records are listed");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["admission"], "verified");
    assert_eq!(rows[0]["currentness"], "current");
    assert_eq!(rows[0]["obligation_match"], "matched");
    assert_eq!(rows[0]["record"]["pair"], pair);
    let actual_discharges = pair["result"]["discharge"]["discharges"]
        .as_array()
        .expect("producer result carries discharge rows");
    let actual_guarantee_rows = actual_discharges
        .iter()
        .filter(|row| row.pointer("/by/guarantee").is_some())
        .collect::<Vec<_>>();
    let discharges = rows[0]["discharges"]
        .as_array()
        .expect("verified rows expose resolved discharges");
    assert_eq!(discharges.len(), actual_guarantee_rows.len());
    for (projected, actual) in discharges.iter().zip(actual_guarantee_rows) {
        let slot = actual["slot"].as_u64().expect("slot is an integer");
        let guarantee_index = actual["by"]["guarantee"]
            .as_u64()
            .expect("guarantee index is an integer");
        let guarantee_position =
            usize::try_from(guarantee_index).expect("producer guarantee index fits this platform");
        let guarantee = &pair["request"]["guarantees"][guarantee_position];
        assert_eq!(projected["slot"], slot);
        assert_eq!(
            projected["slotRecord"],
            pair["request"]["slots"][slot_position(slot)]
        );
        assert_eq!(projected["guaranteeIndex"], guarantee_index);
        assert_eq!(
            projected["producerRequestIndex"],
            guarantee["request"]["request_index"]
        );
        assert_eq!(
            projected["producerClaimIdentity"],
            guarantee["request"]["claim"]["node"]
        );
        assert_eq!(projected["outcome"], guarantee["result"]["result"]);
        assert_eq!(
            projected["certification"],
            guarantee["result"]["certification"]
        );
        assert_eq!(projected["extent"], guarantee["request"]["extent"]);
        assert_eq!(&projected["slotResult"], result_slot(&pair, slot));
        assert_eq!(
            projected["externalAssumptions"],
            pair["result"]["discharge"]["environment"]
        );
        assert_eq!(
            projected["fairness"],
            pair["result"]["discharge"]["fairness"]
        );
    }
}

fn slot_position(slot: u64) -> usize {
    usize::try_from(slot).expect("producer slot index fits this platform")
}

fn result_slot(pair: &Value, slot: u64) -> &Value {
    pair["result"]["slots"]
        .as_array()
        .expect("producer result carries slots")
        .iter()
        .find(|row| row["slot"].as_u64() == Some(slot))
        .expect("producer result contains the exact slot id")
}
