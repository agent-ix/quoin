// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! A mutation run that names the suite it measured reaches the mutation floor
//! (PLAT-2661, PLAT-1669), against the real binary.

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use std::fs;
use std::process::{Command, Output};

use ix_trace_rs::trace;
use serde_json::{Value, json};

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
const STRYKER: &str = include_str!("../../../quoin-evidence/tests/fixtures/stryker-10.2.0.json");
const MUTMUT: &str = include_str!("../../../quoin-evidence/tests/fixtures/mutmut-3.10.0-all.txt");

/// Half of the mutants of one function survive.
fn mutants(summaries: &[&str]) -> String {
    let outcomes: Vec<Value> = summaries
        .iter()
        .map(|summary| {
            json!({"scenario": {"Mutant": {"file": "src/lib.rs",
                "function": {"function_name": "f"}, "name": "replace f"}}, "summary": summary})
        })
        .collect();
    json!({ "outcomes": outcomes }).to_string()
}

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
        let suites: [String; 9] = std::array::from_fn(|i| format!("SUITE-{}", i + 1));
        crate::suite_registry::declare_suites(repo.path(), &suites);
        Self { repo, home }
    }

    /// A repository whose criterion is bound to a run of `SUITE-1` at second 1.
    fn tested() -> Self {
        let fixture = Self::new();
        let output = fixture.record("SUITE-1", 1, "runner 1.0.0", Some("entries"), TESTS, &[]);
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
        fixture.inspect("SUITE-1", 1);
        fixture
    }

    /// Say that the tests of the run at second `at` use no stand-in.
    fn inspect(&self, suite: &str, at: u32) {
        let timestamp = format!("2026-12-22T00:00:0{at}Z");
        let mut arguments = vec!["evidence", "inspect-mocks", "--suite", suite];
        arguments.extend(["--timestamp", &timestamp]);
        let output = self.quoin(&arguments);
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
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

    #[allow(clippy::too_many_arguments, reason = "the options of one recording")]
    fn record(
        &self,
        suite: &str,
        at: u32,
        tool: &str,
        adapter: Option<&str>,
        results: &str,
        extra: &[&str],
    ) -> Output {
        let path = self.home.path().join("results");
        fs::write(&path, results).unwrap();
        let timestamp = format!("2026-12-22T00:00:0{at}Z");
        let mut arguments = vec!["evidence", "record", "--module", ".", "--suite", suite];
        arguments.extend(["--tool", tool, "--timestamp", &timestamp]);
        arguments.extend(["--results", path.to_str().unwrap()]);
        if let Some(adapter) = adapter {
            arguments.extend(["--adapter", adapter]);
        }
        arguments.extend(extra);
        self.quoin(&arguments)
    }

    /// Record a `cargo-mutants` run of `suite` that measured `measured`.
    fn measure(&self, suite: &str, at: u32, measured: &str, summaries: &[&str]) {
        let output = self.record(
            suite,
            at,
            "cargo-mutants 25.1.0",
            None,
            &mutants(summaries),
            &["--measured-suite", measured],
        );
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    }

    fn run_file(&self, suite: &str, at: u32) -> std::path::PathBuf {
        self.repo.path().join(format!(
            "spec/evidence/runs/{suite}/2026-12-22T00~3A00~3A0{at}Z.json"
        ))
    }

    fn stored(&self, suite: &str, at: u32) -> Value {
        serde_json::from_slice(&fs::read(self.run_file(suite, at)).unwrap()).unwrap()
    }

    fn audit(&self) -> Value {
        let output = self.quoin(&[
            "evidence",
            "audit",
            "--module",
            ".",
            "--json",
            "--mutation-floor",
            "high=0.8",
        ]);
        serde_json::from_slice(&output.stdout).unwrap_or_else(|_| panic!("{}", stderr(&output)))
    }
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn findings(report: &Value) -> Vec<&Value> {
    report["findings"].as_array().unwrap().iter().collect()
}

fn kinds(report: &Value) -> Vec<&str> {
    findings(report)
        .into_iter()
        .map(|finding| finding["kind"].as_str().unwrap())
        .collect()
}

#[trace("FR-039-AC-18", "FR-033-AC-36")]
#[test]
fn a_mutation_run_of_its_own_suite_reaches_the_floor_for_each_tool() {
    // Tool, a report below the floor, the `path` of its survivors, and a clean one.
    let below = mutants(&["CaughtMutant", "MissedMutant"]);
    let clean = mutants(&["CaughtMutant"]);
    let stryker_clean = r#"{"schemaVersion":"1.0","files":{"src/s.js":{"mutants":[{"id":"1","mutatorName":"m","status":"Killed","location":{"start":{"line":1,"column":1},"end":{"line":1,"column":2}}}]}}}"#;
    for (tool, report, has_path, clean) in [
        ("cargo-mutants 25.1.0", below.as_str(), true, clean.as_str()),
        ("stryker 10.2.0", STRYKER, true, stryker_clean),
        (
            "mutmut 3.10.0",
            MUTMUT,
            false,
            "    s.x_f__mutmut_1: killed\n",
        ),
    ] {
        let fixture = Fixture::tested();
        let extra = ["--measured-suite", "SUITE-1"];
        let output = fixture.record("SUITE-2", 2, tool, None, report, &extra);
        assert_eq!(output.status.code(), Some(0), "{tool}: {}", stderr(&output));
        let audit = fixture.audit();
        assert!(
            kinds(&audit).contains(&"insufficient-mutation-score"),
            "{tool}: {audit}"
        );
        let survivor = findings(&audit)
            .into_iter()
            .find(|finding| finding["kind"] == "surviving-mutant")
            .unwrap_or_else(|| panic!("{tool}: {audit}"));
        assert_eq!(survivor.get("path").is_some(), has_path, "{tool}");

        let output = fixture.record("SUITE-2", 3, tool, None, clean, &extra);
        assert_eq!(output.status.code(), Some(0), "{tool}: {}", stderr(&output));
        let audit = fixture.audit();
        assert_eq!(audit["healthy"], json!(["FR-001-AC-1"]), "{tool}: {audit}");
    }
}

#[trace("FR-039-AC-20")]
#[test]
fn an_unmeasured_criterion_says_why_each_mutation_run_does_not_count() {
    let fixture = Fixture::tested();
    let output = fixture.record(
        "SUITE-2",
        2,
        "cargo-mutants 25.1.0",
        None,
        &mutants(&["CaughtMutant"]),
        &[],
    );
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    fixture.measure("SUITE-3", 2, "SUITE-9", &["CaughtMutant"]);
    fixture.measure("SUITE-4", 2, "SUITE-2", &["CaughtMutant"]);
    fixture.measure("SUITE-5", 0, "SUITE-1", &["CaughtMutant"]);
    let audit = fixture.audit();
    assert_eq!(kinds(&audit), ["unmeasured-mutation-score"], "{audit}");
    let summary = audit["findings"][0]["summary"].as_str().unwrap();
    for reason in [
        "Not counted: SUITE-2 names no measured suite",
        "SUITE-3 measured SUITE-9, which has no recorded run",
        "SUITE-4 measured SUITE-2, which is not bound to this criterion",
        "SUITE-5 is older than the newest run of SUITE-1, which it measured",
        "run the mutation tool again after the tests, then record that run",
        "--measured-suite",
    ] {
        assert!(summary.contains(reason), "{reason}: {summary}");
    }
}

#[trace("FR-039-AC-19", "FR-039-AC-22")]
#[test]
fn a_run_of_the_same_second_counts_and_the_worst_score_is_compared() {
    let fixture = Fixture::new();
    let scored = r#"{"entries":[{"symbol":"unit_case","outcome":"pass","traceIds":["FR-001-AC-1"],"score":1.0,"metric":"mutation-score"}]}"#;
    let output = fixture.record("SUITE-1", 2, "runner 1.0.0", Some("entries"), scored, &[]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    fixture.inspect("SUITE-1", 2);
    assert_eq!(fixture.audit()["healthy"], json!(["FR-001-AC-1"]));
    fixture.measure("SUITE-2", 2, "SUITE-1", &["CaughtMutant", "MissedMutant"]);
    assert!(kinds(&fixture.audit()).contains(&"insufficient-mutation-score"));
}

#[trace("FR-039-AC-21", "FR-030-AC-74")]
#[test]
fn a_mutation_run_is_never_test_evidence() {
    let fixture = Fixture::tested();
    fixture.measure("SUITE-1", 2, "SUITE-7", &["CaughtMutant", "MissedMutant"]);
    let audit = fixture.audit();
    assert_eq!(kinds(&audit), ["undischarged"], "{audit}");
    assert!(audit.get("recordedFailures").is_none(), "{audit}");

    let fixture = Fixture::new();
    fixture.measure("SUITE-2", 2, "SUITE-1", &["CaughtMutant"]);
    assert_eq!(kinds(&fixture.audit()), ["undischarged"]);

    // A score entry whose symbol is the tagged test, in the adapter that would
    // otherwise join it: nothing binds, and no warning says so.
    let joined = r#"{"entries":[{"symbol":"unit_case","outcome":"pass","score":1.0,"metric":"mutation-score"}]}"#;
    let output = fixture.record(
        "SUITE-3",
        3,
        "runner 1.0.0",
        Some("entries"),
        joined,
        &["--measured-suite", "SUITE-8"],
    );
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(kinds(&fixture.audit()), ["undischarged"]);
}

#[trace("FR-030-AC-72")]
#[test]
fn the_record_names_the_measured_suite_only_when_it_has_one() {
    let fixture = Fixture::tested();
    let tests = fixture.stored("SUITE-1", 1);
    assert!(tests.get("measuredSuite").is_none());
    assert_eq!(tests["schemaVersion"], 3);
    fixture.measure("SUITE-2", 2, "SUITE-1", &["CaughtMutant"]);
    let mutation = fixture.stored("SUITE-2", 2);
    assert_eq!(mutation["measuredSuite"], "SUITE-1");
    assert_eq!(mutation["schemaVersion"], 4);

    let text = fs::read_to_string(fixture.run_file("SUITE-2", 2)).unwrap();
    fs::write(
        fixture.run_file("SUITE-2", 2),
        text.replace("\"schemaVersion\": 4", "\"schemaVersion\": 3"),
    )
    .unwrap();
    let output = fixture.quoin(&["evidence", "audit", "--module", ".", "--strict"]);
    assert_ne!(output.status.code(), Some(0));
}

#[trace("FR-030-AC-73")]
#[test]
fn a_recording_that_cannot_name_a_measured_suite_stores_nothing() {
    let fixture = Fixture::tested();
    let report = mutants(&["CaughtMutant"]);
    let unlabelled = r#"{"entries":[{"symbol":"a","outcome":"pass"}]}"#;
    let traced = r#"{"entries":[{"symbol":"a","outcome":"pass","score":1.0,"metric":"mutation-score","traceIds":["FR-001-AC-1"]}]}"#;
    let measured: &[&str] = &["--measured-suite", "SUITE-1"];
    for (adapter, results, extra, why) in [
        ("entries", unlabelled, measured, "not labelled"),
        ("entries", traced, measured, "carries a trace id"),
        (
            "cargo-mutants",
            report.as_str(),
            &["--measured-suite", "SUITE-1", "--discharges", "FR-001-AC-1"],
            "--discharges",
        ),
        (
            "cargo-mutants",
            report.as_str(),
            &["--measured-suite", "SUITE-2"],
            "its own suite",
        ),
        (
            "sarif",
            r#"{"version":"2.1.0","runs":[]}"#,
            measured,
            "only to a run",
        ),
    ] {
        let output = fixture.record("SUITE-2", 2, "runner 1.0.0", Some(adapter), results, extra);
        assert_ne!(output.status.code(), Some(0), "{why}");
        assert!(stderr(&output).contains(why), "{why}: {}", stderr(&output));
        assert!(
            !fixture
                .repo
                .path()
                .join("spec/evidence/runs/SUITE-2")
                .exists()
        );
    }
}

#[trace("FR-033-AC-35", "FR-033-AC-36")]
#[test]
fn the_tool_selects_the_stryker_and_mutmut_adapters() {
    let fixture = Fixture::tested();
    let bindings = fixture.repo.path().join("spec/evidence/bindings.json");
    let before = fs::read(&bindings).unwrap();
    for (suite, tool, report) in [
        ("SUITE-2", "stryker 10.2.0", STRYKER),
        ("SUITE-3", "mutmut 3.10.0", MUTMUT),
    ] {
        let discharges = ["--discharges", "FR-001-AC-1"];
        for (results, extra) in [(report, discharges.as_slice()), ("not a report", &[])] {
            let output = fixture.record(suite, 2, tool, None, results, extra);
            assert_ne!(output.status.code(), Some(0), "{tool}");
            assert!(!fixture.run_file(suite, 2).exists(), "{tool}");
        }
        let output = fixture.record(suite, 2, tool, None, report, &[]);
        assert_eq!(output.status.code(), Some(0), "{tool}: {}", stderr(&output));
        for entry in fixture.stored(suite, 2)["entries"].as_array().unwrap() {
            assert_eq!(entry["metric"], "mutation-score", "{tool}");
            assert!(entry["score"].is_number(), "{tool}");
            assert!(entry.get("traceIds").is_none(), "{tool}");
        }
    }
    assert_eq!(fs::read(&bindings).unwrap(), before);
}

#[trace("FR-033-AC-37")]
#[test]
fn the_help_and_the_how_to_state_what_a_cut_mutmut_text_does() {
    let fixture = Fixture::new();
    let help = fixture.quoin(&["evidence", "record", "--help"]);
    let help = String::from_utf8(help.stdout).unwrap();
    let how_to = include_str!("../../../../../docs/how-to-record-mutation-runs.md");
    for text in [help.as_str(), how_to] {
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        for stated in [
            "cut at the end of a line is accepted",
            "survivor lost",
            "mutmut export-cicd-stats",
            "--measured-suite",
        ] {
            assert!(text.contains(stated), "{stated}: {text}");
        }
    }
}
