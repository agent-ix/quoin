// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Line and branch coverage as evidence (FR-290, PLAT-1670), against the real
//! binary.

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use ix_trace_rs::trace;
use serde_json::Value;

const MODULE: &str = r##"name: quoin-cli-measured-mutation-fixture
version: 0.1.0
description: Synthetic module for mutation floor tests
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
      criticality_field: criticality
  trace_tags:
    markers:
      - name: rust-trace-attribute
        language: rust
        pattern: '#\[trace\(([^)]*)\)\]'
        template: "#[trace({ids})]"
"##;
const SPEC: &str = "---\nid: FR-001\ntype: FR\ntitle: Fixture\ncriticality: high\n---\n\n## Acceptance Criteria\n\n| ID | Criteria | Verification |\n|----|----------|--------------|\n| FR-001-AC-1 | It works. |  |\n";
const TAGGED: &str = "#[trace(\"FR-001-AC-1\")]\n#[test]\nfn unit_case() {}\n";
const TESTS: &str =
    r#"{"entries":[{"symbol":"unit_case","outcome":"pass","traceIds":["FR-001-AC-1"]}]}"#;
const PY_BRANCH: &str =
    include_str!("../../../quoin-evidence/tests/fixtures/lcov-coverage-py-branch.info");
const VITEST_V8: &str = include_str!("../../../quoin-evidence/tests/fixtures/lcov-vitest-v8.info");
const VITEST_ISTANBUL: &str =
    include_str!("../../../quoin-evidence/tests/fixtures/lcov-vitest-istanbul.info");
const CLOSURES: &str =
    include_str!("../../../quoin-evidence/tests/fixtures/lcov-llvm-cov-closures.info");
const COBERTURA_PY: &str =
    include_str!("../../../quoin-evidence/tests/fixtures/cobertura-py-branch.xml");
const COBERTURA_V8: &str =
    include_str!("../../../quoin-evidence/tests/fixtures/cobertura-vitest-v8.xml");
const COBERTURA_ISTANBUL: &str =
    include_str!("../../../quoin-evidence/tests/fixtures/cobertura-vitest-istanbul.xml");
/// Every line of the one file runs.
const FULL: &str = "SF:src/lib.rs\nDA:1,1\nLF:1\nLH:1\nend_of_record\n";

struct Fixture {
    repo: tempfile::TempDir,
    home: tempfile::TempDir,
}

impl Fixture {
    fn new() -> Self {
        let (repo, home) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        fs::create_dir_all(repo.path().join("spec")).unwrap();
        fs::create_dir_all(repo.path().join("tests")).unwrap();
        fs::write(repo.path().join("manifest.yaml"), MODULE).unwrap();
        fs::write(repo.path().join("spec/FR-001.md"), SPEC).unwrap();
        fs::write(repo.path().join("tests/unit.rs"), TAGGED).unwrap();
        let suites: [String; 10] = std::array::from_fn(|i| format!("SUITE-{i}"));
        crate::suite_registry::declare_suites(repo.path(), &suites);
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

    fn record(&self, suite: &str, at: u32, tool: &str, results: &str, options: &[&str]) -> Output {
        fs::write(self.repo.path().join("results"), results).unwrap();
        let timestamp = format!("2026-12-22T00:00:0{at}Z");
        let mut arguments = vec!["evidence", "record", "--suite", suite, "--tool", tool];
        arguments.extend(["--timestamp", &timestamp, "--results", "results"]);
        arguments.extend(["--repo", ".", "--module", "."]);
        arguments.extend(options);
        self.quoin(&arguments)
    }

    fn recorded(&self, suite: &str, at: u32, tool: &str, results: &str) -> Output {
        let output = self.record(suite, at, tool, results, &[]);
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
        output
    }

    fn evidence(&self) -> PathBuf {
        self.repo.path().join("spec/evidence")
    }

    /// Every file of the store with its content.
    fn store(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        let mut files = BTreeMap::new();
        let mut directories = vec![self.evidence()];
        while let Some(directory) = directories.pop() {
            let Ok(entries) = fs::read_dir(directory) else {
                continue;
            };
            for entry in entries {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    directories.push(path);
                } else if path
                    .extension()
                    .is_some_and(|extension| extension == "json")
                {
                    files.insert(path.clone(), fs::read(path).unwrap());
                }
            }
        }
        files
    }

    fn records(&self, arguments: &[&str]) -> Vec<Value> {
        let mut all = vec!["evidence", "coverage", "--json"];
        all.extend(arguments);
        let output = self.quoin(&all);
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
        serde_json::from_str(&stdout(&output)).unwrap()
    }

    /// The refusal of a recording, which left the store as it was.
    fn refused(&self, suite: &str, tool: &str, results: &str, options: &[&str]) -> String {
        let before = self.store();
        let output = self.record(suite, 9, tool, results, options);
        assert_ne!(output.status.code(), Some(0), "{}", stdout(&output));
        assert_eq!(self.store(), before, "{}", stderr(&output));
        stderr(&output)
    }

    fn audit(&self) -> String {
        let output = self.quoin(&[
            "evidence",
            "audit",
            "--json",
            "--repo",
            ".",
            "--module",
            ".",
            "--mutation-floor",
            "high=0.8",
        ]);
        stdout(&output)
    }
}

fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).unwrap()
}

fn stderr(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).unwrap()
}

fn names(store: &BTreeMap<PathBuf, Vec<u8>>, root: &Path) -> Vec<String> {
    store
        .keys()
        .map(|path| path.strip_prefix(root).unwrap().display().to_string())
        .collect()
}

#[trace("FR-290-AC-1", "FR-290-AC-2", "FR-290-AC-3")]
#[test]
fn each_real_report_is_kept_as_a_coverage_record_alone() {
    let fixture = Fixture::new();
    for (index, (tool, report, adapter)) in [
        ("llvm-cov 23.1.1", CLOSURES, None),
        ("coverage.py 7.18.0", COBERTURA_PY, None),
        ("vitest 5.1.2", VITEST_V8, Some("lcov")),
        ("vitest 5.1.2", VITEST_ISTANBUL, Some("lcov")),
        ("vitest 5.1.2", COBERTURA_V8, Some("cobertura")),
        ("vitest 5.1.2", COBERTURA_ISTANBUL, Some("cobertura")),
        ("coverage.py 7.18.0", PY_BRANCH, Some("lcov")),
    ]
    .into_iter()
    .enumerate()
    {
        // The reports were written below `/work`; this repository is elsewhere.
        let root = fixture.repo.path().canonicalize().unwrap();
        let report = report.replace("/work", root.to_str().unwrap());
        let suite = format!("SUITE-{index}");
        let options = adapter.map_or_else(Vec::new, |adapter| vec!["--adapter", adapter]);
        let output = fixture.record(&suite, 1, tool, &report, &options);
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    }
    let store = names(&fixture.store(), &fixture.evidence());
    assert_eq!(store.len(), 7, "{store:?}");
    assert!(store.iter().all(|name| name.starts_with("coverage/")));
    let record = &fixture.records(&["--suite", "SUITE-4"])[0];
    assert_eq!(
        record["files"][0].to_string(),
        r#"{"branches":{"measured":{"covered":4,"valid":8}},"lines":{"covered":6,"valid":9},"path":"src/calc.ts"}"#
    );

    // A runner's name selects the adapter for its test results.
    let refusal = fixture.refused("SUITE-8", "vitest 5.1.2", COBERTURA_V8, &[]);
    assert!(refusal.contains("results file results"), "{refusal}");
}

#[trace("FR-290-AC-7", "FR-290-AC-8", "FR-290-AC-13")]
#[test]
fn a_kept_stated_total_warns_and_another_tool_is_refused() {
    let fixture = Fixture::new();
    let closures = CLOSURES.replace("/work/", "");
    let output = fixture.recorded("SUITE-1", 1, "llvm-cov 23.1.1", &closures);
    let warning = stderr(&output);
    assert!(warning.contains("states 15 of 19 lines"), "{warning}");
    assert!(warning.contains("list 12 of 15"), "{warning}");
    let record = &fixture.records(&[])[0];
    assert_eq!(
        record["statedTotals"].to_string(),
        r#"{"lines":{"covered":15,"valid":19}}"#
    );
    let output = fixture.quoin(&["evidence", "coverage"]);
    assert!(
        stdout(&output).contains("total lines: stated 15 of 19, counted 12 of 15"),
        "{}",
        stdout(&output)
    );
    let refusal = fixture.refused("SUITE-2", "lcov 2.3.1", &closures, &["--adapter", "lcov"]);
    assert!(refusal.contains("disagree with the records"), "{refusal}");
}

#[trace("FR-290-AC-8", "FR-290-AC-9", "FR-290-AC-10", "FR-290-AC-12")]
#[test]
fn a_refused_report_stores_nothing() {
    let fixture = Fixture::new();
    let tool = "coverage.py 7.18.0";
    for (report, reason) in [
        (String::new(), "empty"),
        (
            PY_BRANCH.replacen("end_of_record", "end_of_rec", 1),
            "line ",
        ),
        (PY_BRANCH.replacen("SF:src", "SF:/elsewhere", 1), "no path"),
        (PY_BRANCH.replacen("SF:src", "SF:../src", 1), "no path"),
    ] {
        let message = fixture.refused("SUITE-1", tool, &report, &["--adapter", "lcov"]);
        assert!(message.contains(reason), "{reason}: {message}");
        assert!(message.contains("results file results"), "{message}");
    }
}

#[trace("FR-290-AC-13")]
#[test]
fn the_newest_record_of_each_suite_is_read_back() {
    let fixture = Fixture::new();
    let tool = "coverage.py 7.18.0";
    let options = ["--adapter", "lcov"];
    for (suite, at) in [("SUITE-1", 1), ("SUITE-1", 2), ("SUITE-2", 3)] {
        let output = fixture.record(suite, at, tool, PY_BRANCH, &options);
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    }
    let records = fixture.records(&[]);
    assert_eq!(records.len(), 2);
    assert_eq!(records[0]["timestamp"], "2026-12-22T00:00:02Z");
    let one = fixture.records(&["--suite", "SUITE-2"]);
    assert_eq!(one.len(), 1);
    assert_eq!(one[0]["suite"], "SUITE-2");
    let text = stdout(&fixture.quoin(&["evidence", "coverage", "--suite", "SUITE-2"]));
    assert!(
        text.contains("src/dosing/flat.py  lines 3 of 3  branches not measured"),
        "{text}"
    );
    let output = fixture.quoin(&["evidence", "coverage", "--suite", "SUITE-7"]);
    assert_ne!(output.status.code(), Some(0));
    assert!(stderr(&output).contains("SUITE-7"), "{}", stderr(&output));
}

#[trace("FR-290-AC-14")]
#[test]
fn coverage_changes_no_audit_result_and_reaches_no_floor() {
    let fixture = Fixture::new();
    let output = fixture.record(
        "SUITE-1",
        1,
        "runner 1.0.0",
        TESTS,
        &["--adapter", "entries"],
    );
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let before = fixture.audit();
    assert!(before.contains("unmeasured-mutation-score"), "{before}");
    // A suite with a binding and one without.
    fixture.recorded("SUITE-1", 2, "lcov 2.3.1", FULL);
    fixture.recorded("SUITE-2", 3, "lcov 2.3.1", FULL);
    assert_eq!(fixture.audit(), before);
}

#[trace("FR-290-AC-15")]
#[test]
fn a_coverage_recording_discharges_nothing() {
    let fixture = Fixture::new();
    let refusal = fixture.refused(
        "SUITE-1",
        "lcov 2.3.1",
        FULL,
        &["--discharges", "FR-001-AC-1"],
    );
    assert!(refusal.contains("--discharges"), "{refusal}");
}

#[trace("FR-290-AC-16")]
#[test]
fn gc_keeps_the_newest_coverage_record_of_a_suite() {
    let fixture = Fixture::new();
    fixture.recorded("SUITE-1", 1, "lcov 2.3.1", FULL);
    fixture.recorded("SUITE-1", 2, "lcov 2.3.1", FULL);
    let before = fixture.store();
    let output = fixture.quoin(&["evidence", "gc", "--dry-run"]);
    assert!(
        stdout(&output).contains("would delete"),
        "{}",
        stderr(&output)
    );
    assert_eq!(fixture.store(), before);
    let output = fixture.quoin(&["evidence", "gc"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let store = fixture.store();
    let kept = names(&store, &fixture.evidence());
    assert_eq!(kept.len(), 2, "{kept:?}");
    assert!(kept[0].ends_with("00~3A02Z.json"), "{kept:?}");
    let log = store
        .iter()
        .find(|(path, _)| path.starts_with(fixture.evidence().join("retired")))
        .map(|(_, content)| String::from_utf8_lossy(content).into_owned())
        .unwrap();
    assert!(log.contains(r#""files": 1"#), "{log}");
}

#[trace("FR-290-AC-18")]
#[test]
fn the_help_and_the_how_to_state_what_cannot_be_noticed() {
    let fixture = Fixture::new();
    let help = stdout(&fixture.quoin(&["evidence", "record", "--help"]));
    let how_to = fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../docs/how-to-record-coverage.md"),
    )
    .unwrap();
    for text in [help, how_to] {
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        for stated in [
            "cut between two files",
            "cannot be noticed",
            "coverage lcov",
        ] {
            assert!(text.contains(stated), "{stated}: {text}");
        }
    }
}
