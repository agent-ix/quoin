// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

//! A scope whose module lost a traceability declaration is refused, never
//! computed over by `formal-rules coverage|status` (FR-029-AC-21, FR-029-AC-23).
//!
//! The module is the scope's own `manifest.yaml`. Appending a flow rule that
//! names an archetype nothing declares makes the engine drop that one
//! declaration; the same scope without it computes normally.
//!
//! Provenance: PLAT-1854.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use ix_trace_rs::trace;
use serde_json::Value;

/// The line the refusal names for the dropped flow rule.
const DROP_LINE: &str = "module=quoin-cli-dropped-fixture kind=flow_rule item=bad";

const MANIFEST: &str = r##"name: quoin-cli-dropped-fixture
version: 0.1.0
description: Fixture module for the dropped-declaration refusals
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

/// A flow rule the engine cannot load: it names an archetype nothing declares.
const BAD_FLOW_RULE: &str = "  flow_rules:
    - name: bad
      subject: [nowhere]
      match: [{path: [], field: id, present: true}]
      check: bad-check
      rationale: Names an archetype nothing declares.
";

const SPEC: &str = "---
id: FR-001
type: FR
title: Three criteria
---

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-001-AC-1 | Every stored payload shall round-trip through the reader unchanged. |  |
| FR-001-AC-2 | The reader shall refuse a payload over its ceiling. |  |
";

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// One scope: a repository root holding the fixture module and one document.
struct Scope {
    dir: tempfile::TempDir,
}

impl Scope {
    fn new() -> Self {
        let scope = Self {
            dir: tempfile::tempdir().unwrap(),
        };
        scope.write("manifest.yaml", MANIFEST);
        scope.write("spec/FR-001-example.md", SPEC);
        scope
    }

    fn path(&self) -> &Path {
        self.dir.path()
    }

    fn write(&self, relative: &str, contents: &str) -> PathBuf {
        let path = self.path().join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, contents).unwrap();
        path
    }

    /// The same scope with its whole `traceability:` section unreadable, so
    /// every declaration is dropped and the merged model is empty.
    fn drop_every_declaration(&self) {
        let head = MANIFEST.split("traceability:").next().unwrap();
        self.write(
            "manifest.yaml",
            &format!("{head}traceability:\n  required_relations: 5\n"),
        );
    }

    /// The same scope, now declaring a flow rule that cannot load.
    fn drop_a_declaration(&self) {
        self.write("manifest.yaml", &format!("{MANIFEST}{BAD_FLOW_RULE}"));
    }
}

/// A refusal: exit 2, `QQ-1022` and the dropped declaration on stderr, nothing
/// on stdout.
fn assert_refused(output: &Output) {
    let stderr = text(&output.stderr);
    assert_eq!(output.status.code(), Some(2), "stderr {stderr}");
    assert!(stderr.contains("QQ-1022"), "{stderr}");
    assert!(stderr.contains(DROP_LINE), "{stderr}");
    assert!(output.stdout.is_empty(), "stdout {}", text(&output.stdout));
}

fn run_git(dir: &Path, args: &[&str]) {
    let result = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "git {args:?}: {}",
        text(&result.stderr)
    );
}

fn git_commit_all(dir: &Path) {
    run_git(dir, &["init", "-q"]);
    run_git(dir, &["config", "user.name", "Dropped test"]);
    run_git(dir, &["config", "user.email", "dropped@example.invalid"]);
    run_git(dir, &["add", "."]);
    run_git(dir, &["commit", "-qm", "scope"]);
}

fn executable(dir: &Path, name: &str, body: &str) -> PathBuf {
    let path = dir.join(name);
    quoin_test_support::write_script(&path, body.as_bytes()).unwrap();
    path
}

/// A scope under git with the trust inputs `formal-rules` reads: a fake
/// engineering-assurance that identifies itself, and an allowed-signers file.
struct Formal {
    scope: Scope,
    tools: tempfile::TempDir,
}

impl Formal {
    fn new() -> Self {
        let formal = Self {
            scope: Scope::new(),
            tools: tempfile::tempdir().unwrap(),
        };
        executable(
            formal.tools.path(),
            "engineering-assurance",
            "#!/bin/sh\necho 'engineering-assurance 0.0.0'\n",
        );
        fs::write(formal.tools.path().join("allowed-signers"), "").unwrap();
        git_commit_all(formal.scope.path());
        formal
    }

    fn run(&self, subcommand: &str) -> Output {
        Command::new(env!("CARGO_BIN_EXE_quoin"))
            .args(["formal-rules", subcommand, "--json", "--repo"])
            .arg(self.scope.path())
            .arg("--engineering-assurance")
            .arg(self.tools.path().join("engineering-assurance"))
            .arg("--allowed-signers")
            .arg(self.tools.path().join("allowed-signers"))
            .output()
            .unwrap()
    }
}

#[trace("FR-029-AC-21")]
#[test]
fn formal_rules_status_over_a_dropped_declaration_is_refused() {
    let formal = Formal::new();
    formal.scope.drop_a_declaration();
    assert_refused(&formal.run("status"));
}

#[trace("FR-029-AC-21")]
#[test]
fn formal_rules_coverage_over_a_dropped_declaration_is_refused() {
    let formal = Formal::new();
    formal.scope.drop_a_declaration();
    assert_refused(&formal.run("coverage"));
}

#[trace("FR-029-AC-23")]
#[test]
fn formal_rules_status_without_a_dropped_declaration_reports() {
    let formal = Formal::new();
    let status = formal.run("status");
    assert_eq!(status.status.code(), Some(0), "{}", text(&status.stderr));
    let report: Value = serde_json::from_slice(&status.stdout).unwrap();
    assert_eq!(report["protocol"], "quoin.formal-rule-status/v1");
}

#[trace("FR-276-AC-24")]
#[test]
fn formal_rules_coverage_names_a_damaged_policy_analysis() {
    let formal = Formal::new();
    formal.scope.write(
        "spec/evidence/runs/SUITE-AUTHZ/2026-12-22T00~3A00~3A00Z.json",
        r#"{"schemaVersion":1,"suite":"SUITE-AUTHZ","tool":"cedar 4.14.1","timestamp":"2026-12-22T00:00:00Z","entries":[]}"#,
    );
    let coverage = formal.run("coverage");
    let stderr = text(&coverage.stderr);
    assert_eq!(coverage.status.code(), Some(0), "{stderr}");
    assert!(stderr.contains("damaged-policy-analysis"), "{stderr}");
    assert!(
        stderr.contains("SUITE-AUTHZ at 2026-12-22T00:00:00Z: "),
        "{stderr}"
    );
}

/// With every declaration dropped the model is empty and reads as absent; the
/// command still names the drop, not the absent-model code QQ-1020.
#[trace("FR-029-AC-20")]
#[test]
fn formal_rules_status_over_an_all_dropped_model_is_qq_1022_not_qq_1020() {
    let formal = Formal::new();
    formal.scope.drop_every_declaration();
    let output = formal.run("status");
    let stderr = text(&output.stderr);
    assert_eq!(output.status.code(), Some(2), "{stderr}");
    assert!(output.stdout.is_empty(), "{}", text(&output.stdout));
    assert!(stderr.contains("QQ-1022"), "{stderr}");
    assert!(!stderr.contains("QQ-1020"), "{stderr}");
    assert!(
        stderr.contains(
            "module=quoin-cli-dropped-fixture kind=traceability_section item=traceability"
        ),
        "{stderr}"
    );
}

#[trace("FR-029-AC-23")]
#[test]
fn formal_rules_coverage_without_a_dropped_declaration_reports() {
    let formal = Formal::new();
    let coverage = formal.run("coverage");
    assert_eq!(
        coverage.status.code(),
        Some(0),
        "{}",
        text(&coverage.stderr)
    );
    assert_ne!(coverage.stdout, [] as [u8; 0]);
    let report: Value = serde_json::from_slice(&coverage.stdout).unwrap();
    assert!(report.is_object(), "{report}");
}
