// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Check the freshly signed release store on the tag producer (FR-186).
//! Replay with `make release-signed-binding-test`, setting QUOIN_RELEASE_EVIDENCE_DIR
//! and QUOIN_RELEASE_REVISION to the downloaded store and expected commit.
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
fn export(evidence: &Path, provenance: &Path, work: &Path, subject: &Path) -> Value {
    let output = work.join("statement.json");
    let result = Command::new(env!("CARGO_BIN_EXE_quoin"))
        .args(["evidence", "export-test-result", "--subject"])
        .arg(subject)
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

fn missing_bindings(statement: &Value, predicate: &Value) -> Vec<String> {
    release_criteria(statement)
        .into_iter()
        .filter(|id| {
            !lists(predicate, "passedTests", id)
                || lists(predicate, "failedTests", id)
                || lists(predicate, "warnedTests", id)
        })
        .collect()
}

// This ordinary suite test provides the AC-1 binding before the producer signs
// its store. The post-signing check below cannot provide its own prerequisite.
#[trace("FR-186-AC-1")]
#[test]
fn release_binding_gate_derives_the_population_and_rejects_incomplete_results() {
    let signed = json!({"predicate":{"testMatrix":[{"criteria":[
        {"id":"FR-186-AC-1","method":"Test","static_status":"tagged"},
        {"id":"FR-186-AC-99","method":"Test","static_status":"untagged"},
        {"id":"FR-186-AC-3","method":"Inspection"},
        {"id":"FR-186-AC-88","method":"Test","static_status":"retired"},
        {"id":"FR-185-AC-1","method":"Test"}
    ]}]}});
    let mut result = json!({"passedTests":["FR-186-AC-1", "FR-186-AC-99"]});
    assert!(missing_bindings(&signed, &result).is_empty());
    result["passedTests"] = json!(["FR-186-AC-1"]);
    assert_eq!(missing_bindings(&signed, &result), ["FR-186-AC-99"]);
    result["failedTests"] = json!(["FR-186-AC-1"]);
    assert_eq!(
        missing_bindings(&signed, &result),
        ["FR-186-AC-1", "FR-186-AC-99"]
    );
}

#[trace("FR-186-AC-1")]
#[test]
#[ignore = "run after the tagged checkout's release tests with make release-binding-test"]
fn every_release_test_criterion_has_a_passing_binding() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let reports = PathBuf::from(variable("QUOIN_RELEASE_REPORTS"));
    let revision = Command::new("git")
        .current_dir(&root)
        .args(["rev-parse", "HEAD"])
        .output()
        .unwrap();
    assert!(revision.status.success());
    let revision = String::from_utf8(revision.stdout).unwrap();
    assert_eq!(revision.trim(), variable("QUOIN_RELEASE_REVISION"));
    let output = Command::new(env!("CARGO_BIN_EXE_quoin"))
        .current_dir(&root)
        .args(["matrix", "--repo", ".", "--json"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let matrix: Value = serde_json::from_slice(&output.stdout).unwrap();
    let rows = &matrix["requirements"];
    let required = release_criteria(&json!({"predicate":{"testMatrix":rows}}));
    let logs = ["quoin-cli", "quoin-workflow-check"].map(|name| {
        (
            name,
            fs::read_to_string(reports.join(format!("{name}.log"))).expect("fresh libtest results"),
        )
    });
    let mut bindings = Vec::new();
    for id in required {
        let criterion = rows
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|row| row["criteria"].as_array().into_iter().flatten())
            .find(|criterion| criterion["id"] == id)
            .unwrap();
        let symbols: Vec<_> = criterion["binders"]
            .as_array()
            .expect("criterion binders")
            .iter()
            .filter_map(|binder| {
                let path = binder["path"].as_str()?;
                let function = binder["qualified_name"].as_str()?;
                logs.iter().find_map(|(name, log)| {
                    let module = path
                        .strip_prefix(&format!("rust/crates/{name}/tests/integration/"))?
                        .strip_suffix(".rs")?;
                    let symbol = format!("{module}::{function}");
                    log.lines()
                        .any(|line| line.strip_prefix("ok ") == Some(&symbol))
                        .then_some(symbol)
                })
            })
            .collect();
        assert!(
            !symbols.is_empty(),
            "{id}: no passing tagged test in this run"
        );
        bindings.push(json!({"suite":"SUITE-001", "obligation":id, "symbols":symbols}));
    }
    fs::write(
        reports.join("release-bindings.json"),
        json!({"revision":revision.trim(), "bindings":bindings}).to_string(),
    )
    .unwrap();
}

#[trace("FR-186-AC-1")]
#[test]
#[ignore = "needs the signed release-evidence artifact"]
fn signed_release_artifact_covers_every_test_criterion() {
    let evidence = PathBuf::from(variable("QUOIN_RELEASE_EVIDENCE_DIR"));
    let work = tempfile::tempdir().expect("work directory");
    let signed = statement(&bundle(&evidence));
    let revision = variable("QUOIN_RELEASE_REVISION");
    assert_eq!(signed["predicate"]["sourceRevision"], revision);
    let mut subjects = signed["subject"].clone();
    for subject in subjects.as_array_mut().expect("signed subjects") {
        subject["annotations"]["revision"] = json!(revision);
    }
    let subject = work.path().join("subjects.json");
    fs::write(&subject, subjects.to_string()).expect("subjects");
    let predicate = export(
        &evidence,
        &evidence.join("execution-provenance.dsse.json"),
        work.path(),
        &subject,
    );
    let missing = missing_bindings(&signed, &predicate);
    assert!(
        missing.is_empty(),
        "FR-186 Test criteria without a passing binding: {missing:?}"
    );
}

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
    let predicate = export(
        &evidence,
        &provenance,
        work.path(),
        Path::new(&variable("QUOIN_RELEASE_SUBJECT")),
    );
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

#[test]
#[ignore = "needs a downloaded release-evidence artifact and Engineering Assurance"]
fn engineering_assurance_accepts_only_the_signed_bytes_for_their_tag() {
    let evidence = PathBuf::from(variable("QUOIN_RELEASE_EVIDENCE_DIR"));
    let signed = evidence.join("execution-provenance.dsse.json");
    let tag = variable("QUOIN_RELEASE_TAG");
    let work = tempfile::tempdir().expect("work directory");
    assert!(verify(&signed, &tag, work.path()));

    let mut tampered = bundle(&evidence);
    // Signed content changes and stays valid JSON, so only the signature can
    // refuse it.
    let mut altered = statement(&tampered);
    altered["predicate"]["runs"][0]["recordPath"] = json!("runs/altered.json");
    tampered["dsseEnvelope"]["payload"] = json!(STANDARD.encode(altered.to_string()));
    let tampered_path = work.path().join("tampered.json");
    fs::write(&tampered_path, tampered.to_string()).expect("tampered bundle");
    assert!(!verify(&tampered_path, &tag, work.path()));

    assert!(!verify(&signed, &format!("{tag}-other"), work.path()));
}
