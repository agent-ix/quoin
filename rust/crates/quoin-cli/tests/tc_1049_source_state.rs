// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `quoin measurement record` does not store a self-attested source state it
//! could not check: a fabricated revision or a `clean` claim on a dirty tree
//! is refused, and outside git the claim is stored as `unverified`
//! (PLAT-1049).
//!
//! Provenance: PLAT-1049

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

mod installed_binary;
#[cfg(unix)]
mod seeded_fault;

use ix_trace_rs::trace;
use std::path::Path;
use std::process::{Command, Output};

use serde_json::{Value, json};

const ZEROS: &str = "0000000000000000000000000000000000000000";

/// The `quoin-measurement` verify fixtures, compiled in because the self-test
/// runner has no source tree (FR-235).
const PLAN: &str =
    include_str!("../../quoin-measurement/tests/fixtures/verify/plans/MP-961-gate.md");
const COLLECTION: &str = include_str!(
    "../../quoin-measurement/tests/fixtures/verify/wrong/selectively-reported-run/1.json"
);

fn git(repo: &Path, arguments: &[&str]) -> String {
    let output = Command::new("git")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args([
            "-c",
            "user.name=fixture",
            "-c",
            "user.email=fixture@example.invalid",
        ])
        .arg("-C")
        .arg(repo)
        .args(arguments)
        .output()
        .unwrap();
    assert!(output.status.success(), "git {arguments:?}");
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

fn with_plan(repo: &Path) {
    let assurance = repo.join("spec").join("assurance");
    std::fs::create_dir_all(&assurance).unwrap();
    std::fs::write(assurance.join("MP-961-gate.md"), PLAN).unwrap();
}

fn init_git(repo: &Path) -> String {
    git(repo, &["init", "--quiet"]);
    git(repo, &["add", "spec"]);
    git(repo, &["commit", "--quiet", "-m", "plan"]);
    git(repo, &["rev-parse", "HEAD"])
}

fn record(repo: &Path, revision: &str, state: &str) -> Output {
    record_collection(repo, COLLECTION, revision, state)
}

fn record_collection(repo: &Path, source: &str, revision: &str, state: &str) -> Output {
    let mut collection: Value = serde_json::from_str(source).unwrap();
    let stack = collection["verificationStack"].as_object_mut().unwrap();
    stack.remove("protectedApparatus");
    stack.insert(
        "sources".to_owned(),
        json!({ "subject": { "revision": revision, "sourceState": state } }),
    );
    // Outside the repo: an untracked input file would itself make it dirty.
    let scratch = tempfile::tempdir().unwrap();
    let input = scratch.path().join("input.json");
    std::fs::write(&input, collection.to_string()).unwrap();
    Command::new(installed_binary::quoin_binary())
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args(["measurement", "record", "--input", input.to_str().unwrap()])
        .args(["--repo", repo.to_str().unwrap()])
        .output()
        .unwrap()
}

fn stored_collections(repo: &Path) -> Vec<String> {
    std::fs::read_dir(repo.join("spec/evidence/measurements"))
        .unwrap()
        .map(|entry| std::fs::read_to_string(entry.unwrap().path()).unwrap())
        .collect()
}

fn stored_state(repo: &Path) -> String {
    let stored: Value = serde_json::from_str(&stored_collections(repo)[0]).unwrap();
    stored["verificationStack"]["sources"]["subject"]["sourceState"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// A plan-governed collection lands with what the producer recorded, writing
/// it again changes nothing, and an observation naming no active plan is
/// refused naming the metric and leaves no collection.
#[trace("FR-044-AC-1", "FR-044-AC-2")]
#[test]
fn tc_1049_a_plan_governed_collection_lands_once_and_an_unplanned_one_is_refused() {
    let repo = tempfile::tempdir().unwrap();
    with_plan(repo.path());
    let first = record(repo.path(), ZEROS, "dirty");
    assert!(first.status.success(), "{}", stderr(&first));
    let stored = stored_collections(repo.path());
    assert_eq!(stored.len(), 1, "the value is stored once: {stored:?}");
    let written: Value = serde_json::from_str(&stored[0]).unwrap();
    let authored: Value = serde_json::from_str(COLLECTION).unwrap();
    for field in [
        "schemaVersion",
        "collectionId",
        "subject",
        "scope",
        "toolIdentity",
        "toolVersion",
        "timestamp",
        "environment",
        "observations",
        "rawEvidence",
    ] {
        assert_eq!(written[field], authored[field], "{field}");
    }

    let again = record(repo.path(), ZEROS, "dirty");
    assert!(again.status.success(), "{}", stderr(&again));
    assert_eq!(stored_collections(repo.path()), stored);

    let unplanned = tempfile::tempdir().unwrap();
    with_plan(unplanned.path());
    let refused = record_collection(
        unplanned.path(),
        &COLLECTION.replace("gate.pass_rate", "gate.unplanned"),
        ZEROS,
        "dirty",
    );
    assert!(!refused.status.success());
    assert!(
        stderr(&refused).contains("gate.unplanned"),
        "{}",
        stderr(&refused)
    );
    assert!(!unplanned.path().join("spec/evidence/measurements").exists());
}

/// Outside git nothing can be checked: the claim is kept out of the store as
/// `unverified`, never as `clean`, and the record is not refused.
#[trace("FR-044", "PLAT-1049")]
#[test]
fn tc_1049_001_outside_git_a_clean_claim_is_stored_unverified() {
    let repo = tempfile::tempdir().unwrap();
    with_plan(repo.path());
    let output = record(repo.path(), ZEROS, "clean");
    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(stored_state(repo.path()), "unverified");
}

/// A revision that is not a commit in `--repo` may belong to another
/// repository: the record is accepted and the claim stored as `unverified`.
#[trace("FR-044", "PLAT-1049")]
#[test]
fn tc_1049_002_an_unresolvable_revision_in_git_is_stored_unverified() {
    let repo = tempfile::tempdir().unwrap();
    with_plan(repo.path());
    init_git(repo.path());
    let output = record(repo.path(), ZEROS, "clean");
    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(stored_state(repo.path()), "unverified");
}

#[trace("FR-044", "PLAT-1049")]
#[test]
fn tc_1049_003_a_clean_claim_on_a_dirty_tree_is_refused() {
    let repo = tempfile::tempdir().unwrap();
    with_plan(repo.path());
    let head = init_git(repo.path());
    std::fs::write(
        repo.path().join("spec/assurance/MP-961-gate.md"),
        "edited\n",
    )
    .unwrap();
    let output = record(repo.path(), &head, "clean");
    assert!(!output.status.success());
    assert!(
        stderr(&output).contains("sources.subject.sourceState"),
        "{}",
        stderr(&output)
    );
}

#[trace("FR-044", "PLAT-1049")]
#[test]
fn tc_1049_004_a_dirty_claim_on_a_dirty_tree_and_a_clean_claim_on_a_clean_tree_are_kept() {
    let repo = tempfile::tempdir().unwrap();
    with_plan(repo.path());
    let head = init_git(repo.path());
    let output = record(repo.path(), &head, "clean");
    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(stored_state(repo.path()), "clean");

    let other = tempfile::tempdir().unwrap();
    with_plan(other.path());
    let head = init_git(other.path());
    std::fs::write(other.path().join("untracked.txt"), "x\n").unwrap();
    let output = record(other.path(), &head, "dirty");
    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(stored_state(other.path()), "dirty");
}

#[trace("FR-044", "FR-116-AC-22")]
#[test]
fn a_checkout_with_converted_line_endings_is_clean() {
    let repo = tempfile::tempdir().unwrap();
    with_plan(repo.path());
    std::fs::write(repo.path().join("spec/source.txt"), "one\ntwo\n").unwrap();
    let head = init_git(repo.path());
    git(repo.path(), &["config", "core.autocrlf", "true"]);
    std::fs::write(repo.path().join("spec/source.txt"), "one\r\ntwo\r\n").unwrap();
    let output = record(repo.path(), &head, "clean");
    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(stored_state(repo.path()), "clean");
}

/// A directory no ignore rule names, holding only files a committed rule
/// ignores, hides nothing; one more file in it does make the tree dirty.
#[trace("FR-044", "FR-116-AC-22")]
#[test]
fn an_untracked_directory_of_ignored_files_is_clean() {
    let repo = tempfile::tempdir().unwrap();
    with_plan(repo.path());
    std::fs::write(repo.path().join("spec/.gitignore"), "*.log\n").unwrap();
    let head = init_git(repo.path());
    std::fs::create_dir_all(repo.path().join("logs/old")).unwrap();
    std::fs::write(repo.path().join("logs/old/a.log"), "x\n").unwrap();
    let output = record(repo.path(), &head, "clean");
    assert!(
        !output.status.success(),
        "spec/.gitignore does not cover logs/"
    );

    std::fs::remove_dir_all(repo.path().join("logs")).unwrap();
    std::fs::create_dir_all(repo.path().join("spec/logs/old")).unwrap();
    std::fs::write(repo.path().join("spec/logs/old/a.log"), "x\n").unwrap();
    let output = record(repo.path(), &head, "clean");
    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(stored_state(repo.path()), "clean");

    std::fs::write(repo.path().join("spec/logs/old/b.txt"), "x\n").unwrap();
    let output = record(repo.path(), &head, "clean");
    assert!(!output.status.success());
}

#[trace("FR-044")]
#[test]
fn a_clean_claim_over_an_index_that_hides_a_file_is_stored_unverified() {
    let repo = tempfile::tempdir().unwrap();
    with_plan(repo.path());
    std::fs::write(repo.path().join("spec/source.txt"), "committed\n").unwrap();
    let head = init_git(repo.path());
    git(
        repo.path(),
        &["update-index", "--assume-unchanged", "spec/source.txt"],
    );
    std::fs::write(repo.path().join("spec/source.txt"), "edited\n").unwrap();
    let output = record(repo.path(), &head, "clean");
    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(stored_state(repo.path()), "unverified");
}

/// Measurement: a tool that records one value twice.
#[cfg(unix)]
#[trace("FR-297-AC-5")]
#[test]
fn a_tool_that_records_a_value_twice_fails_the_measurement_check() {
    seeded_fault::require_failure(
        "tc_1049_a_plan_governed_collection_lands_once_and_an_unplanned_one_is_refused",
        "the value is stored once",
        r#""$REAL" "$@"
status=$?
previous=
for argument in "$@"; do
  if [ "$previous" = --repo ]; then
    for stored in "$argument"/spec/evidence/measurements/*; do
      case "$stored" in *.copy) ;; *) [ -f "$stored" ] && cp "$stored" "$stored.copy" ;; esac
    done
  fi
  previous=$argument
done
exit $status"#,
    );
}
