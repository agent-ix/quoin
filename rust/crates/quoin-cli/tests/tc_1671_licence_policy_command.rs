// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `quoin evidence record --adapter licence-policy --policy` through the real
//! binary and a real store (FR-150).
//!
//! The SBOM is the Syft 1.57.1 capture quoin keeps with the evidence adapter
//! tests; the policy is a person-authored file written here.

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

mod installed_binary;
#[cfg(unix)]
mod seeded_fault;
#[path = "suite_registry/mod.rs"]
mod suite_registry;

use ix_trace_rs::trace;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

const MODULE: &str = r##"name: quoin-cli-matrix-fixture
version: 0.1.0
description: Fixture module for the quoin matrix command tests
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
const POLICY: &str = "format: licence-policy-v1\nallow: [MIT]\ndeny: [GPL-3.0-only]\nban:\n  - purl: pkg:npm/fx-vale\n";

struct Fixture {
    dir: tempfile::TempDir,
    home: tempfile::TempDir,
}

impl Fixture {
    fn new() -> Self {
        let fixture = Self {
            dir: tempfile::tempdir().unwrap(),
            home: tempfile::tempdir().unwrap(),
        };
        std::fs::write(fixture.dir.path().join("manifest.yaml"), MODULE).unwrap();
        std::fs::create_dir_all(fixture.dir.path().join("spec")).unwrap();
        std::fs::write(fixture.dir.path().join("spec/FR-001-example.md"), SPEC).unwrap();
        suite_registry::declare_suites(fixture.dir.path(), &["SUITE-LIC", "SUITE-X"]);
        fixture
    }

    /// The Syft capture, compiled in because the self-test runner has no
    /// source tree (FR-235), written beside the policy.
    fn sbom(&self) -> PathBuf {
        let path = self.home.path().join("licence-npm.syft.cdx.json");
        std::fs::write(
            &path,
            include_str!("../../quoin-evidence/tests/fixtures/licence-npm.syft.cdx.json"),
        )
        .unwrap();
        path
    }

    fn policy(&self) -> PathBuf {
        let path = self.home.path().join("policy.yaml");
        std::fs::write(&path, POLICY).unwrap();
        path
    }

    fn record(&self, extra: &[&str]) -> Output {
        self.record_results(&self.sbom(), extra)
    }

    fn record_results(&self, sbom: &Path, extra: &[&str]) -> Output {
        let mut arguments = vec![
            "evidence",
            "record",
            "--repo",
            ".",
            "--module",
            ".",
            "--suite",
            "SUITE-LIC",
            "--tool",
            "licence-policy 1.0.0",
            "--results",
            sbom.to_str().unwrap(),
            "--timestamp",
            "2026-01-01T00:00:00Z",
            "--json",
        ];
        arguments.extend_from_slice(extra);
        Command::new(installed_binary::quoin_binary())
            .args(&arguments)
            .current_dir(self.dir.path())
            .env("IX_HOME", self.home.path())
            .env("GIT_CEILING_DIRECTORIES", self.dir.path().parent().unwrap())
            .output()
            .unwrap()
    }

    fn files(&self, family: &str) -> bool {
        self.dir.path().join("spec/evidence").join(family).exists()
    }
}

/// The recorded scan holds the four licence and ban finding kinds and nothing
/// lands under `runs/`.
#[trace("FR-150-AC-1", "FR-150-AC-12")]
#[test]
fn tc_1671_040_the_command_records_a_scan_from_the_syft_capture() {
    let fixture = Fixture::new();
    let policy = fixture.policy();
    let output = fixture.record(&["--policy", policy.to_str().unwrap()]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let payload: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(payload["kind"], "scan");
    let mut rules: Vec<&str> = payload["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["ruleId"].as_str().unwrap())
        .collect();
    rules.sort_unstable();
    rules.dedup();
    assert_eq!(
        rules,
        [
            "licence-denied",
            "licence-not-allowed",
            "licence-unknown",
            "package-banned"
        ],
        "the recorded finding kinds"
    );
    assert!(fixture.files("scans"));
    assert!(!fixture.files("runs"));
}

/// Omitting `--policy` exits non-zero with a usage message and records
/// nothing; `--policy` on another adapter names that adapter and records
/// nothing.
#[trace("FR-150-AC-6", "FR-150-AC-13")]
#[test]
fn tc_1671_041_a_missing_or_misplaced_policy_exits_non_zero_and_writes_nothing() {
    let fixture = Fixture::new();
    let missing = fixture.record(&[]);
    assert!(!missing.status.success());
    let stderr = String::from_utf8_lossy(&missing.stderr);
    assert!(stderr.contains("--policy <file> is required"), "{stderr}");

    let policy = fixture.policy();
    let misplaced = Command::new(installed_binary::quoin_binary())
        .args([
            "evidence",
            "record",
            "--repo",
            ".",
            "--module",
            ".",
            "--suite",
            "SUITE-X",
            "--tool",
            "syft 1.57.1",
            "--adapter",
            "sbom",
            "--results",
            fixture.sbom().to_str().unwrap(),
            "--policy",
            policy.to_str().unwrap(),
        ])
        .current_dir(fixture.dir.path())
        .env("IX_HOME", fixture.home.path())
        .env(
            "GIT_CEILING_DIRECTORIES",
            fixture.dir.path().parent().unwrap(),
        )
        .output()
        .unwrap();
    assert!(!misplaced.status.success());
    let stderr = String::from_utf8_lossy(&misplaced.stderr);
    assert!(stderr.contains("sbom: --policy applies only"), "{stderr}");
    assert!(!fixture.files("scans") && !fixture.files("runs"));
}

#[trace("FR-041-AC-2", "FR-041-AC-6")]
#[test]
fn evidence_records_the_package_url_from_both_spdx_formats() {
    for document in [
        r#"{"spdxVersion":"SPDX-2.3","packages":[{
            "name":"widget","externalRefs":[{
                "referenceCategory":"PACKAGE-MANAGER","referenceType":"purl",
                "referenceLocator":"pkg:cargo/widget@1.0.0"}]}]}"#,
        r#"{"@context":"https://spdx.org/rdf/3.0.1/spdx-context.jsonld",
            "@graph":[{"spdxId":"urn:widget","type":"software_Package",
                "name":"widget","software_packageUrl":"pkg:cargo/widget@1.0.0"}]}"#,
    ] {
        let fixture = Fixture::new();
        let input = fixture.home.path().join("spdx.json");
        std::fs::write(&input, document).unwrap();
        let output = fixture.record_results(&input, &["--adapter", "sbom"]);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(report["kind"], "run");
        let recorded = fixture
            .dir
            .path()
            .join(report["run_path"].as_str().unwrap());
        let run: Value = serde_json::from_slice(&std::fs::read(recorded).unwrap()).unwrap();
        let entries = run["entries"].as_array().unwrap();
        assert_eq!(entries.len(), 1, "{run}");
        assert_eq!(entries[0]["symbol"], "pkg:cargo/widget@1.0.0");
        assert_eq!(entries[0]["outcome"], "pass");
    }
}

#[trace("FR-041-AC-13")]
#[test]
fn evidence_refuses_an_invalid_spdx3_graph_without_recording_a_run() {
    for graph in [
        r#"[{"spdxId":"urn:same","type":"software_Package","name":"one"},
            {"spdxId":"urn:same","type":"Organization","name":"two"}]"#,
        r#"[{"type":"software_Package","name":"missing identifier"}]"#,
    ] {
        let fixture = Fixture::new();
        let input = fixture.home.path().join("invalid-spdx.json");
        let document = format!(
            r#"{{"@context":"https://spdx.org/rdf/3.0.1/spdx-context.jsonld",
                "@graph":{graph},"spdxVersion":"SPDX-2.3",
                "packages":[{{"name":"legacy fallback"}}]}}"#
        );
        std::fs::write(&input, document).unwrap();
        let output = fixture.record_results(&input, &["--adapter", "sbom"]);
        assert!(!output.status.success());
        assert_eq!(output.stdout, b"");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("invalid SPDX 3 JSON-LD document"),
            "{stderr}"
        );
        assert!(!fixture.files("runs"));
    }
}

/// Provenance: PLAT-2808
#[trace("FR-291-AC-9")]
#[test]
fn tc_2808_009_a_policy_with_a_repeated_key_is_named_in_the_refusal() {
    let fixture = Fixture::new();
    let policy = fixture.policy();
    std::fs::write(&policy, format!("{POLICY}allow: [GPL-3.0-only]\n")).unwrap();
    let path = policy.to_str().unwrap();
    let output = fixture.record(&["--adapter", "licence-policy", "--policy", path]);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains(path), "{stderr}");
    assert!(
        stderr.contains(
            "the key \"allow\" is given twice in one mapping, on line 2 and again on line 6"
        ),
        "{stderr}"
    );
    assert!(!fixture.files("scans") && !fixture.files("runs"));
}

/// Dependency evidence: a tool that records no finding for a refused license.
#[cfg(unix)]
#[trace("FR-297-AC-5")]
#[test]
fn a_tool_that_ignores_refused_licenses_fails_the_license_check() {
    seeded_fault::require_failure(
        "tc_1671_040_the_command_records_a_scan_from_the_syft_capture",
        "the recorded finding kinds",
        r#"previous=
for argument in "$@"; do
  if [ "$previous" = --policy ]; then
    sed 's/^deny:.*/deny: []/' "$argument" > "$argument.kept" && mv "$argument.kept" "$argument"
  fi
  previous=$argument
done
exec "$REAL" "$@""#,
    );
}
