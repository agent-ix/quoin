// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Command-level evidence suite retention and run-record contract tests.

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "test assertions report command-contract failures"
)]

use ix_trace_rs::trace;
use serde_json::{Value, json};
use std::path::Path;
use std::process::Command;

#[trace("FR-030-AC-43", "FR-030-AC-44", "FR-236-AC-1", "FR-236-AC-8")]
#[test]
fn retain_suite_command_produces_report_input_from_the_evidence_store_and_matrix() {
    let directory = tempfile::tempdir().expect("fixture directory");
    let run = directory.path().join("run.json");
    let matrix = directory.path().join("matrix.json");
    std::fs::write(&run, serde_json::to_vec(&json!({
        "schemaVersion":1,"suite":"SUITE-001","tool":"cargo-nextest 1.0.0",
        "timestamp":"2026-11-29T12:00:00Z","evidenceKind":"Unit",
        "entries":[{"symbol":"suite::test","outcome":"pass","path":"test.rs","traceIds":["FR-001-AC-1"],"config":{"artifact":"producer-result.json"}},
            {"symbol":"other::tc_same","outcome":"pass"}]
    })).expect("run JSON")).expect("run file");
    std::fs::write(
        &matrix,
        serde_json::to_vec(&json!({"requirements":[{"id":"FR-001","criteria":[{
            "id":"FR-001-AC-1","static_status":"tagged","binders":[{"path":"test.rs","line":1,"column":1,"qualified_name":"test","kind":"function"}],"evidence_status":"bound",
            "evidence_detail":{"bindings":[],"findings":[],"unevaluated":[]}
        }]}]}))
        .expect("matrix JSON"),
    )
    .expect("matrix file");
    let context = capture_suite_context(directory.path(), &run);
    let retained = directory.path().join("retained.json");
    let output = Command::new(env!("CARGO_BIN_EXE_quoin"))
        .args(["evidence", "retain-suite", "--run"])
        .arg(&run)
        .arg("--context")
        .arg(&context)
        .arg("--matrix")
        .arg(&matrix)
        .arg("--out")
        .arg(&retained)
        .output()
        .expect("retention command");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let input: Value =
        serde_json::from_slice(&std::fs::read(&retained).expect("retained record")).expect("JSON");
    let version = Command::new(env!("CARGO_BIN_EXE_quoin"))
        .arg("--version")
        .output()
        .expect("version command");
    assert!(version.status.success());
    let version = String::from_utf8(version.stdout).expect("version UTF-8");
    assert_eq!(input["toolVersion"], version.trim_end());
    assert_eq!(input["normalSuite"]["run"]["tool"], "cargo-nextest 1.0.0");
    // The record is published with a release, so it names the retained file,
    // not the directory of the machine that wrote it.
    assert_eq!(input["retainedLocation"], "retained.json");
    let text = String::from_utf8(std::fs::read(&retained).expect("retained bytes")).expect("UTF-8");
    let local = directory.path().to_string_lossy();
    assert!(!text.contains(local.as_ref()), "{text}");
    assert_eq!(input["tool"], "quoin");
    assert_eq!(input["os"], std::env::consts::OS);
    assert_eq!(input["architecture"], std::env::consts::ARCH);
    assert_eq!(input["suite"], "SUITE-001");
    assert_eq!(
        input["expectedTests"],
        json!(["other::tc_same", "suite::test"])
    );
    assert_eq!(input["validationInputs"]["provided"], true);
    assert!(input["validationInputs"]["documents"].is_array());
    assert_eq!(input["anomalySet"]["provided"], true);
    assert_eq!(input["anomalySet"]["producerVersion"], input["toolVersion"]);
    assert!(input["anomalySet"]["documents"].is_array());
    assert_eq!(
        input["normalSuite"]["matrix"]["requirements"][0]["criteria"][0]["id"],
        "FR-001-AC-1"
    );
    assert_eq!(
        input["normalSuite"]["matrix"]["requirements"][0]["criteria"][0]["evidence_status"],
        "bound"
    );
    assert_eq!(input["timestamp"], input["normalSuite"]["run"]["timestamp"]);
    let cases = input["results"].as_array().expect("retained case results");
    assert_eq!(cases.len(), 2);
    assert_eq!(cases[0]["id"], "suite::test");
    assert_eq!(cases[0]["status"], "pass");
    assert_eq!(cases[0]["criteria"], json!(["FR-001-AC-1"]));
    let detail: Value =
        serde_json::from_str(cases[0]["detail"].as_str().expect("test case detail"))
            .expect("retained result detail is JSON");
    assert_eq!(detail["config"]["artifact"], "producer-result.json");
    assert_eq!(cases[1]["id"], "other::tc_same");
    assert_eq!(cases[1]["criteria"], json!([]));
}

fn capture_suite_context(directory: &Path, run: &Path) -> std::path::PathBuf {
    let context = directory.join("context.json");
    // Two `cargo nextest list --message-format json` inventories, as the
    // separately run workspace and `quoin-jev` lists are given.
    let workspace = directory.join("workspace-list.json");
    std::fs::write(
        &workspace,
        serde_json::to_vec(
            &json!({"rust-suites":{"suite":{"binary-id":"suite","testcases":{
                "test":{"ignored":false,"filter-match":{"status":"matches"}},
                "ignored":{"ignored":true,"filter-match":{"status":"mismatch","reason":"ignored"}}
            }}}}),
        )
        .expect("inventory JSON"),
    )
    .expect("workspace inventory");
    let separate = directory.join("separate-list.json");
    std::fs::write(
        &separate,
        serde_json::to_vec(
            &json!({"rust-suites":{"other::tc_same":{"binary-id":"other::tc_same","testcases":{
                "tc_same":{"ignored":false,"filter-match":{"status":"matches"}}
            }}}}),
        )
        .expect("inventory JSON"),
    )
    .expect("separate inventory");
    let captured = Command::new(env!("CARGO_BIN_EXE_quoin"))
        .args([
            "evidence",
            "suite-context",
            "--suite",
            "SUITE-001",
            "--nextest-list",
        ])
        .arg(&workspace)
        .arg("--nextest-list")
        .arg(&separate)
        .arg("--out")
        .arg(&context)
        .output()
        .expect("capture context");
    assert!(
        captured.status.success(),
        "{}",
        String::from_utf8_lossy(&captured.stderr)
    );
    let saved: Value =
        serde_json::from_slice(&std::fs::read(&context).expect("context")).expect("context JSON");
    assert_eq!(
        saved["expectedTests"],
        json!(["other::tc_same", "suite::test"])
    );
    assert_eq!(saved["results"], json!([]));
    let mut run_value: Value =
        serde_json::from_slice(&std::fs::read(run).expect("run")).expect("run JSON");
    run_value["timestamp"] = saved["timestamp"].clone();
    std::fs::write(run, serde_json::to_vec(&run_value).expect("matching run"))
        .expect("retained run");
    context
}
