// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Results of a built image, through the shipped commands and a real store
//! (FR-300).
//!
//! Provenance: PLAT-3002

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

use std::fs;
use std::process::{Command, Output};

use ix_trace_rs::trace;
use quoin_evidence_types::{EntriesDocument, ImageDigest, Outcome, RunEntry};
use serde_json::{Value, json};

const MODULE: &str = "name: quoin-cli-image-fixture
version: 0.1.0
description: Fixture module for the image result tests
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
| FR-001-AC-1 | The image of the press passes its procedure. |  |
| FR-001-AC-2 | The running press keeps its guard rule. |  |
";
const IMAGE_TEST: &str = "image-test/procedure-1/press-controller";
const MONITOR: &str = "monitor/guard-rule/press-7";

fn digest(of: char) -> String {
    format!("sha256:{}", of.to_string().repeat(64))
}

fn entry(symbol: &str, outcome: Outcome, criterion: &str, image: char) -> RunEntry {
    let mut entry =
        RunEntry::new(symbol, outcome).with_image(&ImageDigest::parse(&digest(image)).unwrap());
    entry.trace_ids = Some(vec![criterion.to_owned()]);
    entry
}

struct Fixture {
    repo: tempfile::TempDir,
    home: tempfile::TempDir,
}

impl Fixture {
    fn new() -> Self {
        let (repo, home) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        fs::create_dir(repo.path().join("spec")).unwrap();
        fs::write(repo.path().join("manifest.yaml"), MODULE).unwrap();
        fs::write(repo.path().join("spec/FR-001.md"), SPEC).unwrap();
        Self { repo, home }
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

    /// Record `payload` as one run of `suite` at second `at`.
    fn record(&self, suite: &str, at: u32, payload: &str) -> Output {
        let results = self.home.path().join("entries.json");
        fs::write(&results, payload).unwrap();
        let timestamp = format!("2026-12-22T00:00:0{at}Z");
        self.quoin(&[
            "evidence",
            "record",
            "--module",
            ".",
            "--suite",
            suite,
            "--adapter",
            "entries",
            "--tool",
            "lab 1.0.0",
            "--results",
            results.to_str().unwrap(),
            "--timestamp",
            &timestamp,
        ])
    }

    fn recorded(&self, suite: &str, at: u32, entries: Vec<RunEntry>) {
        let payload = serde_json::to_string(&EntriesDocument { entries }).unwrap();
        let output = self.record(suite, at, &payload);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(0), "{stderr}");
    }

    /// The `index`th criterion of `quoin matrix --json`.
    fn criterion(&self, index: usize) -> Value {
        let text = self.ok(&["matrix", "--module", ".", "--json"]);
        let matrix: Value = serde_json::from_str(&text).unwrap();
        matrix["requirements"][0]["criteria"][index].clone()
    }
}

#[trace("FR-300-AC-1", "FR-300-AC-3")]
#[test]
fn image_results_bind_their_criteria_with_no_test_in_the_source() {
    let fixture = Fixture::new();
    fixture.recorded(
        "image-tests",
        1,
        vec![entry(IMAGE_TEST, Outcome::Pass, "FR-001-AC-1", 'a')],
    );
    fixture.recorded(
        "monitor",
        1,
        vec![entry(MONITOR, Outcome::Pass, "FR-001-AC-2", 'a')],
    );
    for index in [0, 1] {
        let criterion = fixture.criterion(index);
        assert_eq!(criterion["evidence_status"], "bound", "{criterion}");
    }
    // An inspection finds no test function of these names, and that changes nothing.
    fixture.ok(&["evidence", "inspect-mocks", "--suite", "image-tests"]);
    let criterion = fixture.criterion(0);
    assert_eq!(criterion["evidence_status"], "bound", "{criterion}");
}

#[trace("FR-300-AC-3")]
#[test]
fn a_result_without_an_image_or_with_a_path_still_asks_for_an_inspection() {
    let fixture = Fixture::new();
    let mut plain = RunEntry::new(IMAGE_TEST, Outcome::Pass);
    plain.trace_ids = Some(vec!["FR-001-AC-1".to_owned()]);
    let mut placed = entry(MONITOR, Outcome::Pass, "FR-001-AC-2", 'a');
    placed.path = Some("tests/guard.rs".to_owned());
    fixture.recorded("image-tests", 1, vec![plain, placed]);
    for index in [0, 1] {
        let criterion = fixture.criterion(index);
        assert_eq!(criterion["evidence_status"], "undischarged", "{criterion}");
    }
}

#[trace("FR-300-AC-2")]
#[test]
fn a_digest_of_another_form_is_refused_and_nothing_is_stored() {
    let fixture = Fixture::new();
    for image in [
        "latest".to_owned(),
        format!("sha256:{}", "A".repeat(64)),
        format!("sha256:{}", "a".repeat(63)),
    ] {
        let payload = json!({"entries": [{"symbol": IMAGE_TEST, "outcome": "pass",
            "config": {"image": image}}]});
        let output = fixture.record("image-tests", 1, &payload.to_string());
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_ne!(output.status.code(), Some(0), "{image}");
        assert!(stderr.contains("sha256:"), "{stderr}");
        assert!(!fixture.repo.path().join("spec/evidence/runs").exists());
    }
}

#[trace("FR-300-AC-4", "FR-300-AC-5")]
#[test]
fn the_matrix_names_the_image_of_a_failure_and_of_the_pass_that_ends_it() {
    let fixture = Fixture::new();
    let images = |criterion: &Value| criterion["images"].clone();
    fixture.recorded(
        "image-tests",
        1,
        vec![entry(IMAGE_TEST, Outcome::Fail, "FR-001-AC-1", 'b')],
    );
    let criterion = fixture.criterion(0);
    assert_eq!(
        images(&criterion),
        json!([{"image": digest('b'), "outcome": "fail", "suite": "image-tests",
            "timestamp": "2026-12-22T00:00:01Z"}])
    );

    fixture.recorded(
        "image-tests",
        2,
        vec![entry(IMAGE_TEST, Outcome::Pass, "FR-001-AC-1", 'c')],
    );
    assert_eq!(fixture.criterion(0)["evidence_status"], "bound");

    fixture.recorded(
        "image-tests",
        3,
        vec![entry(IMAGE_TEST, Outcome::Fail, "FR-001-AC-1", 'd')],
    );
    assert_eq!(fixture.criterion(0)["evidence_status"], "stale");

    fixture.recorded(
        "image-tests",
        4,
        vec![entry(IMAGE_TEST, Outcome::Pass, "FR-001-AC-1", 'e')],
    );
    let criterion = fixture.criterion(0);
    assert_eq!(criterion["evidence_status"], "bound", "{criterion}");
    assert_eq!(
        images(&criterion),
        json!([{"image": digest('e'), "outcome": "pass", "suite": "image-tests",
            "timestamp": "2026-12-22T00:00:04Z"}])
    );
    let text = fixture.ok(&["matrix", "--module", "."]);
    let line = format!(
        "image {} pass (image-tests, 2026-12-22T00:00:04Z)",
        digest('e')
    );
    assert!(text.contains(&line), "{text}");
}
