// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! C and C++ sources through the real binary: tagged tests count (FR-029), the
//! evidence of untagged ones counts whichever version of Quoin recorded it
//! (FR-030), marked code is named (FR-115), and the engine's source warnings
//! reach stderr.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use ix_trace_rs::trace;
use std::path::Path;
use std::process::{Command, Output};

use serde_json::{Value, json};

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

/// The C and C++ tag form of `spec-artifacts-process`.
const C_FAMILY_PATTERN: &str = r#"\A(?://[/!]?[ \t]*|/\*[*!]?[\s*]*)trace:[ \t]*((?:[A-Za-z][A-Za-z0-9_]*(?:-[A-Za-z0-9]+)*-[A-Za-z0-9]*[0-9][A-Za-z0-9]*(?:-[A-Za-z0-9]+)*)(?:\.\.[A-Za-z0-9_-]+)?(?:[ \t]*,[ \t]*(?:[A-Za-z][A-Za-z0-9_]*(?:-[A-Za-z0-9]+)*-[A-Za-z0-9]*[0-9][A-Za-z0-9]*(?:-[A-Za-z0-9]+)*)(?:\.\.[A-Za-z0-9_-]+)?)*|"(?:[A-Za-z][A-Za-z0-9_]*(?:-[A-Za-z0-9]+)*-[A-Za-z0-9]*[0-9][A-Za-z0-9]*(?:-[A-Za-z0-9]+)*)(?:\.\.[A-Za-z0-9_-]+)?"(?:[ \t]*,[ \t]*"(?:[A-Za-z][A-Za-z0-9_]*(?:-[A-Za-z0-9]+)*-[A-Za-z0-9]*[0-9][A-Za-z0-9]*(?:-[A-Za-z0-9]+)*)(?:\.\.[A-Za-z0-9_-]+)?")*)(?:[\s*]*\*/)?\s*\z"#;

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
const WARNED: [(&str, &str, &str); 3] = [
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
];

/// A file whose declarations the engine cannot read.
const UNREAD: (&str, &str) = (
    "src/split.c",
    "int split(int x) {\n#ifdef A\n    if (x) {\n#else\n    if (!x) {\n#endif\n    }\n    return x;\n}\n",
);

const SUITE_RUNS: &str = "spec/evidence/runs/SUITE-1";
const FIRST_RUN: &str = include_str!("../fixtures/c-family-store/run.json");
/// What Quoin 0.53.0 stored for [`FIRST_RUN`] on its default modules.
const STORED_BY_0_53_0: &str = include_str!("../fixtures/c-family-store/bindings-0.53.0.json");
/// What a Quoin that stores origins and cannot read C and C++ stored for it.
const STORED_WITHOUT_C: &str = include_str!("../fixtures/c-family-store/bindings-without-c.json");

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

    /// The untagged tests on a module without C and C++ tag forms, as the default
    /// modules were when C and C++ support came.
    fn untagged() -> Self {
        Self::new(MODULE_HEAD, &untagged(C_TEST), &untagged(CPP_TEST))
    }

    /// The store of an earlier version, which holds [`FIRST_RUN`].
    fn stored(self, bindings: &str) -> Self {
        self.write("spec/evidence/bindings.json", bindings);
        self.write(
            &format!("{SUITE_RUNS}/2026-12-22T00~3A00~3A01Z.json"),
            FIRST_RUN,
        );
        self
    }

    /// Record the results of [`FIRST_RUN`] as a run at this second.
    fn record(&self, second: u32) {
        let run: Value = serde_json::from_str(FIRST_RUN).unwrap();
        self.record_results(second, &run["entries"]);
    }

    fn record_results(&self, second: u32, entries: &Value) {
        self.write("results.json", &json!({ "entries": entries }).to_string());
        let timestamp = format!("2026-12-22T00:00:0{second}Z");
        let mut arguments = vec!["evidence", "record", "--module", ".", "--suite", "SUITE-1"];
        arguments.extend(["--adapter", "entries", "--tool", "ctest 3.30.0"]);
        arguments.extend(["--results", "results.json", "--timestamp", &timestamp]);
        let output = self.quoin(&arguments);
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    }

    /// The origin that the store holds for each test, as `<symbol>: <origin>`.
    fn origins(&self) -> Vec<String> {
        let store = self.dir.path().join("spec/evidence/bindings.json");
        let store: Value = serde_json::from_slice(&std::fs::read(store).unwrap()).unwrap();
        let bindings = store["bindings"].as_array().unwrap().iter();
        let origins = bindings.flat_map(|binding| binding["origins"].as_object().unwrap());
        origins
            .map(|(symbol, origin)| format!("{symbol}: {}", text(origin)))
            .collect()
    }

    /// The detail of each criterion in `quoin matrix`, and the stored tests that
    /// `quoin evidence audit` does not count, as `<symbol>: <reason>`.
    fn evidence(&self) -> (Vec<String>, Vec<String>) {
        let matrix = self.quoin(&["matrix", "--module", "."]);
        assert_eq!(matrix.status.code(), Some(0), "{}", stderr(&matrix));
        let details = String::from_utf8(matrix.stdout)
            .unwrap()
            .lines()
            .filter(|line| line.starts_with("| FR-001 |"))
            .map(|line| line.trim_end_matches(" |").rsplit(" | ").next().unwrap())
            .map(str::to_owned)
            .collect();
        let audit = self.quoin(&["evidence", "audit", "--module", ".", "--json"]);
        let report: Value = serde_json::from_slice(&audit.stdout).unwrap();
        let unbacked = report["unbackedTests"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|test| format!("{}: {}", text(&test["symbol"]), text(&test["reason"])))
            .collect();
        (details, unbacked)
    }

    /// Assert that all three tests count by the run at this second.
    fn assert_counts(&self, second: u32) {
        let (details, unbacked) = self.evidence();
        assert_eq!(details.len(), 3);
        for detail in &details {
            let bound = format!("bound by SUITE-1 (run 2026-12-22T00:00:0{second}Z)");
            assert!(detail.starts_with(&bound), "{details:?}");
        }
        assert_eq!(unbacked, [""; 0]);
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

fn text(value: &Value) -> &str {
    value.as_str().unwrap()
}

/// What stderr holds under this code, as `(message, context)`.
fn diagnostics(output: &Output, code: &str) -> Vec<(String, Value)> {
    stderr(output)
        .lines()
        .filter_map(|line| serde_json::from_str::<Vec<Value>>(line).ok())
        .flatten()
        .filter(|item| item["code"] == code)
        .map(|item| (text(&item["message"]).to_owned(), item["context"].clone()))
        .collect()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn with_forms() -> String {
    let markers = ["c", "cpp"].map(|language| {
        format!(
            "      - name: {language}-trace-comment
        language: {language}
        syntax: comment
        pattern: '{C_FAMILY_PATTERN}'
        template: '// trace: {{ids}}'\n"
        )
    });
    format!("{MODULE_HEAD}{}", markers.concat())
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

/// The module with the C and C++ forms for tests and for code.
fn with_code_forms() -> String {
    let pattern = C_FAMILY_PATTERN.replacen("trace:", "implements:", 1);
    let forms = ["c", "cpp"].map(|language| {
        format!(
            "      - name: {language}-implements-comment
        language: {language}
        syntax: comment
        pattern: '{pattern}'
        template: '// implements: {{ids}}'\n"
        )
    });
    format!("{}    implements:\n{}", with_forms(), forms.concat())
}

const C_CODE: &str = "// implements: FR-001-AC-1
int lamp_start(void) { return 0; }
";

const CPP_CODE: &str = "class Panel {
 public:
  // implements: FR-001-AC-2
  void stop() { on_ = false; }
  void start();

 private:
  bool on_ = false;
};

/* implements: FR-001-AC-3 */
void Panel::start() { on_ = true; }
";

/// An ordinary comment that names each id, above a C function and a C++ method.
const NAMED_ONLY: [(&str, &str); 2] = [
    (
        "src/note.c",
        "// Starts the lamp, see FR-001-AC-1.\nint note(void) { return 0; }\n",
    ),
    (
        "src/note.cpp",
        "struct Note {\n  // FR-001-AC-2, FR-001-AC-3\n  void stop() {}\n};\n",
    ),
];

#[trace("FR-115-AC-37")]
#[test]
fn the_matrix_names_marked_c_and_cpp_code() {
    let tree = Tree::new(&with_code_forms(), &untagged(C_TEST), &untagged(CPP_TEST));
    tree.write("src/lamp.c", C_CODE);
    tree.write("src/panel.cpp", CPP_CODE);
    for (path, source) in NAMED_ONLY {
        tree.write(path, source);
    }
    let text = tree.quoin(&["matrix", "--module", "."]);
    assert_eq!(text.status.code(), Some(0), "{}", stderr(&text));
    let text = String::from_utf8(text.stdout).unwrap();
    let code = "\nCode:\n\n\
        - FR-001-AC-1: src/lamp.c (lamp_start)\n\
        - FR-001-AC-2: src/panel.cpp (Panel.stop)\n\
        - FR-001-AC-3: src/panel.cpp (Panel.start)\n\n";
    assert!(text.contains(code), "{text}");
    assert!(!text.contains("src/note"), "{text}");

    let json = tree.quoin(&["matrix", "--module", ".", "--json"]);
    let json: Value = serde_json::from_slice(&json.stdout).unwrap();
    let mark = |id: &str, path: &str, symbol: &str, form: &str| json!({ "trace_id": id, "path": path, "symbol": symbol, "form": form });
    assert_eq!(
        json["requirements"][0]["implements"],
        json!([
            mark(
                "FR-001-AC-1",
                "src/lamp.c",
                "lamp_start",
                "c-implements-comment"
            ),
            mark(
                "FR-001-AC-2",
                "src/panel.cpp",
                "Panel.stop",
                "cpp-implements-comment"
            ),
            mark(
                "FR-001-AC-3",
                "src/panel.cpp",
                "Panel.start",
                "cpp-implements-comment"
            ),
        ])
    );
    let untagged = ["FR-001-AC-1", "FR-001-AC-2", "FR-001-AC-3"].map(|id| row(id, "untagged", &[]));
    assert_eq!(tree.matrix(), untagged);
}

/// A marked `typedef` of an unnamed struct, union and enum.
fn unnamed_typedefs(prefix: &str) -> String {
    format!(
        "// implements: FR-001-AC-1
typedef struct {{ int on; }} {prefix}_pump_t;

// implements: FR-001-AC-2
typedef union {{ int raw; float scaled; }} {prefix}_cell_t;

// implements: FR-001-AC-3
typedef enum {{ {prefix}_OFF, {prefix}_ON }} {prefix}_mode_t;
"
    )
}

#[trace("FR-115-AC-38")]
#[test]
fn the_matrix_names_marked_unnamed_typedefs_in_c_and_cpp() {
    let tree = Tree::new(&with_code_forms(), &untagged(C_TEST), &untagged(CPP_TEST));
    tree.write("src/types.c", &unnamed_typedefs("c"));
    tree.write("src/types.cpp", &unnamed_typedefs("cpp"));

    let json = tree.quoin(&["matrix", "--module", ".", "--json"]);
    assert_eq!(json.status.code(), Some(0), "{}", stderr(&json));
    let json: Value = serde_json::from_slice(&json.stdout).unwrap();
    let marks = [
        ("FR-001-AC-1", "pump_t"),
        ("FR-001-AC-2", "cell_t"),
        ("FR-001-AC-3", "mode_t"),
    ];
    let expected: Vec<Value> = marks
        .iter()
        .flat_map(|(id, name)| {
            ["c", "cpp"].map(|language| {
                json!({
                    "trace_id": id,
                    "path": format!("src/types.{language}"),
                    "symbol": format!("{language}_{name}"),
                    "form": format!("{language}-implements-comment"),
                })
            })
        })
        .collect();
    assert_eq!(
        json["requirements"][0]["implements"],
        Value::Array(expected)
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
    warned.write(UNREAD.0, UNREAD.1);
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
        for code in ["source-warning", "source-unreadable"] {
            assert_eq!(diagnostics(&without, code), [], "{command:?}");
        }
        assert_eq!(without.status.code(), with.status.code(), "{command:?}");
        assert_eq!(
            judged(&without, &clean),
            judged(&with, &warned),
            "{command:?}"
        );
        let warnings = diagnostics(&with, "source-warning");
        assert_eq!(warnings.len(), WARNED.len(), "{command:?}: {warnings:?}");
        for (path, _, kind) in WARNED {
            assert!(
                warnings.iter().any(|(message, context)| {
                    context["path"] == path && message.starts_with(&format!("{kind}: {path}:"))
                }),
                "{command:?} lacks {kind} for {path}: {warnings:?}"
            );
        }
        let unread = diagnostics(&with, "source-unreadable");
        assert_eq!(unread.len(), 1, "{command:?}: {unread:?}");
        assert_eq!(unread[0].1["files"], UNREAD.0, "{command:?}");
    }
}

/// The report without the list of the inputs that an audit did not read, which
/// only a tree with such an input has (FR-029-AC-37), and without the closing note
/// on what `healthy` covers, which comes after that list.
fn judged(output: &Output, tree: &Tree) -> String {
    let text = stdout_of(output, tree);
    let report = text
        .split("\n\nInputs that this audit did not read:")
        .next()
        .and_then(|text| text.split("\n\nHealthy describes evidence present").next());
    report.unwrap_or_default().trim_end().to_owned()
}

/// A file that cannot be read leaves a test that the source does not name open for
/// the criteria whose ids it holds, and changes no other answer.
#[trace("FR-029-AC-25", "FR-030-AC-49")]
#[test]
fn an_unread_file_decides_only_the_criteria_whose_ids_it_holds() {
    let without = Tree::untagged();
    without.record(1);
    let without_id = Tree::untagged();
    without_id.write(UNREAD.0, UNREAD.1);
    without_id.record(1);
    let with_id = Tree::untagged();
    with_id.write(UNREAD.0, &format!("// FR-001-AC-3\n{}", UNREAD.1));
    with_id.record(1);
    for command in [
        &["matrix", "--module", "."][..],
        &["evidence", "audit", "--module", ".", "--strict"],
    ] {
        let [plain, same, other] =
            [&without, &without_id, &with_id].map(|tree| (tree.quoin(command), tree));
        assert_eq!(diagnostics(&plain.0, "source-unreadable"), []);
        for unread in [&same, &other] {
            let named = diagnostics(&unread.0, "source-unreadable");
            assert_eq!(named.len(), 1, "{command:?}");
            assert_eq!(named[0].1["files"], UNREAD.0, "{command:?}");
        }
        assert_eq!(same.0.status.code(), plain.0.status.code(), "{command:?}");
        assert_eq!(judged(&same.0, same.1), judged(&plain.0, plain.1));
        assert_ne!(judged(&other.0, other.1), judged(&plain.0, plain.1));
    }
    let (details, unbacked) = with_id.evidence();
    assert_eq!(unbacked, ["lamp_turns_on: source-unreadable"]);
    assert_eq!(details[..2], without.evidence().0[..2]);
    let open = "lamp_turns_on is not evaluated: the test was not found and an unread file";
    assert!(details[2].contains(open), "{details:?}");
    assert!(details[2].contains(UNREAD.0), "{details:?}");
}

/// Thirteen warnings of one kind and ten of another: only the first kind has a
/// line for the rest.
#[trace("FR-029-AC-26")]
#[test]
fn at_most_ten_source_warnings_of_a_kind_are_listed() {
    let tree = Tree::untagged();
    let unnamed = |line| format!("int PRIV(name_{line})(int x) {{ return x; }}\n");
    tree.write("src/unnamed.c", &(1..=13).map(unnamed).collect::<String>());
    let hidden = |at| format!("TEST(Panel, Hidden{at}) {{ EXPECT_EQ(1, 1); }}\n");
    let hidden: String = (1..=10).map(hidden).collect();
    tree.write("tests/hidden_test.cpp", &hidden);
    for command in [
        &["matrix", "--module", "."][..],
        &["advise", "--module", "."],
        &["evidence", "audit", "--module", "."],
    ] {
        let warnings = diagnostics(&tree.quoin(command), "source-warning");
        let of_kind = |kind: &str| {
            let own = warnings.iter().filter(|(text, _)| text.starts_with(kind));
            own.map(|(text, _)| text.as_str()).collect::<Vec<_>>()
        };
        let unnamed = of_kind("unnamed-declaration: ");
        assert_eq!(unnamed.len(), 11, "{command:?}: {warnings:?}");
        for (line, text) in (1..=10).zip(&unnamed) {
            let place = format!("unnamed-declaration: src/unnamed.c:{line} ");
            assert!(text.starts_with(&place), "{command:?}: {text}");
        }
        let rest = "unnamed-declaration: 3 more of this kind not listed";
        assert_eq!(unnamed[10], rest, "{command:?}");
        assert_eq!(of_kind("uncounted-test: ").len(), 10, "{command:?}");
        let last = warnings.last().unwrap();
        assert_eq!(last.0, rest, "{command:?}");
        assert_eq!(last.1, json!({"kind": "unnamed-declaration", "left": "3"}));
    }
}

/// A test under its source name in C and in C++, and one that only the runner
/// names, which no module could tag when they were recorded.
#[trace("FR-030-AC-46", "FR-030-AC-47")]
#[test]
fn an_untagged_c_or_cpp_test_recorded_with_c_support_counts() {
    let tree = Tree::untagged();
    tree.record(1);
    tree.assert_counts(1);
    assert_eq!(
        tree.origins(),
        [
            "test_starts_off: untagged",
            "Panel.Stops: untagged",
            "lamp_turns_on: absent"
        ]
    );
}

/// The report of a run of `GoogleTest` 1.17.0, and its source.
const GTEST_REPORT: &str =
    include_str!("../../../quoin-evidence/tests/fixtures/junit/googletest-instances.xml");
const GTEST_SOURCE: &str =
    include_str!("../../../quoin-evidence/tests/fixtures/junit/googletest-instances.cc.txt");

/// `TEST`, `TEST_F`, `TEST_P` and typed tests bind the criteria of their tags. One with a
/// skipped or failed instance binds nothing.
#[trace("FR-033-AC-38", "FR-033-AC-43")]
#[test]
fn a_googletest_report_binds_its_tagged_tests() {
    let tree = Tree::new(&with_forms(), C_TEST, CPP_TEST);
    let rows: Vec<String> = (1..=8)
        .map(|at| format!("| FR-001-AC-{at} | The lamp shall do {at}. | Test |\n"))
        .collect();
    let head = SPEC.split("| FR-001-AC-1").next().unwrap();
    let rows = rows.concat();
    tree.write("spec/FR-001-lamp.md", &format!("{head}{rows}"));
    std::fs::remove_file(tree.dir.path().join("tests/panel_test.cpp")).unwrap();
    // The engine cannot read a file with an instantiation that has no prefix, so the
    // source goes without that line. It declares no test.
    let source = GTEST_SOURCE.replace("INSTANTIATE_TEST_SUITE_P(, ", "// ");
    tree.write("tests/googletest_instances.cc", &source);
    tree.write("results.xml", GTEST_REPORT);
    let mut arguments = vec!["evidence", "record", "--module", ".", "--suite", "SUITE-1"];
    arguments.extend(["--adapter", "junit", "--tool", "googletest 1.17.0"]);
    arguments.extend(["--results", "results.xml"]);
    arguments.extend(["--timestamp", "2026-12-22T00:00:01Z"]);
    let output = tree.quoin(&arguments);
    // The report carries no trace id (FR-030-AC-33).
    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));

    let (details, _) = tree.evidence();
    let bound: Vec<bool> = details
        .iter()
        .map(|detail| detail.starts_with("bound by SUITE-1 "))
        .collect();
    // AC-4 and AC-7 have a skipped instance, AC-5 a failed one.
    assert_eq!(
        bound,
        [true, true, true, false, false, true, false, true],
        "{details:?}"
    );
}

#[trace("FR-030-AC-46")]
#[test]
fn a_c_or_cpp_test_recorded_without_c_support_counts() {
    let tree = Tree::untagged().stored(STORED_WITHOUT_C);
    tree.assert_counts(1);
    tree.record(2);
    tree.assert_counts(2);
}

/// Version 0.53.0 did not store whether the test was in the source.
#[trace("FR-030-AC-46", "FR-030-AC-47", "FR-032-AC-32")]
#[test]
fn a_c_or_cpp_store_of_0_53_0_needs_one_new_recording() {
    let tree = Tree::untagged().stored(STORED_BY_0_53_0);
    let (details, unbacked) = tree.evidence();
    assert_eq!(details.len(), 3);
    for detail in details {
        assert!(detail.contains(" is not evaluated: "), "{detail}");
        assert!(
            detail.ends_with("; run the suite again and record it"),
            "{detail}"
        );
    }
    assert_eq!(
        unbacked,
        [
            "test_starts_off: origin-not-recorded",
            "Panel.Stops: origin-not-recorded",
            "lamp_turns_on: origin-not-recorded"
        ]
    );
    tree.record(2);
    tree.assert_counts(2);
}

/// The module that declares the C and C++ tag forms comes after the recording.
/// Tests without a tag keep counting. A tag that was there at a recording and is
/// removed withdraws the evidence.
#[trace("FR-029-AC-24", "FR-030-AC-46", "FR-030-AC-47")]
#[test]
fn a_module_with_c_and_cpp_tag_forms_that_comes_later_withdraws_only_removed_tags() {
    let recorded = Tree::untagged();
    recorded.record(1);
    let without_c = Tree::untagged().stored(STORED_WITHOUT_C);
    for tree in [recorded, without_c] {
        tree.write("manifest.yaml", &with_forms());
        tree.assert_counts(1);

        tree.write("tests/test_lamp.c", C_TEST);
        tree.write("tests/panel_test.cpp", CPP_TEST);
        tree.assert_counts(1);
        tree.record(2);
        tree.assert_counts(2);

        tree.write("tests/test_lamp.c", &untagged(C_TEST));
        tree.write("tests/panel_test.cpp", &untagged(CPP_TEST));
        let (details, unbacked) = tree.evidence();
        for detail in &details[..2] {
            assert!(detail.contains(" is withdrawn: "), "{detail}");
        }
        assert!(details[2].starts_with("bound by SUITE-1"), "{details:?}");
        assert_eq!(
            unbacked,
            ["test_starts_off: tag-removed", "Panel.Stops: tag-removed"]
        );
    }
}

/// One passing result per criterion, in the order of the criteria.
fn passes(symbols: [&str; 3]) -> Value {
    let ids = ["FR-001-AC-1", "FR-001-AC-2", "FR-001-AC-3"];
    let entry = |(symbol, id)| json!({"symbol": symbol, "outcome": "pass", "traceIds": [id]});
    symbols.into_iter().zip(ids).map(entry).collect()
}

/// A header of a C++ project that ends in `.h` and names the criteria. The results
/// carry names that the source does not have: a `TEST_P` instance, a tagged Rust
/// test as cargo-nextest reports it, and a test in a language that is not read.
#[trace("FR-030-AC-46")]
#[test]
fn a_cpp_header_named_h_that_names_the_criteria_takes_no_evidence_away() {
    let tree = Tree::untagged();
    tree.write(
        "include/lamp.h",
        "#pragma once
#include \"device.h\"
// Implements FR-001-AC-1, FR-001-AC-2 and FR-001-AC-3.
class Lamp : public Device {
 public:
  bool on() const override { return on_; }
 private:
  bool on_ = false;
};
",
    );
    tree.write(
        "tests/lamp_test.cpp",
        "#include <gtest/gtest.h>
#include \"lamp.h\"
class LampP : public ::testing::TestWithParam<int> {};
TEST_P(LampP, StartsOff) { Lamp lamp; EXPECT_FALSE(lamp.on()); }
INSTANTIATE_TEST_SUITE_P(All, LampP, ::testing::Values(1, 2));
",
    );
    tree.write(
        "tests/alarm.rs",
        "#[trace(\"FR-001-AC-2\")]\n#[test]\nfn raises() {}\n",
    );
    tree.write(
        "tests/lamp_test.go",
        "package lamp\nimport \"testing\"\nfunc TestTurnsOn(t *testing.T) {}\n",
    );
    let results = passes([
        "All/LampP.StartsOff/0",
        "alarm-crate::alarm::raises",
        "TestTurnsOn",
    ]);
    tree.record_results(1, &results);
    tree.assert_counts(1);
    let matrix = tree.quoin(&["matrix", "--module", "."]);
    assert_eq!(diagnostics(&matrix, "source-unreadable"), []);
}

/// A Unity runner that also registers a test of another file.
#[trace("FR-029-AC-24", "FR-030-AC-46")]
#[test]
fn a_unity_runner_with_a_test_of_another_file_keeps_its_own_tests() {
    let runner = C_TEST
        .replace("int main", "void test_other(void);\n\nint main")
        .replace("    return", "    RUN_TEST(test_other);\n    return");
    let tree = Tree::new(&with_forms(), &runner, CPP_TEST);
    tree.write("tests/test_other.c", "void test_other(void) {}\n");
    let results = passes(["test_starts_off", "Panel.Stops", "test_other"]);
    tree.record_results(1, &results);
    tree.assert_counts(1);
    let matrix = tree.quoin(&["matrix", "--module", "."]);
    let warnings = diagnostics(&matrix, "source-warning");
    assert!(
        warnings.iter().any(|(message, _)| {
            message.starts_with("unbound-registration: tests/test_lamp.c:")
                && message.contains("RUN_TEST(test_other)")
        }),
        "{warnings:?}"
    );
    let status = tree.matrix();
    assert_eq!(
        status[0],
        row("FR-001-AC-1", "tagged", &["tests/test_lamp.c"])
    );
}

/// A Unity test in a `.h` that also holds a C++ class. The class came after the
/// recording, so a test that is no longer found would be withdrawn.
#[trace("FR-029-AC-24", "FR-030-AC-46")]
#[test]
fn a_unity_test_in_a_header_with_a_guarded_cpp_class_stays_a_test() {
    let tree = Tree::new(&with_forms(), "", CPP_TEST);
    tree.write("tests/test_lamp.h", C_TEST);
    tree.record(1);
    tree.assert_counts(1);
    let class = "#ifdef __cplusplus
class Lamp { public: bool on() const { return on_; } bool on_; };
#endif

int main";
    tree.write("tests/test_lamp.h", &C_TEST.replace("int main", class));
    tree.assert_counts(1);
    assert_eq!(
        tree.matrix()[0],
        row("FR-001-AC-1", "tagged", &["tests/test_lamp.h"])
    );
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

/// Two headers that name a criterion, each with a macro name that the class
/// reader has to pass over.
const MACRO_HEADERS: [&str; 2] = [
    "// Lamp, see FR-001-AC-3.
class LAMP_API Lamp : public Device {
 public:
  void on();
};
",
    "// Panel, see FR-001-AC-3.
class Panel : public QObject {
  Q_OBJECT
 public:
  void stop();
};
",
];

struct RecordedBeside {
    detail: String,
    unread: Vec<(String, Value)>,
    warned: Vec<(String, Value)>,
    unbacked: Vec<String>,
}

/// The matrix detail of FR-001-AC-3, what stderr names as unread, the source
/// warnings that name `path` and the tests that the audit does not count, with
/// `header` at `path` and a recorded test of the criterion that no source names.
fn recorded_beside(path: &str, header: &str) -> RecordedBeside {
    let tree = Tree::new(&with_forms(), C_TEST, CPP_TEST);
    tree.write(path, header);
    tree.record_results(
        1,
        &json!([{ "symbol": "bench_turns_on", "outcome": "pass", "traceIds": ["FR-001-AC-3"] }]),
    );
    let matrix = tree.quoin(&["matrix", "--module", "."]);
    let mut warned = diagnostics(&matrix, "source-warning");
    warned.retain(|(message, context)| format!("{message} {context}").contains(path));
    let (details, unbacked) = tree.evidence();
    RecordedBeside {
        detail: details[2].clone(),
        unread: diagnostics(&matrix, "source-unreadable"),
        warned,
        unbacked,
    }
}

#[trace("FR-029-AC-32")]
#[test]
fn a_cpp_header_behind_a_macro_name_leaves_its_criterion_evaluated() {
    for header in MACRO_HEADERS {
        let found = recorded_beside("src/lamp.hpp", header);
        let detail = &found.detail;
        assert!(detail.starts_with("bound by SUITE-1"), "{header}{detail}");
        assert_eq!(found.unread, [], "{header}");
        assert_eq!(found.warned, [], "{header}");
        assert_eq!(found.unbacked, [""; 0], "{header}");
    }
    // The same record beside a file that cannot be read, which names the criterion.
    let split = format!("// FR-001-AC-3\n{}", UNREAD.1);
    let found = recorded_beside(UNREAD.0, &split);
    let (detail, unread) = (&found.detail, &found.unread);
    assert!(detail.contains("not evaluated"), "{detail}");
    assert_eq!(unread.len(), 1, "{unread:?}");
    assert_eq!(found.unbacked, ["bench_turns_on: source-unreadable"]);
}
