// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! C and C++ sources through the real binary (FR-029): tagged tests count, an
//! untagged tree is computed, and the engine's source warnings reach stderr.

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

const MODULE_HEAD: &str = r##"name: quoin-cli-c-family-fixture
version: 0.1.0
description: Fixture module for C and C++ sources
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
      - name: rust-trace-attribute
        language: rust
        pattern: '#\[trace\(([^)]*)\)\]'
        template: "#[trace({ids})]"
"##;

const C_FAMILY_MARKERS: &str = r#"      - name: c-trace-comment
        language: c
        syntax: comment
        pattern: '//\s*trace:\s*(.+)'
        template: "// trace: {ids}"
      - name: cpp-trace-comment
        language: cpp
        syntax: comment
        pattern: '//\s*trace:\s*(.+)'
        template: "// trace: {ids}"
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

const C_TEST: &str = r#"#include "unity.h"

// trace: FR-001-AC-1
void test_starts_off(void) { TEST_ASSERT_EQUAL(0, 0); }

int main(void) {
    UNITY_BEGIN();
    RUN_TEST(test_starts_off);
    return UNITY_END();
}
"#;

const CPP_TEST: &str = "#include <gtest/gtest.h>

// trace: FR-001-AC-2
TEST(Panel, Stops) { EXPECT_EQ(1, 1); }
";

/// One definition for each warning of the engine that Quoin must pass on.
const WARNED: [(&str, &str, &str); 4] = [
    (
        "src/unnamed.c",
        "int PRIV(name)(int x) { return x; }\n",
        "unnamed-declaration",
    ),
    (
        "src/nested.c",
        "void outer(void) {\n    int inner(int x) { return x; }\n    inner(1);\n}\n",
        "definition-in-body",
    ),
    (
        "tests/hidden_test.cpp",
        "#include <gtest/gtest.h>\n#ifdef HAS_X\nTEST(Panel, Hidden) { EXPECT_EQ(1, 1); }\n#endif\n",
        "uncounted-test",
    ),
    (
        "src/split.c",
        "int split(int x) {\n#ifdef A\n    if (x) {\n#else\n    if (!x) {\n#endif\n    }\n    return x;\n}\n",
        "unresolvable declaration structure",
    ),
];

struct Tree {
    dir: tempfile::TempDir,
    home: tempfile::TempDir,
}

impl Tree {
    fn new(module: &str, c_test: &str, cpp_test: &str) -> Self {
        let tree = Self {
            dir: tempfile::tempdir().unwrap(),
            home: tempfile::tempdir().unwrap(),
        };
        tree.write("manifest.yaml", module);
        tree.write("spec/FR-001-lamp.md", SPEC);
        tree.write("tests/test_lamp.c", c_test);
        tree.write("tests/panel_test.cpp", cpp_test);
        tree
    }

    fn write(&self, relative: &str, text: &str) {
        let path = self.dir.path().join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    /// A stand-in verifier that only identifies itself, an empty signer file
    /// and a committed repository: what `formal-rules coverage` asks for.
    fn verifier(&self) -> (String, String) {
        let tool = self.home.path().join("engineering-assurance");
        quoin_test_support::write_script(&tool, b"#!/bin/sh\necho 'engineering-assurance 0.0.0'\n")
            .unwrap();
        let signers = self.home.path().join("allowed-signers");
        std::fs::write(&signers, "").unwrap();
        for arguments in [
            &["init", "-q"] as &[&str],
            &["add", "-A"],
            &[
                "-c",
                "user.name=test",
                "-c",
                "user.email=test@example.invalid",
                "-c",
                "commit.gpgsign=false",
                "commit",
                "-qm",
                "fixture",
            ],
        ] {
            let status = Command::new("git")
                .current_dir(self.dir.path())
                .args(arguments)
                .status()
                .unwrap();
            assert!(status.success(), "git {arguments:?}");
        }
        (tool.display().to_string(), signers.display().to_string())
    }

    fn quoin(&self, arguments: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_quoin"))
            .current_dir(self.dir.path())
            .env("IX_HOME", self.home.path())
            .env("GIT_CEILING_DIRECTORIES", self.dir.path().parent().unwrap())
            .args(arguments)
            .output()
            .expect("the native quoin binary runs")
    }

    /// `(id, static_status, binder paths)` for each criterion of the matrix.
    fn matrix(&self) -> Vec<(String, String, Vec<String>)> {
        let output = self.quoin(&["matrix", "--module", ".", "--json"]);
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
        let matrix: Value = serde_json::from_slice(&output.stdout).unwrap();
        matrix["requirements"][0]["criteria"]
            .as_array()
            .unwrap()
            .iter()
            .map(|criterion| {
                (
                    criterion["id"].as_str().unwrap().to_owned(),
                    criterion["static_status"].as_str().unwrap().to_owned(),
                    criterion["binders"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|binder| binder["path"].as_str().unwrap().to_owned())
                        .collect(),
                )
            })
            .collect()
    }
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn with_forms() -> String {
    format!("{MODULE_HEAD}{C_FAMILY_MARKERS}")
}

fn untagged(source: &str) -> String {
    source
        .lines()
        .filter(|line| !line.starts_with("// trace:"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn row(id: &str, status: &str, paths: &[&str]) -> (String, String, Vec<String>) {
    (
        id.to_owned(),
        status.to_owned(),
        paths.iter().map(|path| (*path).to_owned()).collect(),
    )
}

#[trace("FR-029-AC-24")]
#[test]
fn tagged_c_and_cpp_tests_count_in_the_matrix() {
    let tree = Tree::new(&with_forms(), C_TEST, CPP_TEST);
    assert_eq!(
        tree.matrix(),
        [
            row("FR-001-AC-1", "tagged", &["tests/test_lamp.c"]),
            row("FR-001-AC-2", "tagged", &["tests/panel_test.cpp"]),
            row("FR-001-AC-3", "untagged", &[]),
        ]
    );
}

#[trace("FR-029-AC-24")]
#[test]
fn a_c_and_cpp_tree_without_tags_or_tag_forms_is_computed() {
    let none = [
        row("FR-001-AC-1", "untagged", &[]),
        row("FR-001-AC-2", "untagged", &[]),
        row("FR-001-AC-3", "untagged", &[]),
    ];
    let without_tags = Tree::new(&with_forms(), &untagged(C_TEST), &untagged(CPP_TEST));
    assert_eq!(without_tags.matrix(), none);
    let without_forms = Tree::new(MODULE_HEAD, C_TEST, CPP_TEST);
    assert_eq!(without_forms.matrix(), none);
}

#[trace("FR-029-AC-25")]
#[test]
fn each_source_walking_command_writes_the_source_warnings_to_stderr() {
    const RESULTS: &str =
        r#"{"entries":[{"symbol":"test_starts_off","outcome":"pass","traceIds":["FR-001-AC-1"]}]}"#;
    let commands: [&[&str]; 6] = [
        &["matrix", "--module", "."],
        &["matrix", "--module", ".", "--json"],
        &["advise", "--module", "."],
        &[
            "evidence",
            "record",
            "--module",
            ".",
            "--suite",
            "SUITE-1",
            "--tool",
            "unity 2.6.1",
            "--results",
            "results.json",
            "--timestamp",
            "2026-01-01T00:00:00Z",
        ],
        &["evidence", "audit", "--module", "."],
        &["formal-rules", "coverage", "--module", "."],
    ];
    let clean = Tree::new(&with_forms(), C_TEST, CPP_TEST);
    let warned = Tree::new(&with_forms(), C_TEST, CPP_TEST);
    for tree in [&clean, &warned] {
        tree.write("results.json", RESULTS);
    }
    for (path, source, _) in WARNED {
        warned.write(path, source);
    }
    let verifiers = [&clean, &warned].map(Tree::verifier);
    for command in commands {
        let [without, with] =
            [(&clean, &verifiers[0]), (&warned, &verifiers[1])].map(|(tree, (tool, signers))| {
                let mut arguments = command.to_vec();
                if command[0] == "formal-rules" {
                    arguments.extend([
                        "--engineering-assurance",
                        tool,
                        "--allowed-signers",
                        signers,
                    ]);
                }
                tree.quoin(&arguments)
            });
        assert!(
            !stderr(&without).contains("source-warning"),
            "{command:?}: {}",
            stderr(&without)
        );
        assert_eq!(without.status.code(), with.status.code(), "{command:?}");
        assert_eq!(
            stdout_of(&without, &clean),
            stdout_of(&with, &warned),
            "{command:?}"
        );
        let diagnostics = stderr(&with);
        for (path, _, warning) in WARNED {
            assert!(
                diagnostics.lines().any(|line| {
                    serde_json::from_str::<Vec<Value>>(line).is_ok_and(|items| {
                        items.iter().any(|item| {
                            item["code"] == "source-warning"
                                && item["context"]["path"] == path
                                && item["message"].as_str().unwrap().contains(warning)
                        })
                    })
                }),
                "{command:?} lacks {warning} for {path}: {diagnostics}"
            );
        }
    }
}

/// Stdout with the temporary repository's own path removed.
fn stdout_of(output: &Output, tree: &Tree) -> String {
    let root: &Path = tree.dir.path();
    String::from_utf8_lossy(&output.stdout)
        .replace(
            &root.canonicalize().unwrap().display().to_string(),
            "<repo>",
        )
        .replace(&root.display().to_string(), "<repo>")
}
