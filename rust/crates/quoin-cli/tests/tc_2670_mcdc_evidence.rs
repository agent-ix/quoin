// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! FR-298 through the real binary, over unedited llvm-cov exports
//! (`fixtures/mcdc`).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

mod installed_binary;
#[path = "suite_registry/mod.rs"]
mod suite_registry;

use ix_trace_rs::trace;
use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use std::process::{Command, Output};

const DOSE_C: &str = include_str!("fixtures/mcdc/src/dose.c");
const PLAIN_C: &str = include_str!("fixtures/mcdc/src/plain.c");
const MAIN2_C: &str = include_str!("fixtures/mcdc/src/main2.c");
const DOSE: &str = include_str!("fixtures/mcdc/dose.json");
const SUMMARY_ONLY: &str = include_str!("fixtures/mcdc/summary-only.json");
const NO_MCDC: &str = include_str!("fixtures/mcdc/no-mcdc.json");
const MIXED: &str = include_str!("fixtures/mcdc/mixed.json");
const COMMENTED_C: &str = include_str!("fixtures/mcdc/src/commented.c");
const ALIASED_C: &str = include_str!("fixtures/mcdc/src/aliased.c");
const COMMENTED: &str = include_str!("fixtures/mcdc/commented.json");
const ALIASED: &str = include_str!("fixtures/mcdc/aliased.json");
const GATE_C: &str = include_str!("fixtures/mcdc/src/gate.c");
const GATE: &str = include_str!("fixtures/mcdc/gate.json");
const MACROS_C: &str = include_str!("fixtures/mcdc/src/macros.c");
const HALFMACRO_C: &str = include_str!("fixtures/mcdc/src/halfmacro.c");
const MACROS: &str = include_str!("fixtures/mcdc/macros.json");
const HALFMACRO: &str = include_str!("fixtures/mcdc/halfmacro.json");
const OPERANDS_C: &str = include_str!("fixtures/mcdc/src/operands.c");
const OPERANDS: &str = include_str!("fixtures/mcdc/operands.json");
const OPERANDS_LLVM19: &str = include_str!("fixtures/mcdc/operands-llvm19.json");
const SINGLE: &str = include_str!("fixtures/mcdc/single.json");
const MACRO_C: &str = include_str!("fixtures/mcdc/src/macro.c");
const MACRO: &str = include_str!("fixtures/mcdc/macro.json");
const MACRO_LLVM19: &str = include_str!("fixtures/mcdc/macro-llvm19.json");
const DOSE_LLVM: [&str; 3] = [
    include_str!("fixtures/mcdc/dose-llvm18.json"),
    include_str!("fixtures/mcdc/dose-llvm19.json"),
    include_str!("fixtures/mcdc/dose-llvm20.json"),
];

const RUN_AT: &str = "2026-12-01T00:00:00Z";
const IMPLEMENTS_PATTERN: &str = r#"\A(?://[/!]?[ 	]*|/\*[*!]?[\s*]*)implements:[ 	]*((?:[A-Za-z][A-Za-z0-9_]*(?:-[A-Za-z0-9]+)*-[A-Za-z0-9]*[0-9][A-Za-z0-9]*(?:-[A-Za-z0-9]+)*)(?:\.\.[A-Za-z0-9_-]+)?(?:[ 	]*,[ 	]*(?:[A-Za-z][A-Za-z0-9_]*(?:-[A-Za-z0-9]+)*-[A-Za-z0-9]*[0-9][A-Za-z0-9]*(?:-[A-Za-z0-9]+)*)(?:\.\.[A-Za-z0-9_-]+)?)*|"(?:[A-Za-z][A-Za-z0-9_]*(?:-[A-Za-z0-9]+)*-[A-Za-z0-9]*[0-9][A-Za-z0-9]*(?:-[A-Za-z0-9]+)*)(?:\.\.[A-Za-z0-9_-]+)?"(?:[ 	]*,[ 	]*"(?:[A-Za-z][A-Za-z0-9_]*(?:-[A-Za-z0-9]+)*-[A-Za-z0-9]*[0-9][A-Za-z0-9]*(?:-[A-Za-z0-9]+)*)(?:\.\.[A-Za-z0-9_-]+)?")*)(?:[\s*]*\*/)?\s*\z"#;

const MODULE: &str = r##"name: quoin-cli-mcdc-fixture
version: 0.1.0
description: Fixture module for MC/DC evidence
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
  trace_tags:
    markers:
      - name: rust-trace-attribute
        language: rust
        pattern: '#\[trace\(([^)]*)\)\]'
        template: "#[trace({ids})]"
    implements:
      - name: c-implements-comment
        language: c
        syntax: comment
        pattern: 'PATTERN'
        template: '// implements: {ids}'
"##;

const SPEC: &str = "---\nid: FR-001\ntype: FR\ntitle: Dose\n---\n\n## Acceptance Criteria\n\n| ID | Criteria | Verification |\n|----|----------|--------------|\n| FR-001-AC-1 | It delivers only when armed. | Test |\n| FR-001-AC-2 | It accepts a dose in range. | Test |\n| FR-001-AC-3 | It stops. | Test |\n";

struct Tree {
    repo: tempfile::TempDir,
    home: tempfile::TempDir,
}

impl Tree {
    /// A repository with the measured source and no recorded run.
    fn new() -> Self {
        let tree = Self {
            repo: tempfile::tempdir().unwrap(),
            home: tempfile::tempdir().unwrap(),
        };
        tree.write(
            "manifest.yaml",
            &MODULE.replace("PATTERN", IMPLEMENTS_PATTERN),
        );
        tree.write("spec/FR-001-dose.md", SPEC);
        tree.write("src/dose.c", DOSE_C);
        suite_registry::declare_suites(tree.repo.path(), &["SUITE-1", "SUITE-2", "SUITE-MCDC"]);
        tree.write(
            "spec/evidence/footprints.yaml",
            "protocol: quoin.evidence-footprint/v1\nsuites:\n  SUITE-1: [src]\n",
        );
        let init = Command::new("git")
            .args(["init", "-q"])
            .current_dir(tree.repo.path())
            .status()
            .unwrap();
        assert!(init.success());
        tree
    }

    /// A repository whose measured program is `name`, with a recorded run.
    fn measuring(name: &str, text: &str) -> Self {
        let tree = Self::new();
        fs::remove_file(tree.repo.path().join("src/dose.c")).unwrap();
        tree.write(name, text);
        tree.record_tests(RUN_AT);
        tree
    }

    fn with_run() -> Self {
        let tree = Self::new();
        tree.record_tests(RUN_AT);
        tree
    }

    fn write(&self, relative: &str, text: &str) {
        let path = self.repo.path().join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn results(&self, name: &str, text: &str) -> String {
        let path = self.home.path().join(name);
        fs::write(&path, text).unwrap();
        path.to_str().unwrap().to_owned()
    }

    fn quoin(&self, args: &[&str]) -> Output {
        Command::new(installed_binary::quoin_binary())
            .args(args)
            .current_dir(self.repo.path())
            .env("IX_HOME", self.home.path())
            .env(
                "GIT_CEILING_DIRECTORIES",
                self.repo.path().parent().unwrap(),
            )
            .output()
            .unwrap()
    }

    fn record_tests(&self, timestamp: &str) {
        let results = self.results(
            "tests.json",
            r#"{"entries":[{"symbol":"dose_test","outcome":"pass"}]}"#,
        );
        let output = self.quoin(&[
            "evidence",
            "record",
            "--module",
            ".",
            "--suite",
            "SUITE-1",
            "--tool",
            "unit 1.0.0",
            "--results",
            &results,
            "--timestamp",
            timestamp,
        ]);
        assert!(
            self.repo.path().join("spec/evidence/runs/SUITE-1").is_dir(),
            "{output:?}"
        );
    }

    fn record_export(&self, export: &str, extra: &[&str]) -> Output {
        let results = self.results("export.json", export);
        let mut args = vec![
            "evidence",
            "record",
            "--module",
            ".",
            "--suite",
            "SUITE-MCDC",
            "--tool",
            "llvm-cov 21.0.0",
            "--adapter",
            "llvm-cov-mcdc",
            "--results",
            &results,
            "--json",
        ];
        args.extend(extra);
        self.quoin(&args)
    }

    fn record(&self, export: &str, timestamp: &str) -> Output {
        let test_run = format!("SUITE-1@{RUN_AT}");
        self.record_export(
            export,
            &[
                "--test-run",
                &test_run,
                "--timestamp",
                timestamp,
                "--discharges",
                "FR-001-AC-1",
            ],
        )
    }

    fn scan(&self, output: &Output) -> Value {
        let payload: Value =
            serde_json::from_slice(&output.stdout).unwrap_or_else(|_| panic!("{output:?}"));
        let path = Path::new(payload["scan_path"].as_str().unwrap());
        serde_json::from_slice(&fs::read(self.repo.path().join(path)).unwrap()).unwrap()
    }

    fn report(&self) -> (Option<i32>, Value) {
        let output = self.quoin(&[
            "evidence",
            "mcdc",
            "--suite",
            "SUITE-MCDC",
            "--module",
            ".",
            "--json",
        ]);
        let report =
            serde_json::from_slice(&output.stdout).unwrap_or_else(|_| panic!("{output:?}"));
        (output.status.code(), report)
    }

    /// Nothing of a refused export is stored.
    fn refuses(&self, output: &Output, reason: &str) {
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{output:?}");
        assert!(stderr.contains(reason), "{reason:?} not in {stderr}");
        assert!(!self.repo.path().join("spec/evidence/scans").exists());
    }
}

fn statuses(report: &Value) -> Vec<(&str, &str)> {
    report["requirements"]
        .as_array()
        .unwrap()
        .iter()
        .map(|it| (it["id"].as_str().unwrap(), it["status"].as_str().unwrap()))
        .collect()
}

fn states(decision: &Value) -> Vec<&str> {
    decision["conditions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|it| it["state"].as_str().unwrap())
        .collect()
}

#[trace("FR-298-AC-1", "FR-298-AC-5")]
#[test]
fn tc_2670_a_real_export_is_reported_per_decision_and_requirement() {
    let tree = Tree::with_run();
    let output = tree.record(DOSE, "2026-12-02T00:00:00Z");
    assert!(output.status.success(), "{output:?}");
    let scan = tree.scan(&output);
    let coverage = &scan["structuralCoverage"];
    assert_eq!(
        coverage["testRun"],
        json!({ "suite": "SUITE-1", "timestamp": RUN_AT })
    );
    let id = Command::new("git")
        .args(["hash-object", "src/dose.c"])
        .current_dir(tree.repo.path())
        .output()
        .unwrap();
    assert_eq!(
        coverage["objects"]["src/dose.c"]["id"],
        String::from_utf8(id.stdout).unwrap().trim()
    );
    assert_eq!(scan["rulesEvaluated"], 2);
    assert_eq!(scan["findings"].as_array().unwrap().len(), 1);
    assert_eq!(scan["findings"][0]["ruleId"], "mcdc-uncovered-condition");
    assert!(scan["findings"][0].get("closed").is_none());

    let (status, report) = tree.report();
    assert_eq!(status, Some(1));
    assert_eq!(report["scan"]["state"], "current");
    assert_eq!(
        statuses(&report),
        [("FR-001-AC-1", "uncovered"), ("FR-001-AC-2", "covered")]
    );
    let decisions = report["decisions"].as_array().unwrap();
    assert_eq!(decisions.len(), 2);
    assert_eq!(decisions[0]["requirements"], json!(["FR-001-AC-1"]));
    assert_eq!(states(&decisions[0]), ["covered", "covered", "uncovered"]);
    assert_eq!(decisions[1]["requirements"], json!(["FR-001-AC-2"]));
    assert_eq!(states(&decisions[1]), ["covered", "covered"]);

    let text = tree.quoin(&["evidence", "mcdc", "--suite", "SUITE-MCDC", "--module", "."]);
    let text = String::from_utf8(text.stdout).unwrap();
    assert!(
        text.contains("requirement FR-001-AC-1: uncovered"),
        "{text}"
    );
    assert!(text.contains("condition 3: missing"), "{text}");
}

#[trace("FR-298-AC-2")]
#[test]
fn tc_2670_an_export_without_whole_mcdc_data_is_refused() {
    let tree = Tree::new();
    tree.write("src/plain.c", PLAIN_C);
    tree.write("src/main2.c", MAIN2_C);
    tree.write("src/commented.c", COMMENTED_C);
    tree.write("src/aliased.c", ALIASED_C);
    tree.write("src/macros.c", MACROS_C);
    tree.write("src/halfmacro.c", HALFMACRO_C);
    tree.record_tests(RUN_AT);
    for (export, reason) in [
        (NO_MCDC, "holds no MC/DC record"),
        (
            SINGLE,
            "a program with only such decisions cannot be told from one built without -fcoverage-mcdc",
        ),
        (
            MACROS,
            "src/macros.c:4 holds a compound condition without MC/DC data",
        ),
        (
            HALFMACRO,
            "src/halfmacro.c:3 holds a compound condition without MC/DC data",
        ),
        (SUMMARY_ONLY, "partial export"),
        (
            MIXED,
            "src/plain.c:2 holds a compound condition without MC/DC data",
        ),
        (
            COMMENTED,
            "src/commented.c:3 holds a compound condition without MC/DC data",
        ),
        (
            ALIASED,
            "src/aliased.c:3 holds a compound condition without MC/DC data",
        ),
        ("{}", "not an llvm-cov JSON export"),
    ] {
        tree.refuses(&tree.record(export, "2026-12-02T00:00:00Z"), reason);
    }
}

#[trace("FR-298-AC-3")]
#[test]
fn tc_2670_an_export_that_is_not_tied_to_its_run_and_source_is_refused() {
    let tree = Tree::with_run();
    tree.refuses(&tree.record_export(DOSE, &[]), "--test-run");
    tree.refuses(
        &tree.record_export(DOSE, &["--test-run", "SUITE-1@2026-11-01T00:00:00Z"]),
        "no run of SUITE-1 is recorded",
    );
    tree.refuses(
        &tree.quoin(&[
            "evidence",
            "record",
            "--module",
            ".",
            "--suite",
            "SUITE-2",
            "--tool",
            "unit 1.0.0",
            "--results",
            &tree.results("e.json", r#"{"entries":[]}"#),
            "--test-run",
            "SUITE-1@x",
        ]),
        "--test-run applies only",
    );
    // A run that states no source of the measured files.
    let bare = Tree::new();
    fs::remove_file(bare.repo.path().join("spec/evidence/footprints.yaml")).unwrap();
    bare.record_tests(RUN_AT);
    bare.refuses(
        &bare.record(DOSE, "2026-12-02T00:00:00Z"),
        "does not state the source of src/dose.c",
    );
    // A run that could not state one of the paths it covers.
    let partly = Tree::new();
    partly.write(
        "spec/evidence/footprints.yaml",
        "protocol: quoin.evidence-footprint/v1\nsuites:\n  SUITE-1: [src, include]\n",
    );
    partly.record_tests(RUN_AT);
    partly.refuses(
        &partly.record(DOSE, "2026-12-02T00:00:00Z"),
        "the test run could not state include",
    );
    // The source changes, and the export is written after the change.
    tree.write("src/dose.c", &format!("{DOSE_C}\n/* later */\n"));
    tree.refuses(
        &tree.record(DOSE, "2026-12-02T00:00:00Z"),
        "another source version",
    );
    // The export is written, and the source changes after it.
    let tree = Tree::with_run();
    let export = tree.results("export.json", DOSE);
    std::thread::sleep(std::time::Duration::from_millis(50));
    tree.write("src/dose.c", DOSE_C);
    let test_run = format!("SUITE-1@{RUN_AT}");
    let output = tree.quoin(&[
        "evidence",
        "record",
        "--module",
        ".",
        "--suite",
        "SUITE-MCDC",
        "--tool",
        "llvm-cov 21.0.0",
        "--adapter",
        "llvm-cov-mcdc",
        "--results",
        &export,
        "--test-run",
        &test_run,
    ]);
    tree.refuses(&output, "changed-after-results");
}

#[trace("FR-298-AC-4", "FR-298-AC-5")]
#[test]
fn tc_2670_an_exception_carries_name_reason_and_date_for_one_source_version() {
    let tree = Tree::with_run();
    let first = tree.record(DOSE, "2026-12-02T00:00:00Z");
    let object = tree.scan(&first)["structuralCoverage"]["objects"]["src/dose.c"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let exceptions = |object: &str, name: &str| {
        format!(
            "protocol: quoin.mcdc-exceptions/v1\nexceptions:\n  - path: src/dose.c\n    function: 'dose.c:may_deliver'\n    line: 5\n    column: 7\n    condition: 3\n    object: '{object}'\n    name: '{name}'\n    reason: The key is tested by hand.\n    date: '2026-12-02'\n"
        )
    };

    tree.write(
        "spec/evidence/mcdc-exceptions.yaml",
        &exceptions(&object, " "),
    );
    let refused = tree.record(DOSE, "2026-12-03T00:00:00Z");
    assert!(!refused.status.success(), "{refused:?}");
    assert!(String::from_utf8_lossy(&refused.stderr).contains("exceptions[0].name"));

    let good = exceptions(&object, "A. Reviewer");
    for (entry, field) in [
        (good.replace("The key is tested by hand.", "' '"), "reason"),
        (
            good.replace("    reason: The key is tested by hand.\n", ""),
            "reason",
        ),
        (good.replace("    date: '2026-12-02'\n", ""), "date"),
        (good.replace("2026-12-02", "2026-13-40"), "date"),
        (good.replace("2026-12-02", "December"), "date"),
    ] {
        tree.write("spec/evidence/mcdc-exceptions.yaml", &entry);
        let refused = tree.record(DOSE, "2026-12-03T00:00:00Z");
        let stderr = String::from_utf8_lossy(&refused.stderr);
        assert!(!refused.status.success(), "{refused:?}");
        assert!(stderr.contains(field), "{field} not in {stderr}");
    }
    tree.write(
        "spec/evidence/mcdc-exceptions.yaml",
        &good.replace("condition: 3", "condition: 1"),
    );
    let covered = tree.scan(&tree.record(DOSE, "2026-12-02T12:00:00Z"));
    assert!(covered["findings"][0].get("closed").is_none());
    assert!(
        covered["notes"][0]
            .as_str()
            .unwrap()
            .contains("no uncovered condition is there"),
        "{covered}"
    );

    tree.write(
        "spec/evidence/mcdc-exceptions.yaml",
        &exceptions(&"0".repeat(40), "A. Reviewer"),
    );
    let other = tree.scan(&tree.record(DOSE, "2026-12-03T00:00:00Z"));
    assert!(other["findings"][0].get("closed").is_none());
    assert!(other["notes"][0].as_str().unwrap().contains("not applied"));

    tree.write(
        "spec/evidence/mcdc-exceptions.yaml",
        &exceptions(&object, "A. Reviewer"),
    );
    let excepted = tree.scan(&tree.record(DOSE, "2026-12-04T00:00:00Z"));
    assert_eq!(excepted["findings"][0]["closed"], "excepted");
    let (status, report) = tree.report();
    assert_eq!(status, Some(0), "{report}");
    assert_eq!(
        statuses(&report),
        [
            ("FR-001-AC-1", "covered-with-exceptions"),
            ("FR-001-AC-2", "covered")
        ]
    );
    assert_eq!(
        report["decisions"][0]["conditions"][2],
        json!({ "state": "excepted", "name": "A. Reviewer", "reason": "The key is tested by hand.", "date": "2026-12-02" })
    );
}

#[trace("FR-298-AC-6")]
#[test]
fn tc_2670_missing_data_is_never_reported_as_covered() {
    let tree = Tree::with_run();
    let (status, report) = tree.report();
    assert_eq!(status, Some(1));
    assert_eq!(report["scan"]["state"], "no-record");
    assert_eq!(
        statuses(&report),
        [
            ("FR-001-AC-1", "missing-data"),
            ("FR-001-AC-2", "missing-data")
        ]
    );

    tree.record(DOSE, "2026-12-02T00:00:00Z");
    // Marked code that the measured program does not hold.
    tree.write(
        "src/stop.c",
        "// implements: FR-001-AC-3\nint stop(int a, int b) { return a && b; }\n",
    );
    let (status, report) = tree.report();
    assert_eq!(status, Some(1));
    assert_eq!(statuses(&report)[2], ("FR-001-AC-3", "missing-data"));

    tree.write("src/dose.c", &format!("{DOSE_C}\n/* later */\n"));
    let (status, report) = tree.report();
    assert_eq!(status, Some(1));
    assert_eq!(
        report["scan"],
        json!({ "state": "other-source-version", "changed": ["src", "src/dose.c"] })
    );
    assert_eq!(report["decisions"], json!([]));
    assert!(
        statuses(&report)
            .iter()
            .all(|(_, status)| *status == "missing-data")
    );
}

#[trace("FR-298-AC-6")]
#[test]
fn tc_2670_a_change_anywhere_the_test_run_covered_is_another_source_version() {
    for (path, text) in [
        ("src/limits.h", "enum { LIMIT = 0 };\n"),
        (
            "src/added.c",
            "int added(int a, int b) { return a && b; }\n",
        ),
    ] {
        let tree = Tree::new();
        tree.write("src/limits.h", "enum { LIMIT = 1 };\n");
        tree.record_tests(RUN_AT);
        let output = tree.record(DOSE, "2026-12-02T00:00:00Z");
        assert!(output.status.success(), "{output:?}");
        assert_eq!(tree.report().1["scan"]["state"], "current");

        tree.write(path, text);
        let (status, report) = tree.report();
        assert_eq!(status, Some(1), "{path}: {report}");
        assert_eq!(
            report["scan"],
            json!({ "state": "other-source-version", "changed": ["src"] })
        );
        assert_eq!(report["decisions"], json!([]));
        assert!(
            statuses(&report)
                .iter()
                .all(|(_, status)| *status == "missing-data")
        );
    }
}

#[trace("FR-298-AC-7", "FR-298-AC-6")]
#[test]
fn tc_2670_a_one_condition_decision_is_reported_and_code_without_one_is_missing() {
    let tree = Tree::measuring("src/gate.c", GATE_C);
    let output = tree.record(GATE, "2026-12-02T00:00:00Z");
    assert!(output.status.success(), "{output:?}");
    let (status, report) = tree.report();
    assert_eq!(status, Some(1));
    assert_eq!(
        statuses(&report),
        [
            ("FR-001-AC-1", "uncovered"),
            ("FR-001-AC-2", "missing-data"),
            ("FR-001-AC-3", "missing-data")
        ]
    );
    let missing = |at: usize| report["requirements"][at]["missing"][0].as_str().unwrap();
    assert!(missing(1).contains("no decision was reported"), "{report}");
    assert!(missing(2).contains("no compiled function"), "{report}");
    // `a && b` and `if (c)`; neither `while (0)` nor the cases.
    let decisions: Vec<Vec<&str>> = report["decisions"]
        .as_array()
        .unwrap()
        .iter()
        .map(states)
        .collect();
    assert_eq!(
        decisions,
        [vec!["covered", "covered"], vec!["uncovered"]],
        "{report}"
    );
}

#[trace("FR-298-AC-8")]
#[test]
fn tc_2670_exports_of_llvm_18_19_and_20_are_read() {
    for export in DOSE_LLVM {
        let tree = Tree::with_run();
        let output = tree.record(export, "2026-12-02T00:00:00Z");
        assert!(output.status.success(), "{output:?}");
        let (_, report) = tree.report();
        assert_eq!(
            statuses(&report),
            [("FR-001-AC-1", "uncovered"), ("FR-001-AC-2", "covered")]
        );
        assert_eq!(
            states(&report["decisions"][0]),
            ["covered", "covered", "uncovered"]
        );
    }
}

#[trace("FR-298-AC-8", "FR-298-AC-7")]
#[test]
fn tc_2670_a_decision_that_a_macro_writes_is_read_in_both_formats() {
    for export in [MACRO, MACRO_LLVM19] {
        let tree = Tree::measuring("src/macro.c", MACRO_C);
        let output = tree.record(export, "2026-12-02T00:00:00Z");
        assert!(output.status.success(), "{output:?}");
        let (_, report) = tree.report();
        assert_eq!(statuses(&report), [("FR-001-AC-1", "uncovered")]);
        let decisions = report["decisions"].as_array().unwrap();
        assert_eq!(decisions.len(), 2, "{report}");
        assert_eq!(decisions[0]["line"], 2);
        assert_eq!(decisions[0]["path"], "src/macro.c");
        assert_eq!(states(&decisions[0]), ["covered", "covered"]);
        assert_eq!(states(&decisions[1]), ["uncovered"]);
    }
}

#[trace("FR-298-AC-8")]
#[test]
fn tc_2670_a_decision_of_macro_operands_is_read_in_both_formats() {
    for export in [OPERANDS, OPERANDS_LLVM19] {
        let tree = Tree::measuring("src/operands.c", OPERANDS_C);
        let output = tree.record(export, "2026-12-02T00:00:00Z");
        assert!(output.status.success(), "{output:?}");
        let (status, report) = tree.report();
        assert_eq!(status, Some(0), "{report}");
        assert_eq!(statuses(&report), [("FR-001-AC-1", "covered")]);
        let decisions = report["decisions"].as_array().unwrap();
        assert_eq!(decisions.len(), 1, "{report}");
        assert_eq!(decisions[0]["path"], "src/operands.c");
        assert_eq!(decisions[0]["line"], 8);
        assert_eq!(states(&decisions[0]), ["covered", "covered"]);
    }
}

/// A program of `main2.c` and the file `name`, which was built without MC/DC.
fn half_measured(name: &str, source: &str) -> Tree {
    let tree = Tree::new();
    tree.write(name, source);
    tree.write("src/main2.c", MAIN2_C);
    tree.record_tests(RUN_AT);
    tree
}

#[trace("FR-298-AC-2")]
#[test]
fn tc_2670_a_compound_condition_of_any_shape_without_mcdc_data_is_refused() {
    let mut accepted = Vec::new();
    for (name, source, export) in [
        (
            "src/tailop.c",
            include_str!("fixtures/mcdc/src/tailop.c"),
            include_str!("fixtures/mcdc/tailop.json"),
        ),
        (
            "src/headop.c",
            include_str!("fixtures/mcdc/src/headop.c"),
            include_str!("fixtures/mcdc/headop.json"),
        ),
        (
            "src/nested.c",
            include_str!("fixtures/mcdc/src/nested.c"),
            include_str!("fixtures/mcdc/nested.json"),
        ),
        (
            "src/directive.c",
            include_str!("fixtures/mcdc/src/directive.c"),
            include_str!("fixtures/mcdc/directive.json"),
        ),
        (
            "src/system.c",
            include_str!("fixtures/mcdc/src/system.c"),
            include_str!("fixtures/mcdc/system.json"),
        ),
        (
            "src/objtail.c",
            include_str!("fixtures/mcdc/src/objtail.c"),
            include_str!("fixtures/mcdc/objtail.json"),
        ),
        (
            "src/objname.c",
            include_str!("fixtures/mcdc/src/objname.c"),
            include_str!("fixtures/mcdc/objname.json"),
        ),
        (
            "src/check.c",
            include_str!("fixtures/mcdc/src/check.c"),
            include_str!("fixtures/mcdc/check.json"),
        ),
        (
            "src/checkgroups.c",
            include_str!("fixtures/mcdc/src/checkgroups.c"),
            include_str!("fixtures/mcdc/checkgroups.json"),
        ),
        (
            "src/require.c",
            include_str!("fixtures/mcdc/src/require.c"),
            include_str!("fixtures/mcdc/require.json"),
        ),
        (
            "src/assertarg.c",
            include_str!("fixtures/mcdc/src/assertarg.c"),
            include_str!("fixtures/mcdc/assertarg.json"),
        ),
        (
            "src/forward.c",
            include_str!("fixtures/mcdc/src/forward.c"),
            include_str!("fixtures/mcdc/forward.json"),
        ),
        (
            "src/assertand.c",
            include_str!("fixtures/mcdc/src/assertand.c"),
            include_str!("fixtures/mcdc/assertand.json"),
        ),
        (
            "src/sysboth.c",
            include_str!("fixtures/mcdc/src/sysboth.c"),
            include_str!("fixtures/mcdc/sysboth.json"),
        ),
        (
            "src/wrapcheck.c",
            include_str!("fixtures/mcdc/src/wrapcheck.c"),
            include_str!("fixtures/mcdc/wrapcheck.json"),
        ),
        (
            "src/wrapreq.c",
            include_str!("fixtures/mcdc/src/wrapreq.c"),
            include_str!("fixtures/mcdc/wrapreq.json"),
        ),
        (
            "src/wrapid.c",
            include_str!("fixtures/mcdc/src/wrapid.c"),
            include_str!("fixtures/mcdc/wrapid.json"),
        ),
    ] {
        let tree = half_measured(name, source);
        let output = tree.record(export, "2026-12-02T00:00:00Z");
        let stderr = String::from_utf8_lossy(&output.stderr);
        let reason = "holds a compound condition without MC/DC data";
        if output.status.success() || !stderr.contains(reason) {
            accepted.push((name, stderr.into_owned()));
        }
    }
    assert!(accepted.is_empty(), "{accepted:#?}");
}

#[trace("FR-298-AC-9")]
#[test]
fn tc_2670_decisions_of_one_condition_that_stand_close_together_are_accepted() {
    let tree = half_measured(
        "src/separate.c",
        include_str!("fixtures/mcdc/src/separate.c"),
    );
    let output = tree.record(
        include_str!("fixtures/mcdc/separate.json"),
        "2026-12-02T00:00:00Z",
    );
    assert!(output.status.success(), "{output:?}");
}

#[trace("FR-298-AC-2")]
#[test]
fn tc_2670_a_compound_macro_argument_built_with_mcdc_is_recorded() {
    let tree = half_measured("src/check.c", include_str!("fixtures/mcdc/src/check.c"));
    let export = include_str!("fixtures/mcdc/check-measured.json");
    let output = tree.record(export, "2026-12-02T00:00:00Z");
    assert!(output.status.success(), "{output:?}");
}

#[trace("FR-298-AC-9")]
#[test]
fn tc_2670_a_compound_assert_built_with_mcdc_is_recorded() {
    let tree = half_measured(
        "src/assertand.c",
        include_str!("fixtures/mcdc/src/assertand.c"),
    );
    let export = include_str!("fixtures/mcdc/assertand-measured.json");
    let output = tree.record(export, "2026-12-02T00:00:00Z");
    assert!(output.status.success(), "{output:?}");
}

#[trace("FR-298-AC-9")]
#[test]
fn tc_2670_a_compound_require_built_with_mcdc_is_recorded() {
    let tree = half_measured("src/require.c", include_str!("fixtures/mcdc/src/require.c"));
    let export = include_str!("fixtures/mcdc/require-measured.json");
    let output = tree.record(export, "2026-12-02T00:00:00Z");
    assert!(output.status.success(), "{output:?}");
}

const LIMIT_H: &str = include_str!("fixtures/mcdc/src/limit.h");
const OTHER_C: &str = include_str!("fixtures/mcdc/src/other.c");

fn program_with_header(main: (&str, &str), header: &str, export: &str) -> Tree {
    let tree = Tree::new();
    fs::remove_file(tree.repo.path().join("src/dose.c")).unwrap();
    tree.write("src/limit.h", header);
    tree.write("src/other.c", OTHER_C);
    tree.write(main.0, main.1);
    tree.record_tests(RUN_AT);
    let output = tree.record(export, "2026-12-02T00:00:00Z");
    assert!(output.status.success(), "{output:?}");
    tree
}

#[trace("FR-298-AC-10")]
#[test]
fn tc_2670_a_function_that_was_never_run_is_not_covered() {
    let main = ("src/unused.c", include_str!("fixtures/mcdc/src/unused.c"));
    let export = include_str!("fixtures/mcdc/unused.json");
    let tree = program_with_header(main, LIMIT_H, export);
    let (status, report) = tree.report();
    assert_eq!(status, Some(1), "{report}");
    assert_eq!(statuses(&report), [("FR-001-AC-1", "missing-data")]);
    assert_eq!(report["not_measured"][0]["path"], "src/limit.h", "{report}");

    // Without a mark on it, it is listed and fails the report all the same.
    let unmarked = LIMIT_H.replace("// implements: FR-001-AC-1", "// no mark");
    let tree = program_with_header(main, &unmarked, export);
    let (status, report) = tree.report();
    assert_eq!(status, Some(1), "{report}");
    assert_eq!(statuses(&report), [("FR-001-AC-1", "covered")]);
    assert_eq!(report["not_measured"][0]["path"], "src/limit.h", "{report}");
}

#[trace("FR-298-AC-10")]
#[test]
fn tc_2670_a_header_function_that_one_file_runs_is_measured() {
    let main = ("src/used.c", include_str!("fixtures/mcdc/src/used.c"));
    let export = include_str!("fixtures/mcdc/used.json");
    let tree = program_with_header(main, LIMIT_H, export);
    let (status, report) = tree.report();
    assert_eq!(status, Some(0), "{report}");
    assert_eq!(statuses(&report), [("FR-001-AC-1", "covered")]);
    assert_eq!(report["not_measured"], json!([]));
}

#[trace("FR-298-AC-11")]
#[test]
fn tc_2670_a_source_file_that_cannot_be_read_for_marks_fails_the_report() {
    let main = ("src/used.c", include_str!("fixtures/mcdc/src/used.c"));
    let export = include_str!("fixtures/mcdc/used.json");
    let tree = program_with_header(main, LIMIT_H, export);
    assert_eq!(tree.report().0, Some(0));
    // A mark in a file with a Latin-1 byte, outside what the test run states.
    let latin = b"// Dosis \xE9\n// implements: FR-001-AC-2\nint stop(void) { return 1; }\n";
    fs::create_dir_all(tree.repo.path().join("tools")).unwrap();
    fs::write(tree.repo.path().join("tools/stop.c"), latin).unwrap();
    let (status, report) = tree.report();
    assert_eq!(status, Some(1), "{report}");
    assert_eq!(report["not_read"], json!(["tools/stop.c"]), "{report}");
}

#[trace("FR-298-AC-12")]
#[test]
fn tc_2670_gc_keeps_the_test_run_that_a_scan_names() {
    let tree = Tree::with_run();
    let output = tree.record(DOSE, "2026-12-02T00:00:00Z");
    assert!(output.status.success(), "{output:?}");
    tree.record_tests("2026-12-03T00:00:00Z");
    let runs = || {
        fs::read_dir(tree.repo.path().join("spec/evidence/runs/SUITE-1"))
            .unwrap()
            .count()
    };
    assert_eq!(runs(), 2);
    let output = tree.quoin(&["evidence", "gc"]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(runs(), 2, "{output:?}");
}
