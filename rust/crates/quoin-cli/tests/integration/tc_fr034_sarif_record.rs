// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The public evidence-record command persists clean SARIF scans distinctly.

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "integration-test assertions use panics as the failure report"
)]

use ix_trace_rs::trace;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const AUDIT_REAL: &str =
    include_str!("../../../../../tests/fixtures/evidence/cargo-audit-real.json");

const MODULE: &str = r##"name: quoin-cli-fr034-sarif-fixture
version: 0.1.0
description: Fixture for FR-034 SARIF recording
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

const SPEC: &str = "---\nid: FR-001\ntype: FR\ntitle: One\n---\n\n## Acceptance Criteria\n\n| ID | Criteria | Verification |\n|----|----------|--------------|\n| FR-001-AC-1 | It works. | Test |\n| FR-001-AC-2 | Other behavior works. | Test |\n";
const CLEAN_SARIF: &str = r#"{
  "version": "2.1.0",
  "runs": [{
    "tool": {"driver": {"name": "semgrep", "rules": [{"id": "S001"}]}},
    "results": []
  }]
}"#;

struct Fixture {
    repo: tempfile::TempDir,
    home: tempfile::TempDir,
    results: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let repo = tempfile::tempdir().unwrap();
        let home = tempfile::tempdir().unwrap();
        std::fs::write(repo.path().join("manifest.yaml"), MODULE).unwrap();
        std::fs::create_dir_all(repo.path().join("spec")).unwrap();
        std::fs::write(repo.path().join("spec/FR-001-example.md"), SPEC).unwrap();
        crate::suite_registry::declare_suites(
            repo.path(),
            &[
                "SCAN",
                "SUITE-CLEAN",
                "SUITE-SARIF",
                "SUITE-UNKNOWN",
                "SUITE-VACUOUS",
            ],
        );
        let results = home.path().join("clean.sarif");
        std::fs::write(&results, CLEAN_SARIF).unwrap();
        Self {
            repo,
            home,
            results,
        }
    }

    fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_quoin"));
        command
            .current_dir(self.repo.path())
            .env("IX_HOME", self.home.path())
            .env(
                "GIT_CEILING_DIRECTORIES",
                self.repo.path().parent().unwrap(),
            );
        command
    }

    fn set_driver(&self, driver: &Value) {
        std::fs::write(
            &self.results,
            json!({"version":"2.1.0","runs":[{"tool":{"driver":driver},"results":[]}]}).to_string(),
        )
        .unwrap();
    }

    fn record(&self, suite: &str, extra: &[&str]) -> Value {
        let output = self
            .command()
            .args([
                "evidence",
                "record",
                "--repo",
                ".",
                "--module",
                ".",
                "--suite",
                suite,
                "--tool",
                "semgrep 1.2.3",
                "--adapter",
                "sarif",
                "--results",
                self.results.to_str().unwrap(),
                "--timestamp",
                "2026-11-26T00:00:00Z",
                "--json",
            ])
            .args(extra)
            .output()
            .unwrap();
        payload(&output)
    }

    /// Record `text` with `adapter`, whatever the outcome.
    fn attempt(&self, adapter: &str, tool: &str, text: &str, extra: &[&str]) -> Output {
        std::fs::write(&self.results, text).unwrap();
        self.command()
            .args(["evidence", "record", "--module", ".", "--suite", "SCAN"])
            .args(["--adapter", adapter, "--tool", tool])
            .args(["--timestamp", "2026-11-26T00:00:00Z", "--results"])
            .arg(&self.results)
            .args(extra)
            .output()
            .unwrap()
    }

    fn read_scan(&self, report: &Value) -> Value {
        let path = report["scan_path"].as_str().unwrap();
        serde_json::from_slice(&std::fs::read(self.repo.path().join(path)).unwrap()).unwrap()
    }
}

fn payload(output: &Output) -> Value {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

/// The explicit SARIF route records an executed clean scan under scans only,
/// retaining the empty finding list and the rule count from the SARIF driver.
#[trace("FR-034-AC-13", "FR-034-AC-14")]
#[test]
fn tc_fr034_clean_sarif_records_scan_with_rule_count_and_no_run() {
    let fixture = Fixture::new();
    let payload = fixture.record("SUITE-SARIF", &[]);
    assert_eq!(payload["kind"], "scan");
    assert_eq!(payload["findings"], json!([]));
    let scan_path = Path::new(payload["scan_path"].as_str().unwrap());
    assert!(
        scan_path.starts_with("./spec/evidence/scans/SUITE-SARIF/"),
        "scan path {scan_path:?} is outside the scans family"
    );
    let stored = fixture.read_scan(&payload);
    assert_eq!(stored["findings"], json!([]));
    assert_eq!(stored["rulesEvaluated"], 1);
    assert!(!fixture.repo.path().join("spec/evidence/runs").exists());
}

#[trace("FR-034-AC-10", "FR-034-AC-11")]
#[test]
fn audit_distinguishes_zero_rules_from_unreported_rule_count() {
    let fixture = Fixture::new();
    fixture.set_driver(&json!({"name":"semgrep","rules":[]}));
    let zero = fixture.record("SUITE-VACUOUS", &[]);
    assert_eq!(fixture.read_scan(&zero)["rulesEvaluated"], 0);
    fixture.set_driver(&json!({"name":"semgrep"}));
    let unknown = fixture.record("SUITE-UNKNOWN", &[]);
    assert!(fixture.read_scan(&unknown).get("rulesEvaluated").is_none());

    // Older stores can contain these bindings even though current recording
    // refuses to bind a scan that evaluated zero rules.
    std::fs::write(
        fixture.repo.path().join("spec/evidence/bindings.json"),
        br#"{"schemaVersion":1,"bindings":[
            {"obligation":"FR-001-AC-1","suite":"SUITE-VACUOUS","symbols":[]},
            {"obligation":"FR-001-AC-2","suite":"SUITE-UNKNOWN","symbols":[]}
        ]}"#,
    )
    .unwrap();
    let output = fixture
        .command()
        .args(["evidence", "audit", "--module", ".", "--json"])
        .output()
        .unwrap();
    let audit = payload(&output);
    let vacuous: Vec<_> = audit["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|finding| finding["kind"] == "vacuous-evidence")
        .collect();
    assert_eq!(vacuous.len(), 1, "{audit}");
    assert_eq!(vacuous[0]["obligation"], "FR-001-AC-1");
    assert_eq!(vacuous[0]["severity"], "high");
}

#[trace("FR-034-AC-16", "FR-034-AC-17")]
#[test]
fn only_the_clean_scan_binds_its_stated_discharge() {
    let fixture = Fixture::new();
    fixture.set_driver(&json!({"name":"semgrep","rules":[]}));
    let zero = fixture.record("SUITE-VACUOUS", &["--discharges", "FR-001-AC-1"]);
    assert_eq!(zero["bound"], json!([]));
    assert_eq!(zero["unknown"], json!([]));
    assert_eq!(fixture.read_scan(&zero)["rulesEvaluated"], 0);
    let bindings = fixture.repo.path().join("spec/evidence/bindings.json");
    assert!(!bindings.exists());

    fixture.set_driver(&json!({"name":"semgrep","rules":[{"id":"S001"}]}));
    let clean = fixture.record("SUITE-CLEAN", &["--discharges", "FR-001-AC-1"]);
    assert_eq!(clean["findings"], json!([]));
    assert_eq!(clean["bound"], json!(["FR-001-AC-1"]));
    let graph: Value = serde_json::from_slice(&std::fs::read(bindings).unwrap()).unwrap();
    assert_eq!(
        graph["bindings"],
        json!([{"obligation":"FR-001-AC-1","suite":"SUITE-CLEAN","symbols":[]}])
    );
}

/// A scan binding names no symbol, so an untagged criterion cannot make it stale.
#[trace("FR-034-AC-9", "FR-030-AC-46")]
#[test]
fn audit_keeps_a_clean_scan_discharge_of_an_untagged_criterion() {
    let fixture = Fixture::new();
    let clean = fixture.record("SUITE-CLEAN", &["--discharges", "FR-001-AC-1"]);
    assert_eq!(clean["bound"], json!(["FR-001-AC-1"]));
    let output = fixture
        .command()
        .args(["evidence", "audit", "--module", ".", "--json"])
        .output()
        .unwrap();
    let audit = payload(&output);
    let kinds = |obligation: &str| -> Vec<&str> {
        audit["findings"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|finding| finding["obligation"] == obligation)
            .map(|finding| finding["kind"].as_str().unwrap())
            .collect()
    };
    // `unknown-method` needs no evidence; the fixture declares no method catalog.
    assert_eq!(kinds("FR-001-AC-1"), ["unknown-method"], "{audit}");
    assert_eq!(
        kinds("FR-001-AC-2"),
        ["undischarged", "unknown-method"],
        "{audit}"
    );
}

/// A scan that failed discharges nothing: it is refused in its own words and the
/// store stays as it was.
#[trace("FR-034-AC-28", "FR-034-AC-29")]
#[test]
fn a_report_of_a_failed_run_is_refused_and_binds_nothing() {
    let run = |members: &str| {
        format!(
            r#"{{"version":"2.1.0","runs":[{{"tool":{{"driver":{{"name":"semgrep","rules":[{{"id":"r1"}}]}}}}{members}}}]}}"#
        )
    };
    let mut audit: Value = serde_json::from_str(AUDIT_REAL).unwrap();
    audit["vulnerabilities"] = json!({"found":true,"count":3,"list":[]});
    for (adapter, tool, text, said) in [
        (
            "sarif",
            "semgrep 1.2.3",
            run(
                r#","results":[],"invocations":[{"executionSuccessful":false,"toolExecutionNotifications":[{"level":"error","message":{"text":"out of memory"}}]}]"#,
            ),
            "out of memory",
        ),
        ("sarif", "semgrep 1.2.3", run(""), "`results`"),
        (
            "sarif",
            "semgrep 1.2.3",
            run(r#","results":null"#),
            "`results`",
        ),
        (
            "sarif",
            "semgrep 1.2.3",
            run(
                r#","results":[],"externalPropertyFileReferences":{"results":[{"location":{"uri":"r.json"},"itemCount":7}]}"#,
            ),
            "r.json",
        ),
        ("cargo-audit", "cargo-audit 0.21.0", audit.to_string(), "3"),
    ] {
        let fixture = Fixture::new();
        let output = fixture.attempt(adapter, tool, &text, &["--discharges", "FR-001-AC-1"]);
        assert!(!output.status.success(), "{text}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains(said), "{text}: {stderr}");
        let store = fixture.repo.path().join("spec/evidence");
        assert!(!store.join("scans").exists(), "{text}");
        assert!(!store.join("bindings.json").exists(), "{text}");
    }
}

/// A run that succeeded can still say that it skipped something.
#[trace("FR-034-AC-30", "FR-034-AC-31")]
#[test]
fn what_a_scan_report_says_beside_its_results_is_named_in_the_answer() {
    let sarif = json!({"runs":[{"tool":{"driver":{"name":"semgrep"}},"results":[],"invocations":[{
        "executionSuccessful":true,
        "toolExecutionNotifications":[
            {"level":"warning","message":{"text":"a.c was not parsed"}},
            {"level":"note","message":{"text":"took 3 s"}}],
        "toolConfigurationNotifications":[{"message":{"text":"rule r9 is unknown"}}]
    }]}]})
    .to_string();
    let deny = concat!(
        r#"{"type":"log","fields":{"level":"WARN","message":"db is old"}}"#,
        "\n",
        r#"{"type":"summary","fields":{"bans":{"errors":0,"warnings":0}}}"#
    );
    for (adapter, tool, text, named) in [
        (
            "sarif",
            "semgrep 1.2.3",
            sarif.as_str(),
            ["a.c was not parsed", "rule r9 is unknown"].as_slice(),
        ),
        (
            "cargo-deny",
            "cargo-deny 0.19.8",
            deny,
            ["db is old"].as_slice(),
        ),
    ] {
        let fixture = Fixture::new();
        let answer = payload(&fixture.attempt(adapter, tool, text, &["--json"]));
        assert_eq!(answer["findings"], json!([]), "{text}");
        let reasons: Vec<&str> = answer["unrepresented"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["reason"].as_str().unwrap())
            .collect();
        assert_eq!(reasons, named, "{text}");
        let human = fixture.attempt(adapter, tool, text, &[]);
        let human = String::from_utf8(human.stdout).unwrap();
        for reason in named {
            assert!(human.contains("not transcribed"), "{human}");
            assert!(human.contains(reason), "{human}");
        }
    }
    let quiet = Fixture::new().attempt("sarif", "semgrep 1.2.3", CLEAN_SARIF, &["--json"]);
    assert!(payload(&quiet).get("unrepresented").is_none());
}

/// Many scanners write messages of several lines.
///
/// Provenance: PLAT-2576
#[trace("FR-034-AC-43")]
#[test]
fn a_message_with_line_breaks_is_recorded_on_one_line() {
    let results = json!([
        {"ruleId":"r","message":{"text":"Unsafe call.\n\tUse `run`.\n"}},
        {"ruleId":"r","message":{"text":"\n"}}
    ]);
    let log = json!({"runs":[{"tool":{"driver":{"name":"semgrep"}},"results":results}]});
    let fixture = Fixture::new();
    let answer = payload(&fixture.attempt("sarif", "semgrep 1.2.3", &log.to_string(), &["--json"]));
    let scan = fixture.read_scan(&answer);
    assert_eq!(scan["findings"][0]["message"], "Unsafe call.  Use `run`.");
    assert_eq!(scan["findings"][1].get("message"), None);
}

/// The record of an audit script keeps the lines that are no result.
#[trace("FR-036-AC-12")]
#[test]
fn a_line_of_an_audit_script_that_states_no_result_is_stored_as_a_note() {
    let text = "Boundary checks\n=====\n\nlayering: OK\n2 files skipped\n";
    let named = json!([
        "line 1 states no result: \"Boundary checks\"",
        "line 5 states no result: \"2 files skipped\""
    ]);
    let fixture = Fixture::new();
    let answer = payload(&fixture.attempt("audit-script", "audits 1.0.0", text, &["--json"]));
    assert_eq!(answer["findings"], json!([]));
    assert_eq!(answer["notes"], named);
    assert_eq!(fixture.read_scan(&answer)["notes"], named);
    let human = Fixture::new().attempt("audit-script", "audits 1.0.0", text, &[]);
    let human = String::from_utf8(human.stdout).unwrap();
    assert!(
        human.contains("  note \u{2014} line 5 states no result"),
        "{human}"
    );
}

/// The answer and the stored record say what the scan covered and what the
/// report leaves open.
#[trace("FR-034-AC-35", "FR-034-AC-36", "FR-034-AC-37")]
#[test]
fn a_recorded_scan_says_what_it_covered_and_what_stays_open() {
    let fixture = Fixture::new();
    let bare = r#"{"runs":[{"tool":{"driver":{"name":"semgrep"}},"results":[]}]}"#;
    let answer = payload(&fixture.attempt("sarif", "semgrep 1.2.3", bare, &["--json"]));
    let note = answer["notes"][0].as_str().unwrap();
    assert!(note.contains("does not say what was checked"), "{note}");
    assert_eq!(fixture.read_scan(&answer)["notes"], answer["notes"]);

    let fixture = Fixture::new();
    let shown = fixture.attempt("sarif", "semgrep 1.2.3", bare, &[]);
    let shown = String::from_utf8(shown.stdout).unwrap();
    assert!(shown.contains(&format!("  note — {note}")), "{shown}");

    let fixture = Fixture::new();
    let lockfile = fixture.repo.path().join("Cargo.lock");
    std::fs::write(
        &lockfile,
        "version = 4\n\n[[package]]\nname = \"itoa\"\nversion = \"1.0.19\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\n",
    )
    .unwrap();
    let mut audit: Value = serde_json::from_str(AUDIT_REAL).unwrap();
    audit["lockfile"]["dependency-count"] = json!(1);
    let extra = ["--lockfile", lockfile.to_str().unwrap(), "--json"];
    let tool = "cargo-audit 0.21.0";
    let answer = payload(&fixture.attempt("cargo-audit", tool, &audit.to_string(), &extra));
    let stored = fixture.read_scan(&answer);
    assert_eq!(stored["evaluated"], json!(["itoa@1.0.19"]));
    assert_eq!(stored.get("notes"), None);

    let fixture = Fixture::new();
    let output = fixture.attempt("sarif", "semgrep 1.2.3", bare, &extra);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("--lockfile applies only"), "{stderr}");
}
