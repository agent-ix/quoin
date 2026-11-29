// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `quoin evidence release-provenance` over a real evidence directory (FR-186).

#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::unwrap_used,
    reason = "test fixtures panic with the failed setup step"
)]

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use ix_trace_rs::trace;
use serde_json::{Value, json};

const REVISION: &str = "0123456789abcdef0123456789abcdef01234567";

fn run(root: &Path, records: &[&str]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_quoin"));
    command.current_dir(root).args([
        "evidence",
        "release-provenance",
        "--matrix",
        "matrix.json",
        "--source-revision",
        REVISION,
        "--tag",
        "v1.2.3",
        "--workflow-run-id",
        "42",
        "--workflow-run-attempt",
        "2",
        "--workflow-name",
        "Tag attestation",
        "--evidence-exit-code",
        "1",
        "--predicate-out",
        "predicate.json",
    ]);
    for record in records {
        command.args(["--record", record]);
    }
    command.output().expect("quoin runs")
}

fn json_at(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).expect("file")).expect("JSON")
}

#[trace("FR-186-AC-5", "FR-186-AC-8")]
#[test]
fn the_command_binds_the_produced_record_to_the_tag_commit_and_run() {
    let root = tempfile::tempdir().expect("temporary root");
    let evidence = root.path().join("spec/evidence");
    fs::create_dir_all(evidence.join("runs/SUITE-001")).expect("run directory");
    fs::write(evidence.join("suites.md"), b"# suites\n").expect("suites");
    fs::write(evidence.join("runs/SUITE-001/a.json"), b"record").expect("record");
    let requirements = json!([{ "criteria": [
        { "id": "FR-1-AC-1", "static_status": "tagged", "method": "Test" }
    ] }]);
    fs::write(
        root.path().join("matrix.json"),
        json!({ "requirements": requirements }).to_string(),
    )
    .expect("matrix");

    let output = run(root.path(), &["spec/evidence/runs/SUITE-001/a.json"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let predicate = json_at(&root.path().join("predicate.json"));
    assert_eq!(predicate["sourceRevision"], REVISION);
    assert_eq!(
        predicate["runs"][0],
        json!({
            "suite": "SUITE-001",
            "recordPath": "runs/SUITE-001/a.json",
            "sha256": quoin_store::attachment::sha256_hex(b"record"),
        })
    );
    assert_eq!(json_at(&evidence.join("test-matrix.json")), requirements);
    assert_eq!(
        json_at(&evidence.join("release-provenance.json")),
        json!({
            "tag": "v1.2.3",
            "sourceRevision": REVISION,
            "workflowRunId": "42",
            "workflowRunAttempt": "2",
            "workflowName": "Tag attestation",
            "evidenceExitCode": 1,
        })
    );

    // No record: a signed null digest.
    assert!(run(root.path(), &[]).status.success());
    assert!(json_at(&root.path().join("predicate.json"))["runs"][0]["sha256"].is_null());

    // A named record without its bytes, or more than one, is refused.
    assert!(
        !run(root.path(), &["spec/evidence/runs/SUITE-001/missing.json"])
            .status
            .success()
    );
    assert!(
        !run(
            root.path(),
            &[
                "spec/evidence/runs/SUITE-001/a.json",
                "spec/evidence/runs/SUITE-001/a.json"
            ]
        )
        .status
        .success()
    );
}
