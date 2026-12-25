// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! OSV-Scanner evidence recording goes through the finding-shaped scan store.

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "integration-test assertions use panics as the failure report"
)]

mod installed_binary;
#[path = "suite_registry/mod.rs"]
mod suite_registry;

use ix_trace_rs::trace;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const MODULE: &str = r##"name: quoin-cli-osv-record-fixture
version: 0.1.0
description: Fictional module for OSV recording contract tests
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
const SPEC: &str = "---\nid: FR-001\ntype: FR\ntitle: One\n---\n\n## Acceptance Criteria\n\n| ID | Criteria | Verification |\n|----|----------|--------------|\n| FR-001-AC-1 | It works. |  |\n";
// Synthetic input: this test checks Quoin's storage family, not scanner output.
const RESULTS: &str = r#"{"results":[{"source":{"path":"synthetic.cdx.json"},"packages":[{"package":{"name":"left-pad","version":"1.3.0","purl":"pkg:npm/left-pad@1.3.0"},"vulnerabilities":[{"id":"GHSA-synthetic"}],"groups":[]}]}]}"#;

const EXIT_0: &str = r#"{"kind":"completed","observation":{"exitCode":0}}"#;
const CLEAN: &str = r#"{"results":[{"source":{"path":"synthetic.cdx.json","type":"sbom"},"packages":[{"package":{"name":"left-pad","version":"1.3.0","ecosystem":"npm","purl":"pkg:npm/left-pad@1.3.0"}}]}]}"#;

struct Fixture {
    repo: tempfile::TempDir,
    home: tempfile::TempDir,
}

impl Fixture {
    fn new() -> Self {
        let repo = tempfile::tempdir().unwrap();
        let home = tempfile::tempdir().unwrap();
        std::fs::write(repo.path().join("manifest.yaml"), MODULE).unwrap();
        std::fs::create_dir_all(repo.path().join("spec")).unwrap();
        std::fs::write(repo.path().join("spec/FR-001-example.md"), SPEC).unwrap();
        suite_registry::declare_suites(repo.path(), &["SUITE-OSV"]);
        std::fs::create_dir_all(home.path().join("capability/out")).unwrap();
        Self { repo, home }
    }

    /// Leave what a `producer-execute` run in `state` leaves: the report beneath
    /// the capability root and the result line, which is returned.
    fn producer_run(&self, state: &str, report: &str) -> PathBuf {
        std::fs::write(
            self.home.path().join("capability/out/osv-scanner.json"),
            report,
        )
        .unwrap();
        let result = self.home.path().join("producer-result.json");
        std::fs::write(
            &result,
            format!(
                r#"{{"protocol":"engineering-assurance.producer-execution-result/v1","producer":{{"name":"osv-scanner","version":"2.7.1"}},"state":{state},"artifacts":[{{"role":"advisory-report","path":"out/osv-scanner.json","byteLength":{}}}]}}"#,
                report.len()
            ),
        )
        .unwrap();
        result
    }

    fn record(&self, results: &Path) -> Output {
        let capability = self.home.path().join("capability");
        self.record_as(
            "osv-scanner 2.7.1",
            results,
            &["--capability-root", capability.to_str().unwrap()],
        )
    }

    fn record_as(&self, tool: &str, results: &Path, extra: &[&str]) -> Output {
        Command::new(installed_binary::quoin_binary())
            .args([
                "evidence",
                "record",
                "--repo",
                ".",
                "--module",
                ".",
                "--suite",
                "SUITE-OSV",
                "--tool",
                tool,
                "--results",
                results.to_str().unwrap(),
                "--timestamp",
                "2026-11-13T00:00:00Z",
                "--json",
            ])
            .args(extra)
            .current_dir(self.repo.path())
            .env("IX_HOME", self.home.path())
            .env(
                "GIT_CEILING_DIRECTORIES",
                self.repo.path().parent().unwrap(),
            )
            .output()
            .unwrap()
    }

    fn refused(&self, output: &Output, naming: &str) {
        assert!(!output.status.success());
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains(naming), "{stderr}");
        assert!(!self.repo.path().join("spec/evidence/scans").exists());
    }
}

/// The command persists an OSV finding-shaped record under `scans/`, never `runs/`.
#[trace("FR-149-AC-1")]
#[test]
fn tc_1692_001_osv_scanner_record_persists_only_a_scan_record() {
    let fixture = Fixture::new();
    let output = fixture.record(&fixture.producer_run(
        r#"{"kind":"completed","observation":{"exitCode":1}}"#,
        RESULTS,
    ));
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let payload: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(payload["kind"], "scan");
    let scan_path = Path::new(payload["scan_path"].as_str().unwrap());
    let evidence = fixture.repo.path().join("spec/evidence");
    assert!(
        scan_path.starts_with("./spec/evidence/scans/SUITE-OSV/"),
        "scan path {scan_path:?} is outside the scan family"
    );
    let persisted = fixture.repo.path().join(scan_path);
    assert!(persisted.is_file());
    let stored: Value = serde_json::from_slice(&std::fs::read(&persisted).unwrap()).unwrap();
    assert_eq!(stored["tool"], "osv-scanner 2.7.1");
    assert_eq!(stored["findings"][0]["ruleId"], "GHSA-synthetic");
    assert_eq!(stored["findings"][0]["path"], "pkg:npm/left-pad@1.3.0");
    assert!(!evidence.join("runs").exists());
    assert!(!evidence.join("runs/SUITE-OSV").exists());
}

/// A clean `--all-packages` report is recorded as a scan with no findings.
#[trace("FR-149-AC-2")]
#[test]
fn tc_1692_002_a_clean_all_packages_report_is_recorded() {
    let fixture = Fixture::new();
    let output = fixture.record(&fixture.producer_run(EXIT_0, CLEAN));
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let payload: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(payload["kind"], "scan");
    let scan_path = Path::new(payload["scan_path"].as_str().unwrap());
    let stored: Value =
        serde_json::from_slice(&std::fs::read(fixture.repo.path().join(scan_path)).unwrap())
            .unwrap();
    assert_eq!(stored["findings"], serde_json::json!([]));
}

/// A report with the content of a clean one is not recorded unless a completed
/// producer result names it.
#[trace("FR-149-AC-15")]
#[test]
fn tc_1692_003_a_bare_or_failed_run_is_never_recorded() {
    let fixture = Fixture::new();

    let bare = fixture.home.path().join("capability/out/osv-scanner.json");
    std::fs::write(&bare, CLEAN).unwrap();
    fixture.refused(
        &fixture.record_as("osv-scanner 2.7.1", &bare, &[]),
        "producer-execute",
    );
    fixture.refused(&fixture.record(&bare), "producer-execute");

    let failed = fixture.producer_run(
        r#"{"kind":"failed","reason":{"kind":"exit_code","value":127}}"#,
        CLEAN,
    );
    fixture.refused(&fixture.record(&failed), "completed");

    let completed = fixture.producer_run(EXIT_0, CLEAN);
    fixture.refused(
        &fixture.record_as("osv-scanner 2.7.1", &completed, &[]),
        "--capability-root",
    );
    fixture.refused(
        &fixture.record_as(
            "cargo-audit 0.23.0",
            &completed,
            &["--capability-root", "."],
        ),
        "--capability-root applies only",
    );
}
