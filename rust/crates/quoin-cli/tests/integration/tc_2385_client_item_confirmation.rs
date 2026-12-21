// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "a failing fixture reports the failed assertion"
)]

use std::fs;
use std::path::Path;
use std::process::Command;

use ix_trace_rs::trace;
use serde_json::Value;

fn git(work: &Path, args: &[&str]) {
    let output = Command::new("git")
        .args(args)
        .current_dir(work)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn git_output(work: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args(args)
        .current_dir(work)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

fn write(path: &Path, value: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, value).unwrap();
}

fn repository() -> tempfile::TempDir {
    let work = tempfile::tempdir().unwrap();
    git(work.path(), &["init", "-q"]);
    git(work.path(), &["config", "user.name", "Dossier test"]);
    git(
        work.path(),
        &["config", "user.email", "dossier@example.invalid"],
    );
    write(
        &work.path().join("evidence/plan.md"),
        "Client plan revision one\n",
    );
    git(work.path(), &["add", "evidence/plan.md"]);
    git(work.path(), &["commit", "-qm", "add client plan"]);
    work
}

fn profile(work: &Path, path: &str, revision: Option<&str>) {
    let confirmation = revision.map_or_else(String::new, |revision| {
        format!("\n        confirmation:\n          path: \"{path}\"\n          revision: \"{revision}\"")
    });
    let contents = format!(
        "schemaVersion: submission-profile-v1\nname: package\ntitle: Example package\nbundleId: EX-1\ndescription: Example client package\nsections:\n  - id: docs\n    title: Documents\n    clientProvided:\n      - id: plan\n        description: Client plan{confirmation}\n"
    );
    write(&work.join("module/submissions/package.yaml"), &contents);
}

fn generate(work: &Path) -> (Value, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_quoin"))
        .args(["dossier", "generate", "--version", "1.0", "--scope"])
        .arg(work)
        .args(["--module"])
        .arg(work.join("module"))
        .args(["--submission", "package", "--json"])
        .current_dir(work)
        .output()
        .unwrap();
    assert!(
        matches!(output.status.code(), Some(0 | 1)),
        "quoin exited {:?}: {}",
        output.status.code(),
        String::from_utf8_lossy(&output.stderr)
    );
    let report: Value = serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
        panic!(
            "quoin output is not JSON ({error}): stdout={}, stderr={}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
    });
    let document_path = report["documents"][0]["path"].as_str().unwrap();
    let body = fs::read_to_string(work.join(document_path)).unwrap();
    (report, body)
}

fn assert_unconfirmed(report: &Value) {
    assert_eq!(report["documents"][0]["status"], "incomplete", "{report}");
    assert_eq!(
        report["documents"][0]["gaps"][0]["gap_kind"], "client_item_unconfirmed",
        "{report}"
    );
}

#[trace("FR-245-AC-12")]
#[test]
fn unchanged_committed_client_item_is_shown_as_supplied() {
    let work = repository();
    let revision = git_output(work.path(), &["rev-parse", "HEAD"]);
    profile(work.path(), "evidence/plan.md", Some(&revision));

    let (report, body) = generate(work.path());

    assert_eq!(report["documents"][0]["status"], "complete", "{report}");
    assert!(
        report["documents"][0]["gaps"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert!(body.contains("supplied at evidence/plan.md"));
    assert!(body.contains(&revision));
    assert!(body.contains("accepted exception: none recorded"));
    assert!(body.contains("substantive verification: not assessed"));
}

#[trace("FR-245-AC-12")]
#[test]
fn missing_revision_keeps_the_client_item_unconfirmed() {
    let work = repository();
    profile(
        work.path(),
        "evidence/plan.md",
        Some("0000000000000000000000000000000000000000"),
    );

    let (report, body) = generate(work.path());

    assert_unconfirmed(&report);
    assert!(body.contains("confirmed revision"));
    assert!(body.contains("unconfirmed"));
}

#[trace("FR-245-AC-12")]
#[test]
fn moved_client_item_keeps_the_old_confirmation_unconfirmed() {
    let work = repository();
    let revision = git_output(work.path(), &["rev-parse", "HEAD"]);
    profile(work.path(), "evidence/plan.md", Some(&revision));
    git(
        work.path(),
        &["mv", "evidence/plan.md", "evidence/moved-plan.md"],
    );
    git(work.path(), &["commit", "-qm", "move client plan"]);

    let (report, body) = generate(work.path());

    assert_unconfirmed(&report);
    assert!(body.contains("missing from current HEAD"));
}

#[trace("FR-245-AC-12")]
#[test]
fn replaced_client_item_requires_confirmation_of_the_new_revision() {
    let work = repository();
    let confirmed_revision = git_output(work.path(), &["rev-parse", "HEAD"]);
    profile(work.path(), "evidence/plan.md", Some(&confirmed_revision));
    write(
        &work.path().join("evidence/plan.md"),
        "Client plan replaced with new content\n",
    );
    git(work.path(), &["add", "evidence/plan.md"]);
    git(work.path(), &["commit", "-qm", "replace client plan"]);

    let (report, body) = generate(work.path());

    assert_unconfirmed(&report);
    assert!(body.contains("changed after revision"));

    let current_revision = git_output(work.path(), &["rev-parse", "HEAD"]);
    profile(work.path(), "evidence/plan.md", Some(&current_revision));
    let (confirmed_report, confirmed_body) = generate(work.path());
    assert_eq!(
        confirmed_report["documents"][0]["status"], "complete",
        "{confirmed_report}"
    );
    assert!(confirmed_body.contains(&current_revision));
}

#[trace("FR-245-AC-12")]
#[test]
fn worktree_change_invalidates_the_client_confirmation() {
    let work = repository();
    let revision = git_output(work.path(), &["rev-parse", "HEAD"]);
    profile(work.path(), "evidence/plan.md", Some(&revision));
    write(
        &work.path().join("evidence/plan.md"),
        "Uncommitted replacement\n",
    );

    let (report, body) = generate(work.path());

    assert_unconfirmed(&report);
    assert!(body.contains("uncommitted changes"));
}
