// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Native producer checks using a committed Lake workspace and the pinned Lean toolchain.

#![allow(
    clippy::expect_used,
    reason = "fixture failures should name the missing input"
)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use ix_trace_rs::trace;
use quoin_evidence::lean_proofs::{
    LEAN_COMMIT, LEAN_VERSION, PERMITTED_AXIOMS, ProofRejection, ProofReport, ProofResult,
    parse_report,
};
use quoin_quire::coverage::{LeanManifest, LeanNameComponent};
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
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).expect("fixture Git output is UTF-8")
}

fn fixture(modules: &[&str]) -> tempfile::TempDir {
    let scratch = tempfile::tempdir().expect("temp fixture root");
    let repo = scratch.path().join("repo");
    fs::create_dir(&repo).expect("create fixture repo");
    for source in fs::read_dir(FIXTURE).expect("list pinned fixture") {
        let source = source.expect("open fixture entry");
        fs::copy(source.path(), repo.join(source.file_name())).expect("copy fixture source");
    }
    fs::write(
        repo.join("proof-modules.json"),
        json!({"modules": modules}).to_string(),
    )
    .expect("write the committed module list");
    git(&repo, &["init", "-q"]);
    commit(&repo);
    scratch
}

fn commit(repo: &Path) -> String {
    git(repo, &["add", "."]);
    git(repo, &["commit", "-qm", "Lean source revision"]);
    git(repo, &["rev-parse", "HEAD"]).trim().to_owned()
}

fn command(scratch: &Path, toolchain: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_quoin"))
        .args(["observe", "lean-proofs", "--repo"])
        .arg(scratch.join("repo"))
        .arg("--toolchain-dir")
        .arg(toolchain)
        .args(["--modules", "proof-modules.json"])
        .output()
        .expect("execute producer")
}

fn report(output: &Output, status: i32, scratch: &Path) -> ProofReport<LeanManifest> {
    assert_eq!(output.status.code(), Some(status), "{output:?}");
    let report = parse_report(&output.stdout).expect("producer returned a valid proof report");
    let revision = git(&scratch.join("repo"), &["rev-parse", "HEAD"]);
    ProofReport {
        schema: report.schema,
        modules_path: report.modules_path,
        manifest: LeanManifest::parse(report.manifest.get().as_bytes(), revision.trim())
            .expect("producer emitted the compiler bindings for the fixture commit"),
        results: report.results,
    }
}

fn refused(output: &Output, reason: &str) {
    assert!(!output.status.success(), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains(reason),
        "{output:?}"
    );
}

fn observed_toolchain() -> PathBuf {
    std::env::var_os("QUOIN_LEAN_4_36_DIR")
        .map(PathBuf::from)
        .expect("set QUOIN_LEAN_4_36_DIR to the official Lean 4.36.0 distribution root")
}

#[trace("FR-240-AC-5")]
#[test]
fn missing_compiler_prevents_an_admissible_report() {
    let scratch = fixture(&["Sample"]);
    refused(
        &command(scratch.path(), &scratch.path().join("absent")),
        "lean-proof-toolchain",
    );
}

#[trace("FR-240-AC-1", "FR-240-AC-2", "FR-240-AC-3")]
#[test]
#[cfg_attr(
    not(feature = "release-tools"),
    ignore = "requires the official Lean 4.36.0 toolchain in QUOIN_LEAN_4_36_DIR"
)]
#[expect(
    clippy::panic,
    reason = "unexpected theorem name shapes must show the compiled components"
)]
fn checks_exact_bindings_and_retains_transitive_axioms() {
    let mut expected = BTreeMap::from([
        (
            ("good", "FR-001-AC-1"),
            ProofResult::Checked { axioms: vec![] },
        ),
        (
            ("good", "FR-001-AC-2"),
            ProofResult::Checked { axioms: vec![] },
        ),
        (
            ("standardAxioms", "FR-001-AC-1"),
            ProofResult::Checked {
                axioms: vec!["Classical.choice".to_owned(), "propext".to_owned()],
            },
        ),
        (
            ("quotientSound", "FR-001-AC-1"),
            ProofResult::Checked {
                axioms: vec!["Quot.sound".to_owned()],
            },
        ),
        (
            ("#x.y", "FR-001-AC-1"),
            ProofResult::Checked { axioms: Vec::new() },
        ),
        (
            ("foo✝", "FR-001-AC-1"),
            ProofResult::Checked { axioms: Vec::new() },
        ),
        (("directSorry", "FR-001-AC-1"), forbidden("sorryAx")),
        (("usesImportedSorry", "FR-001-AC-1"), forbidden("sorryAx")),
        (("custom", "FR-001-AC-1"), forbidden("customPick")),
        (
            ("usesImportedInductive", "FR-001-AC-1"),
            forbidden("customPick"),
        ),
        (
            ("usesQuotedAxiom", "FR-001-AC-1"),
            forbidden("Sample.«first\nsecond»"),
        ),
    ]);
    let scratch = fixture(&["Sample", "Empty"]);
    let toolchain = observed_toolchain();
    let output = command(scratch.path(), &toolchain);
    let result = report(&output, 1, scratch.path());
    let published = Command::new(toolchain.join("bin/lake"))
        .current_dir(scratch.path().join("repo"))
        .args([
            "--quiet",
            "exe",
            "@ix-trace-lean/ix-trace-lean",
            "export",
            "--module",
            "Empty",
            "--module",
            "Sample",
        ])
        .env_remove("LEAN_PATH")
        .env_remove("LEAN_SRC_PATH")
        .output()
        .expect("export through the released Lake package");
    assert!(published.status.success(), "{published:?}");
    assert_eq!(
        LeanManifest::parse(&published.stdout, result.manifest.revision())
            .expect("parse the standalone compiler export"),
        result.manifest,
    );
    assert_eq!(result.modules_path, "proof-modules.json");
    assert_eq!(result.manifest.toolchain().version, LEAN_VERSION);
    assert_eq!(result.manifest.toolchain().commit, LEAN_COMMIT);
    let [empty, selected]: &[_; 2] = result
        .manifest
        .modules()
        .try_into()
        .expect("the inventory should contain the two selected modules");
    assert_eq!(empty.module, "Empty");
    assert_eq!(empty.path, "Empty.lean");
    assert_eq!(empty.bindings.as_slice(), &[]);
    assert_eq!(selected.module, "Sample");
    assert_eq!(selected.path, "Sample.lean");
    assert_eq!(result.results.len(), expected.len());
    for (binding, result) in selected.bindings.iter().zip(result.results) {
        let [
            LeanNameComponent::String(namespace),
            LeanNameComponent::String(name),
        ] = binding.theorem.as_slice()
        else {
            panic!("unexpected compiled theorem name: {:?}", binding.theorem);
        };
        assert_eq!(namespace, "Sample");
        assert!(binding.line.is_some());
        assert_eq!(
            Some(result),
            expected.remove(&(name.as_str(), binding.criterion_id.as_str())),
            "{name}"
        );
    }
    assert!(expected.is_empty());
}

#[trace("FR-240-AC-2")]
#[test]
#[cfg_attr(
    not(feature = "release-tools"),
    ignore = "requires the official Lean 4.36.0 toolchain in QUOIN_LEAN_4_36_DIR"
)]
fn rejects_a_repository_axiom_with_a_pinned_name() {
    let scratch = tempfile::tempdir().expect("forged module directory");
    let toolchain = observed_toolchain();
    let source = scratch.path().join("Forged.lean");
    let artifact = scratch.path().join("Forged.olean");
    fs::write(
        source,
        "prelude\naxiom propext : ∀ p : Prop, p\ntheorem proof (p : Prop) : p := propext p\n",
    )
    .expect("write an axiom with a pinned name");
    let run = || {
        let mut command = Command::new(toolchain.join("bin/lean"));
        command
            .current_dir(scratch.path())
            .env("LEAN_SYSROOT", &toolchain)
            .env_remove("LEAN_PATH")
            .env_remove("LEAN_SRC_PATH");
        command
    };
    let build = run()
        .args(["-o", "Forged.olean", "Forged.lean"])
        .output()
        .expect("build the isolated fake axiom fixture");
    assert!(build.status.success(), "{build:?}");
    let output = run()
        .arg("--run")
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/lean_proofs/check.lean"
        ))
        .args(["Forged", r#"[{"kind":"string","value":"proof"}]"#])
        .arg(scratch.path())
        .arg(artifact.canonicalize().expect("check the exact artifact"))
        .args(PERMITTED_AXIOMS)
        .output()
        .expect("inspect the forged module");
    assert!(output.status.success(), "{output:?}");
    let result: Value = serde_json::from_slice(&output.stdout).expect("inspection result");
    assert_eq!(
        result,
        json!({
            "outcome":"inspected", "untrusted_origin":true, "axioms":["propext"]
        })
    );
}

#[trace("FR-240-AC-1", "FR-240-AC-3", "FR-240-AC-4", "FR-240-AC-7")]
#[test]
#[cfg_attr(
    not(feature = "release-tools"),
    ignore = "requires the official Lean 4.36.0 toolchain in QUOIN_LEAN_4_36_DIR"
)]
fn stale_outputs_are_excluded_and_dirty_sources_are_refused() {
    let scratch = fixture(&["Good"]);
    let repo = scratch.path().join("repo");
    let toolchain = observed_toolchain();
    let old = Command::new(toolchain.join("bin/lake"))
        .current_dir(&repo)
        .args(["--quiet", "--no-cache", "-J", "query", "@/+Good:olean"])
        .env_remove("LEAN_PATH")
        .env_remove("LEAN_SRC_PATH")
        .output()
        .expect("build valid baseline artifact");
    assert!(old.status.success(), "{old:?}");
    let old_artifact: PathBuf = serde_json::from_slice(&old.stdout).expect("old artifact path");
    assert!(old_artifact.is_file());
    let valid = command(scratch.path(), &toolchain);
    let checked = report(&valid, 0, scratch.path());
    assert_eq!(checked.results.len(), 2);
    assert!(checked.results.iter().all(ProofResult::is_checked));
    assert!(
        checked
            .manifest
            .modules()
            .first()
            .expect("the selected module")
            .bindings
            .iter()
            .any(|binding| {
                matches!(
                    binding.theorem.as_slice(),
                    [LeanNameComponent::String(namespace), LeanNameComponent::Number(value)]
                    if namespace == "Good" && value == "123"
                )
            })
    );

    let source = repo.join("Good.lean");
    let original = fs::read_to_string(&source).expect("load previous proof");
    fs::write(
        &source,
        original.replace("good : True := trivial", "good : False := by trivial"),
    )
    .expect("break the selected proof");
    refused(&command(scratch.path(), &toolchain), "lean-proof-source");

    commit(&repo);
    refused(&command(scratch.path(), &toolchain), "lean-proof-build");
    assert!(
        old_artifact.is_file(),
        "the original valid artifact remains"
    );
}

#[trace("FR-240-AC-5", "FR-240-AC-7")]
#[test]
#[cfg_attr(
    not(feature = "release-tools"),
    ignore = "requires the official Lean 4.36.0 toolchain in QUOIN_LEAN_4_36_DIR"
)]
fn refuses_an_empty_inventory_and_an_unreviewed_library() {
    let scratch = fixture(&["Empty"]);
    let toolchain = observed_toolchain();
    refused(
        &command(scratch.path(), &toolchain),
        "no formalizes bindings",
    );

    let repo = scratch.path().join("repo");
    let lock = repo.join("lake-manifest.json");
    let mut manifest: Value = serde_json::from_slice(&fs::read(&lock).expect("fixture lock"))
        .expect("parse committed lake manifest");
    *manifest
        .pointer_mut("/packages/0/url")
        .expect("the reviewed package URL") = json!("https://example.invalid/ix-trace-lean");
    fs::write(lock, manifest.to_string()).expect("replace reviewed library origin");
    commit(&repo);
    refused(&command(scratch.path(), &toolchain), "lean-proof-library");
}

fn forbidden(axiom: &str) -> ProofResult {
    ProofResult::Rejected {
        reason: ProofRejection::ForbiddenAxiom,
        axioms: Some(vec![axiom.to_owned()]),
    }
}
