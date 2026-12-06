// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `quoin assurance --validation-report` reads the report `quoin validation
//! report` writes (FR-224).

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "integration-test assertions use panics as the failure report"
)]

use ix_trace_rs::trace;
use serde_json::{Value, json};
use std::path::Path;
use std::process::{Command, Output};

const MODULE: &str = r"name: quoin-cli-tool-confidence-fixture
version: 0.1.0
description: Fictional module for tool-confidence tests
artifact_types:
  - name: StR
    grammar_ref: iso-spec-core
    defaults:
      id_pattern: StR-{next:03d}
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
const STAKEHOLDER: &str =
    "---\nid: StR-001\ntype: StR\ntitle: Need\n---\n\n## Statement\n\nThe user needs it.\n";
const REQUIREMENT: &str = "---\nid: FR-001\ntype: FR\ntitle: One\nrelationships:\n  - target: ix://agent-ix/fixture/StR-001\n    type: traces_to\n---\n\n## Acceptance Criteria\n\n| ID | Criteria | Verification |\n|----|----------|--------------|\n| FR-001-AC-1 | It works. |  |\n";

fn quoin(repo: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_quoin"))
        .args(args)
        .current_dir(repo)
        .env("IX_HOME", repo.join("ix-home"))
        .env("GIT_CEILING_DIRECTORIES", repo.parent().unwrap())
        .output()
        .unwrap()
}

fn succeeded(output: &Output) {
    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

fn write(repo: &Path, relative: &str, body: &str) {
    let path = repo.join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, body).unwrap();
}

/// The GSN model `quoin assurance` exports over one retained run, supplied the
/// report `quoin validation report` writes from `run_record`.
fn gsn_over_generated_report(run_record: &Value) -> Value {
    let root = tempfile::tempdir().unwrap();
    let repo = root.path();
    write(repo, "manifest.yaml", MODULE);
    write(repo, "spec/StR-001-need.md", STAKEHOLDER);
    write(repo, "spec/FR-001-one.md", REQUIREMENT);
    write(
        repo,
        "results.json",
        r#"{"entries":[{"symbol":"tests::one","outcome":"pass","traceIds":["FR-001-AC-1"]}]}"#,
    );
    succeeded(&quoin(
        repo,
        &[
            "evidence",
            "record",
            "--repo",
            ".",
            "--module",
            ".",
            "--suite",
            "SUITE-001",
            "--tool",
            "quoin 0.38.0",
            "--results",
            "results.json",
            "--timestamp",
            "2026-11-13T00:00:00Z",
        ],
    ));

    // Without a mock inspection the leaf stays an unevaluated goal.
    succeeded(&quoin(
        repo,
        &[
            "evidence",
            "inspect-mocks",
            "--repo",
            ".",
            "--suite",
            "SUITE-001",
        ],
    ));

    write(repo, "run-record.json", &run_record.to_string());
    let generated = quoin(
        repo,
        &[
            "validation",
            "report",
            "--results",
            "run-record.json",
            "--out",
            "report",
        ],
    );
    assert!(
        repo.join("report/validation-report.json").is_file(),
        "{}",
        String::from_utf8_lossy(&generated.stderr)
    );

    let output = quoin(
        repo,
        &[
            "assurance",
            "--repo",
            ".",
            "--module",
            ".",
            "--gsn",
            "--validation-report",
            "report/validation-report.json",
        ],
    );
    succeeded(&output);
    serde_json::from_slice(&output.stdout).unwrap()
}

fn sources(model: &Value) -> Vec<&str> {
    model["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|node| node["source"].as_str().unwrap())
        .collect()
}

#[trace("FR-224-AC-6")]
#[test]
fn the_generated_validation_report_supplies_the_tool_confidence_facts() {
    let model = gsn_over_generated_report(&selftest_run_record());
    let sources = sources(&model);
    for expected in [
        "tool-confidence:FR-001-AC-1:quoin",
        "IntendedUse:quoin",
        "report/validation-report.json",
        "spec/evidence/runs/SELFTEST/quoin.json",
        "self-test-results:quoin",
        "anomaly-inventory",
    ] {
        assert!(sources.contains(&expected), "{expected}: {model:#}");
    }
    assert!(
        !sources
            .iter()
            .any(|source| source.starts_with("tool-confidence-gap")),
        "{model:#}"
    );
}

#[trace("FR-224-AC-7")]
#[test]
fn a_generated_report_with_an_unexecuted_case_leaves_a_gap() {
    let mut run_record = selftest_run_record();
    run_record["results"][0]["status"] = "not-executed".into();
    let model = gsn_over_generated_report(&run_record);
    let reason = model["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["source"] == "tool-confidence-gap:FR-001-AC-1")
        .and_then(|node| node["openReason"].as_str())
        .unwrap_or_else(|| panic!("no gap: {model:#}"));
    assert!(
        reason.contains("self-test case basic-command was not executed"),
        "{reason}"
    );
    assert!(
        reason.contains(
            "validation report is incomplete: not-executed tool quoin case basic-command"
        ),
        "{reason}"
    );
}

/// The version as `quoin selftest` records it: `--version` output, newline kept.
fn selftest_run_record() -> Value {
    json!({
        "schemaVersion": 1,
        "tool": "quoin",
        "toolVersion": "0.38.0\n",
        "os": "linux",
        "architecture": "x86_64",
        "suite": "SELFTEST",
        "timestamp": "2026-11-12T00:00:00Z",
        "results": [{
            "id": "basic-command",
            "status": "pass",
            "criteria": ["FR-001-AC-1"],
            "detail": "",
            "stderr": "",
        }],
        "validationInputs": {"provided": true, "documents": [{
            "path": "IU-001.md",
            "raw": "---\nid: IU-001\ntype: IntendedUse\ntool: quoin\n---\nPurpose: Inspect output.\n",
        }]},
        "anomalySet": {"provided": true, "producerVersion": "0.38.0\n", "documents": []},
        "externalTools": [],
        "retainedLocation": "spec/evidence/runs/SELFTEST/quoin.json",
    })
}
