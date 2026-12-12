// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Native producer checks using a committed Lake workspace and the pinned Lean toolchain.

#![allow(
    clippy::expect_used,
    reason = "fixture failures should name the missing input"
)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use ix_trace_rs::trace;
use quoin_evidence::lean_proofs::{
    LEAN_COMMIT, LEAN_VERSION, ProofRejection, ProofReport, ProofResult, ProofUnavailability,
    parse_report,
};
use serde_json::{Value, json};

const FIXTURE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/lean-proofs");

fn git(root: &Path, arguments: &[&str]) -> String {
    let output = Command::new("git")
        .current_dir(root)
        .args([
            "-c",
            "user.name=Lean Proof Test",
            "-c",
            "user.email=lean-fixture@example.invalid",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(arguments)
        .output()
        .expect("execute git in fixture");
    assert!(output.status.success(), "{:?}", output);
    String::from_utf8(output.stdout).expect("fixture Git output is UTF-8")
}

fn fixture(selections: &[Value]) -> tempfile::TempDir {
    let scratch = tempfile::tempdir().expect("temp fixture root");
    let repo = scratch.path().join("repo");
    fs::create_dir(&repo).expect("create fixture repo");
    for source in fs::read_dir(FIXTURE).expect("list pinned fixture") {
        let source = source.expect("open fixture entry");
        fs::copy(source.path(), repo.join(source.file_name())).expect("copy fixture source");
    }
    fs::write(
        repo.join("proof-selection.json"),
        json!({"selections": selections}).to_string(),
    )
    .expect("write the committed selection input");
    git(&repo, &["init", "-q"]);
    commit(&repo);
    scratch
}

fn commit(repo: &Path) -> String {
    git(repo, &["add", "."]);
    git(repo, &["commit", "-qm", "Lean source revision"]);
    git(repo, &["rev-parse", "HEAD"]).trim().to_owned()
}

fn select(name: &str) -> Value {
    json!({
        "path": "Sample.lean",
        "module": "Sample",
        "qualified_name": name,
        "symbol_id": format!("lean:Sample.lean::{name}"),
        "criterion": {"source":"acceptance-criterion", "document":"spec/FR-001.md", "id":"FR-001-AC-1"}
    })
}

fn command(scratch: &Path, toolchain: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_quoin"))
        .args(["observe", "lean-proofs", "--repo"])
        .arg(scratch.join("repo"))
        .arg("--toolchain-dir")
        .arg(toolchain)
        .arg("--selection")
        .arg("proof-selection.json")
        .output()
        .expect("execute producer")
}

fn report(output: &Output, status: i32) -> ProofReport {
    assert_eq!(output.status.code(), Some(status), "{output:?}");
    parse_report(&output.stdout).expect("producer returned a valid proof report")
}

fn observed_toolchain() -> PathBuf {
    std::env::var_os("QUOIN_LEAN_4_36_DIR")
        .map(PathBuf::from)
        .expect("set QUOIN_LEAN_4_36_DIR to the official Lean 4.36.0 distribution root")
}

#[trace("FR-240-AC-5")]
#[test]
fn missing_compiler_produces_an_unavailable_report() {
    let scratch = fixture(&[select("Sample.good")]);
    let output = command(scratch.path(), &scratch.path().join("absent"));
    let result = report(&output, 1);
    assert!(result.toolchain.is_none(), "{result:?}");
    assert_eq!(
        result
            .observations
            .first()
            .expect("one unavailable observation")
            .result,
        ProofResult::Unavailable {
            reason: ProofUnavailability::ToolUnavailable
        }
    );
}

#[trace("FR-240-AC-1", "FR-240-AC-2", "FR-240-AC-3")]
#[test]
#[ignore = "requires the official Lean 4.36.0 toolchain in QUOIN_LEAN_4_36_DIR"]
fn checks_the_exact_theorem_and_retains_transitive_axioms() {
    let expected = [
        ("Sample.good", ProofResult::Checked { axioms: vec![] }),
        (
            "Sample.standardAxioms",
            ProofResult::Checked {
                axioms: vec!["Classical.choice".to_owned(), "propext".to_owned()],
            },
        ),
        (
            "Sample.quotientSound",
            ProofResult::Checked {
                axioms: vec!["Quot.sound".to_owned()],
            },
        ),
        ("Sample.«#x.y»", ProofResult::Checked { axioms: Vec::new() }),
        ("Sample.«foo✝»", ProofResult::Checked { axioms: Vec::new() }),
        ("Sample.directSorry", forbidden("sorryAx")),
        ("Sample.usesImportedSorry", forbidden("sorryAx")),
        ("Sample.custom", forbidden("customPick")),
        ("Sample.usesImportedInductive", forbidden("customPick")),
        (
            "Sample.pretend",
            ProofResult::Rejected {
                reason: ProofRejection::NotTheorem,
                axioms: None,
            },
        ),
        (
            "indirectSorry",
            ProofResult::Rejected {
                reason: ProofRejection::WrongModule,
                axioms: None,
            },
        ),
    ];
    let selections: Vec<_> = expected.iter().map(|(name, _)| select(name)).collect();
    let scratch = fixture(&selections);
    let output = command(scratch.path(), &observed_toolchain());
    let result = report(&output, 1);
    assert_eq!(result.selection_path, "proof-selection.json");
    let toolchain = result.toolchain.expect("toolchain identity was measured");
    assert_eq!(toolchain.version, LEAN_VERSION);
    assert_eq!(toolchain.commit, LEAN_COMMIT);
    assert_eq!(
        result.revision,
        git(&scratch.path().join("repo"), &["rev-parse", "HEAD"]).trim()
    );
    assert_eq!(result.observations.len(), expected.len());
    for (entry, (name, expected)) in result.observations.iter().zip(expected) {
        assert_eq!(entry.selection.qualified_name, name);
        assert_eq!(
            entry.selection.symbol_id,
            format!("lean:Sample.lean::{name}")
        );
        assert_eq!(entry.selection.criterion.id, "FR-001-AC-1");
        assert_eq!(entry.result, expected, "{name}");
    }
}

#[trace("FR-240-AC-2")]
#[test]
#[ignore = "requires the official Lean 4.36.0 toolchain in QUOIN_LEAN_4_36_DIR"]
fn rejects_a_repository_axiom_with_a_pinned_name() {
    let scratch = fixture(&[select("proof")]);
    let repo = scratch.path().join("repo");
    fs::write(
        repo.join("Sample.lean"),
        "prelude\naxiom propext : ∀ p : Prop, p\ntheorem proof (p : Prop) : p := propext p\n",
    )
    .expect("write an axiom with a pinned name");
    let revision = commit(&repo);
    let output = command(scratch.path(), &observed_toolchain());
    let result = report(&output, 1);
    assert_eq!(result.revision, revision);
    assert_eq!(
        result.observations.first().expect("one observation").result,
        ProofResult::Rejected {
            reason: ProofRejection::UntrustedAxiom,
            axioms: Some(vec!["propext".to_owned()]),
        },
    );
}

#[trace("FR-240-AC-3", "FR-240-AC-4", "FR-240-AC-7")]
#[test]
#[ignore = "requires the official Lean 4.36.0 toolchain in QUOIN_LEAN_4_36_DIR"]
fn stale_outputs_are_excluded_and_dirty_sources_are_refused() {
    let scratch = fixture(&[select("Sample.good")]);
    let repo = scratch.path().join("repo");
    let toolchain = observed_toolchain();
    let old = Command::new(toolchain.join("bin/lake"))
        .current_dir(&repo)
        .args(["--no-cache", "-J", "query", "./Sample.lean:olean"])
        .env_remove("LEAN_PATH")
        .env_remove("LEAN_SRC_PATH")
        .output()
        .expect("build valid baseline artifact");
    assert!(old.status.success(), "{old:?}");
    let old_artifact: PathBuf = serde_json::from_slice(&old.stdout).expect("old artifact path");
    assert!(old_artifact.is_file());
    let valid = command(scratch.path(), &toolchain);
    assert!(
        report(&valid, 0)
            .observations
            .first()
            .expect("initial result")
            .result
            .is_checked()
    );

    let source = repo.join("Sample.lean");
    let original = fs::read_to_string(&source).expect("load previous proof");
    fs::write(
        &source,
        original.replace("good : True := trivial", "good : False := by trivial"),
    )
    .expect("break the selected proof");
    let dirty = command(scratch.path(), &toolchain);
    assert_eq!(
        report(&dirty, 1)
            .observations
            .first()
            .expect("dirty result")
            .result,
        ProofResult::Unavailable {
            reason: ProofUnavailability::EnvironmentUnavailable
        }
    );

    let revision = commit(&repo);
    let invalid = command(scratch.path(), &toolchain);
    let checked = report(&invalid, 1);
    assert_eq!(checked.revision, revision);
    assert_eq!(
        checked.observations.first().expect("invalid result").result,
        ProofResult::Rejected {
            reason: ProofRejection::BuildFailed,
            axioms: None
        }
    );
    assert!(
        old_artifact.is_file(),
        "the original valid artifact remains"
    );
}

fn forbidden(axiom: &str) -> ProofResult {
    ProofResult::Rejected {
        reason: ProofRejection::ForbiddenAxiom,
        axioms: Some(vec![axiom.to_owned()]),
    }
}
