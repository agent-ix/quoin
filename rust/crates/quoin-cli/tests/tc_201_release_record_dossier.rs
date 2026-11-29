// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The release-record dossier over inputs the test writes (FR-201). These tests
//! are also part of the self-test runner (FR-235), so they use no library
//! crate, git or source-tree fixture.

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

mod installed_binary;

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use ix_trace_rs::trace;
use serde_json::Value;

fn quoin(work: &Path, args: &[&str]) -> Output {
    Command::new(installed_binary::quoin_binary())
        .arg("dossier")
        .args(args)
        .current_dir(work)
        .output()
        .expect("quoin starts")
}

fn code(output: &Output) -> i32 {
    output.status.code().expect("quoin exits with a status")
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn json(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).expect("stdout is JSON")
}

#[trace("FR-201-AC-3")]
#[test]
fn missing_release_record_inputs_leave_gaps_and_exit_partial() {
    let work = tempfile::tempdir().unwrap();
    let output = quoin(
        work.path(),
        &[
            "generate",
            "--version",
            "1.0",
            "--doc",
            "release-record",
            "--json",
        ],
    );
    assert_eq!(code(&output), 1, "{}", stderr(&output));
    let report = json(&output);
    assert_eq!(report["documents"][0]["status"], "incomplete");
    let kinds: Vec<_> = report["documents"][0]["gaps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|gap| gap["gap_kind"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, ["no_snapshot", "no_release_verify_input"]);
    assert!(work.path().join("dossier/DOS-REL.md").exists());
}

#[trace("FR-201-AC-8")]
#[test]
fn release_record_generation_needs_no_git_and_is_repeatable() {
    let work = tempfile::tempdir().unwrap();
    let empty_path = work.path().join("empty-path");
    fs::create_dir(&empty_path).unwrap();
    let snapshot = work.path().join("snapshot.json");
    fs::write(
        &snapshot,
        r#"{"protocol":"quoin.release-snapshot/v1","tool_identity":{"name":"quoin","version":"0.0.0"},"clean_tree_precondition":"not_verified","as_of":"2026-11-01T00:00:00Z","baseline_commit":"baseline-commit","previous_release":null,"coverage":[],"evidence_freshness":{"bound":0,"stale":0,"suspect":0,"undischarged":0,"no run evidence":0},"open_findings":[],"soup":{"rows":[],"not_assessed":[]},"vulnerabilities":[],"anomalies":[],"change_records":[]}"#,
    )
    .unwrap();
    let verify = work.path().join("release-verify.json");
    fs::write(
        &verify,
        r#"{"protocol":"engineering-assurance.release-verify-result/v1","status":"not_released","tag":"v1","reasons":["approval_not_found"]}"#,
    )
    .unwrap();
    let generate = || {
        Command::new(installed_binary::quoin_binary())
            .args([
                "dossier",
                "generate",
                "--version",
                "1.0",
                "--doc",
                "release-record",
                "--snapshot",
                snapshot.to_str().unwrap(),
                "--release-verify",
                verify.to_str().unwrap(),
            ])
            .env("PATH", &empty_path)
            .current_dir(work.path())
            .output()
            .expect("quoin starts without git on PATH")
    };
    let first = generate();
    assert_eq!(
        first.status.code(),
        Some(1),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    let document = work.path().join("dossier/DOS-REL.md");
    let first_bytes = fs::read(&document).unwrap();
    let first_text = String::from_utf8_lossy(&first_bytes);
    assert!(first_text.contains("approval_not_found"), "{first_text}");
    let second = generate();
    assert_eq!(
        second.status.code(),
        Some(1),
        "{}",
        String::from_utf8_lossy(&second.stderr)
    );
    assert_eq!(fs::read(document).unwrap(), first_bytes);
}
