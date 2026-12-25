// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `quoin measurement verify` catches three kinds of tamper that its own
//! read of the current store, alone, cannot see: a protected
//! apparatus genuinely edited between two real runs, a collection deleted
//! after being counted, and a collection's stored file edited after the
//! commit that added it (PLAT-985).
//!
//! Every test here drives the real `quoin` binary and real `git`, the same
//! way `tc_961_verify_command.rs` does — this crate's whole reason for
//! existing is that only it has git, so the checker itself
//! (`quoin_measurement::verify`) cannot be exercised end to end without it.
//!
//! Provenance: PLAT-985

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use ix_trace_rs::trace;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::{Value, json};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../quoin-measurement/tests/fixtures/verify")
}

fn quoin(repo: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_quoin"))
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args(arguments)
        .args(["--repo", repo.to_str().unwrap()])
        .output()
        .unwrap()
}

fn git(repo: &Path, arguments: &[&str]) {
    let status = Command::new("git")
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
        .status()
        .unwrap();
    assert!(status.success(), "git {arguments:?}");
}

fn init_with_plan(repo: &Path, plan_file: &str) {
    let assurance = repo.join("spec").join("assurance");
    std::fs::create_dir_all(&assurance).unwrap();
    std::fs::copy(
        fixtures().join("plans").join(plan_file),
        assurance.join(plan_file),
    )
    .unwrap();
    git(repo, &["init", "--quiet"]);
    git(repo, &["add", "spec"]);
    git(repo, &["commit", "--quiet", "-m", "plan"]);
}

/// Record the fixture collection `name` into `repo`, with its stated
/// timestamp replaced. Mirrors `tc_961_verify_command.rs`'s helper of the
/// same job.
fn record(repo: &Path, name: &str, timestamp: &str) {
    let mut collection: Value = serde_json::from_str(
        &std::fs::read_to_string(fixtures().join("wrong/selectively-reported-run").join(name))
            .unwrap(),
    )
    .unwrap();
    collection["timestamp"] = json!(timestamp);
    let stack = collection["verificationStack"].as_object_mut().unwrap();
    stack.remove("protectedApparatus");
    let input = repo.join("input.json");
    std::fs::write(&input, collection.to_string()).unwrap();
    let output = quoin(
        repo,
        &["measurement", "record", "--input", input.to_str().unwrap()],
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    std::fs::remove_file(input).unwrap();
}

fn verdict(repo: &Path, plan: &str) -> (Option<i32>, Value, String) {
    let output = quoin(repo, &["measurement", "verify", "--plan", plan]);
    let payload = serde_json::from_slice(&output.stdout).unwrap();
    (
        output.status.code(),
        payload,
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

fn reasons(verdict: &Value) -> Vec<String> {
    verdict["reasons"]
        .as_array()
        .unwrap()
        .iter()
        .map(|reason| reason.as_str().unwrap().to_owned())
        .collect()
}

const MEASUREMENTS: &str = "spec/evidence/measurements";

/// A collection once counted and later removed from the store is not simply
/// gone: `quoin measurement verify` reads the store's git history and
/// reports a `collection_deleted` finding, so deleting a regressed run
/// cannot defeat "counts every collection".
///
/// Provenance: PLAT-985
#[trace("FR-108-AC-9")]
#[test]
fn tc_985_103_a_collection_deleted_after_being_counted_is_rejected() {
    let repo = tempfile::tempdir().unwrap();
    init_with_plan(repo.path(), "MP-961-gate.md");

    record(repo.path(), "1.json", "2026-09-01T00:00:00Z");
    git(
        repo.path(),
        &[
            "add",
            &format!("{MEASUREMENTS}/verify-rerun-regressed.json"),
        ],
    );
    git(repo.path(), &["commit", "--quiet", "-m", "first run"]);
    record(repo.path(), "2.json", "2026-09-02T00:00:00Z");
    git(
        repo.path(),
        &["add", &format!("{MEASUREMENTS}/verify-rerun-pass.json")],
    );
    git(repo.path(), &["commit", "--quiet", "-m", "second run"]);

    let (_, before, _) = verdict(repo.path(), "MP-961");
    assert_eq!(before["counts"]["collectionsConsidered"], 2);

    std::fs::remove_file(
        repo.path()
            .join(MEASUREMENTS)
            .join("verify-rerun-regressed.json"),
    )
    .unwrap();
    git(
        repo.path(),
        &[
            "rm",
            "--quiet",
            &format!("{MEASUREMENTS}/verify-rerun-regressed.json"),
        ],
    );
    git(
        repo.path(),
        &["commit", "--quiet", "-m", "delete the regressed run"],
    );

    let (status, after, _) = verdict(repo.path(), "MP-961");
    assert_eq!(status, Some(1));
    assert_eq!(after["verdict"], "reject");
    assert_eq!(after["counts"]["collectionsConsidered"], 1);
    assert!(
        reasons(&after).contains(&"collection_deleted".to_owned()),
        "{after}"
    );
}

/// A collection's stored file, edited by a commit after the one that added
/// it, is `collection_edited` — the store's git history shows a hand-made
/// change intake never made.
///
/// Provenance: PLAT-985
#[trace("FR-108-AC-9")]
#[test]
fn tc_985_104_a_collection_edited_after_intake_is_rejected() {
    let repo = tempfile::tempdir().unwrap();
    init_with_plan(repo.path(), "MP-961-gate.md");

    record(repo.path(), "2.json", "2026-09-01T00:00:00Z");
    git(
        repo.path(),
        &["add", &format!("{MEASUREMENTS}/verify-rerun-pass.json")],
    );
    git(repo.path(), &["commit", "--quiet", "-m", "record the pass"]);

    let stored = repo
        .path()
        .join(MEASUREMENTS)
        .join("verify-rerun-pass.json");
    let mut collection: Value =
        serde_json::from_str(&std::fs::read_to_string(&stored).unwrap()).unwrap();
    collection["environment"]["runner"] = json!("edited-after-the-fact");
    std::fs::write(&stored, collection.to_string()).unwrap();
    git(
        repo.path(),
        &["add", &format!("{MEASUREMENTS}/verify-rerun-pass.json")],
    );
    git(
        repo.path(),
        &["commit", "--quiet", "-m", "hand edit the stored record"],
    );

    let (status, payload, _) = verdict(repo.path(), "MP-961");
    assert_eq!(status, Some(1));
    assert_eq!(payload["verdict"], "reject");
    assert!(
        reasons(&payload).contains(&"collection_edited".to_owned()),
        "{payload}"
    );
}

/// An uncommitted edit the index is told to ignore is still read: the bytes on
/// disk are compared with HEAD's. A `--repo` below the work tree root is
/// refused.
#[trace("FR-108-AC-9")]
#[test]
fn an_edit_the_index_hides_is_still_collection_edited() {
    let repo = tempfile::tempdir().unwrap();
    init_with_plan(repo.path(), "MP-961-gate.md");
    record(repo.path(), "2.json", "2026-09-01T00:00:00Z");
    let relative = format!("{MEASUREMENTS}/verify-rerun-pass.json");
    git(repo.path(), &["add", &relative]);
    git(repo.path(), &["commit", "--quiet", "-m", "record the pass"]);
    git(
        repo.path(),
        &["update-index", "--assume-unchanged", &relative],
    );
    let stored = repo.path().join(&relative);
    let mut collection: Value =
        serde_json::from_str(&std::fs::read_to_string(&stored).unwrap()).unwrap();
    collection["environment"]["runner"] = json!("edited-after-the-fact");
    std::fs::write(&stored, collection.to_string()).unwrap();

    let (_, payload, _) = verdict(repo.path(), "MP-961");
    assert!(
        reasons(&payload).contains(&"collection_edited".to_owned()),
        "{payload}"
    );

    let output = quoin(
        &repo.path().join("spec"),
        &["measurement", "verify", "--plan", "MP-961"],
    );
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("not the root"), "{stderr}");
}

/// A checkout that converts line endings holds other bytes than its commit and
/// is not tampered with; a changed value in such a checkout still is.
#[trace("FR-108-AC-9", "FR-116-AC-22")]
#[test]
fn a_converted_line_ending_is_not_collection_edited() {
    let repo = tempfile::tempdir().unwrap();
    init_with_plan(repo.path(), "MP-961-gate.md");
    record(repo.path(), "2.json", "2026-09-01T00:00:00Z");
    let relative = format!("{MEASUREMENTS}/verify-rerun-pass.json");
    let stored = repo.path().join(&relative);
    let collection: Value =
        serde_json::from_str(&std::fs::read_to_string(&stored).unwrap()).unwrap();
    std::fs::write(&stored, serde_json::to_string_pretty(&collection).unwrap()).unwrap();
    git(repo.path(), &["add", &relative]);
    git(repo.path(), &["commit", "--quiet", "-m", "record the pass"]);
    git(repo.path(), &["config", "core.autocrlf", "true"]);
    std::fs::remove_file(&stored).unwrap();
    git(repo.path(), &["checkout", "--", &relative]);
    let converted = std::fs::read_to_string(&stored).unwrap();
    assert!(converted.contains("\r\n"), "the checkout converted nothing");

    let (_, payload, _) = verdict(repo.path(), "MP-961");
    assert!(
        !reasons(&payload).contains(&"collection_edited".to_owned()),
        "{payload}"
    );

    let edited = converted.replace("\"test\"", "\"edited\"");
    assert_ne!(edited, converted);
    std::fs::write(&stored, edited).unwrap();
    let (_, payload, _) = verdict(repo.path(), "MP-961");
    assert!(
        reasons(&payload).contains(&"collection_edited".to_owned()),
        "{payload}"
    );
}

/// A checkout git refuses to read (another user's) makes `verify` fail rather
/// than report no tampering; the caller's `safe.directory` entry admits it.
#[trace("FR-108-AC-9", "FR-116-AC-22")]
#[test]
fn a_checkout_git_refuses_to_read_is_an_error_unless_listed_safe() {
    let repo = tempfile::tempdir().unwrap();
    init_with_plan(repo.path(), "MP-961-gate.md");
    let config = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(config.path(), "[safe]\n\tdirectory = *\n").unwrap();
    let system_config = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(system_config.path(), "[safe]\n\tdirectory = *\n").unwrap();
    let verify = |global: &Path, no_system: &str| {
        Command::new(env!("CARGO_BIN_EXE_quoin"))
            .env("GIT_TEST_ASSUME_DIFFERENT_OWNER", "1")
            .env("GIT_CONFIG_SYSTEM", system_config.path())
            .env("GIT_CONFIG_GLOBAL", global)
            .env("GIT_CONFIG_NOSYSTEM", no_system)
            .args(["measurement", "verify", "--plan", "MP-961", "--repo"])
            .arg(repo.path())
            .output()
            .unwrap()
    };

    for no_system in ["1", "2"] {
        let refused = verify(Path::new("/dev/null"), no_system);
        let stderr = String::from_utf8_lossy(&refused.stderr);
        assert!(!refused.status.success());
        assert!(stderr.contains("git cannot read the checkout"), "{stderr}");
    }

    let listed = verify(config.path(), "1");
    // No collection is recorded: the verdict is inconclusive, not a git failure.
    assert!(
        !listed.stdout.is_empty(),
        "{}",
        String::from_utf8_lossy(&listed.stderr)
    );
    let payload: Value = serde_json::from_slice(&listed.stdout).unwrap();
    assert!(payload["verdict"].is_string(), "{payload}");
}

/// The plan document's own objective, estimator, decision rule or protected
/// apparatus changing between two committed revisions that share a
/// `definition_version` is `definition_changed_without_version_bump`
/// (engineering-assurance's `definition_change_without_version_bump` check,
/// wired here with access to the plan's git history).
///
/// Provenance: PLAT-985
#[trace("FR-108-AC-9")]
#[test]
fn tc_985_105_a_decision_rule_edited_without_a_version_bump_is_rejected() {
    let repo = tempfile::tempdir().unwrap();
    init_with_plan(repo.path(), "MP-961-gate.md");
    record(repo.path(), "2.json", "2026-09-01T00:00:00Z");
    git(
        repo.path(),
        &["add", &format!("{MEASUREMENTS}/verify-rerun-pass.json")],
    );
    git(repo.path(), &["commit", "--quiet", "-m", "record the pass"]);

    // Loosen the gate's threshold without touching `definition_version`.
    let plan_path = repo.path().join("spec/assurance/MP-961-gate.md");
    let plan_text = std::fs::read_to_string(&plan_path).unwrap();
    let edited = plan_text.replace("threshold: 0.8", "threshold: 0.1");
    assert_ne!(edited, plan_text, "the fixture still states threshold: 0.8");
    std::fs::write(&plan_path, edited).unwrap();
    git(repo.path(), &["add", "spec"]);
    git(
        repo.path(),
        &[
            "commit",
            "--quiet",
            "-m",
            "loosen the gate without a version bump",
        ],
    );

    let (status, payload, _) = verdict(repo.path(), "MP-961");
    assert_eq!(status, Some(1));
    assert_eq!(payload["verdict"], "reject");
    assert!(
        reasons(&payload).contains(&"definition_changed_without_version_bump".to_owned()),
        "{payload}"
    );
}

fn commit_all(repo: &Path, message: &str) {
    git(repo, &["add", "-A", "spec"]);
    git(repo, &["commit", "--quiet", "-m", message]);
}

fn stored(repo: &Path, id: &str) -> PathBuf {
    repo.join(MEASUREMENTS).join(format!("{id}.json"))
}

fn rewrite(repo: &Path, id: &str, edit: impl FnOnce(&mut Value)) {
    let path = stored(repo, id);
    let mut collection: Value =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    edit(&mut collection);
    std::fs::write(&path, collection.to_string()).unwrap();
}

/// Deleting a collection and re-adding a different file under the same id,
/// in two commits, is `collection_edited` — `--no-renames` alone would read
/// the re-add as a fresh intake.
///
/// Provenance: PLAT-985
#[trace("FR-108-AC-9")]
#[test]
fn tc_985_107_a_delete_and_re_add_under_the_same_id_is_edited() {
    let repo = tempfile::tempdir().unwrap();
    init_with_plan(repo.path(), "MP-961-gate.md");
    record(repo.path(), "2.json", "2026-09-01T00:00:00Z");
    commit_all(repo.path(), "record the pass");
    let original = std::fs::read_to_string(stored(repo.path(), "verify-rerun-pass")).unwrap();

    git(
        repo.path(),
        &[
            "rm",
            "--quiet",
            &format!("{MEASUREMENTS}/verify-rerun-pass.json"),
        ],
    );
    git(repo.path(), &["commit", "--quiet", "-m", "remove it"]);
    std::fs::create_dir_all(repo.path().join(MEASUREMENTS)).unwrap();
    std::fs::write(stored(repo.path(), "verify-rerun-pass"), original).unwrap();
    rewrite(repo.path(), "verify-rerun-pass", |collection| {
        collection["environment"]["runner"] = json!("re-added");
    });
    commit_all(repo.path(), "re-add it, changed");

    let (status, payload, _) = verdict(repo.path(), "MP-961");
    assert_eq!(status, Some(1));
    let reasons = reasons(&payload);
    assert!(
        reasons.contains(&"collection_edited".to_owned()),
        "{payload}"
    );
    assert!(
        !reasons.contains(&"collection_deleted".to_owned()),
        "{payload}"
    );
}

/// An edit that re-targets a run's observations away from the plan removes
/// it from the plan's runs; it is still `collection_edited` for the plan the
/// run was first added under.
///
/// Provenance: PLAT-985
#[trace("FR-108-AC-9")]
#[test]
fn tc_985_108_an_edit_moving_a_run_off_the_plan_is_still_edited() {
    let repo = tempfile::tempdir().unwrap();
    init_with_plan(repo.path(), "MP-961-gate.md");
    record(repo.path(), "1.json", "2026-09-01T00:00:00Z");
    commit_all(repo.path(), "record the regressed run");

    rewrite(repo.path(), "verify-rerun-regressed", |collection| {
        for observation in collection["observations"].as_array_mut().unwrap() {
            observation["definitionVersion"] = json!("some-other-version");
        }
    });
    commit_all(repo.path(), "move the run off the plan");

    let (_, payload, _) = verdict(repo.path(), "MP-961");
    assert_eq!(payload["verdict"], "reject", "{payload}");
    assert!(
        reasons(&payload).contains(&"collection_edited".to_owned()),
        "{payload}"
    );
}

/// Corrupting a collection's file before deleting it still attributes the
/// deletion to the plan intake first added it under.
///
/// Provenance: PLAT-985
#[trace("FR-108-AC-9")]
#[test]
fn tc_985_109_a_collection_corrupted_then_deleted_is_still_attributed() {
    let repo = tempfile::tempdir().unwrap();
    init_with_plan(repo.path(), "MP-961-gate.md");
    record(repo.path(), "1.json", "2026-09-01T00:00:00Z");
    commit_all(repo.path(), "first run");
    record(repo.path(), "2.json", "2026-09-02T00:00:00Z");
    commit_all(repo.path(), "second run");

    std::fs::write(stored(repo.path(), "verify-rerun-regressed"), "{}").unwrap();
    commit_all(repo.path(), "corrupt the regressed run");
    std::fs::remove_file(stored(repo.path(), "verify-rerun-regressed")).unwrap();
    commit_all(repo.path(), "delete it");

    let (status, payload, _) = verdict(repo.path(), "MP-961");
    assert_eq!(status, Some(1));
    assert!(
        reasons(&payload).contains(&"collection_deleted".to_owned()),
        "{payload}"
    );
}

/// Renaming the plan document in the same commit that changes its decision
/// rule, without a `definition_version` bump, is still
/// `definition_changed_without_version_bump`: each revision is read at the
/// path it had in its own commit.
///
/// Provenance: PLAT-985
#[trace("FR-108-AC-9")]
#[test]
fn tc_985_110_a_rename_does_not_hide_the_revisions_before_it() {
    let repo = tempfile::tempdir().unwrap();
    init_with_plan(repo.path(), "MP-961-gate.md");
    git(
        repo.path(),
        &[
            "mv",
            "spec/assurance/MP-961-gate.md",
            "spec/assurance/MP-961-renamed.md",
        ],
    );
    let path = repo.path().join("spec/assurance/MP-961-renamed.md");
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::write(
        &path,
        text.replace("threshold: 0.8", "threshold: 0.1")
            .replace("MP-961-gate.md", "MP-961-renamed.md"),
    )
    .unwrap();
    commit_all(repo.path(), "rename and loosen the gate");

    let (_, payload, _) = verdict(repo.path(), "MP-961");
    assert!(
        reasons(&payload).contains(&"definition_changed_without_version_bump".to_owned()),
        "{payload}"
    );
}

/// `measurement.verify` reads the work tree, so an uncommitted edit to a
/// stored collection or to the plan's decision rule is caught as surely as a
/// committed one.
///
/// Provenance: PLAT-985
#[trace("FR-108-AC-9")]
#[test]
fn tc_985_111_uncommitted_work_tree_tampering_is_caught() {
    let repo = tempfile::tempdir().unwrap();
    init_with_plan(repo.path(), "MP-961-gate.md");
    record(repo.path(), "2.json", "2026-09-01T00:00:00Z");
    commit_all(repo.path(), "record the pass");

    rewrite(repo.path(), "verify-rerun-pass", |collection| {
        collection["environment"]["runner"] = json!("edited, not committed");
    });
    let plan_path = repo.path().join("spec/assurance/MP-961-gate.md");
    let plan_text = std::fs::read_to_string(&plan_path).unwrap();
    std::fs::write(
        &plan_path,
        plan_text.replace("threshold: 0.8", "threshold: 0.1"),
    )
    .unwrap();

    let (status, payload, _) = verdict(repo.path(), "MP-961");
    assert_eq!(status, Some(1));
    let reasons = reasons(&payload);
    assert!(
        reasons.contains(&"collection_edited".to_owned()),
        "{payload}"
    );
    assert!(
        reasons.contains(&"definition_changed_without_version_bump".to_owned()),
        "{payload}"
    );
}

/// No false positive: an honestly recorded, committed run, a new
/// uncommitted intake, and a committed plan edit that does bump
/// `definition_version` raise none of the tamper reasons.
///
/// Provenance: PLAT-985
#[trace("FR-108-AC-9")]
#[test]
fn tc_985_112_honest_history_raises_no_tamper_reason() {
    let repo = tempfile::tempdir().unwrap();
    init_with_plan(repo.path(), "MP-961-gate.md");
    record(repo.path(), "1.json", "2026-09-01T00:00:00Z");
    commit_all(repo.path(), "first run");
    record(repo.path(), "2.json", "2026-09-02T00:00:00Z");
    let plan_path = repo.path().join("spec/assurance/MP-961-gate.md");
    let plan_text = std::fs::read_to_string(&plan_path).unwrap();
    std::fs::write(
        &plan_path,
        plan_text
            .replace("threshold: 0.8", "threshold: 0.7")
            .replace("gate.pass-rate-v1", "gate.pass-rate-v2"),
    )
    .unwrap();
    git(repo.path(), &["add", "spec/assurance"]);
    git(
        repo.path(),
        &["commit", "--quiet", "-m", "a genuine version bump"],
    );

    let (_, payload, stderr) = verdict(repo.path(), "MP-961");
    let reasons = reasons(&payload);
    for tamper in [
        "collection_deleted",
        "collection_edited",
        "definition_changed_without_version_bump",
        "definition_history_unreadable",
    ] {
        assert!(
            !reasons.contains(&tamper.to_owned()),
            "{tamper}: {payload} {stderr}"
        );
    }
}

const PLAN: &str = "spec/assurance/MP-961-gate.md";
const OPEN: &str = "definition_history_unreadable";

/// Commit the fixture plan with `from` replaced by `to`, then the plan as it
/// was, then one run. The work tree is honest; one earlier revision is not.
fn repo_with_an_earlier_plan(from: &str, to: &str) -> tempfile::TempDir {
    let repo = tempfile::tempdir().unwrap();
    init_with_plan(repo.path(), "MP-961-gate.md");
    let path = repo.path().join(PLAN);
    let honest = std::fs::read_to_string(&path).unwrap();
    let earlier = honest.replace(from, to);
    assert_ne!(earlier, honest, "the fixture still holds {from:?}");
    std::fs::write(&path, earlier).unwrap();
    commit_all(repo.path(), "the earlier revision");
    std::fs::write(&path, honest).unwrap();
    commit_all(repo.path(), "the plan as it was");
    record(repo.path(), "2.json", "2026-09-01T00:00:00Z");
    commit_all(repo.path(), "record the pass");
    repo
}

/// A revision that does not parse, that holds no plan although it names it, or
/// that states an invalid plan: `verify` does not accept, and stderr names the
/// file, the commit and the reason.
///
/// Provenance: PLAT-2808
#[trace("FR-108-AC-26")]
#[test]
fn tc_2808_an_unreadable_plan_revision_is_named_and_leaves_the_question_open() {
    for (from, to, reason) in [
        ("threshold: 0.8", "threshold: [0.1", ""),
        ("---\nid: MP-961", "id: MP-961", "holds no MeasurementPlan"),
        ("estimator: proportion", "estimator: guess", ""),
    ] {
        let repo = repo_with_an_earlier_plan(from, to);
        let (status, payload, stderr) = verdict(repo.path(), "MP-961");
        assert_eq!(status, Some(1), "{to}: {payload}");
        assert_ne!(payload["verdict"], "accept", "{to}");
        assert_eq!(
            reasons(&payload).iter().filter(|r| *r == OPEN).count(),
            1,
            "{to}: {payload}"
        );
        let named = stderr
            .lines()
            .find(|line| line.starts_with("plan revision not read"))
            .unwrap_or_default();
        assert!(
            named.contains(&format!("{PLAN} at commit ")),
            "{to}: {stderr}"
        );
        assert!(named.contains(reason), "{named}");
    }
}

/// In another encoding, the text does not show the name of the plan either, so
/// it cannot be told from another document.
///
/// Provenance: PLAT-2576
#[trace("FR-108-AC-27")]
#[test]
fn a_plan_revision_in_another_encoding_is_named_and_leaves_the_question_open() {
    for encoding in ["utf-16", "latin-1"] {
        let repo = tempfile::tempdir().unwrap();
        init_with_plan(repo.path(), "MP-961-gate.md");
        let path = repo.path().join(PLAN);
        let honest = std::fs::read_to_string(&path).unwrap();
        let loosened = honest.replace("threshold: 0.8", "threshold: 0.1");
        assert_ne!(loosened, honest);
        let earlier: Vec<u8> = if encoding == "utf-16" {
            loosened.encode_utf16().flat_map(u16::to_le_bytes).collect()
        } else {
            [loosened.as_bytes(), b"\ncaf\xe9\n"].concat()
        };
        std::fs::write(&path, earlier).unwrap();
        commit_all(repo.path(), "the earlier revision");
        std::fs::write(&path, honest).unwrap();
        commit_all(repo.path(), "the plan as it was");
        record(repo.path(), "2.json", "2026-09-01T00:00:00Z");
        commit_all(repo.path(), "record the pass");

        let (status, payload, stderr) = verdict(repo.path(), "MP-961");
        assert_eq!(status, Some(1), "{encoding}: {payload}");
        assert!(reasons(&payload).contains(&OPEN.to_owned()), "{payload}");
        assert!(stderr.contains("text"), "{encoding}: {stderr}");
    }
}

/// The definition was loosened in a revision with a repeated key. Whether the
/// reader takes the last value or refuses the key, the plan is not accepted.
///
/// Provenance: PLAT-2808
#[trace("FR-108-AC-26")]
#[test]
fn tc_2808_a_plan_revision_with_a_repeated_key_is_never_accepted() {
    let repo = repo_with_an_earlier_plan("threshold: 0.8", "threshold: 0.8\n    threshold: 0.1");
    let (_, payload, _) = verdict(repo.path(), "MP-961");
    assert_ne!(payload["verdict"], "accept", "{payload}");
    let reasons = reasons(&payload);
    assert!(
        reasons.contains(&OPEN.to_owned())
            || reasons.contains(&"definition_changed_without_version_bump".to_owned()),
        "{payload}"
    );
}

/// What is no revision of the plan leaves nothing open: a commit that removed
/// the document, and the template that the document was copied from, although
/// that template does not parse.
///
/// Provenance: PLAT-2808
#[trace("FR-108-AC-26")]
#[test]
fn tc_2808_a_removal_and_a_copied_template_leave_nothing_open() {
    for with_template in [false, true] {
        let repo = tempfile::tempdir().unwrap();
        init_with_plan(repo.path(), "MP-961-gate.md");
        let path = repo.path().join(PLAN);
        let honest = std::fs::read_to_string(&path).unwrap();
        git(repo.path(), &["rm", "--quiet", PLAN]);
        git(repo.path(), &["commit", "--quiet", "-m", "remove the plan"]);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        if with_template {
            let template = honest
                .replace("MP-961", "MP-NNN")
                .replace("threshold: 0.8", "threshold: [");
            std::fs::write(repo.path().join("spec/plan-template.txt"), template).unwrap();
            commit_all(repo.path(), "add a template");
        }
        std::fs::write(&path, &honest).unwrap();
        commit_all(repo.path(), "add the plan again");
        record(repo.path(), "2.json", "2026-09-01T00:00:00Z");
        commit_all(repo.path(), "record the pass");

        let (_, payload, stderr) = verdict(repo.path(), "MP-961");
        assert!(
            !reasons(&payload).contains(&OPEN.to_owned()),
            "template {with_template}: {payload} {stderr}"
        );
        assert!(!stderr.contains("plan revision not read"), "{stderr}");
    }
}

/// A plan deleted and added again, loosened, beside a similar file: git's
/// `--follow` goes on in that file, and the revisions of the plan before the
/// deletion are still compared, also after a later rename.
///
/// Provenance: PLAT-2896
#[trace("FR-108-AC-28")]
#[test]
fn plat_2896_a_plan_added_again_beside_a_similar_file_is_compared_across_the_deletion() {
    for (similar_path, similar_id, renamed) in [
        ("spec/plan-template.txt", "MP-NNN", false),
        ("spec/assurance/MP-962-gate.md", "MP-962", false),
        ("spec/plan-template.txt", "MP-NNN", true),
    ] {
        let repo = tempfile::tempdir().unwrap();
        init_with_plan(repo.path(), "MP-961-gate.md");
        record(repo.path(), "2.json", "2026-09-01T00:00:00Z");
        commit_all(repo.path(), "record the pass");
        let path = repo.path().join(PLAN);
        let honest = std::fs::read_to_string(&path).unwrap();
        let loosened = honest.replace("threshold: 0.8", "threshold: 0.1");
        assert_ne!(loosened, honest);

        git(repo.path(), &["rm", "--quiet", PLAN]);
        git(repo.path(), &["commit", "--quiet", "-m", "remove the plan"]);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(
            repo.path().join(similar_path),
            loosened.replace("MP-961", similar_id),
        )
        .unwrap();
        commit_all(repo.path(), "add a similar file");
        std::fs::write(&path, loosened).unwrap();
        commit_all(repo.path(), "add the plan again, loosened");
        if renamed {
            git(repo.path(), &["mv", PLAN, "spec/assurance/MP-961-moved.md"]);
            commit_all(repo.path(), "rename it");
        }

        let (status, payload, stderr) = verdict(repo.path(), "MP-961");
        assert_eq!(status, Some(1), "{similar_path}: {payload} {stderr}");
        assert!(
            reasons(&payload).contains(&"definition_changed_without_version_bump".to_owned()),
            "{similar_path} renamed {renamed}: {payload} {stderr}"
        );
    }
}

/// A deleted collection that never held a readable plan id cannot be ruled out
/// for any plan: it is named and the verdict stays open.
///
/// Provenance: PLAT-2896
#[trace("FR-108-AC-29")]
#[test]
fn plat_2896_a_deleted_collection_with_no_plan_id_is_named_and_leaves_the_question_open() {
    for committed in [true, false] {
        let repo = tempfile::tempdir().unwrap();
        init_with_plan(repo.path(), "MP-961-gate.md");
        record(repo.path(), "2.json", "2026-09-01T00:00:00Z");
        std::fs::write(stored(repo.path(), "broken"), "not json").unwrap();
        commit_all(repo.path(), "a run and a broken one");
        std::fs::write(stored(repo.path(), "broken"), "still not json").unwrap();
        commit_all(repo.path(), "edit the broken one");

        // While the file is there, the read of the store refuses and names it.
        let refused = quoin(repo.path(), &["measurement", "verify", "--plan", "MP-961"]);
        let stderr = String::from_utf8_lossy(&refused.stderr);
        assert!(!refused.status.success());
        assert!(stderr.contains("broken.json"), "{stderr}");

        std::fs::remove_file(stored(repo.path(), "broken")).unwrap();
        if committed {
            commit_all(repo.path(), "delete it");
        }

        let (status, payload, _) = verdict(repo.path(), "MP-961");
        assert_eq!(status, Some(1), "committed {committed}: {payload}");
        assert_eq!(payload["verdict"], "inconclusive", "{payload}");
        assert!(
            payload["findings"]
                .as_array()
                .unwrap()
                .iter()
                .any(|finding| finding["reason"] == "collection_unattributed"
                    && finding["collectionId"] == "broken"),
            "committed {committed}: {payload}"
        );
    }
}

/// A plan deleted in one commit and added again under another file name in a
/// later one, loosened: git sees no rename, and the earlier revisions are found
/// by the plan's id. A document that only mentions the id is no revision.
///
/// Provenance: PLAT-2896
#[trace("FR-108-AC-28")]
#[test]
fn plat_2896_a_plan_added_again_under_another_file_name_is_compared_across_the_deletion() {
    let repo = tempfile::tempdir().unwrap();
    init_with_plan(repo.path(), "MP-961-gate.md");
    record(repo.path(), "2.json", "2026-09-01T00:00:00Z");
    std::fs::write(
        repo.path().join("spec/assurance/notes.md"),
        "# Notes\n\nSee MP-961.\n",
    )
    .unwrap();
    commit_all(repo.path(), "record the pass");
    let honest = std::fs::read_to_string(repo.path().join(PLAN)).unwrap();
    let loosened = honest.replace("threshold: 0.8", "threshold: 0.1");
    assert_ne!(loosened, honest);

    git(repo.path(), &["rm", "--quiet", PLAN]);
    git(repo.path(), &["commit", "--quiet", "-m", "remove the plan"]);
    std::fs::write(repo.path().join("spec/assurance/MP-961-moved.md"), loosened).unwrap();
    commit_all(repo.path(), "add the plan under another name");

    let (status, payload, stderr) = verdict(repo.path(), "MP-961");
    assert_eq!(status, Some(1), "{payload} {stderr}");
    let reasons = reasons(&payload);
    assert!(
        reasons.contains(&"definition_changed_without_version_bump".to_owned()),
        "{payload} {stderr}"
    );
    assert!(!reasons.contains(&OPEN.to_owned()), "{payload} {stderr}");
}

/// A removed collection with no plan id holds open the plans that were there
/// before the removal. A plan whose id is first committed after it is not held.
///
/// Provenance: PLAT-2896
#[trace("FR-108-AC-29")]
#[test]
fn plat_2896_a_plan_registered_after_the_removal_is_not_held_open() {
    let repo = tempfile::tempdir().unwrap();
    init_with_plan(repo.path(), "MP-961-gate.md");
    std::fs::create_dir_all(repo.path().join(MEASUREMENTS)).unwrap();
    std::fs::write(stored(repo.path(), "broken"), "not json").unwrap();
    commit_all(repo.path(), "a broken run");
    std::fs::remove_file(stored(repo.path(), "broken")).unwrap();
    commit_all(repo.path(), "delete it");

    let unattributed = "collection_unattributed".to_owned();
    let (_, older, stderr) = verdict(repo.path(), "MP-961");
    assert!(reasons(&older).contains(&unattributed), "{older}");
    assert!(stderr.contains("new plan id"), "{stderr}");

    let plan = std::fs::read_to_string(repo.path().join(PLAN)).unwrap();
    std::fs::write(repo.path().join(PLAN), plan.replace("MP-961", "MP-962")).unwrap();
    commit_all(repo.path(), "register the plan under a new id");

    let (_, newer, stderr) = verdict(repo.path(), "MP-962");
    assert!(!reasons(&newer).contains(&unattributed), "{newer} {stderr}");
    assert!(!stderr.contains("new plan id"), "{stderr}");
}

/// The store reads deeper nesting than the reader of historical plan ids does,
/// so a collection that is present can have been edited and still yield none.
///
/// Provenance: PLAT-2896
#[trace("FR-108-AC-29")]
#[test]
fn plat_2896_an_edited_collection_with_no_readable_plan_id_is_named() {
    let repo = tempfile::tempdir().unwrap();
    init_with_plan(repo.path(), "MP-961-gate.md");
    record(repo.path(), "2.json", "2026-09-01T00:00:00Z");
    let id = "verify-rerun-pass";
    rewrite(repo.path(), id, |collection| {
        let mut deep = json!("x");
        for _ in 0..200 {
            deep = json!([deep]);
        }
        collection["environment"]["deep"] = deep;
    });
    commit_all(repo.path(), "a run nested deeply");
    let path = stored(repo.path(), id);
    let edited = std::fs::read_to_string(&path).unwrap() + " ";
    std::fs::write(&path, edited).unwrap();
    commit_all(repo.path(), "edit it");

    let (_, payload, stderr) = verdict(repo.path(), "MP-961");
    assert!(
        reasons(&payload).contains(&"collection_unattributed".to_owned()),
        "{payload} {stderr}"
    );
}
