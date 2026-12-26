// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Ada sources through the real binary: a module that declares a `language:
//! ada` tag form loads, a tagged test counts, and a file the engine cannot
//! read whole is named (FR-029).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use ix_trace_rs::trace;
use std::process::Command;

use serde_json::Value;

const MODULE: &str = r"name: quoin-cli-ada-fixture
version: 0.1.0
description: Fixture module for Ada sources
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
      - name: ada-trace-comment
        language: ada
        syntax: comment
        pattern: '\A--[ \t]*trace:[ \t]*(FR-[0-9]+-AC-[0-9]+)\s*\z'
        template: '-- trace: {ids}'
";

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
| FR-001-AC-3 | The lamp shall turn on. | Test |
";

const TESTS: &str = "package body Lamp_Tests is

   -- trace: FR-001-AC-1
   procedure Test_Starts_Off is
   begin
      null;
   end Test_Starts_Off;

   procedure Test_Stops is
   begin
      null;
   end Test_Stops;

end Lamp_Tests;
";

/// A tag in an Ada file with a syntax error.
const UNREAD: &str = "package body Broken_Tests is

   -- trace: FR-001-AC-3
   procedure Test_Turns_On is
   begin
      null
   end Test_Turns_On;
";

#[trace("FR-029-AC-31")]
#[test]
fn tagged_ada_tests_count_and_an_unread_ada_file_is_named() {
    let dir = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("spec")).unwrap();
    std::fs::create_dir_all(dir.path().join("tests")).unwrap();
    for (path, text) in [
        ("manifest.yaml", MODULE),
        ("spec/FR-001-lamp.md", SPEC),
        ("tests/lamp_tests.adb", TESTS),
        ("tests/broken_tests.adb", UNREAD),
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
        [
            ("FR-001-AC-1", "tagged"),
            ("FR-001-AC-2", "untagged"),
            ("FR-001-AC-3", "untagged"),
        ]
    );
    assert!(
        stderr
            .lines()
            .any(|line| line.contains("source-unreadable")
                && line.contains("tests/broken_tests.adb")),
        "{stderr}"
    );
}
