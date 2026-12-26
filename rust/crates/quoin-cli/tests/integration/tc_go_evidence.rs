// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Go sources, test results, coverage and mutation evidence (FR-029, FR-033,
//! FR-290), against the real binary and the reports of a tree with two modules.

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

macro_rules! go {
    ($name:literal) => {
        include_str!(concat!("../../../quoin-evidence/tests/fixtures/go/", $name))
    };
}

/// The files of the tree the reports were made from.
const TREE: [(&str, &str); 5] = [
    ("meter/go.mod", go!("meter.go.mod.txt")),
    ("meter/meter.go", go!("meter.go.txt")),
    ("meter/dial/dial.go", go!("dial.go.txt")),
    ("meter/tools/scale/go.mod", go!("scale.go.mod.txt")),
    ("meter/tools/scale/scale.go", go!("scale.go.txt")),
];
const GREMLINS_METER: &str = go!("gremlins-meter.json");
const GREMLINS_SCALE: &str = go!("gremlins-scale.json");
const GREMLINS_DIAL: &str = go!("gremlins-dial.json");

const MODULE: &str = r##"name: quoin-cli-go-evidence-fixture
version: 0.1.0
description: Synthetic module for Go evidence tests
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

struct Fixture {
    repo: tempfile::TempDir,
    home: tempfile::TempDir,
}

impl Fixture {
    fn new() -> Self {
        let (repo, home) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let fixture = Self { repo, home };
        fixture.write("manifest.yaml", MODULE);
        fixture.write("spec/FR-001.md", SPEC);
        fixture.write("tests/unit.rs", TAGGED);
        crate::suite_registry::declare_suites(
            fixture.repo.path(),
            &[
                "SUITE-1", "SUITE-2", "SUITE-3", "SUITE-4", "SUITE-5", "SUITE-6",
            ],
        );
        for (path, text) in TREE {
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

    fn record(&self, suite: &str, at: u32, tool: &str, results: &str, extra: &[&str]) -> Output {
        let path = self.home.path().join("results");
        fs::write(&path, results).unwrap();
        let timestamp = format!("2026-12-22T00:00:0{at}Z");
        let mut arguments = vec!["evidence", "record", "--module", ".", "--repo", "."];
        arguments.extend(["--suite", suite, "--tool", tool, "--timestamp", &timestamp]);
        arguments.extend(["--results", path.to_str().unwrap()]);
        arguments.extend(extra);
        self.quoin(&arguments)
    }

    fn recorded(&self, suite: &str, at: u32, tool: &str, results: &str, extra: &[&str]) {
        let output = self.record(suite, at, tool, results, extra);
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    }

    /// The one record of `suite` in the family `family` of the store.
    fn stored(&self, family: &str, suite: &str) -> Value {
        let folder = self.repo.path().join("spec/evidence").join(family);
        let mut files = fs::read_dir(folder.join(suite)).unwrap();
        let file = files.next().unwrap().unwrap().path();
        serde_json::from_slice(&fs::read(file).unwrap()).unwrap()
    }

    fn audit(&self) -> Value {
        let mut arguments = vec!["evidence", "audit", "--module", ".", "--json"];
        arguments.extend(["--mutation-floor", "high=0.8"]);
        let output = self.quoin(&arguments);
        serde_json::from_slice(&output.stdout).unwrap_or_else(|_| panic!("{}", stderr(&output)))
    }
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// `symbol`, `path` and the score in thousandths of each entry.
fn scores(run: &Value) -> Vec<(String, String, u64)> {
    run["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| {
            assert_eq!(entry["metric"], "mutation-score");
            let score = entry["score"].as_f64().unwrap();
            (
                entry["symbol"].as_str().unwrap().to_owned(),
                entry["path"].as_str().unwrap().to_owned(),
                format!("{:.0}", score * 1000.0).parse().unwrap(),
            )
        })
        .collect()
}

fn scored(path: &str, function: &str, thousandths: u64) -> (String, String, u64) {
    (format!("{path}::{function}"), path.to_owned(), thousandths)
}

#[trace("FR-033-AC-40", "FR-033-AC-42")]
#[test]
fn gremlins_scores_each_function_under_its_repository_path() {
    let fixture = Fixture::new();
    fixture.recorded("SUITE-1", 1, "gremlins 0.10.1", GREMLINS_METER, &[]);
    assert_eq!(
        scores(&fixture.stored("runs", "SUITE-1")),
        [
            scored("meter/dial/dial.go", "Turn", 333),
            scored("meter/meter.go", "Gauge.Set", 600),
            scored("meter/meter.go", "Limit", 0),
            scored("meter/meter.go", "Sum", 857),
            scored("meter/meter.go", "Unused", 0),
        ]
    );
    // The second module, and a run on a package argument, whose `file_name`
    // is relative to that argument.
    fixture.recorded("SUITE-2", 2, "gremlins 0.10.1", GREMLINS_SCALE, &[]);
    assert_eq!(
        scores(&fixture.stored("runs", "SUITE-2")),
        [scored("meter/tools/scale/scale.go", "Double", 1000)]
    );
    fixture.recorded("SUITE-3", 3, "gremlins 0.10.1", GREMLINS_DIAL, &[]);
    assert_eq!(
        scores(&fixture.stored("runs", "SUITE-3")),
        [scored("meter/dial/dial.go", "Turn", 333)]
    );
}

#[trace("FR-033-AC-41", "FR-033-AC-42")]
#[test]
fn a_gremlins_report_that_cannot_be_placed_or_trusted_stores_nothing() {
    let elsewhere = GREMLINS_SCALE.replace("meter/tools/scale\"", "meter/other\"");
    let gone = GREMLINS_SCALE.replace("scale.go:Double", "gone.go:Double");
    let unverified =
        GREMLINS_SCALE.replace("\"baseline_verified\":true", "\"baseline_verified\":false");
    assert_ne!(unverified, GREMLINS_SCALE);
    for (report, words) in [
        (
            elsewhere.as_str(),
            "no go.mod below the repository root declares module",
        ),
        (
            gone.as_str(),
            "meter/tools/scale/gone.go is no file of the repository",
        ),
        (unverified.as_str(), "baseline_verified is not true"),
        ("", "empty input"),
    ] {
        let fixture = Fixture::new();
        let output = fixture.record("SUITE-1", 1, "gremlins 0.10.1", report, &[]);
        assert_ne!(output.status.code(), Some(0), "{words}");
        assert!(
            stderr(&output).contains(words),
            "{words}: {}",
            stderr(&output)
        );
        assert!(!fixture.repo.path().join("spec/evidence/runs").exists());
    }

    let fixture = Fixture::new();
    fixture.write("copy/go.mod", go!("scale.go.mod.txt"));
    let output = fixture.record("SUITE-1", 1, "gremlins 0.10.1", GREMLINS_SCALE, &[]);
    assert!(
        stderr(&output).contains("copy/go.mod, meter/tools/scale/go.mod"),
        "{}",
        stderr(&output)
    );
    // A copy that the `go` command ignores is no second module.
    let fixture = Fixture::new();
    fixture.write("vendor/go.mod", go!("scale.go.mod.txt"));
    fixture.recorded("SUITE-1", 1, "gremlins 0.10.1", GREMLINS_SCALE, &[]);
}

#[trace("FR-033-AC-42", "FR-039-AC-18")]
#[test]
fn a_gremlins_run_reaches_the_mutation_floor() {
    let fixture = Fixture::new();
    fixture.recorded(
        "SUITE-1",
        1,
        "runner 1.0.0",
        TESTS,
        &["--adapter", "entries"],
    );
    let inspect = fixture.quoin(&[
        "evidence",
        "inspect-mocks",
        "--suite",
        "SUITE-1",
        "--timestamp",
        "2026-12-22T00:00:01Z",
    ]);
    assert_eq!(inspect.status.code(), Some(0), "{}", stderr(&inspect));
    let measured = ["--measured-suite", "SUITE-1"];
    fixture.recorded("SUITE-2", 2, "gremlins 0.10.1", GREMLINS_METER, &measured);
    let audit = fixture.audit();
    let findings = audit["findings"].as_array().unwrap();
    assert!(
        findings
            .iter()
            .any(|finding| finding["kind"] == "insufficient-mutation-score"),
        "{audit}"
    );
    assert!(
        findings
            .iter()
            .any(|finding| finding["kind"] == "surviving-mutant"
                && finding["path"] == "meter/meter.go"),
        "{audit}"
    );
    fixture.recorded("SUITE-2", 3, "gremlins 0.10.1", GREMLINS_SCALE, &measured);
    assert_eq!(fixture.audit()["healthy"], json!(["FR-001-AC-1"]));
}

/// The path, the covered and valid lines, and the branches of each file.
fn files(record: &Value) -> Vec<Value> {
    record["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|file| {
            json!([
                file["path"],
                file["lines"]["covered"],
                file["lines"]["valid"],
                file["branches"]
            ])
        })
        .collect()
}

#[trace("FR-290-AC-19", "FR-290-AC-12")]
#[test]
fn go_coverage_of_two_modules_has_repository_paths_and_no_branch_figure() {
    let dial = json!(["meter/dial/dial.go", 4, 4, "not-measured"]);
    let meter = json!(["meter/meter.go", 13, 15, "not-measured"]);
    let scale = json!(["meter/tools/scale/scale.go", 2, 4, "not-measured"]);
    let fixture = Fixture::new();
    let root = fixture.repo.path().canonicalize().unwrap();
    let cobertura = |report: &str| report.replace("/work", root.to_str().unwrap());
    for (suite, tool, report, expected) in [
        (
            "SUITE-1",
            "cobertura 1.6.0",
            cobertura(go!("cobertura-meter.xml")),
            vec![dial.clone(), meter.clone()],
        ),
        (
            "SUITE-2",
            "cobertura 1.6.0",
            cobertura(go!("cobertura-scale.xml")),
            vec![scale.clone()],
        ),
        (
            "SUITE-3",
            "lcov 1.1.1",
            go!("lcov-meter.info").to_owned(),
            vec![dial.clone(), meter.clone()],
        ),
        (
            "SUITE-4",
            "lcov 1.1.1",
            go!("lcov-scale.info").to_owned(),
            vec![scale.clone()],
        ),
        (
            "SUITE-5",
            "lcov 1.1.1",
            go!("lcov-work.info").to_owned(),
            vec![dial.clone(), meter.clone(), scale.clone()],
        ),
    ] {
        fixture.recorded(suite, 1, tool, &report, &[]);
        assert_eq!(
            files(&fixture.stored("coverage", suite)),
            expected,
            "{suite}"
        );
    }

    let workspace = cobertura(go!("cobertura-work.xml"));
    let output = fixture.record("SUITE-6", 1, "cobertura 1.6.0", &workspace, &[]);
    assert_ne!(output.status.code(), Some(0));
    assert!(stderr(&output).contains("gcov2lcov"), "{}", stderr(&output));
    assert!(
        !fixture
            .repo
            .path()
            .join("spec/evidence/coverage/SUITE-6")
            .exists()
    );
}

/// The tagged tests of the same tree, which the result files were made from.
const GO_TESTS: [(&str, &str); 3] = [
    ("meter/meter_test.go", go!("tagged-meter_test.go.txt")),
    ("meter/dial/dial_test.go", go!("tagged-dial_test.go.txt")),
    (
        "meter/tools/scale/scale_test.go",
        go!("tagged-scale_test.go.txt"),
    ),
];

const GO_MARKERS: &str = r#"      - name: go-trace-call
        language: go
        syntax: go_call
        pattern: '\Aixtrace\.Verifies\([\p{L}_][\p{L}\p{N}_]*, ((?:"[A-Z0-9-]+")(?:, "[A-Z0-9-]+")*)\)\z'
        template: 'ixtrace.Verifies(t, {ids})'
"#;

const MORE_CRITERIA: &str = "| FR-001-AC-2 | It works. |  |
| FR-001-AC-3 | It works. |  |
| FR-001-AC-4 | It works. |  |
| FR-001-AC-5 | It works. |  |
| FR-001-AC-6 | It works. |  |
";

/// The tree with its tagged Go tests, and criteria 1 to 6 of which no test
/// names the last.
fn go_fixture() -> Fixture {
    let fixture = Fixture::new();
    fixture.write("manifest.yaml", &format!("{MODULE}{GO_MARKERS}"));
    fixture.write("spec/FR-001.md", &format!("{SPEC}{MORE_CRITERIA}"));
    fs::remove_file(fixture.repo.path().join("tests/unit.rs")).unwrap();
    for (path, text) in GO_TESTS {
        fixture.write(path, text);
    }
    fixture
}

/// The criteria of `quoin matrix`, in order.
fn matrix(fixture: &Fixture) -> Vec<Value> {
    let output = fixture.quoin(&["matrix", "--module", ".", "--json"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let matrix: Value = serde_json::from_slice(&output.stdout).unwrap();
    matrix["requirements"][0]["criteria"]
        .as_array()
        .unwrap()
        .clone()
}

#[trace("FR-029-AC-35")]
#[test]
fn a_go_test_that_names_a_criterion_counts_as_tagged() {
    let statuses: Vec<Value> = matrix(&go_fixture())
        .iter()
        .map(|criterion| criterion["static_status"].clone())
        .collect();
    assert_eq!(
        statuses,
        ["tagged", "tagged", "tagged", "tagged", "tagged", "untagged"]
    );
}

#[trace("FR-029-AC-35", "FR-033-AC-18")]
#[test]
fn a_record_of_the_go_runner_file_joins_each_case_to_its_test() {
    let fixture = go_fixture();
    fixture.recorded(
        "SUITE-1",
        1,
        "ix-trace-go 0.1.0",
        go!("runner.xml"),
        &["--adapter", "junit"],
    );
    let run = fixture.stored("runs", "SUITE-1");
    let joined: Vec<(&str, &str)> = run["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| {
            (
                entry["symbol"].as_str().unwrap(),
                entry["path"].as_str().unwrap(),
            )
        })
        .collect();
    let set = ("TestSet", "meter/meter_test.go");
    let turn = ("TestTurn", "meter/dial/dial_test.go");
    assert_eq!(
        joined,
        [
            set,
            set,
            ("TestSum", "meter/meter_test.go"),
            turn,
            turn,
            turn,
            ("TestLater", "meter/dial/dial_test.go"),
            ("TestDouble", "meter/tools/scale/scale_test.go"),
        ]
    );
    // Passed and skipped cases of the test that each criterion is bound to.
    // AC-4 is that of the skipped test, and no test names AC-6.
    let ran: Vec<Value> = matrix(&fixture)
        .iter()
        .map(|criterion| {
            let outcomes = &criterion["evidence_detail"]["bindings"][0]["run"]["outcomes"];
            json!([outcomes["pass"], outcomes["skip"]])
        })
        .collect();
    assert_eq!(
        ran,
        [
            json!([2, 0]),
            json!([2, 0]),
            json!([3, 0]),
            json!([0, 1]),
            json!([1, 0]),
            json!([null, null]),
        ]
    );
}

#[trace("FR-033-AC-39", "FR-030-AC-18")]
#[test]
fn a_record_of_a_gotestsum_file_names_the_test_functions() {
    let fixture = go_fixture();
    let results = go!("gotestsum.xml");
    let output = fixture.record("SUITE-1", 1, "gotestsum 1.13.0", results, &["--json"]);
    // gotestsum writes no trace id. The source tags of the tests that passed name
    // criteria, so the recording binds them and exits 0 (FR-030-AC-33).
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let payload: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        payload["bound"],
        json!(["FR-001-AC-1", "FR-001-AC-2", "FR-001-AC-3"])
    );
    assert!(
        !stderr(&output).contains("no entry carries a trace id"),
        "{}",
        stderr(&output)
    );
    let run = fixture.stored("runs", "SUITE-1");
    let symbols: Vec<&str> = run["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| {
            assert_eq!(entry.get("path"), None, "{entry}");
            entry["symbol"].as_str().unwrap()
        })
        .collect();
    assert_eq!(
        symbols,
        [
            "TestSet",
            "TestSet",
            "TestSum",
            "TestLater",
            "TestTurn",
            "TestTurn",
            "TestTurn"
        ]
    );

    // A second `TestSet` in the other module: the report names no file.
    let fixture = go_fixture();
    fixture.write(
        "meter/tools/scale/more_test.go",
        "package scale\n\nimport \"testing\"\n\nfunc TestSet(t *testing.T) {}\n",
    );
    let output = fixture.record("SUITE-1", 1, "gotestsum 1.13.0", results, &["--json"]);
    assert!(
        stderr(&output).contains(
            "ambiguous run symbols: TestSet (meter/meter_test.go, meter/tools/scale/more_test.go)"
        ),
        "{}",
        stderr(&output)
    );
    let payload: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(payload["bound"], json!(["FR-001-AC-3"]));
}
