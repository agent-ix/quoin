// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Build a frozen release-assurance package handoff from release outputs.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Component, Path, PathBuf};

use base64::Engine as _;
use ix_trace_rs::implements;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tempfile::Builder;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use crate::Result;

const REQUEST_PROTOCOL: &str = "quoin.release-assurance-handoff-request/v1";
const PREPARE_PROTOCOL: &str = "engineering-assurance.assurance-package-prepare-request/v1";
const EVIDENCE_SET_PROTOCOL: &str = "engineering-assurance.evidence-set/v1";
const SUBJECT_PROTOCOL: &str = "engineering-assurance.software-subject/v1";
const REPORT_PROTOCOL: &str = "quoin.assurance-report-request/v1";
const MAX_FILE_BYTES: u64 = 134_217_728;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct HandoffRequest {
    protocol: String,
    version: u32,
    tag: String,
    source_revision: String,
    workflow_run_id: String,
    workflow_run_attempt: String,
    release_checkout: PathBuf,
    release_artifacts: PathBuf,
    evidence_dir: PathBuf,
    normal_suite_evidence_dir: PathBuf,
    protected_base: PathBuf,
    output_directory: PathBuf,
    report_request_path: PathBuf,
    prepare_request_path: PathBuf,
    renderer_executable: PathBuf,
    verify_policy_path: PathBuf,
    trusted_root_path: PathBuf,
}

#[derive(Clone)]
struct Member {
    path: String,
    kind: &'static str,
    digest: String,
    producer: &'static str,
}

#[derive(Clone)]
struct Software {
    id: String,
    name: String,
    version: String,
    artifact_name: String,
    digest: String,
    source_revision: String,
}

fn read(path: &Path) -> Result<Vec<u8>> {
    let metadata = fs::symlink_metadata(path).map_err(|error| {
        format!(
            "release_handoff_input_unreadable:{}:{error}",
            path.display()
        )
    })?;
    if !metadata.file_type().is_file() || metadata.len() > MAX_FILE_BYTES {
        return Err(format!("release_handoff_input_invalid:{}", path.display()));
    }
    fs::read(path).map_err(|error| {
        format!(
            "release_handoff_input_unreadable:{}:{error}",
            path.display()
        )
    })
}

fn digest(bytes: &[u8]) -> String {
    let mut hash = Sha256::new();
    hash.update(bytes);
    format!("{:x}", hash.finalize())
}

fn canonical_directory(path: &Path, name: &str) -> Result<PathBuf> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| format!("release_handoff_{name}_invalid:{error}"))?;
    if !metadata.file_type().is_dir() {
        return Err(format!("release_handoff_{name}_invalid"));
    }
    fs::canonicalize(path).map_err(|error| format!("release_handoff_{name}_invalid:{error}"))
}

fn relative_member(path: &Path) -> Result<String> {
    if path.components().any(|component| {
        matches!(
            component,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        )
    }) {
        return Err("release_handoff_member_path_invalid".to_owned());
    }
    let text = path
        .to_str()
        .ok_or_else(|| "release_handoff_member_path_invalid".to_owned())?
        .replace('\\', "/");
    if text.is_empty() || text.starts_with('/') {
        return Err("release_handoff_member_path_invalid".to_owned());
    }
    Ok(text)
}

fn protected_path(root: &Path, relative: &Path) -> Result<PathBuf> {
    if relative.is_absolute()
        || relative.components().any(|component| {
            matches!(
                component,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
    {
        return Err("release_handoff_protected_path_invalid".to_owned());
    }
    let path = fs::canonicalize(root.join(relative))
        .map_err(|error| format!("release_handoff_protected_path_invalid:{error}"))?;
    if !path.starts_with(root) {
        return Err("release_handoff_protected_path_invalid".to_owned());
    }
    Ok(path)
}

fn copy_tree(
    source: &Path,
    destination: &Path,
    prefix: &str,
    producer: &'static str,
    members: &mut Vec<Member>,
) -> Result<()> {
    let mut entries = fs::read_dir(source)
        .map_err(|error| {
            format!(
                "release_handoff_tree_unreadable:{}:{error}",
                source.display()
            )
        })?
        .map(|entry| entry.map_err(|error| format!("release_handoff_tree_unreadable:{error}")))
        .collect::<Result<Vec<_>>>()?;
    entries.sort_by_key(std::fs::DirEntry::file_name);
    for entry in entries {
        let source_path = entry.path();
        let metadata = fs::symlink_metadata(&source_path).map_err(|error| {
            format!(
                "release_handoff_input_unreadable:{}:{error}",
                source_path.display()
            )
        })?;
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| "release_handoff_member_path_invalid".to_owned())?;
        let relative = relative_member(Path::new(prefix).join(&name).as_path())?;
        let destination_path = destination.join(&name);
        if metadata.file_type().is_symlink() {
            return Err(format!("release_handoff_symlink_refused:{relative}"));
        }
        if metadata.file_type().is_dir() {
            fs::create_dir(&destination_path)
                .map_err(|error| format!("release_handoff_output_unwritable:{error}"))?;
            copy_tree(
                &source_path,
                &destination_path,
                &relative,
                producer,
                members,
            )?;
        } else if metadata.file_type().is_file() {
            let bytes = read(&source_path)?;
            fs::write(&destination_path, &bytes)
                .map_err(|error| format!("release_handoff_output_unwritable:{error}"))?;
            members.push(Member {
                path: relative,
                kind: "evidence",
                digest: digest(&bytes),
                producer,
            });
        } else {
            return Err(format!("release_handoff_special_file_refused:{relative}"));
        }
    }
    Ok(())
}

fn artifact_subjects(
    release_artifacts: &Path,
    package: &Path,
    tag: &str,
    source_revision: &str,
    members: &mut Vec<Member>,
) -> Result<Vec<Software>> {
    let manifest_path = release_artifacts.join("quoin-update-manifest.json");
    let manifest: Value = serde_json::from_slice(&read(&manifest_path)?)
        .map_err(|error| format!("release_handoff_release_manifest_invalid:{error}"))?;
    if manifest.get("schema_version").and_then(Value::as_u64) != Some(2)
        || manifest.get("version").and_then(Value::as_str) != tag.strip_prefix('v')
    {
        return Err("release_handoff_release_manifest_invalid".to_owned());
    }
    let artifacts = manifest
        .get("artifacts")
        .and_then(Value::as_array)
        .ok_or_else(|| "release_handoff_release_manifest_invalid".to_owned())?;
    let mut software = Vec::new();
    let mut allowed_assets = BTreeSet::new();
    for row in artifacts {
        let target = row
            .get("target")
            .and_then(Value::as_str)
            .ok_or_else(|| "release_handoff_release_manifest_invalid".to_owned())?;
        let artifact_name = row
            .get("asset")
            .and_then(Value::as_str)
            .ok_or_else(|| "release_handoff_release_manifest_invalid".to_owned())?;
        if !matches!(
            target,
            "x86_64-unknown-linux-gnu"
                | "aarch64-unknown-linux-gnu"
                | "aarch64-apple-darwin"
                | "x86_64-pc-windows-msvc"
        ) || !allowed_assets.insert(artifact_name.to_owned())
        {
            return Err("release_handoff_release_manifest_invalid".to_owned());
        }
        let bytes = read(&release_artifacts.join(artifact_name))?;
        let destination = package.join("software").join(artifact_name);
        fs::write(&destination, &bytes)
            .map_err(|error| format!("release_handoff_output_unwritable:{error}"))?;
        let id = match target {
            "x86_64-unknown-linux-gnu" => "quoin-linux-x86_64",
            "aarch64-unknown-linux-gnu" => "quoin-linux-aarch64",
            "aarch64-apple-darwin" => "quoin-macos-aarch64",
            "x86_64-pc-windows-msvc" => "quoin-windows-x86_64",
            _ => return Err("release_handoff_release_manifest_invalid".to_owned()),
        };
        software.push(Software {
            id: id.to_owned(),
            name: "Quoin".to_owned(),
            version: tag.trim_start_matches('v').to_owned(),
            artifact_name: artifact_name.to_owned(),
            digest: digest(&bytes),
            source_revision: source_revision.to_owned(),
        });
        members.push(Member {
            path: format!("software/{artifact_name}"),
            kind: "software_archive",
            digest: digest(&bytes),
            producer: "native-build",
        });
    }
    if allowed_assets.len() != 4 {
        return Err("release_handoff_release_manifest_invalid".to_owned());
    }

    let version = tag.trim_start_matches('v');
    for target in ["x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu"] {
        let artifact_name = format!("quoin-selftest-runner-v{version}-{target}.tar.gz");
        let bytes = read(&release_artifacts.join(&artifact_name))?;
        fs::write(package.join("software").join(&artifact_name), &bytes)
            .map_err(|error| format!("release_handoff_output_unwritable:{error}"))?;
        software.push(Software {
            id: match target {
                "x86_64-unknown-linux-gnu" => "quoin-selftest-linux-x86_64",
                "aarch64-unknown-linux-gnu" => "quoin-selftest-linux-aarch64",
                _ => return Err("release_handoff_release_manifest_invalid".to_owned()),
            }
            .to_owned(),
            name: "Quoin self-test runner".to_owned(),
            version: version.to_owned(),
            artifact_name: artifact_name.clone(),
            digest: digest(&bytes),
            source_revision: source_revision.to_owned(),
        });
        members.push(Member {
            path: format!("software/{artifact_name}"),
            kind: "software_archive",
            digest: digest(&bytes),
            producer: "native-build",
        });
    }
    let mut expected_files = BTreeSet::from(["quoin-update-manifest.json".to_owned()]);
    expected_files.extend(allowed_assets);
    expected_files.extend(
        software
            .iter()
            .filter(|item| item.name.contains("self-test"))
            .map(|item| item.artifact_name.clone()),
    );
    let mut observed_files = BTreeSet::new();
    for entry in fs::read_dir(release_artifacts)
        .map_err(|error| format!("release_handoff_release_artifacts_invalid:{error}"))?
    {
        let entry =
            entry.map_err(|error| format!("release_handoff_release_artifacts_invalid:{error}"))?;
        let metadata = fs::symlink_metadata(entry.path())
            .map_err(|error| format!("release_handoff_release_artifacts_invalid:{error}"))?;
        if !metadata.file_type().is_file() || metadata.file_type().is_symlink() {
            return Err("release_handoff_release_artifacts_invalid".to_owned());
        }
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| "release_handoff_release_artifacts_invalid".to_owned())?;
        observed_files.insert(name);
    }
    if observed_files != expected_files {
        return Err("release_handoff_release_artifacts_unexpected_members".to_owned());
    }
    let manifest_bytes = read(&manifest_path)?;
    let manifest_name = "evidence/release/quoin-update-manifest.json";
    let manifest_destination = package.join("evidence/release/quoin-update-manifest.json");
    fs::create_dir_all(
        manifest_destination
            .parent()
            .ok_or("release_handoff_output_invalid")?,
    )
    .map_err(|error| format!("release_handoff_output_unwritable:{error}"))?;
    fs::write(&manifest_destination, &manifest_bytes)
        .map_err(|error| format!("release_handoff_output_unwritable:{error}"))?;
    members.push(Member {
        path: manifest_name.to_owned(),
        kind: "evidence",
        digest: digest(&manifest_bytes),
        producer: "native-build",
    });
    Ok(software)
}

fn decode_bundle(bundle: &[u8]) -> Result<Vec<u8>> {
    let value: Value = serde_json::from_slice(bundle)
        .map_err(|error| format!("release_handoff_provenance_bundle_invalid:{error}"))?;
    let encoded = value
        .get("dsseEnvelope")
        .and_then(|envelope| envelope.get("payload"))
        .and_then(Value::as_str)
        .ok_or_else(|| "release_handoff_provenance_bundle_invalid".to_owned())?;
    base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .map_err(|error| format!("release_handoff_provenance_bundle_invalid:{error}"))
}

fn report_inputs(
    evidence_root: &Path,
    software: &[Software],
    tag: &str,
    revision: &str,
    run_id: &str,
) -> Result<Vec<Value>> {
    let mut inputs = Vec::new();
    let mut files = Vec::new();
    collect_files(evidence_root, Path::new(""), &mut files)?;
    for (relative, path) in files {
        let bytes = read(&path)?;
        let relative_text = relative_member(&relative)?;
        let (role, format, subject, activity, platform, identity, relationships) = if relative_text
            == "evidence-set.json"
        {
            ("evidence_set", "json", None, None, None, None, Vec::new())
        } else if relative_text == "suites.md" {
            (
                "suite_declaration",
                "text",
                None,
                None,
                None,
                None,
                Vec::new(),
            )
        } else if relative_text.ends_with(".json")
            && relative_text.starts_with("normal-suite/report-inputs/")
        {
            let record: Value = serde_json::from_slice(&bytes)
                .map_err(|error| format!("release_handoff_run_record_invalid:{error}"))?;
            if record.get("schemaVersion").and_then(Value::as_u64) != Some(1)
                || record.get("suite").and_then(Value::as_str) != Some("SUITE-001")
                || record.get("evidenceKind").and_then(Value::as_str) != Some("test")
            {
                return Err("release_handoff_run_record_invalid".to_owned());
            }
            let activity_id = "quoin-source-suite".to_owned();
            let subject_id = software
                .iter()
                .find(|item| item.name == "Quoin")
                .map(|item| item.id.clone())
                .ok_or_else(|| "release_handoff_subject_invalid".to_owned())?;
            (
                "test_activity",
                "json",
                Some(subject_id),
                Some("source_library"),
                Some("linux-x86_64"),
                Some(run_id.to_owned()),
                vec![json!({"relation":"satisfies_expected","targetId":activity_id})],
            )
        } else if relative_text.ends_with("/evidence.json")
            && relative_text.starts_with("platforms/")
        {
            let platform: Value = serde_json::from_slice(&bytes)
                .map_err(|error| format!("release_handoff_platform_evidence_invalid:{error}"))?;
            if platform.get("protocol").and_then(Value::as_str)
                != Some("quoin.platform-release-evidence/v1")
                || platform.get("tag").and_then(Value::as_str) != Some(tag)
                || platform.get("commit").and_then(Value::as_str) != Some(revision)
            {
                return Err("release_handoff_platform_evidence_invalid".to_owned());
            }
            (
                "platform_evidence",
                "json",
                None,
                None,
                None,
                None,
                Vec::new(),
            )
        } else if relative_text.ends_with(".json") || relative_text.ends_with(".jsonl") {
            (
                "release_evidence",
                "json",
                None,
                None,
                None,
                None,
                Vec::new(),
            )
        } else {
            (
                "release_evidence",
                "text",
                None,
                None,
                None,
                None,
                Vec::new(),
            )
        };
        let mut input = json!({
            "id": format!("input-{}", relative_text.replace('/', "-")),
            "role": role,
            "path": relative_text,
            "sha256": digest(&bytes),
            "format": format,
            "visibility": "public",
            "withheldReason": null,
            "sourceRevision": revision,
            "runIdentity": identity,
            "subjectId": subject,
            "activityKind": activity,
            "platform": platform,
            "relationships": relationships
        });
        if let Some(inputs) = input.as_object_mut() {
            inputs.retain(|_, value| !value.is_null());
        }
        inputs.push(input);
    }
    Ok(inputs)
}

fn collect_files(root: &Path, relative: &Path, output: &mut Vec<(PathBuf, PathBuf)>) -> Result<()> {
    let mut entries = fs::read_dir(root.join(relative))
        .map_err(|error| {
            format!(
                "release_handoff_tree_unreadable:{}:{error}",
                root.join(relative).display()
            )
        })?
        .map(|entry| entry.map_err(|error| format!("release_handoff_tree_unreadable:{error}")))
        .collect::<Result<Vec<_>>>()?;
    entries.sort_by_key(std::fs::DirEntry::file_name);
    for entry in entries {
        let path = relative.join(entry.file_name());
        let metadata = fs::symlink_metadata(entry.path())
            .map_err(|error| format!("release_handoff_tree_unreadable:{error}"))?;
        if metadata.file_type().is_symlink() {
            return Err("release_handoff_symlink_refused".to_owned());
        }
        if metadata.file_type().is_dir() {
            collect_files(root, &path, output)?;
        } else if metadata.file_type().is_file() {
            output.push((path, entry.path()));
        } else {
            return Err("release_handoff_special_file_refused".to_owned());
        }
    }
    Ok(())
}

fn normalize_suite_records(evidence_root: &Path, members: &mut Vec<Member>) -> Result<bool> {
    if !evidence_root.join("runs/SUITE-001").is_dir() {
        return Ok(false);
    }
    let mut files = Vec::new();
    collect_files(evidence_root, Path::new("runs/SUITE-001"), &mut files)?;
    let mut included = false;
    for (relative, source) in files {
        if relative
            .extension()
            .and_then(|extension| extension.to_str())
            != Some("json")
        {
            continue;
        }
        let source_bytes = read(&source)?;
        let Ok(mut record) = serde_json::from_slice::<Value>(&source_bytes) else {
            continue;
        };
        if record.get("schemaVersion").and_then(Value::as_u64) != Some(1)
            || record.get("suite").and_then(Value::as_str) != Some("SUITE-001")
            || record.get("evidenceKind").and_then(Value::as_str) != Some("Unit")
            || record.get("entries").and_then(Value::as_array).is_none()
        {
            continue;
        }
        record["evidenceKind"] = Value::String("test".to_owned());
        let bytes = serde_json::to_vec_pretty(&record)
            .map_err(|error| format!("release_handoff_serialize_failed:{error}"))?;
        let relative = relative
            .strip_prefix("runs/SUITE-001")
            .map_err(|_| "release_handoff_run_record_invalid")?;
        let sidecar = Path::new("normal-suite/report-inputs").join(relative);
        let destination = evidence_root.join(&sidecar);
        fs::create_dir_all(
            destination
                .parent()
                .ok_or("release_handoff_output_invalid")?,
        )
        .map_err(|error| format!("release_handoff_output_unwritable:{error}"))?;
        fs::write(&destination, &bytes)
            .map_err(|error| format!("release_handoff_output_unwritable:{error}"))?;
        members.push(Member {
            path: format!("evidence/{}", relative_member(&sidecar)?),
            kind: "evidence",
            digest: digest(&bytes),
            producer: "release-workflow",
        });
        included = true;
    }
    Ok(included)
}

fn evidence_set(
    software: &[Software],
    members: &[Member],
    policy_path: &str,
    policy_digest: &str,
    root_path: &str,
    root_digest: &str,
    tag: &str,
    run_id: &str,
    attempt: &str,
) -> Result<Value> {
    let producers = [
        ("native-build", "Quoin native release build"),
        ("normal-suite", "Quoin SUITE-001 release test workflow"),
        ("platform-build", "Quoin target build and smoke workflow"),
        ("release-workflow", "Quoin release workflow"),
    ];
    let evidence = members
        .iter()
        .filter(|member| member.kind == "evidence" && member.path != "evidence/evidence-set.json")
        .map(|member| {
            json!({
                "evidenceId": member.path.replace('/', "-"),
                "location": member.path,
                "digest": member.digest,
                "producerId": member.producer,
                "subjects": []
            })
        })
        .collect::<Vec<_>>();
    let subject_values = software
        .iter()
        .map(|subject| {
            json!({
                "protocol": SUBJECT_PROTOCOL,
                "schemaVersion": 1,
                "subjectId": subject.id,
                "name": subject.name,
                "version": subject.version,
                "sourceRevision": subject.source_revision,
                "artifactName": subject.artifact_name,
                "digest": subject.digest
            })
        })
        .collect::<Vec<_>>();
    let created_at = OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .map_err(|error| format!("release_handoff_time_invalid:{error}"))?;
    Ok(json!({
        "protocol": EVIDENCE_SET_PROTOCOL,
        "version": 1,
        "evidenceSetId": format!("quoin-{tag}-run-{run_id}-attempt-{attempt}"),
        "subjects": subject_values,
        "intendedUse": null,
        "scope": format!("Quoin {tag} release archives; retained SUITE-001 source execution, per-target packaged executable smoke and self-test observations, and signed source provenance. The initial pilot excludes Jev from its claim and qualification scope; retained Jev records are evidence only, and no Jev qualification is claimed."),
        "requiredPopulation": ["SUITE-001", "platform-executable-smoke", "linux-packaged-self-test"],
        "evidence": evidence,
        "producers": producers.iter().map(|(id, name)| json!({"producerId":id,"name":name,"version":tag.trim_start_matches('v'),"invocationId":format!("{}:{}", run_id, attempt)})).collect::<Vec<_>>(),
        "policies": [
            {"id":"release-verify-policy","path":policy_path,"digest":policy_digest},
            {"id":"sigstore-trusted-root","path":root_path,"digest":root_digest}
        ],
        "createdAt": created_at
    }))
}

fn verify_policy(policy: &Value, software: &[Software], tag: &str) -> Result<()> {
    let verify = policy
        .get("verify")
        .ok_or_else(|| "release_handoff_verify_policy_invalid".to_owned())?;
    let statements = verify
        .get("signed_statements")
        .and_then(Value::as_array)
        .filter(|statements| statements.len() == 1)
        .ok_or_else(|| "release_handoff_verify_policy_invalid".to_owned())?;
    let statement = statements
        .first()
        .ok_or_else(|| "release_handoff_verify_policy_invalid".to_owned())?;
    let release_signer = &verify["signer"];
    let package_signer = &statement["signer"];
    let release_reference = release_signer["references"]
        .as_array()
        .is_some_and(|references| {
            references
                .iter()
                .any(|reference| reference.as_str() == Some("refs/tags/v0.17.0"))
        });
    let package_reference = package_signer["references"]
        .as_array()
        .is_some_and(|references| {
            references
                .iter()
                .any(|reference| reference.as_str() == Some(format!("refs/tags/{tag}").as_str()))
        });
    if policy.get("protocol").and_then(Value::as_str)
        != Some("engineering-assurance.assurance-package-verify-request/v2")
        || policy.get("version").and_then(Value::as_u64) != Some(2)
        || policy.get("operation").and_then(Value::as_str) != Some("verify")
        || verify["trusted_root_path"] != ".engineering-assurance/trusted-root.json"
        || release_signer["repository"] != "agent-ix/engineering-assurance"
        || release_signer["workflow_path"] != ".github/workflows/release-attestation.yml"
        || release_signer["issuer"] != "https://token.actions.githubusercontent.com"
        || release_signer["transparency"] != "timestamp_only"
        || !release_reference
        || !package_reference
        || package_signer["repository"] != "agent-ix/quoin"
        || package_signer["workflow_path"] != ".github/workflows/native-release-build.yml"
        || package_signer["issuer"] != "https://token.actions.githubusercontent.com"
        || package_signer["transparency"] != "public_log"
        || statement["id"] != "execution-provenance"
        || statement["predicateType"] != "application/vnd.agent-ix.execution-provenance.v2+json"
        || statement["subject"]["softwareSubjects"]
            != Value::Array(software.iter().map(|item| json!(item.id)).collect())
        || verify["required_statement_ids"] != json!(["execution-provenance"])
    {
        return Err("release_handoff_verify_policy_invalid".to_owned());
    }
    let expected = verify["expected_subjects"]
        .as_array()
        .ok_or_else(|| "release_handoff_verify_policy_invalid".to_owned())?;
    if expected.len() != software.len() {
        return Err("release_handoff_verify_policy_subjects_mismatch".to_owned());
    }
    let expected_rows = expected
        .iter()
        .map(|row| {
            Ok((
                row.get("subjectId")
                    .and_then(Value::as_str)
                    .ok_or_else(|| "release_handoff_verify_policy_invalid".to_owned())?,
                row.get("artifactName")
                    .and_then(Value::as_str)
                    .ok_or_else(|| "release_handoff_verify_policy_invalid".to_owned())?,
                row.get("name")
                    .and_then(Value::as_str)
                    .ok_or_else(|| "release_handoff_verify_policy_invalid".to_owned())?,
                row.get("version")
                    .and_then(Value::as_str)
                    .ok_or_else(|| "release_handoff_verify_policy_invalid".to_owned())?,
            ))
        })
        .collect::<Result<BTreeSet<_>>>()?;
    let software_rows = software
        .iter()
        .map(|item| {
            (
                item.id.as_str(),
                item.artifact_name.as_str(),
                item.name.as_str(),
                item.version.as_str(),
            )
        })
        .collect::<BTreeSet<_>>();
    if expected_rows != software_rows {
        return Err("release_handoff_verify_policy_subjects_mismatch".to_owned());
    }
    Ok(())
}

#[implements("FR-186-AC-9")]
fn build(request: &HandoffRequest, stage_handoff: &Path) -> Result<()> {
    let tag_version = request
        .tag
        .strip_prefix('v')
        .ok_or_else(|| "release_handoff_identity_invalid".to_owned())?;
    if request.protocol != REQUEST_PROTOCOL
        || request.version != 1
        || semver::Version::parse(tag_version)
            .map_err(|_| "release_handoff_identity_invalid")?
            .to_string()
            != tag_version
        || tag_version != env!("CARGO_PKG_VERSION")
        || request.source_revision.len() != 40
        || !request
            .source_revision
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit())
        || request
            .workflow_run_id
            .parse::<u64>()
            .ok()
            .filter(|value| *value > 0)
            .is_none()
        || request
            .workflow_run_attempt
            .parse::<u64>()
            .ok()
            .filter(|value| *value > 0)
            .is_none()
    {
        return Err("release_handoff_identity_invalid".to_owned());
    }
    let release_checkout = canonical_directory(&request.release_checkout, "release_checkout")?;
    let release_artifacts = canonical_directory(&request.release_artifacts, "release_artifacts")?;
    let evidence_dir = canonical_directory(&request.evidence_dir, "evidence")?;
    let normal_suite_dir = if request.normal_suite_evidence_dir.is_dir() {
        Some(canonical_directory(
            &request.normal_suite_evidence_dir,
            "normal_suite_evidence",
        )?)
    } else {
        None
    };
    let protected_base = canonical_directory(&request.protected_base, "protected_base")?;
    let renderer = fs::canonicalize(&request.renderer_executable)
        .map_err(|error| format!("release_handoff_renderer_invalid:{error}"))?;
    if !fs::symlink_metadata(&renderer)
        .map_err(|_| "release_handoff_renderer_invalid")?
        .file_type()
        .is_file()
        || renderer.starts_with(&release_checkout)
    {
        return Err("release_handoff_renderer_invalid".to_owned());
    }
    let policy_source = protected_path(&protected_base, &request.verify_policy_path)?;
    let trust_source = protected_path(&protected_base, &request.trusted_root_path)?;
    let policy_bytes = read(&policy_source)?;
    let trust_bytes = read(&trust_source)?;
    let policy: Value = serde_json::from_slice(&policy_bytes)
        .map_err(|error| format!("release_handoff_verify_policy_invalid:{error}"))?;
    let trust: Value = serde_json::from_slice(&trust_bytes)
        .map_err(|error| format!("release_handoff_trusted_root_invalid:{error}"))?;
    if trust.get("mediaType").and_then(Value::as_str).is_none()
        || trust
            .get("tlogs")
            .and_then(Value::as_array)
            .is_none_or(Vec::is_empty)
        || trust
            .get("certificateAuthorities")
            .and_then(Value::as_array)
            .is_none_or(Vec::is_empty)
    {
        return Err("release_handoff_trusted_root_invalid".to_owned());
    }
    if policy["verify"]["trusted_root_path"].as_str() != request.trusted_root_path.to_str() {
        return Err("release_handoff_trusted_root_policy_mismatch".to_owned());
    }

    fs::create_dir_all(stage_handoff.join("package/software"))
        .map_err(|error| format!("release_handoff_output_unwritable:{error}"))?;
    fs::create_dir_all(stage_handoff.join("package/evidence"))
        .map_err(|error| format!("release_handoff_output_unwritable:{error}"))?;
    fs::create_dir_all(stage_handoff.join("package/attestations"))
        .map_err(|error| format!("release_handoff_output_unwritable:{error}"))?;
    fs::create_dir_all(stage_handoff.join("package/policy"))
        .map_err(|error| format!("release_handoff_output_unwritable:{error}"))?;
    let package = stage_handoff.join("package");
    let mut members = Vec::new();
    let software = artifact_subjects(
        &release_artifacts,
        &package,
        &request.tag,
        &request.source_revision,
        &mut members,
    )?;
    copy_tree(
        &evidence_dir,
        &package.join("evidence"),
        "evidence",
        "release-workflow",
        &mut members,
    )?;
    let duplicate_bundle = package.join("evidence/execution-provenance.dsse.json");
    if duplicate_bundle.is_file() {
        fs::remove_file(&duplicate_bundle)
            .map_err(|error| format!("release_handoff_output_unwritable:{error}"))?;
        members.retain(|member| member.path != "evidence/execution-provenance.dsse.json");
    }
    let normal_suite_destination = package.join("evidence/normal-suite");
    fs::create_dir_all(&normal_suite_destination)
        .map_err(|error| format!("release_handoff_output_unwritable:{error}"))?;
    if let Some(normal_suite_dir) = normal_suite_dir {
        copy_tree(
            &normal_suite_dir,
            &normal_suite_destination,
            "evidence/normal-suite",
            "normal-suite",
            &mut members,
        )?;
    } else {
        let absent = br#"{"protocol":"quoin.normal-suite-evidence-status/v1","status":"absent"}
"#;
        fs::write(normal_suite_destination.join("status.json"), absent)
            .map_err(|error| format!("release_handoff_output_unwritable:{error}"))?;
        members.push(Member {
            path: "evidence/normal-suite/status.json".to_owned(),
            kind: "evidence",
            digest: digest(absent),
            producer: "normal-suite",
        });
    }
    let has_suite_report_activity =
        normalize_suite_records(&package.join("evidence"), &mut members)?;

    let bundle_source = evidence_dir.join("execution-provenance.dsse.json");
    let bundle = read(&bundle_source)?;
    let payload = decode_bundle(&bundle)?;
    let payload_value: Value = serde_json::from_slice(&payload)
        .map_err(|error| format!("release_handoff_provenance_payload_invalid:{error}"))?;
    if payload_value.get("predicateType").and_then(Value::as_str)
        != Some("application/vnd.agent-ix.execution-provenance.v2+json")
    {
        return Err("release_handoff_provenance_payload_invalid".to_owned());
    }
    let payload_path = "attestations/execution-provenance.json";
    let bundle_path = "attestations/execution-provenance.sigstore.json";
    fs::write(package.join(payload_path), &payload)
        .map_err(|error| format!("release_handoff_output_unwritable:{error}"))?;
    fs::write(package.join(bundle_path), &bundle)
        .map_err(|error| format!("release_handoff_output_unwritable:{error}"))?;
    members.push(Member {
        path: payload_path.to_owned(),
        kind: "attestation",
        digest: digest(&payload),
        producer: "native-build",
    });
    members.push(Member {
        path: bundle_path.to_owned(),
        kind: "original_bundle",
        digest: digest(&bundle),
        producer: "native-build",
    });

    let policy_member = "policy/assurance-package-verify-request-v2.json";
    let trust_member = "policy/trusted-root.json";
    fs::write(package.join(policy_member), &policy_bytes)
        .map_err(|error| format!("release_handoff_output_unwritable:{error}"))?;
    fs::write(package.join(trust_member), &trust_bytes)
        .map_err(|error| format!("release_handoff_output_unwritable:{error}"))?;
    members.push(Member {
        path: policy_member.to_owned(),
        kind: "policy",
        digest: digest(&policy_bytes),
        producer: "release-workflow",
    });
    members.push(Member {
        path: trust_member.to_owned(),
        kind: "policy",
        digest: digest(&trust_bytes),
        producer: "release-workflow",
    });
    verify_policy(&policy, &software, &request.tag)?;

    let set = evidence_set(
        &software,
        &members,
        policy_member,
        &digest(&policy_bytes),
        trust_member,
        &digest(&trust_bytes),
        &request.tag,
        &request.workflow_run_id,
        &request.workflow_run_attempt,
    )?;
    let evidence_set_bytes = serde_json::to_vec_pretty(&set)
        .map_err(|error| format!("release_handoff_serialize_failed:{error}"))?;
    fs::write(
        package.join("evidence/evidence-set.json"),
        &evidence_set_bytes,
    )
    .map_err(|error| format!("release_handoff_output_unwritable:{error}"))?;
    members.push(Member {
        path: "evidence/evidence-set.json".to_owned(),
        kind: "evidence",
        digest: digest(&evidence_set_bytes),
        producer: "release-workflow",
    });

    let inputs = report_inputs(
        &package.join("evidence"),
        &software,
        &request.tag,
        &request.source_revision,
        &request.workflow_run_id,
    )?;
    let evidence_set_id = set
        .get("evidenceSetId")
        .and_then(Value::as_str)
        .ok_or("release_handoff_evidence_set_invalid")?;
    let subject_rows = software
        .iter()
        .map(|subject| {
            json!({
                "subjectId": subject.id,
                "name": subject.name,
                "version": subject.version,
                "artifactName": subject.artifact_name,
                "sha256": subject.digest,
                "sourceRevision": subject.source_revision
            })
        })
        .collect::<Vec<_>>();
    let first_product = software
        .iter()
        .find(|subject| subject.name == "Quoin")
        .ok_or("release_handoff_subject_invalid")?;
    let report_root = request
        .output_directory
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or("release_handoff_output_invalid")?;
    let expected_population = if has_suite_report_activity {
        json!({
            "declarationId": format!("quoin-{tag_version}-release"),
            "items": [{"itemId":"quoin-source-suite","kind":"test_activity","subjectId":first_product.id}]
        })
    } else {
        Value::Null
    };
    let report_request = json!({
        "protocol": REPORT_PROTOCOL,
        "schemaVersion": 1,
        "operation": "generate",
        "inputRoot": format!("{report_root}/package/evidence"),
        "outputDirectory": format!("{report_root}/package/report"),
        "evidenceSetId": evidence_set_id,
        "scope": set["scope"],
        "subjects": subject_rows,
        "expectedPopulation": expected_population,
        "inputs": inputs,
        "priorManifest": null
    });
    let report_bytes = serde_json::to_vec_pretty(&report_request)
        .map_err(|error| format!("release_handoff_serialize_failed:{error}"))?;
    let report_parent = request
        .report_request_path
        .parent()
        .ok_or("release_handoff_request_path_invalid")?;
    let output_parent = request
        .output_directory
        .parent()
        .ok_or("release_handoff_output_invalid")?;
    let prepare_parent = request
        .prepare_request_path
        .parent()
        .ok_or("release_handoff_request_path_invalid")?;
    if fs::canonicalize(report_parent).ok() != fs::canonicalize(output_parent).ok()
        || fs::canonicalize(prepare_parent).ok() != fs::canonicalize(output_parent).ok()
        || request.report_request_path == request.prepare_request_path
        || fs::symlink_metadata(&request.report_request_path).is_ok()
        || fs::symlink_metadata(&request.prepare_request_path).is_ok()
        || request
            .report_request_path
            .starts_with(&request.output_directory)
        || request
            .prepare_request_path
            .starts_with(&request.output_directory)
    {
        return Err("release_handoff_request_path_invalid".to_owned());
    }

    let expected_members = members
        .iter()
        .map(|member| json!({"path":member.path,"kind":member.kind}))
        .chain([
            json!({"path":"report/index.html","kind":"html_report"}),
            json!({"path":"report/assurance-report.json","kind":"json_report"}),
            json!({"path":"report/assurance-report.md","kind":"markdown_report"}),
            json!({"path":"report/workflow-summary.md","kind":"workflow_summary"}),
            json!({"path":"report/manifest.json","kind":"evidence"}),
        ])
        .collect::<Vec<_>>();
    let first_subject = software
        .iter()
        .find(|subject| subject.name == "Quoin")
        .ok_or("release_handoff_subject_invalid")?;
    let prepare_request = json!({
        "protocol": PREPARE_PROTOCOL,
        "version": 1,
        "operation": "prepare",
        "package_root": request.output_directory.join("package").to_string_lossy(),
        "prepare": {
            "evidenceSetPath": "evidence/evidence-set.json",
            "reportRequestPath": request.report_request_path,
            "reportRequestSha256": digest(&report_bytes),
            "rendererExecutable": renderer,
            "rendererSha256": digest(&read(&renderer)?),
            "releaseCheckout": release_checkout,
            "trustedRootPath": trust_source,
            "signedStatements": [{
                "id": "execution-provenance",
                "payloadPath": payload_path,
                "bundlePath": bundle_path,
                "subjectKind": "sha256",
                "expectedSubject": first_subject.digest,
                "expectedSourceRevision": null,
                "expectedRunInvocationUri": null,
                "signer": {
                    "repository": "agent-ix/quoin",
                    "workflow_path": ".github/workflows/native-release-build.yml",
                    "references": [format!("refs/tags/{}", request.tag)],
                    "issuer": "https://token.actions.githubusercontent.com",
                    "transparency": "public_log"
                }
            }],
            "requiredStatementIds": ["execution-provenance"],
            "expectedMembers": expected_members,
            "attempt": {
                "protocol":"engineering-assurance.verification-attempt/v1",
                "version":1,
                "attemptId":format!("quoin-{tag_version}-{}-attempt-{}", request.workflow_run_id, request.workflow_run_attempt),
                "packageId":format!("quoin-{tag_version}-{}", request.source_revision),
                "kind":"initial",
                "predecessor":null,
                "reason":null,
                "actor":"github-actions",
                "occurredAt":OffsetDateTime::now_utc().format(&Rfc3339).map_err(|error| format!("release_handoff_time_invalid:{error}"))?,
                "predecessorReceipt":null
            }
        }
    });
    let prepare_bytes = serde_json::to_vec_pretty(&prepare_request)
        .map_err(|error| format!("release_handoff_serialize_failed:{error}"))?;
    fs::write(
        stage_handoff.join("package/evidence/evidence-set.json"),
        evidence_set_bytes,
    )
    .map_err(|error| format!("release_handoff_output_unwritable:{error}"))?;
    fs::write(stage_handoff.join("report-request.json"), report_bytes)
        .map_err(|error| format!("release_handoff_output_unwritable:{error}"))?;
    fs::write(stage_handoff.join("prepare-request.json"), prepare_bytes)
        .map_err(|error| format!("release_handoff_output_unwritable:{error}"))?;
    Ok(())
}

#[implements("FR-186-AC-9")]
pub(crate) fn run(request_path: &str) -> Result<()> {
    let request_bytes = read(Path::new(request_path))?;
    let request: HandoffRequest = serde_json::from_slice(&request_bytes)
        .map_err(|error| format!("release_handoff_request_invalid:{error}"))?;
    let output = &request.output_directory;
    let parent = output.parent().ok_or("release_handoff_output_invalid")?;
    let parent = canonical_directory(parent, "output_parent")?;
    let output = parent.join(output.file_name().ok_or("release_handoff_output_invalid")?);
    if fs::symlink_metadata(&output).is_ok() {
        return Err("release_handoff_output_already_exists".to_owned());
    }
    let temporary = Builder::new()
        .prefix("quoin-release-handoff-")
        .tempdir_in(&parent)
        .map_err(|error| format!("release_handoff_output_unwritable:{error}"))?;
    let stage = temporary.path().join("handoff");
    fs::create_dir(&stage).map_err(|error| format!("release_handoff_output_unwritable:{error}"))?;
    let mut staged_request = request;
    staged_request.output_directory = output.clone();
    let build_result = build(&staged_request, &stage);
    if let Err(error) = build_result {
        return Err(error);
    }
    fs::rename(&stage, &output)
        .map_err(|error| format!("release_handoff_output_unwritable:{error}"))?;
    let report_stage = output.join("report-request.json");
    let prepare_stage = output.join("prepare-request.json");
    fs::rename(&report_stage, &staged_request.report_request_path)
        .map_err(|error| format!("release_handoff_request_unwritable:{error}"))?;
    fs::rename(&prepare_stage, &staged_request.prepare_request_path)
        .map_err(|error| format!("release_handoff_request_unwritable:{error}"))?;
    Ok(())
}
