// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Java sources through the real binary: a module that declares a `language:
//! java` annotation form loads, and a marked test counts (FR-029).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use ix_trace_rs::trace;
use std::process::Command;

use serde_json::Value;

const MODULE: &str = r#"name: quoin-cli-java-fixture
version: 0.1.0
description: Fixture module for Java sources
artifact_types:
  - name: FR
    grammar_ref: iso-spec-core
    defaults:
      id_pattern: FR-{next:03d}
verification_catalog:
  unit-testing:
    name: Unit testing
    class: Test
    definition: Exercise the behavior under test.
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
  trace_tags:
    markers:
      - name: java-trace-annotation
        language: java
        syntax: java_annotation
        pattern: '\A@Trace\s*\(\s*("FR-[0-9]+-AC-[0-9]+")\s*\)\z'
        template: '@Trace({ids})'
"#;

const SPEC: &str = "---
id: FR-001
type: FR
title: Lamp
---

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-001-AC-1 | The lamp shall be off at start. | Test |
| FR-001-AC-2 | The panel shall stop. | Test |
";

const TESTS: &str = r#"class LampTest {
    @Test
    @Trace("FR-001-AC-1")
    void startsOff() {}

    @Test
    void stops() {}
}
"#;

#[trace("FR-029-AC-34")]
#[test]
fn a_marked_java_test_counts_as_tagged() {
    let dir = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("spec")).unwrap();
    std::fs::create_dir_all(dir.path().join("tests")).unwrap();
    for (path, text) in [
        ("manifest.yaml", MODULE),
        ("spec/FR-001-lamp.md", SPEC),
        ("tests/LampTest.java", TESTS),
    ] {
        std::fs::write(dir.path().join(path), text).unwrap();
    }

    let output = Command::new(env!("CARGO_BIN_EXE_quoin"))
        .current_dir(dir.path())
        .env("IX_HOME", home.path())
        .env("GIT_CEILING_DIRECTORIES", dir.path().parent().unwrap())
        .args(["matrix", "--module", ".", "--json"])
        .output()
        .expect("the native quoin binary runs");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "{stderr}");

    let matrix: Value = serde_json::from_slice(&output.stdout).unwrap();
    let statuses: Vec<(&str, &str)> = matrix["requirements"][0]["criteria"]
        .as_array()
        .unwrap()
        .iter()
        .map(|criterion| {
            (
                criterion["id"].as_str().unwrap(),
                criterion["static_status"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        statuses,
        [("FR-001-AC-1", "tagged"), ("FR-001-AC-2", "untagged")]
    );
}
