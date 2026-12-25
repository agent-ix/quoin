// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Ways a repository read covered without the evidence for it: a test of a
//! nested project, a run dated ahead, an undeclared suite, an edited run and a
//! matrix cut before it was signed.

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "integration-test assertions use panics as the failure report"
)]

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use ix_trace_rs::trace;
use serde_json::{Value, json};
use time::OffsetDateTime;

const MODULE: &str = r##"name: quoin-cli-false-pass-fixture
version: 0.1.0
description: Fictional module for false pass tests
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
const SPEC: &str = "---\nid: FR-001\ntype: FR\ntitle: One\n---\n\n## Acceptance Criteria\n\n| ID | Criteria | Verification |\n|----|----------|--------------|\n| FR-001-AC-1 | It works. | Test |\n| FR-001-AC-2 | It stops. | Test |\n";

fn test_source(name: &str) -> String {
    format!("#[trace(\"FR-001-AC-1\")]\n#[test]\nfn {name}() {{}}\n")
}

fn write(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// A project with the test `works`, and a nested example project whose test
/// `demo` carries the same criterion id.
fn project() -> tempfile::TempDir {
    let repo = tempfile::tempdir().unwrap();
    write(repo.path(), "manifest.yaml", MODULE);
    write(repo.path(), "spec/FR-001-one.md", SPEC);
    write(
        repo.path(),
        "spec/evidence/suites.md",
        "## Suites\n\n| ID | Name |\n|----|------|\n| SUITE-1 | unit |\n",
    );
    write(repo.path(), "tests/real.rs", &test_source("works"));
    write(repo.path(), "example/spec/FR-001-one.md", SPEC);
    write(repo.path(), "example/tests/demo.rs", &test_source("demo"));
    repo
}

fn quoin(repo: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_quoin"))
        .args(args)
        .args(["--module", "."])
        .current_dir(repo)
        .env("IX_HOME", repo.join(".ix"))
        .env("GIT_CEILING_DIRECTORIES", repo.parent().unwrap())
        .output()
        .unwrap()
}

/// Record one result of `symbol` under `suite`.
fn record(
    repo: &Path,
    suite: &str,
    timestamp: &str,
    (symbol, outcome, ids): (&str, &str, &[&str]),
) -> Output {
    let results = json!({"entries": [{"symbol": symbol, "outcome": outcome, "traceIds": ids}]});
    write(repo, "results.json", &results.to_string());
    quoin(
        repo,
        &[
            "evidence",
            "record",
            "--suite",
            suite,
            "--tool",
            "custom 1.0.0",
            "--results",
            "results.json",
            "--timestamp",
            timestamp,
        ],
    )
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// The first criterion of `quoin matrix --json`.
fn first_criterion(repo: &Path, scope: &str) -> Value {
    let output = quoin(repo, &["matrix", "--repo", scope, "--json"]);
    let matrix: Value = serde_json::from_slice(&output.stdout)
        .unwrap_or_else(|error| panic!("{error}: {}", stderr(&output)));
    matrix["requirements"][0]["criteria"][0].clone()
}

fn binder_paths(criterion: &Value) -> Vec<String> {
    let binders = criterion["binders"].as_array().unwrap();
    binders
        .iter()
        .map(|binder| binder["path"].as_str().unwrap().to_owned())
        .collect()
}

fn bindings(repo: &Path) -> Vec<Value> {
    fs::read(repo.join("spec/evidence/bindings.json")).map_or_else(
        |_| Vec::new(),
        |bytes| {
            let file: Value = serde_json::from_slice(&bytes).unwrap();
            file["bindings"].as_array().unwrap().clone()
        },
    )
}

const AT: &str = "2026-11-13T00:00:00Z";

#[trace("FR-030-AC-78")]
#[test]
fn a_test_of_a_nested_project_binds_only_that_project() {
    let repo = project();
    assert_eq!(
        binder_paths(&first_criterion(repo.path(), ".")),
        ["tests/real.rs"]
    );
    assert_eq!(
        binder_paths(&first_criterion(repo.path(), "example")),
        ["tests/demo.rs"]
    );

    let claimed = record(
        repo.path(),
        "SUITE-1",
        AT,
        ("demo", "pass", &["FR-001-AC-1"]),
    );
    assert_eq!(claimed.status.code(), Some(1), "{}", stderr(&claimed));
    assert!(
        stderr(&claimed).contains(
            "trace ids of tests of a nested project bind nothing here: demo (FR-001-AC-1)"
        ),
        "{}",
        stderr(&claimed)
    );
    let unclaimed = record(
        repo.path(),
        "SUITE-1",
        "2026-11-13T00:00:01Z",
        ("demo", "pass", &[]),
    );
    assert_eq!(unclaimed.status.code(), Some(1), "{}", stderr(&unclaimed));
    assert_eq!(bindings(repo.path()), Vec::<Value>::new());
}

#[trace("FR-030-AC-33")]
#[test]
fn a_result_that_binds_by_its_tag_alone_exits_0() {
    let repo = project();
    let output = record(repo.path(), "SUITE-1", AT, ("works", "pass", &[]));
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(bindings(repo.path())[0]["symbols"], json!(["works"]));
}

#[trace("FR-030-AC-79")]
#[test]
fn a_run_dated_ahead_of_the_clock_is_refused() {
    let repo = project();
    let entry: (&str, &str, &[&str]) = ("works", "pass", &["FR-001-AC-1"]);
    let refused = record(repo.path(), "SUITE-1", "2099-01-01T00:00:00Z", entry);
    assert_eq!(refused.status.code(), Some(1), "{}", stderr(&refused));
    assert!(!repo.path().join("spec/evidence/runs").exists());
    assert_eq!(bindings(repo.path()), Vec::<Value>::new());

    let now = OffsetDateTime::now_utc().saturating_add(time::Duration::minutes(2));
    let near = quoin_cli_support::evidence::canonical_timestamp(now).unwrap();
    let accepted = record(repo.path(), "SUITE-1", &near, entry);
    assert_eq!(accepted.status.code(), Some(0), "{}", stderr(&accepted));
}

#[trace("FR-030-AC-80")]
#[test]
fn a_run_of_a_suite_the_registry_does_not_declare_is_refused() {
    let repo = project();
    let registry = repo.path().join("spec/evidence/suites.md");
    let declared = fs::read_to_string(&registry).unwrap();
    let entry: (&str, &str, &[&str]) = ("works", "pass", &["FR-001-AC-1"]);
    let assert_nothing_recorded = |suite: &str| {
        let refused = record(repo.path(), suite, AT, entry);
        assert_eq!(refused.status.code(), Some(1), "{}", stderr(&refused));
        assert!(stderr(&refused).contains(&format!("{suite} is not declared")));
        assert!(!repo.path().join("spec/evidence/runs").exists());
        assert_eq!(bindings(repo.path()), Vec::<Value>::new());
    };
    assert_nothing_recorded("SUITE-999");
    assert_nothing_recorded("ID");
    fs::remove_file(&registry).unwrap();
    assert_nothing_recorded("SUITE-1");

    fs::write(&registry, &declared).unwrap();
    let accepted = record(repo.path(), "SUITE-1", AT, entry);
    assert_eq!(accepted.status.code(), Some(0), "{}", stderr(&accepted));
    assert_eq!(
        first_criterion(repo.path(), ".")["evidence_status"],
        "bound"
    );

    fs::remove_file(&registry).unwrap();
    let criterion = first_criterion(repo.path(), ".");
    assert_eq!(criterion["evidence_detail"]["bindings"], json!([]));
    assert_ne!(criterion["evidence_status"], "bound");
    let audit = quoin(repo.path(), &["evidence", "audit"]);
    let text = String::from_utf8_lossy(&audit.stdout);
    assert!(
        text.contains("no evidence is bound to FR-001-AC-1"),
        "{text}"
    );
}

#[trace("FR-115-AC-26")]
#[test]
fn a_fail_edited_to_a_pass_is_bound_in_neither_matrix_nor_audit() {
    let repo = project();
    record(
        repo.path(),
        "SUITE-1",
        AT,
        ("works", "fail", &["FR-001-AC-1"]),
    );
    let runs = repo.path().join("spec/evidence/runs/SUITE-1");
    let run = fs::read_dir(runs).unwrap().next().unwrap().unwrap().path();
    let edited = fs::read_to_string(&run)
        .unwrap()
        .replace("\"fail\"", "\"pass\"");
    fs::write(&run, edited).unwrap();

    let criterion = first_criterion(repo.path(), ".");
    assert_eq!(criterion["evidence_detail"]["bindings"], json!([]));
    assert_ne!(criterion["evidence_status"], "bound");
    let audit = quoin(repo.path(), &["evidence", "audit"]);
    let text = String::from_utf8_lossy(&audit.stdout);
    assert!(
        text.contains("no evidence is bound to FR-001-AC-1"),
        "{text}"
    );
}

fn git(repo: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args(["-c", "user.name=Test", "-c", "user.email=test@example.test"])
        .args(args)
        .current_dir(repo)
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", stderr(&output));
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

fn commit(repo: &Path) -> String {
    git(repo, &["add", "manifest.yaml", "spec", "tests"]);
    git(repo, &["commit", "-q", "-m", "source"]);
    git(repo, &["rev-parse", "HEAD"])
}

fn release_provenance(repo: &Path, matrix: &Value, revision: &str) -> Output {
    write(repo, "matrix.json", &matrix.to_string());
    quoin(
        repo,
        &[
            "evidence",
            "release-provenance",
            "--matrix",
            "matrix.json",
            "--source-revision",
            revision,
            "--tag",
            "v1.0.0",
            "--workflow-run-id",
            "1",
            "--workflow-run-attempt",
            "1",
            "--workflow-name",
            "release",
            "--evidence-exit-code",
            "0",
            "--predicate-out",
            "predicate.json",
        ],
    )
}

fn assert_refused(repo: &Path, output: &Output, naming: &str) {
    assert_ne!(output.status.code(), Some(0));
    let said = stderr(output);
    assert!(
        said.contains("release_provenance_matrix_incomplete") && said.contains(naming),
        "{said}"
    );
    assert!(!repo.join("predicate.json").exists());
}

#[trace("FR-186-AC-11")]
#[test]
fn release_provenance_signs_only_the_whole_matrix_of_the_tagged_commit() {
    let repo = project();
    let root = repo.path();
    git(root, &["init", "-q"]);
    let revision = commit(root);
    let output = quoin(root, &["matrix", "--json"]);
    let whole: Value = serde_json::from_slice(&output.stdout).unwrap();

    let mut cut = whole.clone();
    cut["requirements"][0]["criteria"]
        .as_array_mut()
        .unwrap()
        .truncate(1);
    let refused = release_provenance(root, &cut, &revision);
    assert_refused(root, &refused, "FR-001-AC-2");

    let mut relabelled = whole.clone();
    relabelled["requirements"][0]["criteria"][0]["method"] = json!("Inspection");
    let refused = release_provenance(root, &relabelled, &revision);
    assert_refused(root, &refused, "FR-001-AC-1");

    let mut retired = whole.clone();
    retired["requirements"][0]["criteria"][0]["static_status"] = json!("retired");
    let refused = release_provenance(root, &retired, &revision);
    assert_refused(root, &refused, "FR-001-AC-1");

    let other = "0123456789abcdef0123456789abcdef01234567";
    let refused = release_provenance(root, &whole, other);
    assert_refused(root, &refused, "not at --source-revision");

    let accepted = release_provenance(root, &whole, &revision);
    assert_eq!(accepted.status.code(), Some(0), "{}", stderr(&accepted));
    fs::remove_file(root.join("predicate.json")).unwrap();

    let misspelled = SPEC
        .replace("FR-001", "FR-002")
        .replace("type: FR", "type: FRX");
    write(root, "spec/FR-002-two.md", &misspelled);
    let refused = release_provenance(root, &whole, &revision);
    assert_refused(root, &refused, "differs from the commit");
    let revision = commit(root);
    let refused = release_provenance(root, &whole, &revision);
    assert_refused(root, &refused, "FR-002");
}

#[trace("FR-186-AC-11")]
#[test]
fn release_provenance_refuses_a_spec_with_an_unread_document() {
    let repo = project();
    let root = repo.path();
    fs::write(root.join("spec/FR-002-unread.md"), [0xff, 0xfe, 0x00]).unwrap();
    git(root, &["init", "-q"]);
    let revision = commit(root);
    let output = quoin(root, &["matrix", "--json"]);
    let matrix: Value = serde_json::from_slice(&output.stdout).unwrap();

    let refused = release_provenance(root, &matrix, &revision);
    assert_refused(root, &refused, "FR-002-unread.md");
}
