// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Where the trust in signed responses comes from, and which trust decision
//! covers which attestation protocol.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

use std::fs;
use std::path::Path;

use ix_trace_rs::trace;
use quoin_evidence::types::TrustDecision;
use serde_json::json;

use super::{
    SignatureVerifier, git, host_observations, protected_allowed_signers_with_api,
    signed_responses, staged_enrollments,
};
use crate::signed_response::fixture::{OWNER, person};

/// Finds a valid owner signature on every commit.
const VERIFIER: &str = r#"#!/bin/sh
if [ "$1" = --version ]; then echo 'engineering-assurance 0.10.1'; exit 0; fi
cat >/dev/null
echo '{"protocol":"engineering-assurance.signature-verify-result/v1","kind":"commit","status":"signed_valid","signer":{"mapping":"mapped","principal":"owner@example.invalid"}}'
"#;

fn run_git(repo: &Path, arguments: &[&str]) -> String {
    let output = git(repo.to_str().unwrap(), arguments).unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

fn repository() -> tempfile::TempDir {
    let repo = tempfile::tempdir().unwrap();
    run_git(repo.path(), &["init", "-q", "-b", "main"]);
    run_git(repo.path(), &["config", "user.name", "trust test"]);
    run_git(repo.path(), &["config", "user.email", "t@example.invalid"]);
    run_git(repo.path(), &["config", "commit.gpgsign", "false"]);
    repo
}

fn commit(repo: &Path, subject: &str) -> String {
    run_git(repo, &["add", "-A"]);
    run_git(repo, &["commit", "-q", "-m", subject]);
    run_git(repo, &["rev-parse", "HEAD"])
}

fn protected(repo: &Path, tip: &str) -> (tempfile::TempDir, std::path::PathBuf) {
    let repo = repo.to_str().unwrap();
    protected_allowed_signers_with_api(repo, "agent-ix/quoin", "main", |path| {
        Ok(if path.ends_with("/branches/main") {
            json!({"protected": true, "commit": {"sha": tip}})
        } else {
            json!({"default_branch": "main"})
        })
    })
    .unwrap()
}

#[trace("FR-116-AC-30")]
#[test]
fn enrollments_come_from_the_protected_commit_and_never_from_a_branch() {
    let repo = repository();
    let path = repo.path();
    let trusted = path.join(".engineering-assurance");
    fs::create_dir_all(trusted.join("signet/old")).unwrap();
    fs::write(trusted.join("allowed_signers"), "fixture\n").unwrap();
    for name in ["owner.json", "README.md", "old/nested.json"] {
        fs::write(trusted.join("signet").join(name), name).unwrap();
    }
    let tip = commit(path, "enroll");
    run_git(path, &["checkout", "-q", "-b", "pr"]);
    fs::write(trusted.join("signet/mallory.json"), "mallory").unwrap();
    fs::write(trusted.join("signet/owner.json"), "mallory").unwrap();
    commit(path, "enroll another");
    fs::write(trusted.join("signet/uncommitted.json"), "mallory").unwrap();

    let (directory, _) = protected(path, &tip);
    let files = staged_enrollments(directory.path()).unwrap();
    let [only] = files.as_slice() else {
        panic!("{files:?}");
    };
    assert_eq!(fs::read_to_string(only).unwrap(), "owner.json");
    drop(directory);
    assert!(!only.exists(), "the staged copy is removed");

    // A repository without enrollments is read as before.
    fs::remove_dir_all(trusted.join("signet")).unwrap();
    let without = commit(path, "no enrollment");
    let (directory, _) = protected(path, &without);
    assert!(staged_enrollments(directory.path()).unwrap().is_empty());
}

#[trace("FR-116-AC-29", "FR-116-AC-30")]
#[test]
fn a_named_enrollment_needs_a_trusted_signers_file_beside_it() {
    let directory = tempfile::tempdir().unwrap();
    let file = |name: &str, bytes: &[u8]| {
        let path = directory.path().join(name);
        fs::write(&path, bytes).unwrap();
        path
    };
    let owner = person(OWNER);
    let enrollment = file("owner.json", &owner.signer.enrollment_file().unwrap());
    let named = [enrollment.to_str().unwrap().to_owned()];
    let verifier = |staged| SignatureVerifier {
        executable: directory.path().join("engineering-assurance"),
        allowed_signers: file("allowed_signers", b"fixture\n"),
        gitsign: None,
        staged,
    };
    let error = |named: &[String], verifier: Option<&SignatureVerifier>| {
        signed_responses(named, verifier, None)
            .err()
            .expect("refused")
    };
    assert!(signed_responses(&[], None, None).unwrap().is_none());
    assert!(error(&named, None).contains("needs --engineering-assurance and --allowed-signers"));
    let stage = tempfile::tempdir().unwrap();
    assert!(error(&named, Some(&verifier(Some(stage)))).contains("are exclusive"));
    let plain = verifier(None);
    assert!(
        signed_responses(&named, Some(&plain), None)
            .unwrap()
            .is_some()
    );
    let relative = ["owner.json".to_owned()];
    assert!(error(&relative, Some(&plain)).contains("must be an absolute path"));
    let absent = directory.path().join("absent.json");
    let absent = [absent.to_str().unwrap().to_owned()];
    assert!(error(&absent, Some(&plain)).contains("is not a readable file"));
    let twice = [named[0].clone(), named[0].clone()];
    assert!(error(&twice, Some(&plain)).contains("repeats the principal and key"));
}

fn decision(id: &str, contract: &str, day: u8) -> TrustDecision {
    let context = json!({
        "name": "recorder", "version": "1.0", "configuration": "c",
        "validationCorpus": "v", "inputContract": contract, "environment": "e",
    });
    serde_json::from_value(json!({
        "schemaVersion": 1,
        "id": id,
        "use": {
            "id": "qualify-inspection-act",
            "intendedFunction": "record findings",
            "permittedDecisions": ["qualify-inspection-act"],
        },
        "decision": "relied-upon",
        "acceptedContext": context,
        "observedContext": context,
        "revalidateOn": [
            "producer-version", "configuration", "validation-corpus",
            "input-contract", "environment",
        ],
        "validationEvidence": [{"id": "V-1", "reference": "evidence/v-1"}],
        "limitations": [],
        "owner": "owner",
        "decidedAt": format!("2026-01-{day:02}T00:00:00Z"),
    }))
    .unwrap()
}

/// The latest decision that covers a protocol governs it, so a later one for
/// the other protocol takes nothing away.
#[trace("FR-116-AC-37")]
#[test]
fn each_attestation_protocol_has_its_own_governing_decision() {
    let repo = repository();
    let tools = tempfile::tempdir().unwrap();
    let executable = tools.path().join("engineering-assurance");
    quoin_test_support::write_script(&executable, VERIFIER.as_bytes()).unwrap();
    let allowed_signers = tools.path().join("allowed_signers");
    fs::write(&allowed_signers, "fixture\n").unwrap();
    let verifier = SignatureVerifier {
        executable,
        allowed_signers,
        gitsign: None,
        staged: None,
    };
    let path = repo.path().to_str().unwrap();
    let governing = |added: TrustDecision| {
        let mut store = quoin_evidence::DiskEvidence::new(repo.path());
        quoin_evidence::store::write_trust_decision(&mut store, &added).unwrap();
        commit(repo.path(), "decide");
        let host = host_observations(path, &[], Some(&verifier)).unwrap();
        let name = |decision: &TrustDecision| decision.id.as_str().to_owned();
        let first = host
            .act_reliance
            .iter()
            .find(|decision| decision.r#use.id == "qualify-inspection-act");
        (
            first.map(name),
            host.signed_inspection_reliance.as_ref().map(name),
        )
    };
    let ids = |first: Option<&str>, signed: Option<&str>| {
        (first.map(str::to_owned), signed.map(str::to_owned))
    };
    assert_eq!(
        governing(decision("ETD-1", "quoin.inspection-attestation/v1", 1)),
        ids(Some("ETD-1"), None)
    );
    assert_eq!(
        governing(decision("ETD-2", "quoin.inspection-attestation/v2", 2)),
        ids(Some("ETD-1"), Some("ETD-2"))
    );
    assert_eq!(
        governing(decision("ETD-3", "the review checklist", 3)),
        ids(Some("ETD-3"), Some("ETD-3"))
    );
    // Two that cover one protocol at one instant are ambiguous for it alone.
    assert_eq!(
        governing(decision("ETD-4", "quoin.inspection-attestation/v2", 3)),
        ids(Some("ETD-3"), None)
    );
}
