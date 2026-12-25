// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Stored pen-test and fuzz evidence reaches the evidence-audit renderers (FR-278).

#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "test fixtures deliberately panic to report a failed command contract"
)]

use ix_trace_rs::trace;
use serde_json::{Value, json};
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

const MODULE: &str = r##"name: quoin-cli-fr278-security-testing
version: 0.1.0
description: Minimal module for security evidence report tests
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

const SPEC: &str = "---\nid: FR-001\ntype: FR\ntitle: Security evidence fixture\n---\n\n## Acceptance Criteria\n\n| ID | Criteria | Verification |\n|----|----------|--------------|\n| FR-001-AC-1 | Evidence appears in reports. | Test |\n";

struct Fixture {
    repo: tempfile::TempDir,
    home: tempfile::TempDir,
    input: PathBuf,
}

#[trace("FR-278-AC-7")]
#[test]
fn tc_fr278_record_help_names_security_envelope_versions_and_required_fields() {
    let output = Command::new(env!("CARGO_BIN_EXE_quoin"))
        .args(["evidence", "record", "--help"])
        .output()
        .expect("quoin evidence record help runs");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let help = String::from_utf8(output.stdout).expect("help is UTF-8");
    for term in [
        "pen-test-evidence-v1",
        "fuzzing-evidence-v1",
        "schemaVersion",
        "vulnerabilityRef",
        "anomalyRefs",
        "durationSeconds",
    ] {
        assert!(help.contains(term), "missing {term:?}: {help}");
    }
}

impl Fixture {
    fn new() -> Self {
        let repo = tempfile::tempdir().expect("repository fixture");
        let home = tempfile::tempdir().expect("isolated config root");
        fs::write(repo.path().join("manifest.yaml"), MODULE).expect("module manifest");
        fs::create_dir_all(repo.path().join("spec")).expect("spec directory");
        fs::write(repo.path().join("spec/FR-001.md"), SPEC).expect("spec document");
        crate::suite_registry::declare_suites(
            repo.path(),
            &["SUITE-AFL-VERSION", "SUITE-FUZZ", "SUITE-PEN"],
        );
        let input = home.path().join("results.json");
        let init = Command::new("git")
            .args(["init", "--quiet"])
            .current_dir(repo.path())
            .output()
            .expect("git init");
        assert!(
            init.status.success(),
            "{}",
            String::from_utf8_lossy(&init.stderr)
        );
        let add = Command::new("git")
            .args(["add", "."])
            .current_dir(repo.path())
            .output()
            .expect("git add");
        assert!(
            add.status.success(),
            "{}",
            String::from_utf8_lossy(&add.stderr)
        );
        let commit = Command::new("git")
            .args(["commit", "--quiet", "-m", "fixture baseline"])
            .current_dir(repo.path())
            .output()
            .expect("git commit");
        assert!(
            commit.status.success(),
            "{}",
            String::from_utf8_lossy(&commit.stderr)
        );
        Self { repo, home, input }
    }

    fn record(&self, suite: &str, tool: &str, adapter: &str, envelope: &Value) -> Output {
        fs::write(&self.input, envelope.to_string()).expect("security evidence envelope");
        Command::new(env!("CARGO_BIN_EXE_quoin"))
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
                tool,
                "--adapter",
                adapter,
                "--results",
            ])
            .arg(&self.input)
            .args(["--timestamp", "2026-12-21T00:00:00Z", "--json"])
            .current_dir(self.repo.path())
            .env("IX_HOME", self.home.path())
            .env(
                "GIT_CEILING_DIRECTORIES",
                self.repo.path().parent().expect("fixture parent"),
            )
            .output()
            .expect("quoin evidence record runs")
    }

    fn audit(&self, json: bool) -> Output {
        let mut command = Command::new(env!("CARGO_BIN_EXE_quoin"));
        command.args(["evidence", "audit", "--repo", ".", "--module", "."]);
        if json {
            command.arg("--json");
        }
        command
            .current_dir(self.repo.path())
            .env("IX_HOME", self.home.path())
            .env(
                "GIT_CEILING_DIRECTORIES",
                self.repo.path().parent().expect("fixture parent"),
            )
            .output()
            .expect("quoin evidence audit runs")
    }
}

#[trace("FR-278-AC-4")]
#[test]
fn tc_fr278_stored_pen_test_and_fuzz_links_reach_json_and_human_audit_reports() {
    let fixture = Fixture::new();
    let pen_test = json!({
        "schemaVersion": "pen-test-evidence-v1",
        "scope": ["api://payments"],
        "tester": "independent-assessor",
        "independent": true,
        "startedAt": "2026-12-20T10:00:00Z",
        "endedAt": "2026-12-20T11:00:00Z",
        "findings": [{
            "findingId": "PT-001",
            "vulnerabilityRef": "ix://example-org/payments/spec/security/VULN-001",
            "retest": "open"
        }]
    });
    for (suite, tool, adapter, envelope) in [
        ("SUITE-PEN", "pen-test 1.0.0", "pen-test", pen_test),
        (
            "SUITE-FUZZ",
            "cargo fuzz 0.12.0",
            "cargo-fuzz",
            json!({
                "schemaVersion": "fuzzing-evidence-v1",
                "target": "parser::fuzz_target",
                "harness": "libfuzzer",
                "durationSeconds": 60,
                "corpus": "sha256:corpus-a",
                "anomalyRefs": [{
                    "artifact": "artifacts/crash-1",
                    "anomalyRef": "ix://example-org/payments/spec/anomalies/ANOM-001"
                }],
                "output": "#144 NEW cov: 3 ft: 7 corp: 2/9B exec/s: 10 rss: 31MB\nartifact_prefix='/tmp/corpus/'; Test unit written to artifacts/crash-1"
            }),
        ),
        (
            "SUITE-AFL-VERSION",
            "afl-fuzz 4.31c",
            "afl++",
            json!({
                "schemaVersion": "fuzzing-evidence-v1",
                "target": "parser::afl_target",
                "harness": "afl++",
                "durationSeconds": 60,
                "corpus": "sha256:corpus-afl",
                "anomalyRefs": [],
                "output": "saved_crashes : 0\ncorpus_count : 22\nexecs_done : 900\nedges_found : 90"
            }),
        ),
    ] {
        let output = fixture.record(suite, tool, adapter, &envelope);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    let json_output = fixture.audit(true);
    assert!(
        json_output.status.success(),
        "{}",
        String::from_utf8_lossy(&json_output.stderr)
    );
    let report: Value = serde_json::from_slice(&json_output.stdout).expect("audit JSON");
    let records = report["securityTests"].as_array().expect("security tests");
    assert_eq!(records.len(), 3, "{report}");
    assert!(records.iter().any(|record| {
        record["securityTest"]["testType"] == "pen-test"
            && record["securityTest"]["findings"][0]["vulnerabilityRef"]
                == "ix://example-org/payments/spec/security/VULN-001"
    }));
    assert!(records.iter().any(|record| {
        record["securityTest"]["testType"] == "fuzzing"
            && record["securityTest"]["crashes"][0]["anomalyRef"]
                == "ix://example-org/payments/spec/anomalies/ANOM-001"
            && record["securityTest"]["corpus_count"] == 2
            && record["securityTest"]["corpus_size"] == "9B"
    }));

    let human_output = fixture.audit(false);
    assert!(
        human_output.status.success(),
        "{}",
        String::from_utf8_lossy(&human_output.stderr)
    );
    let human = String::from_utf8(human_output.stdout).expect("human audit is UTF-8");
    assert!(human.contains("pen-test"), "{human}");
    assert!(human.contains("fuzzing"), "{human}");
    assert!(human.contains("VULN-001"), "{human}");
    assert!(human.contains("ANOM-001"), "{human}");
}
