// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `quoin evidence record` exits 1 with a `warning:` stderr line, after
//! publishing, and `--json` stdout still lists the unmatched ids.

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "integration-test assertions use panics as the failure report"
)]

use ix_trace_rs::trace;
use serde_json::Value;
use std::process::Command;

const MODULE: &str = r##"name: quoin-cli-record-exit-fixture
version: 0.1.0
description: Fictional module for record exit status tests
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
const RESULTS: &str =
    r#"{"entries":[{"symbol":"a","outcome":"pass","traceIds":["FR-001-AC-1","ZZ-1"]}]}"#;

/// The unmatched id is reported on stderr, stdout stays the JSON payload, and
/// the run record and the matched binding are on disk when the status is 1.
#[trace("FR-030-AC-32")]
#[test]
fn tc_1806_cli_unmatched_id_exits_1_with_a_warning_line() {
    let repo = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    std::fs::write(repo.path().join("manifest.yaml"), MODULE).unwrap();
    std::fs::create_dir_all(repo.path().join("spec")).unwrap();
    std::fs::write(repo.path().join("spec/FR-001-example.md"), SPEC).unwrap();
    crate::suite_registry::declare_suites(repo.path(), &["SUITE-1"]);
    let results = home.path().join("results.json");
    std::fs::write(&results, RESULTS).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_quoin"))
        .args([
            "evidence",
            "record",
            "--repo",
            ".",
            "--module",
            ".",
            "--suite",
            "SUITE-1",
            "--tool",
            "custom 1.0.0",
            "--results",
            results.to_str().unwrap(),
            "--timestamp",
            "2026-11-13T00:00:00Z",
            "--json",
        ])
        .current_dir(repo.path())
        .env("IX_HOME", home.path())
        .env("GIT_CEILING_DIRECTORIES", repo.path().parent().unwrap())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "warning: unmatched trace ids: ZZ-1\n"
    );
    let payload: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(payload["unmatched"], serde_json::json!(["ZZ-1"]));
    assert!(repo.path().join("spec/evidence/bindings.json").is_file());
    assert!(repo.path().join("spec/evidence/runs/SUITE-1").is_dir());
}

/// A module that mints criteria, test case rows, validation criteria and, for
/// reference only, the test case documents.
const DECLARING_MODULE: &str = r##"name: quoin-cli-declared-ids-fixture
version: 0.1.0
description: Fictional module for declared id tests
artifact_types:
  - name: FR
    grammar_ref: iso-spec-core
    defaults:
      id_pattern: FR-{next:03d}
  - name: StR
    grammar_ref: iso-spec-core
    defaults:
      id_pattern: StR-{next:03d}
  - name: TestMatrix
    grammar_ref: iso-spec-core
    defaults:
      id_pattern: TM-{next:03d}
  - name: TC
    grammar_ref: iso-spec-core
    defaults:
      id_pattern: TC-{next:03d}
traceability:
  trace_targets:
    - name: acceptance-criterion
      archetype: FR
      section: Acceptance Criteria
      id_column: ID
    - name: test-case
      archetype: TestMatrix
      section: Test Case Summary
      id_column: Test ID
    - name: stakeholder-validation-criterion
      archetype: StR
      section: Validation Criteria
      id_column: ID
    - name: typed-test-case
      archetype: TC
      from: frontmatter_id
      evidence: reference-only
  document_references:
    - name: verification
      archetype: FR
      section: Acceptance Criteria
      column: Verification
      row_id_column: ID
      pattern: '(TC-[0-9]+)'
      targets: [test-case, typed-test-case]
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

/// Record one passing `JUnit` case whose `trace` property is `ids`, in a repository that
/// declares `FR-001-AC-1`, `FR-001-AC-2` (verified by `TC-003`), `TC-003`, `TC-041`,
/// `StR-001-VC-1` and the document `TC-050`.
fn record_junit(ids: &str, options: &[&str]) -> std::process::Output {
    let repo = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let files = [
        ("manifest.yaml", DECLARING_MODULE),
        (
            "spec/FR-001-example.md",
            "---\nid: FR-001\ntype: FR\ntitle: One\n---\n\n## Acceptance Criteria\n\n| ID | Criteria | Verification |\n|----|----------|--------------|\n| FR-001-AC-1 | It works. | Test |\n| FR-001-AC-2 | It stops. | Test (TC-003) |\n",
        ),
        (
            "spec/StR-001-example.md",
            "---\nid: StR-001\ntype: StR\ntitle: Need\n---\n\n## Validation Criteria\n\n| ID | Criteria |\n|----|----------|\n| StR-001-VC-1 | It helps. |\n",
        ),
        (
            "spec/tests.md",
            "---\nid: TM-001\ntype: TestMatrix\ntitle: Tests\n---\n\n## Test Case Summary\n\n| Test ID | Title |\n|---------|-------|\n| TC-003 | Stops |\n| TC-041 | Works |\n",
        ),
        (
            "spec/TC-050-example.md",
            "---\nid: TC-050\ntype: TC\ntitle: Typed\n---\n\nA test case.\n",
        ),
    ];
    std::fs::create_dir_all(repo.path().join("spec")).unwrap();
    for (path, text) in files {
        std::fs::write(repo.path().join(path), text).unwrap();
    }
    crate::suite_registry::declare_suites(repo.path(), &["SUITE-1"]);
    let results = home.path().join("junit.xml");
    let case = format!(
        r#"<testsuite name="s" tests="1"><testcase classname="tests::coverage" name="tests::coverage" file="tests/coverage.rs"><property name="trace" value="{ids}"/></testcase></testsuite>"#
    );
    std::fs::write(&results, case).unwrap();
    Command::new(env!("CARGO_BIN_EXE_quoin"))
        .args([
            "evidence",
            "record",
            "--repo",
            ".",
            "--module",
            ".",
            "--suite",
            "SUITE-1",
            "--tool",
            "custom 1.0.0",
            "--adapter",
            "junit",
            "--results",
            results.to_str().unwrap(),
            "--timestamp",
            "2026-12-24T00:00:00Z",
        ])
        .args(options)
        .current_dir(repo.path())
        .env("IX_HOME", home.path())
        .env("GIT_CEILING_DIRECTORIES", repo.path().parent().unwrap())
        .output()
        .unwrap()
}

/// The example of FR-120: `TC-041` is a row of the Test Matrix that no Verification
/// cell names. It is listed as declared, and the recording exits 0.
#[trace("FR-030-AC-75", "FR-120-AC-1")]
#[test]
fn a_declared_test_case_id_beside_a_criterion_exits_0() {
    let output = record_junit("FR-001-AC-1,TC-041", &["--json"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(!String::from_utf8_lossy(&output.stderr).contains("unmatched"));
    let payload: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(payload["bound"], serde_json::json!(["FR-001-AC-1"]));
    assert_eq!(payload["unmatched"], serde_json::json!([]));
    assert_eq!(payload["declared"], serde_json::json!(["TC-041"]));
}

/// A validation criterion and a test case document are declared too, and a test case
/// that a Verification cell names still binds its criterion.
#[trace("FR-030-AC-15", "FR-030-AC-75")]
#[test]
fn each_kind_of_declared_id_is_told_apart_from_one_that_binds() {
    let output = record_junit("TC-003 TC-050 StR-001-VC-1", &["--json"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let payload: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(payload["bound"], serde_json::json!(["FR-001-AC-2"]));
    assert_eq!(
        payload["declared"],
        serde_json::json!(["StR-001-VC-1", "TC-050"])
    );
}

/// `TC-042` differs from a declared id in one digit and names nothing. The plain-text
/// answer names the declared id, and stderr only the other.
#[trace("FR-030-AC-32", "FR-030-AC-75", "FR-120-AC-1")]
#[test]
fn an_id_that_names_nothing_exits_1_beside_a_declared_one() {
    let output = record_junit("FR-001-AC-1,TC-041,TC-042", &[]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout
            .lines()
            .any(|line| line == "  declared, binds no criterion: TC-041"),
        "{stdout}"
    );
    assert!(!stdout.contains("TC-042"), "{stdout}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr
            .lines()
            .any(|line| line == "warning: unmatched trace ids: TC-042"),
        "{stderr}"
    );
}
