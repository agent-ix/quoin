// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The maximum evidence age of a suite (FR-304), through the shipped commands
//! and a real store.

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

use std::fs;
use std::process::{Command, Output};

use ix_trace_rs::trace;
use serde_json::{Value, json};

const MODULE: &str = "name: quoin-cli-age-fixture
version: 0.1.0
description: Fixture module for the evidence age tests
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
const SPEC: &str = "---
id: FR-001
type: FR
title: Press
---

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-001-AC-1 | The press runs when the guard is closed. |  |
";
const SOURCE: &str = "#[test]\nfn press_runs() {\n    assert!(press::runs());\n}\n";
const RECORDED: &str = "2025-01-10T10:00:00Z";
const RESULTS: &str = "<testsuite name=\"press\"><testcase classname=\"press\" \
    name=\"press_runs\"><properties><property name=\"trace\" value=\"FR-001-AC-1\"/>\
    </properties></testcase></testsuite>";

struct Fixture {
    repo: tempfile::TempDir,
    home: tempfile::TempDir,
}

impl Fixture {
    /// One passing, inspected run of `SUITE-001`, recorded at [`RECORDED`].
    fn recorded() -> Self {
        let (repo, home) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let fixture = Self { repo, home };
        fixture.write("manifest.yaml", MODULE);
        fixture.write("spec/FR-001.md", SPEC);
        fixture.write("tests/press.rs", SOURCE);
        crate::suite_registry::declare_suites(fixture.repo.path(), &["SUITE-001", "SUITE-002"]);
        let results = fixture.home.path().join("junit.xml");
        fs::write(&results, RESULTS).unwrap();
        fixture.ok(&[
            "evidence",
            "record",
            "--module",
            ".",
            "--suite",
            "SUITE-001",
            "--kind",
            "Unit",
            "--adapter",
            "junit",
            "--tool",
            "cargo 1.0.0",
            "--results",
            results.to_str().unwrap(),
            "--timestamp",
            RECORDED,
        ]);
        fixture.ok(&[
            "evidence",
            "inspect-mocks",
            "--suite",
            "SUITE-001",
            "--timestamp",
            RECORDED,
        ]);
        fixture
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.repo.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    /// Write the suite registry with `section` after the suite table.
    fn declare(&self, section: &str) {
        self.write(
            "spec/evidence/suites.md",
            &format!(
                "---\nid: SR-001\ntype: SuiteRegistry\ntitle: suites\n---\n\n## Suites\n\n\
                 | ID | Name | Command | Tool | Evidence Kind |\n\
                 |----|------|---------|------|---------------|\n\
                 | SUITE-001 | Unit | cargo test | cargo | Unit |\n\
                 | SUITE-002 | Other | cargo test | cargo | Unit |\n\n{section}"
            ),
        );
    }

    fn quoin(&self, arguments: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_quoin"))
            .args(arguments)
            .current_dir(self.repo.path())
            .env("IX_HOME", self.home.path())
            .env(
                "GIT_CEILING_DIRECTORIES",
                self.repo.path().parent().unwrap(),
            )
            .output()
            .unwrap()
    }

    fn ok(&self, arguments: &[&str]) -> String {
        let output = self.quoin(arguments);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(0), "{arguments:?}: {stderr}");
        String::from_utf8(output.stdout).unwrap()
    }

    /// The audit report and the matrix row of the one criterion.
    fn judged(&self) -> (Value, Value) {
        let audit = self.ok(&["evidence", "audit", "--module", ".", "--json"]);
        let matrix = self.ok(&["matrix", "--module", ".", "--json"]);
        let matrix: Value = serde_json::from_str(&matrix).unwrap();
        let row = matrix["requirements"][0]["criteria"][0].clone();
        (serde_json::from_str(&audit).unwrap(), row)
    }
}

fn limit(suite: &str, days: u32) -> String {
    format!("## Evidence Age\n\n| Suite | Maximum Age |\n|---|---|\n| {suite} | {days} days |\n")
}

#[trace("FR-304-AC-1", "FR-304-AC-3")]
#[test]
fn a_run_inside_the_maximum_or_of_a_suite_without_one_stays_healthy() {
    let fixture = Fixture::recorded();
    fixture.declare("");
    let without = fixture.judged();
    assert_eq!(
        without.0["healthy"],
        json!(["FR-001-AC-1"]),
        "{}",
        without.0
    );
    assert_eq!(without.1["evidence_status"], "bound", "{}", without.1);

    for section in [limit("SUITE-001", 1_000_000), limit("SUITE-002", 1)] {
        fixture.declare(&section);
        assert_eq!(fixture.judged(), without, "{section}");
    }
}

#[trace("FR-304-AC-2")]
#[test]
fn a_run_past_the_maximum_is_too_old_in_the_audit_and_the_matrix() {
    let fixture = Fixture::recorded();
    fixture.declare(&limit("SUITE-001", 30));
    let (audit, row) = fixture.judged();

    assert_eq!(audit["healthy"], json!([]), "{audit}");
    let findings = audit["findings"].as_array().unwrap();
    assert_eq!(findings.len(), 1, "{audit}");
    assert_eq!(findings[0]["kind"], "expired-evidence");
    let summary = findings[0]["summary"].as_str().unwrap();
    for part in ["too old", "SUITE-001", RECORDED, "30 days"] {
        assert!(summary.contains(part), "{summary}");
    }
    assert_eq!(row["evidence_status"], "stale", "{row}");
    let strict = fixture.quoin(&["evidence", "audit", "--module", ".", "--strict"]);
    assert_ne!(strict.status.code(), Some(0));
    let markdown = fixture.ok(&["matrix", "--module", "."]);
    assert!(markdown.contains("expired-evidence: FR-001-AC-1 has evidence that is too old"));
}

#[trace("FR-304-AC-4")]
#[test]
fn a_maximum_for_an_unlisted_suite_stops_the_audit() {
    let fixture = Fixture::recorded();
    fixture.declare(&limit("SUITE-009", 30));
    for command in [["evidence", "audit"].as_slice(), &["matrix"]] {
        let output = fixture.quoin(&[command, &["--module", "."]].concat());
        assert_ne!(output.status.code(), Some(0));
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains("does not list SUITE-009"), "{stderr}");
    }
}
