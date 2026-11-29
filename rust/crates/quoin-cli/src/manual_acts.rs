// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Host admission of the signed manual records (FR-116): an Inspection
//! attestation or a waiver is admitted through the commit that introduced its
//! exact bytes, verified by Engineering Assurance `signature-verify` under the
//! host's allowed-signers file, whose principals are the organization owners.

use std::path::{Component, Path};

use ix_trace_rs::implements;
use quoin_evidence::qualify::manual::{
    AdmittedInspection, AdmittedWaiver, INSPECTION_PROTOCOL, InspectionAttestation, Signed, Signer,
    WAIVER_PROTOCOL, Waiver,
};

use crate::analysis_evidence::{SignatureVerifier, admitted_signer, git, introducing_commit};

/// A repository-relative path that stays inside the repository.
fn relative(path: &str) -> bool {
    !path.is_empty()
        && !path.contains(['\0', '\\', '\n'])
        && Path::new(path)
            .components()
            .all(|component| matches!(component, Component::Normal(_)))
}

fn read<T: serde::de::DeserializeOwned>(
    repo: &str,
    file: &str,
    kind: &str,
) -> Result<(Vec<u8>, T), String> {
    if !relative(file) {
        return Err(format!("{kind} {file} must be a repository-relative path"));
    }
    let bytes = std::fs::read(Path::new(repo).join(file))
        .map_err(|error| format!("cannot read {kind} {file}: {error}"))?;
    let record = serde_json::from_slice(&bytes)
        .map_err(|error| format!("cannot parse {kind} {file}: {error}"))?;
    Ok((bytes, record))
}

fn sign<T>(
    repo: &str,
    file: &str,
    bytes: &[u8],
    verifier: Option<&SignatureVerifier>,
    record: T,
) -> Signed<T> {
    let commit = introducing_commit(repo, &[(file.to_owned(), bytes)]);
    let signer = match (&commit, verifier) {
        (None, _) => {
            Signer::Unavailable("no commit introduced the record with these exact bytes".to_owned())
        }
        (Some(_), None) => Signer::Unavailable("no signature verifier is configured".to_owned()),
        (Some(commit), Some(verifier)) => admitted_signer(repo, commit, verifier),
    };
    Signed {
        file: file.to_owned(),
        commit,
        signer,
        record,
    }
}

/// Whether every material path existed at `performed` and is unchanged at
/// `head`; `None` when that cannot be established.
fn material_unchanged(
    repo: &str,
    performed: &str,
    head: &str,
    material: &[String],
) -> Option<bool> {
    if material.is_empty() {
        return None;
    }
    let mut unchanged = true;
    for path in material {
        if !relative(path) {
            return None;
        }
        // A path absent at the performed revision would compare equal to
        // itself and prove nothing.
        let present = git(repo, &["cat-file", "-e", &format!("{performed}:{path}")]).ok()?;
        if !present.status.success() {
            return None;
        }
        let literal = format!(":(literal){path}");
        let difference = git(
            repo,
            &[
                "diff",
                "--quiet",
                "--no-ext-diff",
                "--no-textconv",
                "--end-of-options",
                performed,
                head,
                "--",
                &literal,
            ],
        )
        .ok()?;
        match difference.status.code() {
            Some(0) => {}
            Some(1) => unchanged = false,
            _ => return None,
        }
    }
    Some(unchanged)
}

/// Read and admit each Inspection attestation.
#[implements("FR-116-AC-2")]
pub(crate) fn inspections(
    repo: &str,
    files: &[String],
    verifier: Option<&SignatureVerifier>,
    selected_head: Option<&str>,
) -> Result<Vec<AdmittedInspection>, String> {
    files
        .iter()
        .map(|file| {
            let (bytes, record): (_, InspectionAttestation) =
                read(repo, file, "inspection attestation")?;
            if record.protocol != INSPECTION_PROTOCOL {
                return Err(format!(
                    "inspection attestation {file} has protocol {:?}, expected {INSPECTION_PROTOCOL}",
                    record.protocol
                ));
            }
            let signed = sign(repo, file, &bytes, verifier, record);
            let material_current = signed
                .record
                .targets
                .iter()
                .map(|target| {
                    material_unchanged(
                        repo,
                        signed.commit.as_deref()?,
                        selected_head?,
                        &target.material,
                    )
                })
                .collect();
            Ok(AdmittedInspection {
                signed,
                material_current,
            })
        })
        .collect()
}

/// Read and admit each waiver.
#[implements("FR-116-AC-17")]
pub(crate) fn waivers(
    repo: &str,
    files: &[String],
    verifier: Option<&SignatureVerifier>,
) -> Result<Vec<AdmittedWaiver>, String> {
    files
        .iter()
        .map(|file| {
            let (bytes, record): (_, Waiver) = read(repo, file, "waiver")?;
            if record.protocol != WAIVER_PROTOCOL {
                return Err(format!(
                    "waiver {file} has protocol {:?}, expected {WAIVER_PROTOCOL}",
                    record.protocol
                ));
            }
            if record.target.id != record.obligation
                || record.approval_ref.is_empty()
                || record.reason.is_empty()
            {
                return Err(format!(
                    "waiver {file} needs a matching target, an approval_ref and a reason"
                ));
            }
            Ok(sign(repo, file, &bytes, verifier, record))
        })
        .collect()
}

#[cfg(all(test, unix))]
#[allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "test fixtures may panic"
)]
mod tests {
    use super::{Signer, inspections, waivers};
    use crate::analysis_evidence::{SignatureVerifier, git};
    use ix_trace_rs::trace;
    use serde_json::json;
    use std::fs;
    use std::path::Path;

    const FILE: &str = "spec/evidence/inspections/a.json";
    const MATERIAL: &str = "ci.yml";

    fn run_git(repo: &Path, arguments: &[&str]) -> String {
        let output = git(repo.to_str().expect("path"), arguments).expect("git runs");
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout)
            .expect("UTF-8")
            .trim()
            .to_owned()
    }

    fn commit(repo: &Path, message: &str) -> String {
        run_git(repo, &["add", "-A", "--", "spec", MATERIAL]);
        run_git(repo, &["commit", "-q", "-m", message]);
        run_git(repo, &["rev-parse", "HEAD"])
    }

    fn repository(record: &serde_json::Value, file: &str) -> (tempfile::TempDir, String) {
        let repo = tempfile::tempdir().expect("repository");
        run_git(repo.path(), &["init", "-q"]);
        run_git(repo.path(), &["config", "user.name", "manual act test"]);
        run_git(repo.path(), &["config", "user.email", "m@example.invalid"]);
        run_git(repo.path(), &["config", "commit.gpgsign", "false"]);
        fs::create_dir_all(repo.path().join(file).parent().expect("parent")).expect("directory");
        fs::write(repo.path().join(file), record.to_string()).expect("record");
        fs::write(repo.path().join(MATERIAL), "before\n").expect("material");
        let head = commit(repo.path(), "add record");
        (repo, head)
    }

    /// A verifier reporting `status` for `commit`, signed by `principal`.
    fn verifier(directory: &Path, commit: &str, status: &str) -> SignatureVerifier {
        let result = json!({
            "protocol": "engineering-assurance.signature-verify-result/v1",
            "kind": "commit",
            "status": status,
            "verified_commit_id": commit,
            "signer": {"mapping": "mapped", "principal": "owner@example.invalid"},
        });
        let executable = directory.join("engineering-assurance");
        quoin_test_support::write_script(
            &executable,
            format!("#!/bin/sh\nif [ \"$1\" = --version ]; then echo 'engineering-assurance 0.10.1'; exit 0; fi\ncat >/dev/null\nprintf '%s\\n' '{result}'\n").as_bytes(),
        )
        .expect("verifier");
        let allowed_signers = directory.join("allowed_signers");
        fs::write(&allowed_signers, "fixture\n").expect("allowed signers");
        SignatureVerifier {
            executable,
            allowed_signers,
            gitsign: None,
        }
    }

    fn attestation() -> serde_json::Value {
        json!({
            "protocol": "quoin.inspection-attestation/v1",
            "targets": [{
                "target": {"source": "s", "document": "d", "id": "FR-1-AC-1", "origin": "criterion"},
                "material": [MATERIAL],
                "questions": [{"id": "Q1", "text": "?", "finding": "pass", "note": ""}],
            }],
            "procedure": "read",
            "recording_tool": {"name": "recorder", "version": "1.0"},
            "ci_not_applicable_reason": "requires-human-judgement",
        })
    }

    #[trace("FR-116-AC-2")]
    #[test]
    fn an_attestation_is_admitted_through_its_introducing_commit_while_material_is_unchanged() {
        let (repo, introduced) = repository(&attestation(), FILE);
        let path = repo.path().to_str().expect("path");
        let keys = tempfile::tempdir().expect("tools");
        let signed = verifier(keys.path(), &introduced, "signed_valid");
        let read = |head: &str| {
            inspections(path, &[FILE.to_owned()], Some(&signed), Some(head))
                .expect("attestation")
                .remove(0)
        };
        let admitted = read(&introduced);
        assert_eq!(admitted.signed.commit.as_deref(), Some(introduced.as_str()));
        assert_eq!(
            admitted.signed.signer,
            Signer::Admitted {
                actor: "owner@example.invalid".to_owned(),
                admission_ref: format!("signed-commit:{introduced}"),
            }
        );
        assert_eq!(admitted.material_current, [Some(true)]);

        fs::write(repo.path().join(MATERIAL), "after\n").expect("material");
        let changed = commit(repo.path(), "change material");
        assert_eq!(read(&changed).material_current, [Some(false)]);

        // Edited bytes were introduced by no commit.
        let mut edited = attestation();
        edited["procedure"] = json!("rewritten");
        fs::write(repo.path().join(FILE), edited.to_string()).expect("edit");
        assert!(matches!(
            read(&changed).signed.signer,
            Signer::Unavailable(_)
        ));
    }

    #[trace("FR-116-AC-17")]
    #[test]
    fn a_waiver_without_an_admitted_signature_admits_nobody() {
        let waiver = json!({
            "protocol": "quoin.waiver/v1",
            "obligation": "FR-1-AC-1",
            "target": {"source": "s", "document": "d", "id": "FR-1-AC-1", "origin": "criterion"},
            "approval_ref": "APR-1",
            "reason": "later",
        });
        let file = "spec/evidence/waivers/w.json";
        let (repo, introduced) = repository(&waiver, file);
        let path = repo.path().to_str().expect("path");
        let tools = tempfile::tempdir().expect("tools");
        let unsigned = verifier(tools.path(), &introduced, "unsigned");
        for configured in [Some(&unsigned), None] {
            let admitted = waivers(path, &[file.to_owned()], configured).expect("waiver");
            assert!(matches!(admitted[0].signer, Signer::Unavailable(_)));
        }
        assert!(waivers(path, &["../w.json".to_owned()], None).is_err());
    }
}
