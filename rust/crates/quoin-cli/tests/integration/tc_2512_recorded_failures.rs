// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `quoin evidence audit` names the failures a store holds (FR-032-AC-22..30),
//! against the real binary and runs recorded by it.

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use std::fs;
use std::process::{Command, Output};

use agent_ix_monitoring_contracts::RESULTS_VALID;
use ix_trace_rs::trace;
use serde_json::{Value, json};

/// A monitored log of one access and its end line.
pub(super) const ACCESS_LOG: &str = concat!(
    r#"{"observation":{"sample":{"kind":{"integer":"0"},"actor":{"kind":"string","text":"u1"},"item":{"kind":"string","text":"r1"},"action":{"kind":"string","text":"read"},"classification":{"kind":"string","text":""}}},"stamp":"0"}"#,
    "\n{\"end\":true}\n"
);

const MODULE: &str = include_str!("../fixtures/recorded-failures-module.yaml");
const SPEC: &str = "---\nid: FR-001\ntype: FR\ntitle: Fixture\n---\n\n## Acceptance Criteria\n\n| ID | Criteria | Verification |\n|----|----------|--------------|\n| FR-001-AC-1 | It works. |  |\n";
const TAGGED: &str = "#[trace(\"FR-001-AC-1\")]\n#[test]\nfn unit_case() {}\n";
const REFUTED: &str = include_str!(
    "../../../../../tests/fixtures/evidence/differential-report-v2/agreement-refuted.json"
);
const VERDICTS: &str = include_str!(
    "../../../../../tests/fixtures/evidence/policy-analysis-result-v1/six-verdicts.json"
);

/// The suites that the tests over [`Fixture`] record.
const SUITES: [&str; 18] = [
    "SUITE-1", "SUITE-2", "SUITE-3", "SUITE-9", "UNIT", "UNIT-2", "DIFF", "MON", "SCAN", "REAL",
    "PY", "OLD", "ONE", "TWO", "THREE", "FOUR", "FIVE", "SIX",
];

/// A repository with one criterion, and the real command over it.
pub(super) struct Fixture {
    pub(super) repo: tempfile::TempDir,
    pub(super) home: tempfile::TempDir,
}

impl Fixture {
    pub(super) fn new() -> Self {
        let (repo, home) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        fs::create_dir_all(repo.path().join("spec")).unwrap();
        fs::create_dir_all(repo.path().join("tests")).unwrap();
        fs::write(repo.path().join("manifest.yaml"), MODULE).unwrap();
        fs::write(repo.path().join("spec/FR-001.md"), SPEC).unwrap();
        crate::suite_registry::declare_suites(repo.path(), &SUITES);
        Self { repo, home }
    }

    pub(super) fn quoin(&self, arguments: &[&str]) -> Output {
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

    /// Record one run at second `at`. The exit status is the recording's own
    /// business: a run that binds nothing is stored and exits 1.
    pub(super) fn record(
        &self,
        suite: &str,
        at: u32,
        adapter: [&str; 2],
        results: &str,
        extra: &[&str],
    ) {
        let path = self.home.path().join("results");
        fs::write(&path, results).unwrap();
        fs::write(self.home.path().join("log"), ACCESS_LOG).unwrap();
        let timestamp = format!("2026-12-22T00:00:{at:02}Z");
        let mut arguments = vec!["evidence", "record", "--module", ".", "--suite", suite];
        arguments.extend(["--adapter", adapter[0], "--tool", adapter[1]]);
        arguments.extend([
            "--timestamp",
            &timestamp,
            "--results",
            path.to_str().unwrap(),
        ]);
        arguments.extend(extra);
        let output = self.quoin(&arguments);
        let stored = format!(
            "spec/evidence/runs/{suite}/{}.json",
            timestamp.replace(':', "~3A")
        );
        assert!(
            self.repo.path().join(stored).is_file(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    /// Record a traced test run with these outcomes under monitor-shaped symbols.
    fn monitor(&self, suite: &str, at: u32, clauses: &[(&str, &str)]) {
        let source_path = self.repo.path().join("tests/monitor.rs");
        let mut source = fs::read_to_string(&source_path).unwrap_or_default();
        for (name, _) in clauses {
            let symbol = format!("fsl_monitor_{name}");
            if !source.contains(&format!("fn {symbol}()")) {
                source.push_str(&format!(
                    "#[trace(\"FR-001-AC-1\")]\n#[test]\nfn {symbol}() {{}}\n"
                ));
            }
        }
        fs::write(source_path, source).unwrap();
        let cases = clauses
            .iter()
            .map(|(name, category)| {
                let symbol = format!("fsl_monitor_{name}");
                let failure = if *category == "violation" {
                    "<failure/>"
                } else {
                    ""
                };
                format!(
                    "<testcase classname=\"\" name=\"{symbol}\"><properties><property name=\"trace\" value=\"FR-001-AC-1\"/></properties>{failure}</testcase>"
                )
            })
            .collect::<String>();
        let results = format!("<testsuite>{cases}</testsuite>");
        self.record(suite, at, ["junit", "junit 1.0.0"], &results, &[]);
        self.quoin(&["evidence", "inspect-mocks", "--suite", suite]);
    }

    fn refuse_ruleless_monitor_discharge(&self) {
        let results = self.home.path().join("results");
        let log = self.home.path().join("log");
        fs::write(&results, summary(&[("A", "success")])).unwrap();
        fs::write(&log, ACCESS_LOG).unwrap();
        let output = self.quoin(&[
            "evidence",
            "record",
            "--module",
            ".",
            "--suite",
            "SUITE-1",
            "--adapter",
            "fsl-monitor",
            "--tool",
            "fsl monitor 1.0.0",
            "--discharges",
            "FR-001-AC-1",
            "--log",
            log.to_str().unwrap(),
            "--results",
            results.to_str().unwrap(),
        ]);
        assert!(!output.status.success());
        assert!(String::from_utf8_lossy(&output.stderr).contains("does not carry rule identity"));
        assert!(!self.repo.path().join("spec/evidence/runs/SUITE-1").exists());
    }

    pub(super) fn json(&self) -> Value {
        let output = self.quoin(&["evidence", "audit", "--module", ".", "--json"]);
        serde_json::from_slice(&output.stdout).unwrap()
    }

    /// The text report and the `--strict` exit code.
    pub(super) fn text(&self) -> (String, Option<i32>) {
        let output = self.quoin(&["evidence", "audit", "--module", ".", "--strict"]);
        (
            String::from_utf8(output.stdout).unwrap(),
            output.status.code(),
        )
    }
}

fn summary(clauses: &[(&str, &str)]) -> String {
    let clauses: Vec<Value> = clauses
        .iter()
        .map(|(name, category)| {
            json!({
                "clause": name, "settled": false, "category": category, "basis": "closed-scope",
                "disposition": { "category": category, "stage": "evaluate" },
                "settlement": { "step": "0", "trigger": "finish" }
            })
        })
        .collect();
    json!({ "format": "filament.monitor-summary/1", "clauses": clauses, "records": 2, "refused": 0 })
        .to_string()
}

/// `suite:symbol` of each listed failure.
fn listed(report: &Value) -> Vec<String> {
    report["recordedFailures"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|f| {
            assert_eq!(f["obligation"], "FR-001-AC-1");
            format!(
                "{}:{}",
                f["suite"].as_str().unwrap(),
                f["symbol"].as_str().unwrap()
            )
        })
        .collect()
}

const LIMITS: &str = "Healthy describes evidence present in this project's current store. \
Removed suites and their violations may be absent. Verify the expected suite list, source \
project, revision and collection history independently. Review deletions and check coverage \
end times before relying on this result.";

const HEALTHY: &str = "1 obligation(s) with healthy evidence; nothing to report";

/// The report as printed: what it says, then what `healthy` does not establish.
fn printed(report: &str) -> String {
    format!("{report}\n\n{LIMITS}\n")
}

#[trace("FR-032-AC-63")]
#[test]
fn tc_2552_001_every_audit_report_says_what_healthy_does_not_establish() {
    let fixture = Fixture::new();
    let (text, _) = fixture.text();
    assert!(text.ends_with(&format!("\n\n{LIMITS}\n")), "{text}");
    assert_eq!(fixture.json()["healthyLimits"], LIMITS);
    fixture.monitor("SUITE-1", 1, &[("A", "success")]);
    assert_eq!(fixture.text(), (printed(HEALTHY), Some(0)));
    assert_eq!(fixture.json()["healthyLimits"], LIMITS);
}

#[trace("FR-032-AC-22", "FR-032-AC-23", "FR-032-AC-25", "FR-032-AC-27")]
#[test]
fn never_run_only_failing_and_fixed_read_differently() {
    let fixture = Fixture::new();
    let (text, strict) = fixture.text();
    assert_eq!(
        text,
        printed(
            "[medium] undischarged: no evidence is bound to FR-001-AC-1\n\n1 finding(s), 0 check(s) not evaluated, 0 healthy"
        )
    );
    assert_eq!(strict, Some(1));
    assert!(fixture.json().get("recordedFailures").is_none());

    fixture.monitor("SUITE-1", 1, &[("A", "violation")]);
    let (text, strict) = fixture.text();
    assert_eq!(
        text,
        printed(
            "[medium] undischarged: FR-001-AC-1 ran and failed, and no passing run is bound: SUITE-1:fsl_monitor_A failed in the run of 2026-12-22T00:00:01Z\n\n1 finding(s), 0 check(s) not evaluated, 0 healthy\n\nRecorded failures:\n- FR-001-AC-1: SUITE-1:fsl_monitor_A failed in the run of 2026-12-22T00:00:01Z"
        )
    );
    assert_eq!(strict, Some(1));

    fixture.monitor("SUITE-1", 2, &[("A", "success")]);
    assert_eq!(fixture.text(), (printed(HEALTHY), Some(0)));
    assert!(fixture.json().get("recordedFailures").is_none());
}

#[trace("FR-032-AC-24", "FR-032-AC-27", "FR-032-AC-28")]
#[test]
fn a_failure_beside_a_pass_is_printed_and_fails_strict() {
    type Runs = &'static [(&'static str, &'static [(&'static str, &'static str)])];
    let cases: [(&str, Runs); 3] = [
        (
            "SUITE-1:fsl_monitor_B",
            &[("SUITE-1", &[("A", "success"), ("B", "violation")])],
        ),
        (
            "SUITE-1:fsl_monitor_B",
            &[
                ("SUITE-1", &[("A", "success"), ("B", "violation")]),
                ("SUITE-1", &[("A", "success")]),
            ],
        ),
        (
            "SUITE-1:fsl_monitor_A",
            &[
                ("SUITE-1", &[("A", "violation")]),
                ("SUITE-2", &[("A", "success")]),
            ],
        ),
    ];
    for (failure, runs) in cases {
        let fixture = Fixture::new();
        for (at, (suite, clauses)) in (1..).zip(runs) {
            fixture.monitor(suite, at, clauses);
        }
        let (text, strict) = fixture.text();
        assert!(
            text.contains(&format!(
                "Recorded failures:\n- FR-001-AC-1: {failure} failed in the run of 2026-12-22T00:00:01Z\n"
            )),
            "{text}"
        );
        assert_eq!(strict, Some(1), "{text}");
        let report = fixture.json();
        assert_eq!(report["findings"][0]["kind"], "stale-evidence");
        assert_eq!(report["healthy"], json!([]));
        assert_eq!(listed(&report), [failure]);
        assert_eq!(report["recordedFailures"][0]["outcome"], "fail");
    }
}

/// Adapter, tool, results, extra arguments, and why nothing is named if so.
type AdapterCase<'a> = (
    &'static str,
    &'static str,
    &'a str,
    &'static [&'static str],
    Result<(), &'static str>,
);

/// One failing result per adapter.
#[trace("FR-032-AC-30")]
#[test]
#[allow(clippy::too_many_lines, reason = "one row for each registered adapter")]
fn every_run_adapter_names_a_failure_that_carries_the_criterion() {
    let discharges: &[&str] = &["--discharges", "FR-001-AC-1"];
    let conformance = r#"{"protocol":"filament.contract.conformance-jsonl/v1","corpus_id":"c","operation":"o","fixture_id":"f","status":"mismatch","trace_ids":["FR-001-AC-1"]}"#;
    // Two questions about the criterion, of which one does not hold: the other
    // does not bind it (FR-276-AC-20).
    let analysis = VERDICTS.replace("FR-001-AC-2", "FR-001-AC-1");
    let violation = RESULTS_VALID.iter().find(|(name, _)| *name == "violation");
    let (_, violation) = violation.unwrap();
    // The document names the criterion that its run is recorded for (FR-280-AC-69).
    let violation = violation.replace("FR-7-AC-1", "FR-001-AC-1");
    let cases: [AdapterCase<'_>; 14] = [
        (
            "entries",
            "runner 1.0.0",
            r#"{"entries":[{"symbol":"s","outcome":"fail","traceIds":["FR-001-AC-1"]}]}"#,
            &[],
            Ok(()),
        ),
        (
            "junit",
            "junit 1.0.0",
            r#"<testsuite><testcase classname="" name="s"><properties><property name="trace" value="FR-001-AC-1"/></properties><failure/></testcase></testsuite>"#,
            &[],
            Ok(()),
        ),
        (
            "junit",
            "junit 1.0.0",
            r#"<testsuite><testcase classname="" name="s"><failure/></testcase></testsuite>"#,
            &[],
            Err("the producer wrote no id and no source test carries the criterion"),
        ),
        (
            "cargo-mutants",
            "cargo-mutants 25.1.0",
            r#"{"outcomes":[{"scenario":{"Mutant":{"file":"src/lib.rs","function":{"function_name":"s"}}},"summary":"MissedMutant"}]}"#,
            &[],
            Err("a surviving mutant is not a failed criterion, and carries no id"),
        ),
        (
            "stryker",
            "stryker 10.2.0",
            r#"{"schemaVersion":"1.0","files":{"src/s.js":{"mutants":[{"id":"1","mutatorName":"m","status":"Survived","location":{"start":{"line":1,"column":1},"end":{"line":1,"column":2}}}]}}}"#,
            &[],
            Err("a surviving mutant is not a failed criterion, and carries no id"),
        ),
        (
            "mutmut",
            "mutmut 3.10.0",
            "    s.x_f__mutmut_1: survived\n    s.x_f__mutmut_2: killed\n",
            &[],
            Err("a surviving mutant is not a failed criterion, and carries no id"),
        ),
        (
            "gremlins",
            "gremlins 0.10.1",
            r#"{"schema_version":1,"go_module":"example.com/s","baseline_verified":true,"files":[{"file_name":"s.go","mutations":[{"id":"s.go:s:ARITHMETIC_BASE#1","function":"s","type":"ARITHMETIC_BASE","status":"LIVED","line":1}]}]}"#,
            &[],
            Err("a surviving mutant is not a failed criterion, and carries no id"),
        ),
        (
            "sbom",
            "syft 1.0.0",
            r#"{"bomFormat":"CycloneDX","specVersion":"1.5","components":[{"name":"s","purl":"pkg:cargo/s@1.0.0"}]}"#,
            discharges,
            Err("an inventory records only passes"),
        ),
        (
            "agent-eval",
            "cli-agent-evals 1.0.0",
            r#"{"results":[{"id":"FR-001-AC-1","ok":false}]}"#,
            &[],
            Ok(()),
        ),
        (
            "contract-conformance",
            "filament-contract-conformance 0.1.0",
            conformance,
            &[],
            Ok(()),
        ),
        (
            "differential-report",
            "filament-analyze 0.1.0",
            REFUTED,
            &["--discharges", "FR-001-AC-1", "--run-kind", "analysis"],
            Ok(()),
        ),
        ("cedar-analysis", "cedar 4.14.1", &analysis, &[], Ok(())),
        (
            "fsl-monitor",
            "fsl monitor 1.0.0",
            "",
            &[],
            Err("a ruleless summary cannot discharge an obligation"),
        ),
        (
            "fsl-monitor-session",
            "fsl monitor 0.3.1",
            &violation,
            discharges,
            Ok(()),
        ),
    ];
    let covered: std::collections::BTreeSet<&str> = cases.iter().map(|case| case.0).collect();
    let registered = quoin_evidence::adapters::ADAPTERS.iter().map(|a| a.name);
    assert_eq!(covered, registered.collect(), "every adapter has a row");

    for (adapter, tool, results, extra, named) in cases {
        let fixture = Fixture::new();
        if adapter == "gremlins" {
            // The recorder places the files of this report by their module.
            fs::write(fixture.repo.path().join("go.mod"), "module example.com/s\n").unwrap();
            fs::write(fixture.repo.path().join("s.go"), "package s\n").unwrap();
        }
        if adapter == "fsl-monitor" {
            fixture.refuse_ruleless_monitor_discharge();
        } else {
            fixture.record("SUITE-1", 1, [adapter, tool], results, extra);
        }
        let report = fixture.json();
        let failures = listed(&report);
        match named {
            Ok(()) => {
                assert_eq!(failures.len(), 1, "{adapter}: {report}");
                let summary = report["findings"][0]["summary"].as_str().unwrap();
                // The finding names a session as a session, not as a run.
                let words = if adapter == "fsl-monitor-session" {
                    "no evidence is bound to FR-001-AC-1; its monitoring sessions do not support it"
                } else {
                    "FR-001-AC-1 ran and failed"
                };
                assert!(summary.starts_with(words), "{adapter}: {summary}");
            }
            Err(why) => assert_eq!(failures.len(), 0, "{adapter}: {why}: {report}"),
        }
    }
}

/// A failure stays when the tag of its test is removed or its file is deleted: it
/// names the criterion or a test case of its row, or its run says that the test
/// carried the tag.
#[trace("FR-032-AC-29", "FR-030-AC-46")]
#[test]
fn a_failure_outlives_its_source_tag_when_the_run_names_the_criterion() {
    let untraced = r#"{"entries":[{"symbol":"unit_case","outcome":"fail"}]}"#;
    let traced =
        |id: &str| untraced.replace("\"fail\"", &format!("\"fail\",\"traceIds\":[\"{id}\"]"));
    for results in [untraced.to_owned(), traced("FR-001-AC-1"), traced("TC-001")] {
        let fixture = Fixture::new();
        let spec = SPEC.replace("| It works. |  |", "| It works. | Test (TC-001) |");
        fs::write(fixture.repo.path().join("spec/FR-001.md"), spec).unwrap();
        let source = fixture.repo.path().join("tests/a.rs");
        fs::write(&source, TAGGED).unwrap();
        fixture.record("SUITE-1", 1, ["entries", "runner 1.0.0"], &results, &[]);
        assert_eq!(listed(&fixture.json()), ["SUITE-1:unit_case"], "{results}");

        for left in [Some("#[test]\nfn unit_case() {}\n"), None] {
            match left {
                Some(text) => fs::write(&source, text).unwrap(),
                None => fs::remove_file(&source).unwrap(),
            }
            let report = fixture.json();
            assert_eq!(listed(&report), ["SUITE-1:unit_case"], "{results}");
            let summary = report["findings"][0]["summary"].as_str().unwrap();
            assert!(
                summary.starts_with("FR-001-AC-1 ran and failed"),
                "{summary}"
            );
        }
    }
}

/// `works` in two files: the passing one, run alone later, does not end the
/// other's failure.
#[trace("FR-032-AC-25")]
#[test]
fn a_pass_of_the_same_name_in_another_file_leaves_the_failure() {
    let fixture = Fixture::new();
    let spec = format!("{SPEC}| FR-001-AC-2 | It also works. |  |\n");
    fs::write(fixture.repo.path().join("spec/FR-001.md"), spec).unwrap();
    for (file, id) in [("a.rs", "FR-001-AC-2"), ("b.rs", "FR-001-AC-1")] {
        let source = format!("#[trace(\"{id}\")]\n#[test]\nfn works() {{}}\n");
        fs::write(fixture.repo.path().join("tests").join(file), source).unwrap();
    }
    let passed = r#"{"symbol":"works","outcome":"pass","path":"tests/a.rs"}"#;
    let failed = r#"{"symbol":"works","outcome":"fail","path":"tests/b.rs"}"#;
    let runner = ["entries", "runner 1.0.0"];
    let both = format!(r#"{{"entries":[{passed},{failed}]}}"#);
    fixture.record("SUITE-1", 1, runner, &both, &[]);
    assert_eq!(listed(&fixture.json()), ["SUITE-1:works"]);
    let alone = format!(r#"{{"entries":[{passed}]}}"#);
    fixture.record("SUITE-1", 2, runner, &alone, &[]);
    assert_eq!(listed(&fixture.json()), ["SUITE-1:works"]);
}

/// A test that runs only under an undecided `cfg` still backs its criterion: a
/// passing run joins it through that binder, and the matrix says both.
#[trace("FR-115-AC-45")]
#[test]
fn a_passing_run_binds_a_criterion_whose_only_binder_is_gated() {
    let fixture = Fixture::new();
    fs::write(
        fixture.repo.path().join("tests/gated.rs"),
        "#[cfg(feature = \"extra\")]\n#[trace(\"FR-001-AC-1\")]\n#[test]\nfn gated_case() {}\n",
    )
    .unwrap();
    fixture.record(
        "SUITE-1",
        1,
        ["junit", "junit 1.0.0"],
        r#"<testsuite><testcase classname="" name="gated_case"/></testsuite>"#,
        &[],
    );
    fixture.quoin(&["evidence", "inspect-mocks", "--suite", "SUITE-1"]);

    let output = fixture.quoin(&["matrix", "--module", ".", "--json"]);
    let matrix: Value = serde_json::from_slice(&output.stdout).unwrap();
    let criterion = &matrix["requirements"][0]["criteria"][0];
    assert_eq!(criterion["static_status"], "gated", "{matrix}");
    assert_eq!(
        criterion["binders"].as_array().unwrap().len(),
        1,
        "{matrix}"
    );
    assert_eq!(criterion["binders"][0]["gated"], true, "{matrix}");
    assert_eq!(criterion["evidence_status"], "bound", "{matrix}");
}
