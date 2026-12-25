// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `quoin evidence inspect-mocks` and the audit for tests that the inspection
//! cannot read (FR-032), through the shipped commands and a real store.
//!
//! Provenance: PLAT-2526

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

use ix_trace_rs::trace;
use serde_json::{Value, json};

const MODULE: &str = "name: quoin-cli-uninspected-fixture
version: 0.1.0
description: Fixture module for the mock inspection tests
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
      - name: python-trace-decorator
        language: python
        pattern: '@trace\\(([^)]*)\\)'
        template: \"@trace({ids})\"
";
const SPEC: &str = "---
id: FR-001
type: FR
title: Press
---

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-001-AC-1 | The press stops when the guard opens. |  |
| FR-001-AC-2 | The press runs when the guard is closed. |  |
| FR-001-AC-3 | The press reports its state. |  |
";
const C_TEST: &str = "#include \"unity.h\"
void test_press_stops(void) { TEST_ASSERT_TRUE(mock_guard_open()); }
int main(void) { RUN_TEST(test_press_stops); return 0; }
";
const RUST_TEST: &str = "#[test]\nfn press_runs() {\n    assert!(press::runs());\n}\n";

struct Fixture {
    repo: tempfile::TempDir,
    home: tempfile::TempDir,
}

impl Fixture {
    fn new(sources: &[(&str, &str)]) -> Self {
        let (repo, home) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let fixture = Self { repo, home };
        fixture.write("manifest.yaml", MODULE);
        fixture.write("spec/FR-001.md", SPEC);
        crate::suite_registry::declare_suites(fixture.repo.path(), &["press"]);
        for (path, text) in sources {
            fixture.write(path, text);
        }
        fixture
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.repo.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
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

    /// Record one passing run at second `at`: `(classname, name, criterion)`.
    fn record(&self, tool: &str, at: u32, cases: &[(&str, &str, &str)]) {
        self.record_kind(tool, "Unit", at, cases);
    }

    fn record_kind(&self, tool: &str, kind: &str, at: u32, cases: &[(&str, &str, &str)]) {
        let mut xml = String::from("<testsuite name=\"press\">");
        for (class, name, criterion) in cases {
            write!(
                xml,
                "<testcase classname=\"{class}\" name=\"{name}\"><properties><property \
                 name=\"trace\" value=\"{criterion}\"/></properties></testcase>"
            )
            .unwrap();
        }
        xml.push_str("</testsuite>");
        let results = self.home.path().join("junit.xml");
        fs::write(&results, xml).unwrap();
        let timestamp = format!("2026-12-22T00:00:0{at}Z");
        let mut arguments = vec!["evidence", "record", "--module", ".", "--suite", "press"];
        arguments.extend([
            "--kind",
            kind,
            "--adapter",
            "junit",
            "--tool",
            tool,
            "--results",
        ]);
        arguments.extend([results.to_str().unwrap(), "--timestamp", &timestamp]);
        self.ok(&arguments);
    }

    fn inspect(&self, extra: &[&str]) -> String {
        let mut arguments = vec!["evidence", "inspect-mocks", "--suite", "press"];
        arguments.extend(extra);
        self.ok(&arguments)
    }

    fn audit(&self) -> Value {
        let text = self.ok(&["evidence", "audit", "--module", ".", "--json"]);
        serde_json::from_str(&text).unwrap()
    }

    fn strict(&self) -> (String, Option<i32>) {
        let output = self.quoin(&["evidence", "audit", "--module", ".", "--strict"]);
        let text = String::from_utf8(output.stdout).unwrap();
        (text, output.status.code())
    }

    /// The one stored inspection record.
    fn inspection(&self) -> PathBuf {
        let folder = self
            .repo
            .path()
            .join("spec/evidence/mock-inspections/press");
        let mut files = fs::read_dir(folder).unwrap();
        let file = files.next().unwrap().unwrap().path();
        assert!(files.next().is_none(), "one inspection is stored");
        file
    }
}

/// `obligation: reason` of each check that was not evaluated.
fn unevaluated(report: &Value) -> Vec<(String, String)> {
    let checks = report["unevaluated"].as_array().unwrap().iter();
    checks
        .map(|check| {
            assert_eq!(check["check"], "mocked-confirmation");
            assert_eq!(check["suites"], json!(["press"]));
            let text = |key: &str| check[key].as_str().unwrap().to_owned();
            (text("obligation"), text("reason"))
        })
        .collect()
}

/// A C suite whose tests pass was healthy, with no file of it read.
#[trace("FR-032-AC-16", "FR-032-AC-38", "FR-032-AC-39")]
#[test]
fn a_c_suite_is_not_healthy_because_its_tests_were_not_read() {
    let fixture = Fixture::new(&[("tests/press_test.c", C_TEST)]);
    let case = ("press_test", "test_press_stops", "FR-001-AC-1");
    fixture.record("unity 2.6.1", 0, &[case]);
    let text = fixture.inspect(&["--timestamp", "2026-12-22T00:00:01Z"]);
    let report = fixture.audit();
    assert_eq!(report["healthy"], json!([]), "{text}\n{report}");

    let checks = unevaluated(&report);
    assert_eq!(checks.len(), 1);
    assert_eq!(checks[0].0, "FR-001-AC-1");
    assert_eq!(
        checks[0].1,
        "tests of press were not inspected for mocks: press_test::test_press_stops: \
         its test can be in tests/press_test.c, which is in a language that is not inspected."
    );
    let (strict, exit) = fixture.strict();
    assert_ne!(exit, Some(0));
    assert!(strict.contains("[not-evaluated] mocked-confirmation: FR-001-AC-1"));
    assert!(strict.contains("0 healthy"), "{strict}");

    let expected = "\n  injections: 0\n  tests inspected: 0 of 1\n  NOT INSPECTED: 1 test(s). The \
                    audit reports their mocked-confirmation check as not evaluated.\n  - \
                    press_test::test_press_stops: its test can be in tests/press_test.c, which is \
                    in a language that is not inspected";
    assert!(text.trim_end().ends_with(expected), "{text}");
}

/// The rows whose tests were read stay healthy; the suite as a whole does not
/// pass because of them.
#[trace("FR-032-AC-39", "FR-115-AC-20")]
#[test]
fn a_suite_in_c_and_rust_is_judged_for_each_test() {
    let sources = [
        ("tests/press_test.c", C_TEST),
        ("tests/press.rs", RUST_TEST),
    ];
    let fixture = Fixture::new(&sources);
    let cases = [
        ("press_test", "test_press_stops", "FR-001-AC-1"),
        ("press", "press_runs", "FR-001-AC-2"),
        ("press_test", "test_press_stops", "FR-001-AC-3"),
        ("press", "press_runs", "FR-001-AC-3"),
    ];
    fixture.record("runner 1.0.0", 0, &cases);
    let json: Value = serde_json::from_str(&fixture.inspect(&["--json"])).unwrap();
    assert_eq!(json["injections"], json!([]));
    assert_eq!(json["tests"]["run"], "2026-12-22T00:00:00Z");
    assert_eq!(json["tests"]["inspected"], json!(["press::press_runs"]));
    assert_eq!(
        json["tests"]["notInspected"],
        json!([{
            "symbol": "press_test::test_press_stops",
            "reason": "language-not-read",
            "path": "tests/press_test.c"
        }])
    );
    let stored: Value =
        serde_json::from_str(&fs::read_to_string(fixture.inspection()).unwrap()).unwrap();
    assert_eq!(stored["tests"], json["tests"]);

    let report = fixture.audit();
    assert_eq!(report["healthy"], json!(["FR-001-AC-2"]));
    let open: Vec<String> = unevaluated(&report)
        .into_iter()
        .map(|check| check.0)
        .collect();
    assert_eq!(open, ["FR-001-AC-1", "FR-001-AC-3"]);
    assert_ne!(fixture.strict().1, Some(0));

    let matrix: Value =
        serde_json::from_str(&fixture.ok(&["matrix", "--module", ".", "--json"])).unwrap();
    let criteria = matrix["requirements"][0]["criteria"].as_array().unwrap();
    let statuses: Vec<&str> = criteria
        .iter()
        .map(|criterion| criterion["evidence_status"].as_str().unwrap())
        .collect();
    assert_eq!(statuses, ["undischarged", "bound", "undischarged"]);
}

/// Suites the inspection reads keep their healthy state, whatever form the
/// runner gives a name.
#[trace("FR-032-AC-36", "FR-032-AC-38", "FR-032-AC-39")]
#[test]
fn rust_python_and_typescript_suites_stay_healthy() {
    let rust = "#[tokio::test]\nasync fn press_stops() {}\n#[rstest]\n#[case(1)]\n\
                fn press_runs(#[case] speed: u8) {}\n";
    let python = "class TestPress:\n    @trace(\"FR-001-AC-1\")\n    @pytest.mark.parametrize('speed', [1])\n    \
                  def test_stops(self, speed):\n        pass\n\n\n@trace(\"FR-001-AC-2\")\ndef test_runs():\n    pass\n";
    let script = "describe('press', () => {\n  it(\"doesn't restart\", () => {});\n  \
                  it.each([1])('runs at %i', () => {});\n});\n";
    let suites = [
        (
            "cargo-nextest 0.9.100",
            ("tests/press.rs", rust),
            [("press", "press_stops"), ("press", "press_runs::case_1")],
        ),
        (
            "pytest 8.3.2",
            ("tests/test_press.py", python),
            [
                ("tests.test_press.TestPress", "test_stops[1]"),
                ("tests.test_press", "test_runs"),
            ],
        ),
        (
            "vitest 3.0.0",
            ("tests/press.test.ts", script),
            [
                ("tests/press.test.ts", "press &gt; doesn&apos;t restart"),
                ("tests/press.test.ts", "press &gt; runs at 1"),
            ],
        ),
    ];
    for (tool, source, [first, second]) in suites {
        let fixture = Fixture::new(&[source]);
        let cases = [
            (first.0, first.1, "FR-001-AC-1"),
            (second.0, second.1, "FR-001-AC-2"),
        ];
        fixture.record(tool, 0, &cases);
        let text = fixture.inspect(&[]);
        assert!(
            text.trim_end()
                .ends_with("\n  injections: 0\n  tests inspected: 2 of 2"),
            "{tool}: {text}"
        );
        let report = fixture.audit();
        let healthy = json!(["FR-001-AC-1", "FR-001-AC-2"]);
        assert_eq!(report["healthy"], healthy, "{tool}: {report}");
        assert_eq!(report["unevaluated"], json!([]), "{tool}");
    }
}

/// A record from before the statement existed, and a run newer than its
/// inspection: both can be read, neither answers, and the command can be run
/// again.
#[trace("FR-032-AC-40", "FR-030-AC-16")]
#[test]
fn an_older_inspection_is_not_evaluated_until_the_command_runs_again() {
    let fixture = Fixture::new(&[("tests/press.rs", RUST_TEST)]);
    let case = ("press", "press_runs", "FR-001-AC-2");
    fixture.record("runner 1.0.0", 0, &[case]);
    fixture.inspect(&["--timestamp", "2026-12-22T00:00:01Z"]);
    let file = fixture.inspection();
    let mut stored: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    stored.as_object_mut().unwrap().remove("tests").unwrap();
    fs::write(&file, stored.to_string()).unwrap();

    let report = fixture.audit();
    assert_eq!(report["healthy"], json!([]));
    let again = "Run quoin evidence inspect-mocks --suite press again.";
    assert_eq!(
        unevaluated(&report),
        [(
            "FR-001-AC-2".to_owned(),
            format!(
                "tests of press were not inspected for mocks: press::press_runs: the inspection \
                 record does not say which tests it read. {again}"
            )
        )]
    );
    assert_ne!(fixture.strict().1, Some(0));

    fixture.inspect(&["--timestamp", "2026-12-22T00:00:02Z"]);
    assert_eq!(fixture.audit()["healthy"], json!(["FR-001-AC-2"]));

    // A run after the inspection may report a test whose source changed.
    let changed =
        "#[test]\nfn press_runs() { MockPress::runs(); }\n#[test]\nfn press_reports() {}\n";
    fixture.write("tests/press.rs", changed);
    let new = ("press", "press_reports", "FR-001-AC-3");
    fixture.record("runner 1.0.0", 3, &[case, new]);
    let report = fixture.audit();
    assert_eq!(report["healthy"], json!([]));
    let checks = unevaluated(&report);
    let open: Vec<&str> = checks.iter().map(|check| check.0.as_str()).collect();
    assert_eq!(open, ["FR-001-AC-2", "FR-001-AC-3"]);
    for (_, reason) in &checks {
        assert!(reason.ends_with(again), "{reason}");
    }
    fixture.inspect(&["--timestamp", "2026-12-22T00:00:04Z"]);
    let report = fixture.audit();
    assert_eq!(report["healthy"], json!(["FR-001-AC-3"]));
    let findings = report["findings"].as_array().unwrap();
    let mut mocked = findings
        .iter()
        .filter(|finding| finding["kind"] == "mocked-confirmation");
    assert_eq!(mocked.next().unwrap()["obligation"], "FR-001-AC-2");
}

#[trace("FR-032-AC-38")]
#[test]
fn an_inspection_before_any_run_says_to_record_the_run_first() {
    let fixture = Fixture::new(&[("tests/press.rs", RUST_TEST)]);
    let text = fixture.inspect(&["--dry-run"]);
    assert!(
        text.contains("NOT INSPECTED: the suite has no readable run"),
        "{text}"
    );
    assert!(text.contains("Record the run first"), "{text}");
}

/// The text lists 20 tests and counts the rest; `--json` lists them all.
#[trace("FR-032-AC-38")]
#[test]
fn the_text_lists_twenty_tests_and_the_json_lists_all() {
    let fixture = Fixture::new(&[]);
    let names: Vec<String> = (10..35).map(|n| format!("test_{n}")).collect();
    let cases: Vec<(&str, &str, &str)> = names
        .iter()
        .map(|name| ("press_test", name.as_str(), "FR-001-AC-1"))
        .collect();
    fixture.record("unity 2.6.1", 0, &cases);
    let text = fixture.inspect(&["--dry-run"]);
    let listed = text.lines().filter(|line| line.contains("press_test::"));
    assert_eq!(listed.count(), 20, "{text}");
    assert!(text.contains("press_test::test_29"), "{text}");
    assert!(!text.contains("press_test::test_30"), "{text}");
    let last = "\n  - and 5 more; --json lists all";
    assert!(text.trim_end().ends_with(last), "{text}");

    let json: Value = serde_json::from_str(&fixture.inspect(&["--dry-run", "--json"])).unwrap();
    let all = json["tests"]["notInspected"].as_array().unwrap();
    let all: Vec<&str> = all
        .iter()
        .map(|test| test["symbol"].as_str().unwrap())
        .collect();
    let expected: Vec<String> = names.iter().map(|n| format!("press_test::{n}")).collect();
    assert_eq!(all, expected);
}

/// The record of a suite without a run says that it compared nothing.
#[trace("FR-032-AC-35")]
#[test]
fn an_inspection_without_a_run_records_no_run_and_two_empty_lists() {
    let fixture = Fixture::new(&[("tests/press.rs", RUST_TEST)]);
    fixture.inspect(&[]);
    let stored = fs::read_to_string(fixture.inspection()).unwrap();
    let stored: Value = serde_json::from_str(&stored).unwrap();
    assert_eq!(
        stored["tests"],
        json!({"inspected": [], "notInspected": []})
    );
}

/// Static analysis has no test source, yet nobody looked until an inspection of
/// its suite is recorded.
#[trace("FR-032-AC-41")]
#[test]
fn exempt_results_are_healthy_once_their_suite_was_inspected() {
    let fixture = Fixture::new(&[]);
    let case = ("lint", "clippy", "FR-001-AC-1");
    fixture.record_kind("cargo 1.93.0", "Static", 0, &[case]);
    let report = fixture.audit();
    assert_eq!(report["healthy"], json!([]));
    let checks = unevaluated(&report);
    assert_eq!(checks.len(), 1);
    assert!(
        checks[0].1.contains("no current mock inspection exists"),
        "{}",
        checks[0].1
    );
    let text = fixture.inspect(&[]);
    assert!(text.contains("tests inspected: none"), "{text}");
    let report = fixture.audit();
    assert_eq!(report["healthy"], json!(["FR-001-AC-1"]), "{report}");
    assert_eq!(report["unevaluated"], json!([]));
}

/// Two classes with the same method: the mock of one is not reported for the
/// other.
#[trace("FR-032-AC-43", "FR-032-AC-45", "FR-032-AC-15")]
#[test]
fn a_mock_is_reported_for_its_own_test_only() {
    let python = "class TestRealPress:\n    @trace(\"FR-001-AC-1\")\n    def test_stops(self):\n        \
                  assert press.stops()\n\n\nclass TestPanel:\n    @trace(\"FR-001-AC-2\")\n    \
                  def test_stops(self):\n        assert panel(Guard.mock())\n";
    let fixture = Fixture::new(&[("tests/test_press.py", python)]);
    let class = |name: &str| format!("tests.test_press.{name}");
    let (real, panel) = (class("TestRealPress"), class("TestPanel"));
    let cases = [
        (real.as_str(), "test_stops", "FR-001-AC-1"),
        (panel.as_str(), "test_stops", "FR-001-AC-2"),
    ];
    fixture.record("pytest 8.3.2", 0, &cases);
    let text = fixture.inspect(&[]);
    assert!(text.contains("tests inspected: 2 of 2"), "{text}");
    let report = fixture.audit();
    assert_eq!(report["healthy"], json!(["FR-001-AC-1"]), "{report}");
    let findings = report["findings"].as_array().unwrap().iter();
    let mocked: Vec<&Value> = findings
        .filter(|finding| finding["kind"] == "mocked-confirmation")
        .collect();
    assert_eq!(mocked.len(), 1, "{report}");
    assert_eq!(mocked[0]["obligation"], "FR-001-AC-2");
    assert_eq!(mocked[0]["symbol"], "TestPanel.test_stops");
}

/// The names and the commands of `docs/how-to-record-ci-observations.md`.
#[trace("FR-032-AC-48")]
#[test]
fn a_documentation_example_recorded_as_documented_is_healthy() {
    let source = "//! Press.\n\n/// Sounds.\n///\n/// ```\n/// # // trace: FR-001-AC-1\n\
                  /// press::alarm();\n/// ```\npub fn alarm() {}\n";
    let manifest = "[package]\nname = \"press\"\n";
    let fixture = Fixture::new(&[("src/lib.rs", source), ("Cargo.toml", manifest)]);
    let results = fixture.home.path().join("results.json");
    let entries = json!({"entries": [{
        "symbol": "src/lib.rs - alarm (line 5)",
        "outcome": "pass",
        "traceIds": ["FR-001-AC-1"]
    }]});
    fs::write(&results, entries.to_string()).unwrap();
    let mut arguments = vec!["evidence", "record", "--module", ".", "--suite", "press"];
    arguments.extend(["--kind", "Unit", "--tool", "cargo 1.93.0", "--results"]);
    arguments.push(results.to_str().unwrap());
    fixture.ok(&arguments);
    let text = fixture.inspect(&[]);
    assert!(text.contains("tests inspected: 1 of 1"), "{text}");
    let report = fixture.audit();
    assert_eq!(report["healthy"], json!(["FR-001-AC-1"]), "{report}");
}

/// A Python suite that replaces what it tests was reported as inspected with
/// no injection.
#[trace("FR-032-AC-64")]
#[test]
fn a_python_stand_in_is_counted_and_accuses_its_criterion() {
    let source = "from unittest.mock import patch\n\n\ndef test_stops():\n    \
                  with patch(\"press.stops\"):\n        pass\n\n\ndef test_runs():\n    pass\n";
    let fixture = Fixture::new(&[("tests/test_press.py", source)]);
    let cases = [
        ("tests.test_press", "test_stops", "FR-001-AC-1"),
        ("tests.test_press", "test_runs", "FR-001-AC-2"),
    ];
    fixture.record("pytest 8.3.2", 0, &cases);
    let text = fixture.inspect(&[]);
    assert!(text.contains("injections: 1"), "{text}");
    assert!(text.contains("tests inspected: 2 of 2"), "{text}");
    let report = fixture.audit();
    assert_eq!(report["healthy"], json!(["FR-001-AC-2"]), "{report}");
    let findings = report["findings"].as_array().unwrap().iter();
    let mocked: Vec<&str> = findings
        .filter(|finding| finding["kind"] == "mocked-confirmation")
        .map(|finding| finding["obligation"].as_str().unwrap())
        .collect();
    assert_eq!(mocked, ["FR-001-AC-1"], "{report}");
}
