// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! FR-033 run adapters reach the evidence store through `quoin evidence record`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "test fixtures may panic"
)]

mod installed_binary;
#[cfg(unix)]
mod seeded_fault;
#[path = "suite_registry/mod.rs"]
mod suite_registry;

use ix_trace_rs::trace;
use serde_json::Value;
use std::fs;
use std::path::Path;
use std::process::{Command, Output};

const MODULE: &str = r##"name: quoin-cli-fr033-record-fixture
version: 0.1.0
description: Synthetic module for adapter record tests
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
"##;

const SPEC: &str = "---\nid: FR-001\ntype: FR\ntitle: Adapter fixture\n---\n\n## Acceptance Criteria\n\n| ID | Criteria | Verification |\n|----|----------|--------------|\n| FR-001-AC-1 | It works. | Test |\n";

struct Fixture {
    repo: tempfile::TempDir,
    home: tempfile::TempDir,
}

impl Fixture {
    fn new() -> Self {
        let repo = tempfile::tempdir().expect("repository fixture");
        let home = tempfile::tempdir().expect("isolated config root");
        fs::write(repo.path().join("manifest.yaml"), MODULE).expect("module manifest");
        fs::create_dir_all(repo.path().join("spec")).expect("spec directory");
        fs::write(repo.path().join("spec/FR-001.md"), SPEC).expect("spec document");
        suite_registry::declare_suites(
            repo.path(),
            &[
                "SUITE-CONFORMANCE",
                "SUITE-COUNT",
                "SUITE-CUT",
                "SUITE-JUNIT",
                "SUITE-LOST",
                "SUITE-MONITOR",
                "SUITE-MUTANTS",
                "SUITE-SUBTESTS",
                "SUITE-TOOL-SELECTED",
                "SUITE-REPEATED",
            ],
        );
        Self { repo, home }
    }

    fn record(&self, adapter: Option<&str>, tool: &str, results: &str, suite: &str) -> Output {
        self.record_with(adapter, tool, results, suite, &[])
    }

    fn record_with(
        &self,
        adapter: Option<&str>,
        tool: &str,
        results: &str,
        suite: &str,
        extra: &[&str],
    ) -> Output {
        let results_path = self.home.path().join("results.txt");
        fs::write(&results_path, results).expect("adapter results");
        let mut command = Command::new(installed_binary::quoin_binary());
        command.args([
            "evidence", "record", "--repo", ".", "--module", ".", "--suite", suite, "--tool", tool,
        ]);
        if let Some(adapter) = adapter {
            command.args(["--adapter", adapter]);
        }
        command
            .arg("--results")
            .arg(&results_path)
            .args(["--timestamp", "2026-11-13T00:00:00Z", "--json"])
            .args(extra)
            .current_dir(self.repo.path())
            .env("IX_HOME", self.home.path())
            .env(
                "GIT_CEILING_DIRECTORIES",
                self.repo.path().parent().expect("fixture parent"),
            )
            .output()
            .expect("quoin evidence record runs")
    }

    fn stored_run(&self, output: &Output) -> Value {
        let payload: Value = serde_json::from_slice(&output.stdout).expect("JSON response");
        let run_path = Path::new(payload["run_path"].as_str().expect("run_path"));
        serde_json::from_slice(
            &fs::read(self.repo.path().join(run_path)).expect("run record persists"),
        )
        .expect("stored run is JSON")
    }
}

#[trace("FR-033-AC-11")]
#[test]
fn tc_1915_junit_record_keeps_the_extracted_symbol_and_trace_id() {
    let fixture = Fixture::new();
    let output = fixture.record(
        Some("junit"),
        "junit 1.0.0",
        r#"<testsuite><testcase classname="tests.adapter" name="test_acceptance"><properties><property name="trace" value="FR-001-AC-1"/></properties></testcase><testcase classname="tests.adapter" name="test_rejection"><properties><property name="trace" value="FR-001-AC-1"/></properties><failure/></testcase></testsuite>"#,
        "SUITE-JUNIT",
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let run = fixture.stored_run(&output);
    assert_eq!(
        run["entries"][0]["symbol"],
        "tests::adapter::test_acceptance"
    );
    assert_eq!(
        run["entries"][0]["traceIds"],
        serde_json::json!(["FR-001-AC-1"])
    );
    assert_eq!(run["entries"][0]["outcome"], "pass");
    assert_eq!(
        run["entries"][1]["symbol"],
        "tests::adapter::test_rejection"
    );
    assert_eq!(
        run["entries"][1]["outcome"], "fail",
        "the stored outcome of the failed case"
    );
}

#[trace("FR-033-AC-12")]
#[test]
fn tc_1915_cargo_mutants_record_keeps_the_per_function_score() {
    let fixture = Fixture::new();
    let results = r#"{"outcomes":[{"scenario":{"Mutant":{"file":"src/lib.rs","function":{"function_name":"target"}}},"summary":"CaughtMutant"},{"scenario":{"Mutant":{"file":"src/lib.rs","function":{"function_name":"target"}}},"summary":"MissedMutant"}]}"#;
    let output = fixture.record(
        Some("cargo-mutants"),
        "cargo-mutants 25.1.0",
        results,
        "SUITE-MUTANTS",
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let run = fixture.stored_run(&output);
    assert_eq!(run["entries"][0]["symbol"], "src/lib.rs::target");
    assert_eq!(run["entries"][0]["score"], 0.5);
}

#[trace("FR-033-AC-13")]
#[test]
fn tc_1915_tool_name_selects_the_run_adapter_when_adapter_flag_is_absent() {
    let fixture = Fixture::new();
    let results = r#"{"outcomes":[{"scenario":{"Mutant":{"file":"src/lib.rs","function":{"function_name":"target"}}},"summary":"CaughtMutant"},{"scenario":{"Mutant":{"file":"src/lib.rs","function":{"function_name":"target"}}},"summary":"MissedMutant"}]}"#;
    let output = fixture.record(None, "cargo-mutants 25.1.0", results, "SUITE-TOOL-SELECTED");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let run = fixture.stored_run(&output);
    assert_eq!(run["suite"], "SUITE-TOOL-SELECTED");
    assert_eq!(run["entries"][0]["symbol"], "src/lib.rs::target");
    assert_eq!(run["entries"][0]["score"], 0.5);
}

#[trace("FR-069-AC-10")]
#[test]
fn tc_1915_malformed_conformance_row_after_valid_row_writes_no_run_or_binding() {
    let fixture = Fixture::new();
    let valid = r#"{"protocol":"filament.contract.conformance-jsonl/v1","corpus_id":"c","operation":"o","fixture_id":"good","status":"match","trace_ids":["FR-001-AC-1"]}"#;
    let malformed = r#"{"protocol":"filament.contract.conformance-jsonl/v1","corpus_id":"c","operation":"o","fixture_id":"bad","status":"match","trace_ids":[]}"#;
    // The control: the valid row alone is recorded, so the refusal below is of
    // the malformed row and not of every recording.
    let control = Fixture::new().record(
        Some("contract-conformance"),
        "filament-contract-conformance 0.1.0",
        valid,
        "SUITE-CONFORMANCE",
    );
    assert!(
        control.status.success(),
        "the valid row alone must be recorded: {}",
        String::from_utf8_lossy(&control.stderr)
    );
    let output = fixture.record(
        Some("contract-conformance"),
        "filament-contract-conformance 0.1.0",
        &format!("{valid}\n{malformed}"),
        "SUITE-CONFORMANCE",
    );

    assert!(
        !output.status.success(),
        "the malformed second row must refuse the recording"
    );
    let evidence = fixture.repo.path().join("spec/evidence");
    assert!(
        !evidence.join("runs/SUITE-CONFORMANCE").exists(),
        "the valid first row must not leave a partial run"
    );
    assert!(
        !evidence.join("bindings.json").exists(),
        "the refused recording must not leave bindings"
    );
}

#[trace("FR-033-AC-45")]
#[test]
fn tc_1915_repeated_json_member_refuses_without_changing_the_recorded_store() {
    let fixture = Fixture::new();
    let valid = r#"{"entries":[{"symbol":"works","outcome":"pass","traceIds":["FR-001-AC-1"]}]}"#;
    let control = fixture.record(Some("entries"), "test 1.0.0", valid, "SUITE-COUNT");
    assert!(
        control.status.success(),
        "the duplicate-free control must record: {}",
        String::from_utf8_lossy(&control.stderr)
    );
    let payload: Value = serde_json::from_slice(&control.stdout).expect("record result JSON");
    let evidence = fixture.repo.path().join("spec/evidence");
    let run_path = fixture
        .repo
        .path()
        .join(payload["run_path"].as_str().expect("run path"));
    let run_before = fs::read(&run_path).expect("control run persists");
    let bindings_path = evidence.join("bindings.json");
    let bindings_before = fs::read(&bindings_path).ok();

    let duplicate = r#"{"entries":[{"symbol":"works","outcome":"fail","outcome":"pass","traceIds":["FR-001-AC-1"]}]}"#;
    let refused = fixture.record(Some("entries"), "test 1.0.0", duplicate, "SUITE-REPEATED");
    assert!(
        !refused.status.success(),
        "the duplicate member must refuse"
    );
    let stderr = String::from_utf8_lossy(&refused.stderr);
    assert!(stderr.contains("member `outcome` is repeated"), "{stderr}");
    assert_eq!(
        fs::read(&run_path).expect("control run remains"),
        run_before
    );
    assert_eq!(fs::read(&bindings_path).ok(), bindings_before);
    assert!(
        !evidence.join("runs/SUITE-REPEATED").exists(),
        "the refused recording must not create a new run directory"
    );
}

/// `--log` reaches the adapter: the same summary is refused over a cut log and
/// recorded over the whole one, with the stated obligation as its trace id.
#[trace("FR-277-AC-1", "FR-277-AC-5")]
#[test]
fn tc_fr277_fsl_monitor_records_a_summary_only_with_its_complete_log() {
    let fixture = Fixture::new();
    let summary = r#"{"clauses":[{"basis":"closed-scope","category":"success","clause":"Audited","disposition":{"category":"success","stage":"evaluate"},"settled":false,"settlement":{"step":"1","trigger":"finish"}}],"format":"filament.monitor-summary/1","records":2,"refused":0}"#;
    let observation = r#"{"observation":{"sample":{"kind":{"integer":"0"},"actor":{"kind":"string","text":""},"item":{"kind":"string","text":""},"action":{"kind":"string","text":""},"classification":{"kind":"string","text":""}}},"stamp":"0"}"#;
    let log = fixture.home.path().join("records.jsonl");
    let extra = [
        "--log",
        log.to_str().expect("UTF-8 log path"),
        "--discharges",
        "FR-001-AC-1",
    ];
    let record = |text: &str| {
        fs::write(&log, text).expect("observation log");
        fixture.record_with(
            Some("fsl-monitor"),
            "fsl monitor 0.3.1",
            summary,
            "SUITE-MONITOR",
            &extra,
        )
    };

    let refused = record(observation);
    assert!(!refused.status.success());
    let stderr = String::from_utf8_lossy(&refused.stderr);
    assert!(stderr.contains("must end with one"), "{stderr}");
    assert!(suite_registry::holds_only_the_registry(fixture.repo.path()));

    let recorded = record(&format!("{observation}\n{{\"end\":true}}\n"));
    assert!(
        recorded.status.success(),
        "{}",
        String::from_utf8_lossy(&recorded.stderr)
    );
    assert_eq!(
        fixture.stored_run(&recorded)["entries"],
        serde_json::json!([{
            "symbol": "fsl-monitor:Audited",
            "outcome": "pass",
            "traceIds": ["FR-001-AC-1"]
        }])
    );
}

/// `fsl` answers `success` for a log in which nothing was accessed. The run is
/// kept as a skip that binds nothing, and the command says so and exits 1.
/// Provenance: PLAT-2609
#[trace("FR-277-AC-10")]
#[test]
fn tc_2609_a_monitored_log_without_an_access_binds_nothing_and_exits_1() {
    let observation = |kind: &str| {
        format!(
            r#"{{"observation":{{"sample":{{"kind":{{"integer":"{kind}"}},"actor":{{"kind":"string","text":""}},"item":{{"kind":"string","text":""}},"action":{{"kind":"string","text":""}},"classification":{{"kind":"string","text":""}}}}}},"stamp":"0"}}"#
        )
    };
    let end = "{\"end\":true}\n";
    for (log_text, records, outcome, status) in [
        (end.to_owned(), 1, "skip", 1),
        (format!("{}\n{end}", observation("1")), 2, "skip", 1),
        (format!("{}\n{end}", observation("2")), 2, "skip", 1),
        (format!("{}\n{end}", observation("0")), 2, "pass", 0),
    ] {
        let fixture = Fixture::new();
        let log = fixture.home.path().join("records.jsonl");
        fs::write(&log, &log_text).expect("observation log");
        let summary = format!(
            r#"{{"clauses":[{{"basis":"closed-scope","category":"success","clause":"Audited","disposition":{{"category":"success","stage":"evaluate"}},"settled":false,"settlement":{{"step":"1","trigger":"finish"}}}}],"format":"filament.monitor-summary/1","records":{records},"refused":0}}"#
        );
        let output = fixture.record_with(
            Some("fsl-monitor"),
            "fsl monitor 0.3.1",
            &summary,
            "SUITE-MONITOR",
            &[
                "--log",
                log.to_str().expect("UTF-8 log path"),
                "--discharges",
                "FR-001-AC-1",
            ],
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(status), "{log_text}: {stderr}");
        assert_eq!(
            stderr.contains("nothing observed"),
            outcome == "skip",
            "{log_text}: {stderr}"
        );
        assert_eq!(
            fixture.stored_run(&output)["entries"],
            serde_json::json!([{
                "symbol": "fsl-monitor:Audited",
                "outcome": outcome,
                "traceIds": ["FR-001-AC-1"]
            }])
        );
        let payload: Value = serde_json::from_slice(&output.stdout).expect("JSON response");
        let bound = if outcome == "pass" {
            serde_json::json!(["FR-001-AC-1"])
        } else {
            serde_json::json!([])
        };
        assert_eq!(payload["bound"], bound, "{log_text}");
    }
}

/// Neither line takes the place of the other: the log holds no access, and no
/// requirement states the criterion that the clause was to discharge.
/// Provenance: PLAT-2609
#[trace("FR-277-AC-10", "FR-030-AC-32", "FR-030-AC-33")]
#[test]
fn tc_2609_an_unknown_criterion_and_a_log_without_an_access_are_both_named() {
    let fixture = Fixture::new();
    let log = fixture.home.path().join("records.jsonl");
    fs::write(&log, "{\"end\":true}\n").expect("observation log");
    let output = fixture.record_with(
        Some("fsl-monitor"),
        "fsl monitor 0.3.1",
        r#"{"clauses":[{"basis":"closed-scope","category":"success","clause":"Audited","disposition":{"category":"success","stage":"evaluate"},"settled":false,"settlement":{"step":"1","trigger":"finish"}}],"format":"filament.monitor-summary/1","records":1,"refused":0}"#,
        "SUITE-MONITOR",
        &[
            "--log",
            log.to_str().expect("UTF-8 log path"),
            "--discharges",
            "FR-404-AC-1",
        ],
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    assert!(
        stderr.contains("unmatched trace ids: FR-404-AC-1"),
        "{stderr}"
    );
    assert!(stderr.contains("nothing observed"), "{stderr}");
    assert!(!stderr.contains("no entry carries a trace id"), "{stderr}");
}

#[trace("FR-033-AC-19")]
#[test]
fn tc_1915_a_cut_off_junit_report_names_the_file_and_stores_nothing() {
    let fixture = Fixture::new();
    let output = fixture.record(
        Some("junit"),
        "junit 1.0.0",
        r#"<testsuite><testcase name="a"/><testcase name="b"><failure>x</failure>"#,
        "SUITE-CUT",
    );

    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    for part in [
        "junit: line 1, column ",
        "nothing was recorded",
        "results.txt",
    ] {
        assert!(stderr.contains(part), "{part}: {stderr}");
    }
    assert!(suite_registry::holds_only_the_registry(fixture.repo.path()));
}

#[trace("FR-033-AC-21")]
#[test]
fn tc_1915_a_low_junit_count_warns_without_changing_the_exit_status() {
    let fixture = Fixture::new();
    let output = fixture.record(
        Some("junit"),
        "junit 1.0.0",
        r#"<testsuite tests="1"><testcase name="a"><properties><property name="trace" value="FR-001-AC-1"/></properties></testcase><testcase name="b"/></testsuite>"#,
        "SUITE-COUNT",
    );

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    assert!(stderr.contains("declares 1 tests but lists 2"), "{stderr}");
    assert_eq!(
        fixture.stored_run(&output)["entries"]
            .as_array()
            .map(Vec::len),
        Some(2)
    );
}

#[trace("FR-033-AC-21")]
#[test]
fn tc_1915_a_high_junit_count_warns_without_changing_the_exit_status() {
    let fixture = Fixture::new();
    // One pytest 9 test with four subtests.
    let output = fixture.record(
        Some("junit"),
        "pytest 9.2.0",
        r#"<testsuites><testsuite name="pytest" errors="0" failures="0" skipped="0" tests="5"><testcase classname="test_c" name="test_subs_ok"><properties><property name="trace" value="FR-001-AC-1"/></properties></testcase></testsuite></testsuites>"#,
        "SUITE-SUBTESTS",
    );

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    assert!(
        stderr.contains("declares 5 tests but its cases show 1"),
        "{stderr}"
    );
    let entries = fixture.stored_run(&output)["entries"].clone();
    assert_eq!(entries.as_array().map(Vec::len), Some(1), "{entries}");
    assert_eq!(entries[0]["symbol"], "test_subs_ok");
    assert_eq!(entries[0]["outcome"], "pass");
}

#[trace("FR-033-AC-20", "FR-033-AC-21")]
#[test]
fn tc_1915_a_junit_failure_that_no_entry_could_carry_stores_nothing() {
    let passed = r#"<testcase name="ok"><properties><property name="trace" value="FR-001-AC-1"/></properties></testcase>"#;
    for (report, reason) in [
        (
            format!(r#"<testsuite failures="1">{passed}</testsuite>"#),
            "declares 1 failure but no case below it shows a failure",
        ),
        (
            format!(r#"<testsuite>{passed}<testcase name="t" result="exploded"/></testsuite>"#),
            r#"the case "t" has result="exploded""#,
        ),
        (
            format!(
                r#"<testsuite>{passed}<testcase classname="tests.test_yaml" name="[case 1]"><failure/></testcase></testsuite>"#
            ),
            "no entry could name the failure",
        ),
    ] {
        let fixture = Fixture::new();
        let output = fixture.record(Some("junit"), "pytest 9.2.0", &report, "SUITE-LOST");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{report}");
        assert!(stderr.contains(reason), "{reason}: {stderr}");
        assert!(stderr.contains("nothing was recorded"), "{stderr}");
        assert!(suite_registry::holds_only_the_registry(fixture.repo.path()));
    }
}

/// Evidence store: a tool that keeps a failed result as passing.
#[cfg(unix)]
#[trace("FR-297-AC-5")]
#[test]
fn a_tool_that_stores_a_failed_case_as_passed_fails_the_junit_check() {
    seeded_fault::require_failure(
        "tc_1915_junit_record_keeps_the_extracted_symbol_and_trace_id",
        "the stored outcome of the failed case",
        r#"previous=
for argument in "$@"; do
  if [ "$previous" = --results ]; then
    sed 's|<failure/>||g' "$argument" > "$argument.kept" && mv "$argument.kept" "$argument"
  fi
  previous=$argument
done
exec "$REAL" "$@""#,
    );
}
