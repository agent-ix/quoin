// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

#![allow(
    clippy::expect_used,
    reason = "a failed fixture launch identifies the missing process step"
)]

use std::io::Write;
use std::process::{Command, Stdio};

use ix_trace_rs::trace;

#[trace("FR-311-AC-1", "FR-311-AC-2")]
#[test]
fn tc_m02_native_cli_refuses_duplicate_members_before_host_dispatch() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_quoin"))
        .args(["design-approval", "submit"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("native Quoin CLI starts");
    child.stdin.take().expect("stdin").write_all(
        br#"{"repository":"/irrelevant","subject":{"revision":"a","revision":"b"},"commit":"original","path":"input","expected_version":0}"#,
    ).expect("request written");
    let result = child.wait_with_output().expect("command completes");
    assert_eq!(result.status.code(), Some(3));
    assert!(result.stdout.is_empty());
    let diagnostics: Vec<quoin_core::protocol::Diagnostic> =
        serde_json::from_slice(&result.stderr).expect("JSON diagnostics");
    assert!(
        diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "CORE_BAD_JSON")
    );
}

#[trace("FR-311-AC-2")]
#[test]
fn tc_m02_native_cli_exposes_submit_current_and_exact_receipt() {
    let result = Command::new(env!("CARGO_BIN_EXE_quoin"))
        .args(["design-approval", "--help"])
        .output()
        .expect("native Quoin CLI starts");
    assert!(result.status.success());
    let output = String::from_utf8(result.stdout).expect("documented help");
    for operation in ["submit", "apply", "current", "receipt", "reconcile"] {
        assert!(output.contains(operation), "{operation} is discoverable");
    }
}
