// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Java sources through the real binary: a module that declares `java_annotation`
//! forms loads, marked code and tests are named, and a file the engine cannot
//! read whole is named (FR-029).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use ix_trace_rs::trace;
use std::path::Path;
use std::process::{Command, Output};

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
        template: '@Trace({ {ids} })'
    implements:
      - name: java-implements-annotation
        language: java
        syntax: java_annotation
        pattern: '\A@Implements\s*\(\s*("FR-[0-9]+-AC-[0-9]+")\s*\)\z'
        template: '@Implements({ {ids} })'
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
| FR-001-AC-3 | The lamp shall turn on. | Test |
";

const CODE: &str = r#"package plant;

@Implements("FR-001-AC-1")
public final class Lamp {
    @Implements("FR-001-AC-1")
    public void off() { }

    // @Implements("FR-001-AC-2")
    public void stop() { }
}
"#;

const TESTS: &str = r#"package plant;

class LampTest {
    @Test
    @Trace("FR-001-AC-1")
    void startsOff() { }

    // @Trace("FR-001-AC-2")
    @Test
    void stops() { }
}
"#;

/// A marked test in a Java file with a syntax error.
const UNREAD: &str = r#"class BrokenTest {
    @Test
    @Trace("FR-001-AC-3")
    void turnsOn() { int x = ; }
}
"#;

/// A repository that holds the fixture module, its requirement and `files`.
fn repository(files: &[(&str, &str)]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for (path, text) in [("manifest.yaml", MODULE), ("spec/FR-001-lamp.md", SPEC)]
        .iter()
        .chain(files)
    {
        let path = dir.path().join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    crate::suite_registry::declare_suites(dir.path(), &["SUITE-1"]);
    dir
}

fn quoin(dir: &Path, home: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_quoin"))
        .current_dir(dir)
        .env("IX_HOME", home)
        .env("GIT_CEILING_DIRECTORIES", dir.parent().unwrap())
        .args(arguments)
        .output()
        .expect("the native quoin binary runs")
}

/// Stdout and stderr of `quoin matrix`, which must succeed.
fn matrix(dir: &Path, home: &Path, arguments: &[&str]) -> (String, String) {
    let arguments = [&["matrix", "--module", "."], arguments].concat();
    let output = quoin(dir, home, &arguments);
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert_eq!(output.status.code(), Some(0), "{stderr}");
    (String::from_utf8_lossy(&output.stdout).into_owned(), stderr)
}

#[trace("FR-029-AC-34")]
#[test]
fn marked_java_code_and_tests_are_named_and_an_unread_java_file_is_named() {
    let dir = repository(&[
        ("src/Lamp.java", CODE),
        ("tests/LampTest.java", TESTS),
        ("tests/BrokenTest.java", UNREAD),
    ]);
    let home = tempfile::tempdir().unwrap();

    let (shown, _) = matrix(dir.path(), home.path(), &[]);
    let code = "\nCode:\n\n- FR-001-AC-1: src/Lamp.java (plant.Lamp, plant.Lamp.off)\n\n";
    assert!(shown.contains(code), "{shown}");

    let (json, stderr) = matrix(dir.path(), home.path(), &["--json"]);
    let report: Value = serde_json::from_str(&json).unwrap();
    let statuses: Vec<(&str, &str)> = report["requirements"][0]["criteria"]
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
        stderr.lines().any(
            |line| line.contains("source-unreadable") && line.contains("tests/BrokenTest.java")
        ),
        "{stderr}"
    );
}

/// Surefire writes the class and the method apart, and the run binds all the same.
#[trace("FR-033-AC-38")]
#[test]
fn a_surefire_result_of_a_marked_java_test_binds() {
    let dir = repository(&[("tests/LampTest.java", TESTS)]);
    let home = tempfile::tempdir().unwrap();
    let results = home.path().join("surefire.xml");
    std::fs::write(
        &results,
        r#"<testsuite><testcase classname="plant.LampTest" name="startsOff"/></testsuite>"#,
    )
    .unwrap();
    let results = results.to_str().unwrap();

    let recorded = quoin(
        dir.path(),
        home.path(),
        &[
            "evidence",
            "record",
            "--module",
            ".",
            "--suite",
            "SUITE-1",
            "--adapter",
            "junit",
            "--tool",
            "maven-surefire 3.5.2",
            "--results",
            results,
        ],
    );

    // No case of a Surefire report carries a trace id; the tag in the source binds, so the
    // command exits 0 without the warning (FR-030-AC-33).
    let stderr = String::from_utf8_lossy(&recorded.stderr);
    assert_eq!(recorded.status.code(), Some(0), "{stderr}");
    assert!(!stderr.contains("no entry carries a trace id"), "{stderr}");
    let (json, _) = matrix(dir.path(), home.path(), &["--json"]);
    let report: Value = serde_json::from_str(&json).unwrap();
    let run = &report["requirements"][0]["criteria"][0]["evidence_detail"]["bindings"][0];
    assert_eq!(run["run"]["outcomes"]["pass"], 1, "{json}");
}
