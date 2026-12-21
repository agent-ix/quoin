// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Signing and verifying an exported submission bundle with a real OpenSSH
//! key (FR-263).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

use std::path::{Path, PathBuf};
use std::process::Command;

use ix_trace_rs::trace;
use quoin_export_sign::{NAMESPACE, SignError, SignRequest, paths_for, sign, verify};

fn run(program: &str, directory: &Path, arguments: &[&str]) -> String {
    let output = Command::new(program)
        .current_dir(directory)
        .args(arguments)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .expect("runs");
    assert!(
        output.status.success(),
        "{program} {arguments:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

const REPORT: &str = r#"{"documents":[
  {"id":"DOS-PKG","kind":"submission-package","path":"dossier/DOS-PKG.md","status":"incomplete",
   "gaps":[{"gap_kind":"client_item_unconfirmed","subject":"3","detail":"CI-1 is provided by the client and is not checked here"}]},
  {"id":"DOS-SRS","kind":"srs","path":"dossier/DOS-SRS.md","status":"complete","gaps":[]}
]}"#;

struct Fixture {
    _dir: tempfile::TempDir,
    repo: PathBuf,
    bundle: PathBuf,
    key: PathBuf,
    signers: PathBuf,
}

fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    std::fs::create_dir_all(repo.join("submissions")).unwrap();
    run("git", &repo, &["init", "-q", "-b", "main"]);
    std::fs::write(
        repo.join("submissions/example.yaml"),
        "title: Example submission\nbundleId: SUB-EX\n",
    )
    .unwrap();
    run("git", &repo, &["add", "-A"]);
    run(
        "git",
        &repo,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-q",
            "-m",
            "profile",
        ],
    );
    let bundle = dir.path().join("submission.pdf");
    std::fs::write(&bundle, b"%PDF-1.7 synthetic bundle\n").unwrap();
    let key = dir.path().join("signer");
    run(
        "ssh-keygen",
        dir.path(),
        &[
            "-q",
            "-t",
            "ed25519",
            "-N",
            "",
            "-C",
            "ada",
            "-f",
            key.to_str().unwrap(),
        ],
    );
    let public = std::fs::read_to_string(dir.path().join("signer.pub")).unwrap();
    let signers = dir.path().join("allowed_signers");
    std::fs::write(
        &signers,
        format!("ada@example.invalid namespaces=\"{NAMESPACE}\" {public}"),
    )
    .unwrap();
    Fixture {
        _dir: dir,
        repo,
        bundle,
        key,
        signers,
    }
}

fn request<'a>(fixture: &'a Fixture, accept: &'a [String]) -> SignRequest<'a> {
    SignRequest {
        repo: &fixture.repo,
        bundle: &fixture.bundle,
        source_rev: "HEAD",
        profile: "submissions/example.yaml",
        report: REPORT,
        accept,
        signer: "ada@example.invalid",
        key: &fixture.key,
    }
}

#[test]
#[trace("FR-263-AC-2")]
fn signing_refuses_while_an_unconfirmed_item_is_not_accepted() {
    let fixture = fixture();
    let error = sign(&request(&fixture, &[])).unwrap_err();
    assert_eq!(error, SignError::Unconfirmed("3:CI-1".to_owned()));
    let (manifest, signature) = paths_for(&fixture.bundle);
    assert!(!manifest.exists() && !signature.exists());
    let wrong = ["3:CI-9".to_owned()];
    assert!(matches!(
        sign(&request(&fixture, &wrong)).unwrap_err(),
        SignError::BadInput(_)
    ));
}

#[test]
#[trace("FR-263-AC-1", "FR-263-AC-3")]
fn a_signed_bundle_verifies_with_signer_commit_and_profile() {
    let fixture = fixture();
    let accept = ["3:CI-1".to_owned()];
    let signed = sign(&request(&fixture, &accept)).unwrap();
    assert_eq!(signed.content.accepted_items.len(), 1);
    assert_eq!(signed.content.profile.path, "submissions/example.yaml");
    let head = run("git", &fixture.repo, &["rev-parse", "HEAD"]);
    assert_eq!(signed.content.source_commit, head);
    let result = verify(&fixture.bundle, &fixture.signers, Some(&fixture.repo)).unwrap();
    assert_eq!(result.status, "verified", "{}", result.signature_detail);
    assert!(result.signature_valid);
    assert!(result.changed.is_empty());
    assert_eq!(result.manifest.signer, "ada@example.invalid");
}

#[test]
#[trace("FR-263-AC-4")]
fn a_changed_bundle_or_manifest_does_not_verify() {
    let fixture = fixture();
    let accept = ["3:CI-1".to_owned()];
    sign(&request(&fixture, &accept)).unwrap();
    std::fs::write(&fixture.bundle, b"%PDF-1.7 altered bundle\n").unwrap();
    let result = verify(&fixture.bundle, &fixture.signers, None).unwrap();
    assert_eq!(result.status, "not_verified");
    assert!(result.signature_valid);
    assert_eq!(result.changed, ["bundle"]);

    let (manifest, _) = paths_for(&fixture.bundle);
    let text = std::fs::read_to_string(&manifest).unwrap();
    std::fs::write(&manifest, text.replace("CI-1", "CI-2")).unwrap();
    let result = verify(&fixture.bundle, &fixture.signers, None).unwrap();
    assert!(!result.signature_valid);
    assert_eq!(result.status, "not_verified");
}

#[test]
#[trace("FR-263-AC-5")]
fn a_signer_not_on_the_list_does_not_verify_and_outputs_are_never_overwritten() {
    let fixture = fixture();
    let accept = ["3:CI-1".to_owned()];
    sign(&request(&fixture, &accept)).unwrap();
    let other = fixture.signers.with_file_name("other_signers");
    std::fs::write(&other, "").unwrap();
    let result = verify(&fixture.bundle, &other, None).unwrap();
    assert!(!result.signature_valid);
    assert!(matches!(
        sign(&request(&fixture, &accept)).unwrap_err(),
        SignError::Exists(_)
    ));
}
