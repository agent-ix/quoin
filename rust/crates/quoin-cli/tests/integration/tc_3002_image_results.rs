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
        crate::suite_registry::declare_suites(
            repo.path(),
            &["image-tests", "unit", "monitor", MONITOR],
        );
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
        self.record_of("lab 1.0.0", suite, at, payload)
    }

    fn record_of(&self, tool: &str, suite: &str, at: u32, payload: &str) -> Output {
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
            tool,
            "--results",
            results.to_str().unwrap(),
            "--timestamp",
            &timestamp,
        ])
    }

    fn recorded(&self, suite: &str, at: u32, entries: Vec<RunEntry>) {
        self.recorded_of("lab 1.0.0", suite, at, entries);
    }

    fn recorded_of(&self, tool: &str, suite: &str, at: u32, entries: Vec<RunEntry>) {
        let payload = serde_json::to_string(&EntriesDocument { entries }).unwrap();
        let output = self.record_of(tool, suite, at, &payload);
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
fn an_image_value_that_is_no_digest_stays_an_ordinary_dimension() {
    let fixture = Fixture::new();
    for (at, image) in [
        "ubuntu-22.04".to_owned(),
        format!("sha256:{}", "A".repeat(64)),
        format!("sha256:{}", "a".repeat(63)),
    ]
    .into_iter()
    .enumerate()
    {
        let payload = json!({"entries": [{"symbol": IMAGE_TEST, "outcome": "pass",
            "traceIds": ["FR-001-AC-1"], "config": {"image": image}}]});
        // From the second on, the stored run of the suite is read first.
        let output = fixture.record(
            "image-tests",
            u32::try_from(at).unwrap(),
            &payload.to_string(),
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(0), "{image}: {stderr}");
        let criterion = fixture.criterion(0);
        assert_eq!(criterion["evidence_status"], "undischarged", "{criterion}");
        assert_eq!(criterion["images"], Value::Null, "{criterion}");
    }
}

/// A source test named `press_passes` that stands a mock in, here or in a helper.
fn write_source_test(fixture: &Fixture, body: &str) {
    let folder = fixture.repo.path().join("tests");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("press.rs"), body).unwrap();
}

const MOCKING_TEST: &str = "mod tests {
    #[test]
    fn press_passes() {
        let procedure = MockProcedure::new();
    }
}
";
const MOCKING_HELPER: &str = "mod tests {
    fn helper() {
        let procedure = MockProcedure::new();
    }

    #[test]
    fn press_passes() {
        helper();
    }
}
";

fn press_result() -> Vec<RunEntry> {
    vec![entry(
        "tests::press_passes",
        Outcome::Pass,
        "FR-001-AC-1",
        'a',
    )]
}

#[trace("FR-300-AC-6")]
#[test]
fn image_result_library_and_matrix_agree_on_a_same_name_test() {
    use quoin_cli_support::evidence::audit::matrix_image_results;
    use quoin_core::runtime::{RuntimeSettings, dispatch};
    use quoin_evidence::source::DiskEvidence;
    use quoin_evidence::store::{audit_runs, read_bindings};

    let fixture = Fixture::new();
    write_source_test(&fixture, MOCKING_HELPER);
    fixture.recorded("image-tests", 1, press_result());
    let repo = fixture.repo.path();
    let repo_path = repo.to_str().unwrap();
    let coverage = dispatch(
        "quire.design_matrix",
        &json!({"scope": repo_path, "modules": [repo_path]}),
        &RuntimeSettings {
            ix_home: Some(fixture.home.path().to_path_buf()),
            ..RuntimeSettings::default()
        },
    )
    .unwrap();
    assert!(coverage.outcome.carries_payload(), "{coverage:?}");
    let source = DiskEvidence::new(repo);
    let mut skipped = Vec::new();
    let audited = audit_runs(&source, &mut skipped).unwrap();
    assert!(skipped.is_empty(), "{skipped:?}");
    let run = &audited.newest[0];
    let entry = &run.entries[0];
    let bindings = read_bindings(&source).unwrap().bindings;
    let counts = |audited| {
        matrix_image_results(repo_path, &coverage.payload, audited, bindings.clone())
            .unwrap()
            .counts(&run.suite, entry, "FR-001-AC-1")
    };
    assert_eq!(fixture.criterion(0)["evidence_status"], "bound");
    assert!(counts(&audited));

    let inspected = fixture.ok(&["evidence", "inspect-mocks", "--suite", "image-tests"]);
    assert!(inspected.contains("NOT INSPECTED"), "{inspected}");
    assert_eq!(fixture.criterion(0)["evidence_status"], "undischarged");
    assert!(!counts(&audited));

    // The old inspection says nothing about a later run.
    fixture.recorded("image-tests", 2, press_result());
    let newest = audit_runs(&source, &mut skipped).unwrap();
    assert_eq!(fixture.criterion(0)["evidence_status"], "bound");
    assert!(counts(&newest));

    let ledgers = repo.join("spec/evidence/test-files");
    fs::create_dir_all(&ledgers).unwrap();
    fs::write(ledgers.join("image-tests.json"), "{").unwrap();
    let audited = audit_runs(&source, &mut skipped).unwrap();
    assert_eq!(skipped, ["test-files/image-tests.json"]);
    assert!(!counts(&audited));
    assert_ne!(fixture.criterion(0)["evidence_status"], "bound");
}

#[trace("FR-300-AC-3", "FR-032-AC-41")]
#[test]
fn an_image_does_not_exempt_the_result_of_a_test_runner() {
    for body in [MOCKING_TEST, MOCKING_HELPER] {
        let fixture = Fixture::new();
        write_source_test(&fixture, body);
        fixture.recorded_of("cargo test 1.93.0", "unit", 1, press_result());
        let criterion = fixture.criterion(0);
        assert_ne!(criterion["evidence_status"], "bound", "{criterion}");
        fixture.ok(&["evidence", "inspect-mocks", "--suite", "unit"]);
        let criterion = fixture.criterion(0);
        assert_ne!(criterion["evidence_status"], "bound", "{criterion}");
    }
    // No test of the name exists, and a test runner is still not exempt.
    let fixture = Fixture::new();
    fixture.recorded_of("cargo test 1.93.0", "unit", 1, press_result());
    fixture.ok(&["evidence", "inspect-mocks", "--suite", "unit"]);
    let criterion = fixture.criterion(0);
    assert_ne!(criterion["evidence_status"], "bound", "{criterion}");
}

#[trace("FR-300-AC-3")]
#[test]
fn an_image_result_keeps_what_an_inspection_could_not_answer() {
    let fixture = Fixture::new();
    write_source_test(&fixture, MOCKING_HELPER);
    fixture.recorded("image-tests", 1, press_result());
    let inspected = fixture.ok(&["evidence", "inspect-mocks", "--suite", "image-tests"]);
    assert!(inspected.contains("NOT INSPECTED"), "{inspected}");
    let criterion = fixture.criterion(0);
    assert_eq!(criterion["evidence_status"], "undischarged", "{criterion}");

    // The inspection does not speak for a later run.
    fixture.recorded("image-tests", 2, press_result());
    let criterion = fixture.criterion(0);
    assert_eq!(criterion["evidence_status"], "bound", "{criterion}");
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
