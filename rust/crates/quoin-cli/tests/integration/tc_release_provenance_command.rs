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

const MODULE: &str = r"name: quoin-cli-release-provenance-fixture
version: 0.1.0
description: Fictional module for release provenance tests
artifact_types:
  - name: FR
    grammar_ref: iso-spec-core
    defaults:
      id_pattern: FR-{next:03d}
traceability:
  trace_targets:
    - name: acceptance-criterion
      archetype: FR
      section: Acceptance Criteria
      id_column: ID
  obligations:
    - name: acceptance-criterion
      target: acceptance-criterion
      statement_column: Criteria
      method_column: Verification
";
const SPEC: &str = "---\nid: FR-001\ntype: FR\ntitle: One\n---\n\n## Acceptance Criteria\n\n| ID | Criteria | Verification |\n|----|----------|--------------|\n| FR-001-AC-1 | It works. | Test |\n";

/// Commit a one-criterion spec under `root` and return the commit.
fn tagged_checkout(root: &Path) -> String {
    fs::create_dir_all(root.join("spec")).expect("spec directory");
    fs::write(root.join("manifest.yaml"), MODULE).expect("module");
    fs::write(root.join("spec/FR-001-one.md"), SPEC).expect("requirement");
    let git = |args: &[&str]| {
        let output = Command::new("git")
            .args(["-c", "user.name=Test", "-c", "user.email=test@example.test"])
            .args(args)
            .current_dir(root)
            .output()
            .expect("git runs");
        assert!(output.status.success(), "git {args:?}");
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    };
    git(&["init", "-q"]);
    git(&["add", "manifest.yaml", "spec"]);
    git(&["commit", "-q", "-m", "source"]);
    git(&["rev-parse", "HEAD"])
}

fn run(root: &Path, revision: &str, records: &[&str]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_quoin"));
    command
        .current_dir(root)
        .env("IX_HOME", root.join(".ix"))
        .args([
            "evidence",
            "release-provenance",
            "--matrix",
            "matrix.json",
            "--source-revision",
            revision,
            "--module",
            ".",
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
    let revision = tagged_checkout(root.path());
    let evidence = root.path().join("spec/evidence");
    fs::create_dir_all(evidence.join("runs/SUITE-001")).expect("run directory");
    fs::write(evidence.join("suites.md"), b"# suites\n").expect("suites");
    fs::write(evidence.join("runs/SUITE-001/a.json"), b"record").expect("record");
    let requirements = json!([{ "criteria": [
        { "id": "FR-001-AC-1", "static_status": "tagged", "method": "Test" }
    ] }]);
    fs::write(
        root.path().join("matrix.json"),
        json!({ "requirements": requirements }).to_string(),
    )
    .expect("matrix");

    let output = run(
        root.path(),
        &revision,
        &["spec/evidence/runs/SUITE-001/a.json"],
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let predicate = json_at(&root.path().join("predicate.json"));
    assert_eq!(predicate["sourceRevision"], revision.as_str());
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
            "sourceRevision": revision,
            "workflowRunId": "42",
            "workflowRunAttempt": "2",
            "workflowName": "Tag attestation",
            "evidenceExitCode": 1,
        })
    );

    // No record: a signed null digest.
    assert!(run(root.path(), &revision, &[]).status.success());
    assert!(json_at(&root.path().join("predicate.json"))["runs"][0]["sha256"].is_null());

    // A named record without its bytes, or more than one, is refused.
    assert!(
        !run(
            root.path(),
            &revision,
            &["spec/evidence/runs/SUITE-001/missing.json"]
        )
        .status
        .success()
    );
    assert!(
        !run(
            root.path(),
            &revision,
            &[
                "spec/evidence/runs/SUITE-001/a.json",
                "spec/evidence/runs/SUITE-001/a.json"
            ]
        )
        .status
        .success()
    );
}
