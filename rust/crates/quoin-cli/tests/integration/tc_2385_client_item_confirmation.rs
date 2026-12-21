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

    write(
        &work.path().join("evidence/plan.md"),
        "Client plan revision one\n",
    );
    git(work.path(), &["add", "evidence/plan.md"]);
    git(work.path(), &["commit", "-qm", "restore client plan bytes"]);
    let (restored_report, restored_body) = generate(work.path());
    assert_unconfirmed(&restored_report);
    assert!(restored_body.contains("requires a new confirmation"));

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
fn staged_change_invalidates_the_client_confirmation_after_worktree_restore() {
    let work = repository();
    let revision = git_output(work.path(), &["rev-parse", "HEAD"]);
    profile(work.path(), "evidence/plan.md", Some(&revision));
    write(
        &work.path().join("evidence/plan.md"),
        "Staged replacement\n",
    );
    git(work.path(), &["add", "evidence/plan.md"]);
    write(
        &work.path().join("evidence/plan.md"),
        "Client plan revision one\n",
    );

    let (report, body) = generate(work.path());

    assert_unconfirmed(&report);
    assert!(body.contains("has staged changes"));
}

#[trace("FR-245-AC-12")]
#[test]
fn an_unrelated_skip_worktree_entry_does_not_hide_the_confirmed_attachment() {
    let work = repository();
    write(&work.path().join("evidence/other.md"), "Unrelated file\n");
    git(work.path(), &["add", "evidence/other.md"]);
    git(work.path(), &["commit", "-qm", "add unrelated file"]);
    let revision = git_output(work.path(), &["rev-parse", "HEAD"]);
    git(
        work.path(),
        &["update-index", "--skip-worktree", "evidence/other.md"],
    );
    profile(work.path(), "evidence/plan.md", Some(&revision));

    let (report, body) = generate(work.path());

    assert_eq!(report["documents"][0]["status"], "complete", "{report}");
    assert!(body.contains("supplied at evidence/plan.md"));
}

#[trace("FR-245-AC-12")]
#[test]
fn pathspec_characters_in_an_attachment_path_are_literal() {
    let work = repository();
    let path = "evidence/plan[.]md";
    write(&work.path().join(path), "Literal bracket path\n");
    git(work.path(), &["add", "--all"]);
    git(
        work.path(),
        &["commit", "-qm", "add literal pathspec characters"],
    );
    let revision = git_output(work.path(), &["rev-parse", "HEAD"]);
    profile(work.path(), path, Some(&revision));

    let (report, body) = generate(work.path());

    assert_eq!(report["documents"][0]["status"], "complete", "{report}");
    assert!(body.contains("supplied at evidence/plan[.]md"));
}

#[cfg(unix)]
#[trace("FR-245-AC-12")]
#[test]
fn a_symlink_is_not_a_confirmed_client_file() {
    use std::os::unix::fs::symlink;

    let work = repository();
    let path = work.path().join("evidence/plan.md");
    fs::remove_file(&path).unwrap();
    write(
        &work.path().join("evidence/plan-target.md"),
        "Target bytes\n",
    );
    symlink("plan-target.md", &path).unwrap();
    git(work.path(), &["add", "--all"]);
    git(
        work.path(),
        &["commit", "-qm", "replace client plan with symlink"],
    );
    let revision = git_output(work.path(), &["rev-parse", "HEAD"]);
    profile(work.path(), "evidence/plan.md", Some(&revision));

    let (report, body) = generate(work.path());

    assert_unconfirmed(&report);
    assert!(body.contains("not a regular file at its revision"));
}

#[cfg(unix)]
#[trace("FR-245-AC-12")]
#[test]
fn a_symlink_at_current_head_invalidates_a_regular_confirmed_file() {
    use std::os::unix::fs::symlink;

    let work = repository();
    let confirmed_revision = git_output(work.path(), &["rev-parse", "HEAD"]);
    profile(work.path(), "evidence/plan.md", Some(&confirmed_revision));
    let path = work.path().join("evidence/plan.md");
    fs::remove_file(&path).unwrap();
    write(
        &work.path().join("evidence/plan-target.md"),
        "Client plan revision one\n",
    );
    symlink("plan-target.md", &path).unwrap();
    git(work.path(), &["add", "--all"]);
    git(
        work.path(),
        &["commit", "-qm", "replace client plan with symlink"],
    );

    let (report, body) = generate(work.path());

    assert_unconfirmed(&report);
    assert!(body.contains("not a regular file at current HEAD"));
}

#[cfg(unix)]
#[trace("FR-245-AC-12")]
#[test]
fn a_symlink_in_the_checkout_is_not_a_confirmed_regular_file() {
    use std::os::unix::fs::symlink;

    let work = repository();
    let revision = git_output(work.path(), &["rev-parse", "HEAD"]);
    profile(work.path(), "evidence/plan.md", Some(&revision));
    let path = work.path().join("evidence/plan.md");
    fs::remove_file(&path).unwrap();
    write(
        &work.path().join("evidence/plan-target.md"),
        "Client plan revision one\n",
    );
    symlink("plan-target.md", &path).unwrap();

    let (report, body) = generate(work.path());

    assert_unconfirmed(&report);
    assert!(body.contains("not a regular file in the checkout"));
}

#[cfg(unix)]
#[trace("FR-245-AC-12")]
#[test]
fn a_symlinked_parent_is_not_a_confirmed_checkout_path() {
    use std::os::unix::fs::symlink;

    let work = repository();
    let revision = git_output(work.path(), &["rev-parse", "HEAD"]);
    profile(work.path(), "evidence/plan.md", Some(&revision));
    fs::rename(
        work.path().join("evidence"),
        work.path().join("evidence-real"),
    )
    .unwrap();
    symlink("evidence-real", work.path().join("evidence")).unwrap();

    let (report, body) = generate(work.path());

    assert_unconfirmed(&report);
    assert!(body.contains("non-directory checkout parent"));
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
    assert!(body.contains("unstaged changes"));
}
