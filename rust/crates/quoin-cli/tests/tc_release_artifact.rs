// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Local checks over the `release-evidence` artifact of one real tag
//! attestation run (FR-186). The artifact is downloaded by hand and read where
//! it lies; nothing of it is committed. Run with:
//!
//! `QUOIN_RELEASE_EVIDENCE_DIR=<artifact> QUOIN_RELEASE_SUBJECT=<subjects.json>
//! cargo test -p quoin-cli --test tc_release_artifact -- --ignored`
//!
//! The Engineering Assurance check also needs `QUOIN_RELEASE_EA`,
//! `QUOIN_RELEASE_REPOSITORY`, `QUOIN_RELEASE_TAG` and
//! `QUOIN_RELEASE_SIGNER_REF`.

#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::panic,
    reason = "a missing input should name itself"
)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use ix_trace_rs::trace;
use serde_json::{Value, json};

fn variable(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("set {name}"))
}

fn bundle(evidence: &Path) -> Value {
    serde_json::from_slice(
        &fs::read(evidence.join("execution-provenance.dsse.json")).expect("signed bundle"),
    )
    .expect("bundle JSON")
}

fn statement(bundle: &Value) -> Value {
    let payload = bundle["dsseEnvelope"]["payload"].as_str().expect("payload");
    serde_json::from_slice(&STANDARD.decode(payload).expect("base64")).expect("statement")
}

/// The active Test criteria of FR-186 in the signed matrix, derived rather than
/// listed.
fn release_criteria(statement: &Value) -> Vec<String> {
    let ids = statement["predicate"]["testMatrix"]
        .as_array()
        .expect("matrix")
        .iter()
        .flat_map(|row| row["criteria"].as_array().into_iter().flatten())
        .filter(|criterion| {
            criterion["static_status"] != "retired" && criterion["method"] == "Test"
        })
        .filter_map(|criterion| criterion["id"].as_str())
        .filter(|id| id.starts_with("FR-186-"))
        .map(str::to_owned)
        .collect::<Vec<_>>();
    assert!(!ids.is_empty(), "the matrix names no FR-186 Test criterion");
    ids
}

/// Export the Test Result from `evidence` and return its serialized predicate.
fn export(evidence: &Path, provenance: &Path, work: &Path) -> Value {
    let output = work.join("statement.json");
    let result = Command::new(env!("CARGO_BIN_EXE_quoin"))
        .args(["evidence", "export-test-result", "--subject"])
        .arg(variable("QUOIN_RELEASE_SUBJECT"))
        .arg("--execution-provenance")
        .arg(provenance)
        .arg("--output")
        .arg(&output)
        .arg("--evidence-dir")
        .arg(evidence)
        .output()
        .expect("quoin runs");
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    serde_json::from_slice::<Value>(&fs::read(output).expect("statement")).expect("statement JSON")
        ["predicate"]
        .clone()
}

fn lists(predicate: &Value, field: &str, id: &str) -> bool {
    predicate[field]
        .as_array()
        .is_some_and(|tests| tests.iter().any(|test| test == id))
}

#[trace("FR-186-AC-1")]
#[test]
#[ignore = "needs a downloaded release-evidence artifact"]
fn every_release_test_criterion_has_a_passing_binding() {
    let evidence = PathBuf::from(variable("QUOIN_RELEASE_EVIDENCE_DIR"));
    let work = tempfile::tempdir().expect("work directory");
    let predicate = export(
        &evidence,
        &evidence.join("execution-provenance.dsse.json"),
        work.path(),
    );
    for id in release_criteria(&statement(&bundle(&evidence))) {
        assert!(lists(&predicate, "passedTests", &id), "{id}: {predicate}");
    }
}

#[trace("FR-186-AC-8")]
#[test]
#[ignore = "needs a downloaded release-evidence artifact"]
fn a_null_run_digest_exports_a_failed_result() {
    let evidence = PathBuf::from(variable("QUOIN_RELEASE_EVIDENCE_DIR"));
    let work = tempfile::tempdir().expect("work directory");
    // Quoin reads an already-authenticated bundle, so the null digest is
    // written into a copy of the real payload.
    let mut copy = bundle(&evidence);
    let mut rewritten = statement(&copy);
    rewritten["predicate"]["runs"][0]["sha256"] = Value::Null;
    copy["dsseEnvelope"]["payload"] = json!(STANDARD.encode(rewritten.to_string()));
    let provenance = work.path().join("provenance.json");
    fs::write(&provenance, copy.to_string()).expect("provenance");
    let predicate = export(&evidence, &provenance, work.path());
    assert_eq!(predicate["result"], "FAILED", "{predicate}");
}

fn verify(bundle_path: &Path, tag: &str, work: &Path) -> bool {
    let evidence = PathBuf::from(variable("QUOIN_RELEASE_EVIDENCE_DIR"));
    let output = quoin_core::runtime::engineering_assurance_call(
        Path::new(&variable("QUOIN_RELEASE_EA")),
        "release-evidence-verify",
        &json!({
            "protocol": "engineering-assurance.release-evidence-verify-request/v1",
            "repository": variable("QUOIN_RELEASE_REPOSITORY"),
            "github_repository": "agent-ix/quoin",
            "base_branch": "main",
            "signer_repository": "agent-ix/engineering-assurance",
            "signer_workflow_path": ".github/workflows/release-attestation.yml",
            "signer_ref": variable("QUOIN_RELEASE_SIGNER_REF"),
            "tag": tag,
            "commit": statement(&bundle(&evidence))["predicate"]["sourceRevision"],
            "bundle_path": bundle_path,
            "subject_path": variable("QUOIN_RELEASE_SUBJECT"),
            "verified_bundle_path": work.join("verified.json"),
        }),
    )
    .expect("Engineering Assurance runs");
    output.status.success()
        && serde_json::from_slice::<Value>(&output.stdout)
            .is_ok_and(|result| result["status"] == "verified")
}

#[trace("FR-186-AC-6")]
#[test]
#[ignore = "needs a downloaded release-evidence artifact and Engineering Assurance"]
fn engineering_assurance_accepts_only_the_signed_bytes_for_their_tag() {
    let evidence = PathBuf::from(variable("QUOIN_RELEASE_EVIDENCE_DIR"));
    let signed = evidence.join("execution-provenance.dsse.json");
    let tag = variable("QUOIN_RELEASE_TAG");
    let work = tempfile::tempdir().expect("work directory");
    assert!(verify(&signed, &tag, work.path()));

    let mut tampered = bundle(&evidence);
    let mut payload = STANDARD
        .decode(
            tampered["dsseEnvelope"]["payload"]
                .as_str()
                .expect("payload"),
        )
        .expect("base64");
    let last = payload.len() - 2;
    payload[last] ^= 1;
    tampered["dsseEnvelope"]["payload"] = json!(STANDARD.encode(payload));
    let tampered_path = work.path().join("tampered.json");
    fs::write(&tampered_path, tampered.to_string()).expect("tampered bundle");
    assert!(!verify(&tampered_path, &tag, work.path()));

    assert!(!verify(&signed, &format!("{tag}-other"), work.path()));
}
