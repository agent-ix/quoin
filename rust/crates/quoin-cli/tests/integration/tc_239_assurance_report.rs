// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

//! Frozen-input assurance report command (FR-239).

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use ix_trace_rs::trace;
use serde_json::{Value, json};

fn quoin(work: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_quoin"))
        .arg("dossier")
        .args(args)
        .current_dir(work)
        .output()
        .expect("quoin starts")
}

fn make_request(work: &Path, digest: &str) {
    let input_root = work.join("frozen");
    fs::create_dir_all(&input_root).unwrap();
    fs::write(input_root.join("run.json"), br#"{"result":"fail"}"#).unwrap();
    let request = json!({
        "protocol": "quoin.assurance-report-request/v1",
        "schemaVersion": 1,
        "operation": "generate",
        "inputRoot": "frozen",
        "outputDirectory": "report",
        "evidenceSetId": "pilot-1",
        "scope": "quoin smoke suite",
        "expectedPopulation": null,
        "subjects": [{
            "subjectId": "quoin",
            "name": "Quoin",
            "version": "0.40.1",
            "artifactName": "quoin",
            "sha256": "a".repeat(64),
            "sourceRevision": "0123456789abcdef"
        }],
        "inputs": [{
            "id": "run-1",
            "role": "test_run",
            "path": "run.json",
            "sha256": digest,
            "format": "json",
            "visibility": "public",
            "withheldReason": null,
            "sourceRevision": "0123456789abcdef",
            "runIdentity": "run-1",
            "relationships": []
        }],
        "priorManifest": null
    });
    fs::write(
        work.join("request.json"),
        serde_json::to_vec(&request).unwrap(),
    )
    .unwrap();
}

#[trace("FR-239-AC-1", "FR-239-AC-2", "FR-239-AC-3", "FR-239-AC-11")]
#[test]
fn command_writes_offline_views_and_refuses_a_digest_mismatch() {
    let work = tempfile::tempdir().unwrap();
    let bytes = br#"{"result":"fail"}"#;
    make_request(work.path(), &quoin_store::attachment::sha256_hex(bytes));
    let output = quoin(
        work.path(),
        &["assurance-report", "--request", "request.json"],
    );
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let response: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(response["operation"], "generate");
    for file in [
        "index.html",
        "assurance-report.json",
        "assurance-report.md",
        "workflow-summary.md",
        "manifest.json",
    ] {
        assert!(work.path().join("report").join(file).is_file(), "{file}");
    }
    let html = fs::read_to_string(work.path().join("report/index.html")).unwrap();
    assert!(html.contains("<input id=\"search\" type=\"search\""));
    assert!(html.contains("<details><summary>Frozen source content</summary>"));
    assert!(html.contains("@media print"));
    assert!(html.contains("q.addEventListener('input'"));
    assert!(!html.contains("src=\"http"));
    assert!(!html.contains("href=\"http"));
    assert!(!html.contains("url(http"));

    fs::remove_dir_all(work.path().join("report")).unwrap();
    make_request(work.path(), &"b".repeat(64));
    let refused = quoin(
        work.path(),
        &["assurance-report", "--request", "request.json"],
    );
    assert_eq!(refused.status.code(), Some(3));
    assert!(!work.path().join("report").exists());
    assert!(
        String::from_utf8_lossy(&refused.stderr).contains("DOSSIER_ASSURANCE_REPORT_INPUT_INVALID")
    );
}
