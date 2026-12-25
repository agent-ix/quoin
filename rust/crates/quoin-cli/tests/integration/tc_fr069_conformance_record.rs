// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Contract-conformance rows bound through `quoin evidence record`.

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "test fixtures may panic"
)]

use std::fs;
use std::process::Command;

use ix_trace_rs::trace;
use serde_json::{Value, json};

/// Rows captured from the real `filament-contract-conformance` runner.
const REAL_ROWS: &str =
    include_str!("../../../../../tests/fixtures/evidence/contract-conformance-criteria-real.jsonl");

const MODULE: &str = r"name: quoin-cli-fr069-record-fixture
version: 0.1.0
description: Synthetic module for conformance record tests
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

/// The first criterion's method cell names an id the real rows carry; the
/// second names the id only a failing row carries.
const SPEC: &str = "---\nid: FR-001\ntype: FR\ntitle: Conformance fixture\n---\n\n## Acceptance Criteria\n\n| ID | Criteria | Verification |\n|----|----------|--------------|\n| FR-001-AC-1 | It replays. | Test (FR-011-AC-3) |\n| FR-001-AC-2 | It rejects. | Test (TC-FAILING) |\n";

#[trace("FR-069-AC-11")]
#[test]
fn a_recorded_conformance_run_binds_through_criterion_targets() {
    let repo = tempfile::tempdir().expect("repository fixture");
    let home = tempfile::tempdir().expect("isolated config root");
    fs::write(repo.path().join("manifest.yaml"), MODULE).expect("module manifest");
    fs::create_dir_all(repo.path().join("spec")).expect("spec directory");
    fs::write(repo.path().join("spec/FR-001.md"), SPEC).expect("spec document");
    crate::suite_registry::declare_suites(repo.path(), &["SUITE-CONFORMANCE"]);
    let failing = r#"{"protocol":"filament.contract.conformance-jsonl/v1","corpus_id":"c","operation":"o","fixture_id":"broken","status":"mismatch","trace_ids":["TC-FAILING"]}"#;
    let results = home.path().join("results.jsonl");
    let rows = format!("{}\n{failing}\n", REAL_ROWS.trim_end());
    fs::write(&results, &rows).expect("results");

    let output = Command::new(env!("CARGO_BIN_EXE_quoin"))
        .args([
            "evidence",
            "record",
            "--repo",
            ".",
            "--module",
            ".",
            "--suite",
            "SUITE-CONFORMANCE",
            "--tool",
            "filament-contract-conformance 0.1.0",
            "--adapter",
            "contract-conformance",
            "--timestamp",
            "2026-11-13T00:00:00Z",
            "--json",
            "--results",
        ])
        .arg(&results)
        .current_dir(repo.path())
        .env("IX_HOME", home.path())
        .env(
            "GIT_CEILING_DIRECTORIES",
            repo.path().parent().expect("fixture parent"),
        )
        .output()
        .expect("quoin evidence record runs");
    // A run holding a failing entry is recorded and exits non-zero.
    assert_eq!(
        output.status.code(),
        Some(1),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let payload: Value = serde_json::from_slice(&output.stdout).expect("JSON response");

    let run: Value = serde_json::from_slice(
        &fs::read(
            repo.path()
                .join(payload["run_path"].as_str().expect("run_path")),
        )
        .expect("run record persists"),
    )
    .expect("stored run is JSON");
    let produced = rows
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).expect("producer row")["trace_ids"].clone())
        .collect::<Vec<_>>();
    let entries = run["entries"].as_array().expect("entries");
    assert_eq!(entries.len(), produced.len(), "one entry per producer row");
    for (entry, ids) in entries.iter().zip(&produced) {
        assert_eq!(&entry["traceIds"], ids);
    }

    assert_eq!(payload["bound"], json!(["FR-001-AC-1"]), "{payload}");
    let unmatched = payload["unmatched"].as_array().expect("unmatched ids");
    assert!(unmatched.contains(&json!("FR-018-AC-1")), "{payload}");
    assert!(!unmatched.contains(&json!("TC-FAILING")), "{payload}");
    let bindings = fs::read_to_string(repo.path().join("spec/evidence/bindings.json"))
        .expect("bindings are written");
    assert!(bindings.contains("FR-001-AC-1"), "{bindings}");
    assert!(!bindings.contains("FR-001-AC-2"), "{bindings}");
}
