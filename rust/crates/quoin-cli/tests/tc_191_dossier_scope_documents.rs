// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `quoin dossier` documents over a scope that carries its own `manifest.yaml`
//! module, written by the test. These tests are also part of the self-test
//! runner (FR-235), so they use no library crate, git or source-tree fixture.

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

mod installed_binary;

use std::fs;
use std::process::{Command, Output};

use ix_trace_rs::trace;

const MODULE: &str = "name: dossier-scope-fixture
version: 0.1.0
artifact_types:
  - name: FR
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

const REQUIREMENT: &str = "---
id: FR-001
type: FR
title: Search
criticality: high
---

## Description

The system SHALL search.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-001-AC-1 | A query returns results. | Test |
| FR-001-AC-2 | An empty query is refused. | Inspection |
";

const BINDING: &str = r#"{"schemaVersion":"clause-binding-v1","clauseSet":{"authority":"quire","id":"spec","version":"1"},"context":{},"clauses":[{"clauseId":"C-1","force":"mandatory","outcome":"binding","reasons":[],"expectedOutputs":[]}]}"#;

/// A scope holding one requirement and the module that reads it, and an empty
/// process home beside it.
fn scope() -> tempfile::TempDir {
    let work = tempfile::tempdir().unwrap();
    fs::create_dir_all(work.path().join("repo/spec")).unwrap();
    fs::create_dir(work.path().join("home")).unwrap();
    fs::write(work.path().join("repo/manifest.yaml"), MODULE).unwrap();
    fs::write(work.path().join("repo/spec/FR-001.md"), REQUIREMENT).unwrap();
    fs::write(work.path().join("binding.json"), BINDING).unwrap();
    work
}

fn quoin(work: &tempfile::TempDir, args: &[&str]) -> Output {
    let home = work.path().join("home");
    Command::new(installed_binary::quoin_binary())
        .args(args)
        .current_dir(work.path().join("repo"))
        .env("HOME", &home)
        .env("IX_HOME", &home)
        .env_remove("IX_CONFIG_ROOT")
        .env_remove("QUOIN_MODULE_PATHS")
        .output()
        .expect("quoin starts")
}

/// Generate one document, which has gaps and so exits 1, and return the text
/// after its front matter.
fn generate(work: &tempfile::TempDir, id: &str, args: &[&str]) -> String {
    let output = quoin(
        work,
        &[&["dossier", "generate", "--version", "1.0"], args].concat(),
    );
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).lines().count(),
        1,
        "{output:?}"
    );
    let document = fs::read_to_string(work.path().join(format!("repo/dossier/{id}.md"))).unwrap();
    let (_, body) = document.split_once("\n---\n\n").expect("front matter");
    body.to_owned()
}

#[trace("FR-192-AC-5")]
#[test]
fn the_srs_lists_every_criterion_under_its_requirement() {
    let body = generate(&scope(), "DOS-SRS", &["--doc", "srs"]);
    assert_eq!(
        body,
        "# Software requirements specification

## FR-001: Search

The system SHALL search.

Criticality: high

Software safety class: unassigned

| Criterion | Text |
|-----------|------|
| FR-001-AC-1 | A query returns results. |
| FR-001-AC-2 | An empty query is refused. |

## Gaps

- `safety_class_unassigned` FR-001: records no software safety class
"
    );
}

#[trace("FR-194-AC-2", "FR-194-AC-4")]
#[test]
fn the_trace_matrix_reports_untagged_criteria_without_evidence() {
    let body = generate(&scope(), "DOS-TRACE", &["--doc", "trace-matrix"]);
    assert_eq!(
        body,
        "# Trace matrix

## FR-001

Criticality: high

| Criterion | Statement | Design | Method | Static status | Evidence status | Software safety class |
| --- | --- | --- | --- | --- | --- | --- |
| FR-001-AC-1 | A query returns results. | n/a | Test | untagged | no run evidence | unassigned |
| FR-001-AC-2 | An empty query is refused. | n/a | Inspection | untagged | no run evidence | unassigned |

## Gaps

- `safety_class_unassigned` FR-001: records no software safety class
- `unbacked_criterion` FR-001-AC-1: untagged
- `no_evidence` FR-001-AC-1: no run evidence
- `unbacked_criterion` FR-001-AC-2: untagged
- `no_evidence` FR-001-AC-2: no run evidence
"
    );
}

#[trace("FR-195-AC-1")]
#[test]
fn the_rmm_rows_are_the_discharge_commands_rows() {
    let work = scope();
    let selected = [
        "--clause-binding",
        "../binding.json",
        "--as-of",
        "2026-08-15T00:00:00Z",
    ];
    let body = generate(
        &work,
        "DOS-RMM",
        &[&["--doc", "rmm"], &selected[..]].concat(),
    );
    let source = quoin(
        &work,
        &[
            "discharge",
            "--repo",
            ".",
            "--binding",
            "../binding.json",
            "--as-of",
            "2026-08-15T00:00:00Z",
            "--rmm",
            "--json",
        ],
    );
    assert!(source.status.success(), "{source:?}");
    let source: serde_json::Value = serde_json::from_slice(&source.stdout).unwrap();
    assert_eq!(source["rows"].as_array().map(Vec::len), Some(1), "{source}");
    let row = &source["rows"][0];
    let text = |member: &str| row[member].as_str().expect("row member").to_owned();
    assert_eq!(
        (text("clauseId"), text("compliance")),
        ("C-1".to_owned(), "undischarged".to_owned())
    );
    assert_eq!(
        body,
        "# Requirements mapping matrix

As of: 2026-08-15T00:00:00Z

## quire/spec@1

| clauseId | force | applicability | compliance | reason | evidenceRefs | tailoringDescription | tailoringRationale |
| --- | --- | --- | --- | --- | --- | --- | --- |
| C-1 | mandatory | applicable | undischarged | no discharge fact | [] | (none) | (none) |

## Gaps

- `clause_open` C-1: undischarged: no discharge fact
"
    );
}

#[trace("FR-191-AC-41", "FR-191-AC-42", "FR-115-AC-29")]
#[test]
fn only_documents_below_spec_are_requirements() {
    let work = scope();
    let decoys = [
        ("skills/example", "FR-097"),
        ("docs/examples/project/spec", "FR-098"),
        ("tests/fixtures", "FR-099"),
    ];
    for (directory, id) in decoys {
        let decoy = REQUIREMENT.replace("FR-001", id).replace("Search", "Decoy");
        let path = work.path().join("repo").join(directory);
        fs::create_dir_all(&path).unwrap();
        fs::write(path.join(format!("{id}.md")), decoy).unwrap();
    }
    // A requirement-shaped file outside spec/ whose id collides with a record:
    // its extra criterion must not join the record's criteria.
    for directory in ["skills/example", "tests/fixtures"] {
        let colliding = REQUIREMENT.replace(
            "| FR-001-AC-2 |",
            "| FR-001-AC-9 | A decoy criterion. | Test |\n| FR-001-AC-2 |",
        );
        let path = work.path().join("repo").join(directory);
        fs::create_dir_all(&path).unwrap();
        fs::write(path.join("FR-001.md"), colliding).unwrap();
    }
    for (id, args) in [
        ("DOS-SRS", ["--doc", "srs"]),
        ("DOS-TRACE", ["--doc", "trace-matrix"]),
        ("DOS-VR", ["--doc", "verification-report"]),
    ] {
        let body = generate(&work, id, &args);
        assert!(body.contains("FR-001"), "{id}: {body}");
        for (_, decoy) in decoys {
            assert!(!body.contains(decoy), "{id} read {decoy}: {body}");
        }
        assert!(
            !body.contains("FR-001-AC-9"),
            "{id} read a colliding id: {body}"
        );
        for criterion in ["FR-001-AC-1 ", "FR-001-AC-2 "] {
            assert_eq!(
                body.matches(criterion).count(),
                1,
                "{id} {criterion}: {body}"
            );
        }
    }
    let matrix = quoin(&work, &["matrix", "--repo", ".", "--json"]);
    assert!(matrix.status.success(), "{matrix:?}");
    let matrix = String::from_utf8_lossy(&matrix.stdout);
    assert!(matrix.contains("FR-001"), "{matrix}");
    assert!(!matrix.contains("FR-001-AC-9"), "{matrix}");
    for (_, decoy) in decoys {
        assert!(
            !matrix.contains(decoy),
            "quoin matrix listed {decoy}: {matrix}"
        );
    }
    // Every figure of the matrix is derived from the kept requirements: the
    // whole payload, with its reason and parent groups, equals the one over the same
    // repository without the decoys.
    let clean = scope();
    let mut payloads = Vec::new();
    for repository in [&work, &clean] {
        let output = quoin(repository, &["matrix", "--repo", ".", "--json"]);
        assert!(output.status.success(), "{output:?}");
        let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        payloads.push(value);
    }
    assert_eq!(payloads[0], payloads[1]);
}

#[trace("FR-191-AC-41")]
#[test]
fn a_scope_without_a_spec_directory_fails_naming_the_document_root() {
    let work = scope();
    fs::remove_dir_all(work.path().join("repo/spec")).unwrap();
    for (id, document) in [("DOS-SRS", "srs"), ("DOS-TRACE", "trace-matrix")] {
        let output = quoin(
            &work,
            &["dossier", "generate", "--version", "1.0", "--doc", document],
        );
        assert_eq!(output.status.code(), Some(3), "{output:?}");
        let text =
            String::from_utf8_lossy(&output.stdout) + String::from_utf8_lossy(&output.stderr);
        assert!(text.contains("spec"), "{text}");
        assert!(!work.path().join(format!("repo/dossier/{id}.md")).exists());
    }
}
