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
    target: String,
    version: String,
    artifact_name: String,
    digest: String,
    source_revision: String,
}

struct EvidenceSetInput<'a> {
    package: &'a Path,
    software: &'a [Software],
    members: &'a [Member],
    policy_path: &'a str,
    policy_digest: &'a str,
    root_path: &'a str,
    root_digest: &'a str,
    tag: &'a str,
    run_id: &'a str,
    attempt: &'a str,
}

struct ValidatedHandoff {
    tag_version: String,
    release_checkout: PathBuf,
    release_artifacts: PathBuf,
    evidence_dir: PathBuf,
    normal_suite_dir: Option<PathBuf>,
    renderer: PathBuf,
    policy: Value,
    policy_bytes: Vec<u8>,
    trust_bytes: Vec<u8>,
    trust_source: PathBuf,
}

struct RequestContext<'a> {
    request: &'a HandoffRequest,
    validated: &'a ValidatedHandoff,
    package: &'a Path,
    stage_handoff: &'a Path,
    software: &'a [Software],
    members: &'a [Member],
    set: &'a Value,
    evidence_set_bytes: &'a [u8],
    has_suite_report_activity: bool,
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

#[implements("FR-186-AC-9")]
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
            target: target.to_owned(),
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

    append_self_test_artifacts(
        tag.trim_start_matches('v'),
        release_artifacts,
        package,
        source_revision,
        &mut software,
        members,
    )?;
    validate_release_artifact_members(release_artifacts, &software, &allowed_assets)?;
    let manifest_bytes = read(&manifest_path)?;
    let manifest_name = "evidence/release/quoin-update-manifest.json";
    let manifest_destination = package.join(manifest_name);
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

#[implements("FR-186-AC-9")]
fn append_self_test_artifacts(
    version: &str,
    release_artifacts: &Path,
    package: &Path,
    source_revision: &str,
    software: &mut Vec<Software>,
    members: &mut Vec<Member>,
) -> Result<()> {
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
            target: target.to_owned(),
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
    Ok(())
}

#[implements("FR-186-AC-9")]
fn validate_release_artifact_members(
    release_artifacts: &Path,
    software: &[Software],
    allowed_assets: &BTreeSet<String>,
) -> Result<()> {
    let mut expected_files = BTreeSet::from(["quoin-update-manifest.json".to_owned()]);
    expected_files.extend(allowed_assets.iter().cloned());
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
    Ok(())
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

#[implements("FR-186-AC-9")]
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
        inputs.push(report_input(
            &relative_text,
            &bytes,
            software,
            tag,
            revision,
            run_id,
        )?);
    }
    Ok(inputs)
}

#[implements("FR-186-AC-9")]
fn report_input(
    relative: &str,
    bytes: &[u8],
    software: &[Software],
    tag: &str,
    revision: &str,
    run_id: &str,
) -> Result<Value> {
    let (role, format, subject, activity, platform, identity, relationships) =
        report_input_classification(relative, bytes, software, tag, revision, run_id)?;
    let mut input = json!({
        "id": format!("input-{}", relative.replace('/', "-")),
        "role": role,
        "path": relative,
        "sha256": digest(bytes),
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
    if let Some(fields) = input.as_object_mut() {
        fields.retain(|_, value| !value.is_null());
    }
    Ok(input)
}

type ReportInputClassification = (
    &'static str,
    &'static str,
    Option<String>,
    Option<&'static str>,
    Option<&'static str>,
    Option<String>,
    Vec<Value>,
);

#[implements("FR-186-AC-9")]
fn report_input_classification(
    relative: &str,
    bytes: &[u8],
    software: &[Software],
    tag: &str,
    revision: &str,
    run_id: &str,
) -> Result<ReportInputClassification> {
    if relative == "evidence-set.json" {
        return Ok(("evidence_set", "json", None, None, None, None, Vec::new()));
    }
    if relative == "suites.md" {
        return Ok((
            "suite_declaration",
            "text",
            None,
            None,
            None,
            None,
            Vec::new(),
        ));
    }
    if relative.starts_with("normal-suite/report-inputs/") && has_extension(relative, "json") {
        return classify_run_record(bytes, software, run_id);
    }
    if relative.starts_with("platforms/") && relative.ends_with("/evidence.json") {
        let evidence: Value = serde_json::from_slice(bytes)
            .map_err(|error| format!("release_handoff_platform_evidence_invalid:{error}"))?;
        if evidence.get("protocol").and_then(Value::as_str)
            != Some("quoin.platform-release-evidence/v1")
            || evidence.get("tag").and_then(Value::as_str) != Some(tag)
            || evidence.get("commit").and_then(Value::as_str) != Some(revision)
        {
            return Err("release_handoff_platform_evidence_invalid".to_owned());
        }
        return Ok((
            "platform_evidence",
            "json",
            None,
            None,
            None,
            None,
            Vec::new(),
        ));
    }
    let format = if has_extension(relative, "json") || has_extension(relative, "jsonl") {
        "json"
    } else {
        "text"
    };
    Ok((
        "release_evidence",
        format,
        None,
        None,
        None,
        None,
        Vec::new(),
    ))
}

#[implements("FR-186-AC-9")]
fn classify_run_record(
    bytes: &[u8],
    software: &[Software],
    run_id: &str,
) -> Result<ReportInputClassification> {
    let record: Value = serde_json::from_slice(bytes)
        .map_err(|error| format!("release_handoff_run_record_invalid:{error}"))?;
    if record.get("schemaVersion").and_then(Value::as_u64) != Some(1)
        || record.get("suite").and_then(Value::as_str) != Some("SUITE-001")
        || record.get("evidenceKind").and_then(Value::as_str) != Some("test")
    {
        return Err("release_handoff_run_record_invalid".to_owned());
    }
    let subject = software
        .iter()
        .find(|item| item.name == "Quoin")
        .map(|item| item.id.clone())
        .ok_or_else(|| "release_handoff_subject_invalid".to_owned())?;
    Ok((
        "test_activity",
        "json",
        Some(subject),
        Some("source_library"),
        Some("linux-x86_64"),
        Some(run_id.to_owned()),
        vec![json!({"relation":"satisfies_expected","targetId":"quoin-source-suite"})],
    ))
}

#[implements("FR-186-AC-9")]
fn has_extension(path: &str, expected: &str) -> bool {
    Path::new(path)
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case(expected))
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

#[implements("FR-186-AC-9")]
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
        let version = record.get("schemaVersion").and_then(Value::as_u64);
        if !matches!(version, Some(1 | 3))
            || record.get("suite").and_then(Value::as_str) != Some("SUITE-001")
            || record.get("evidenceKind").and_then(Value::as_str) != Some("Unit")
            || record.get("entries").and_then(Value::as_array).is_none()
        {
            continue;
        }
        let Some(fields) = record.as_object_mut() else {
            continue;
        };
        if let Some(entries) = fields.get_mut("entries").and_then(Value::as_array_mut) {
            for entry in entries.iter_mut().filter_map(Value::as_object_mut) {
                entry.remove("foundInSource");
            }
        }
        fields.insert("evidenceKind".to_owned(), json!("test"));
        // The pinned renderer reads only the form of a run without a source. The
        // original record stays in the package (FR-296).
        fields.insert("schemaVersion".to_owned(), json!(1));
        fields.remove("source");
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

#[implements("FR-186-AC-9")]
fn evidence_set(input: &EvidenceSetInput<'_>) -> Result<Value> {
    let EvidenceSetInput {
        package,
        software,
        members,
        policy_path,
        policy_digest,
        root_path,
        root_digest,
        tag,
        run_id,
        attempt,
    } = input;
    let producers = [
        ("native-build", "Quoin native release build"),
        ("normal-suite", "Quoin SUITE-001 release test workflow"),
        ("platform-build", "Quoin target build and smoke workflow"),
        ("release-workflow", "Quoin release workflow"),
    ];
    let mut evidence = members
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
    let mut required_population = vec!["SUITE-001".to_owned()];
    let payload = read(&package.join("attestations/execution-provenance.json"))?;
    let statement: Value = serde_json::from_slice(&payload)
        .map_err(|error| format!("release_handoff_provenance_payload_invalid:{error}"))?;
    if let Some(runs) = statement
        .pointer("/predicate/runs")
        .and_then(Value::as_array)
        && let Some(run) = runs.iter().find(|run| run["suite"] == "SUITE-001")
        && let Some(path) = run["recordPath"].as_str()
        && path.starts_with("runs/SUITE-001/")
        && let Some(row) = evidence.iter_mut().find(|row| {
            row["location"]
                .as_str()
                .and_then(|location| location.strip_prefix("evidence/"))
                == Some(path)
                && row["digest"] == run["sha256"]
        })
    {
        bind_population_item(
            row,
            "SUITE-001",
            software.iter().filter(|item| item.name == "Quoin"),
        );
    }
    for subject in software.iter().filter(|item| item.name == "Quoin") {
        let id = format!("platform-{}", subject.target);
        let prefix = format!("evidence/platforms/{}", subject.target);
        required_population.push(id.clone());
        let path = format!("{prefix}/evidence.json");
        if let Some(row) = evidence.iter_mut().find(|row| row["location"] == path)
            && platform_observation_matches(input, subject, &prefix, &path)?
        {
            bind_population_item(row, &id, std::iter::once(subject));
        }
    }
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
        "requiredPopulation": required_population,
        "evidence": evidence,
        "producers": producers.iter().map(|(id, name)| json!({"producerId":id,"name":name,"version":tag.trim_start_matches('v'),"invocationId":format!("{}:{}", run_id, attempt)})).collect::<Vec<_>>(),
        "policies": [
            {"id":"release-verify-policy","path":policy_path,"digest":policy_digest},
            {"id":"sigstore-trusted-root","path":root_path,"digest":root_digest}
        ],
        "createdAt": created_at
    }))
}

#[implements("FR-186-AC-9")]
fn bind_population_item<'a>(
    row: &mut Value,
    id: &str,
    subjects: impl Iterator<Item = &'a Software>,
) {
    row["evidenceId"] = json!(id);
    row["subjects"] = Value::Array(
        subjects
            .map(|subject| {
                json!({
                    "subjectId": subject.id,
                    "digest": subject.digest
                })
            })
            .collect(),
    );
}

#[implements("FR-186-AC-9")]
fn platform_observation_matches(
    input: &EvidenceSetInput<'_>,
    subject: &Software,
    prefix: &str,
    path: &str,
) -> Result<bool> {
    let bytes = read(&input.package.join(path))?;
    let observation: Value = serde_json::from_slice(&bytes)
        .map_err(|error| format!("release_handoff_platform_evidence_invalid:{error}"))?;
    let has_retained_digest = |filename: &str, digest: &Value| {
        let path = format!("{prefix}/{filename}");
        input
            .members
            .iter()
            .any(|member| member.path == path && *digest == member.digest)
    };
    Ok(
        observation["protocol"] == "quoin.platform-release-evidence/v1"
            && observation["target"] == subject.target
            && observation["tag"] == input.tag
            && observation["commit"] == subject.source_revision
            && observation["runId"].as_u64() == input.run_id.parse::<u64>().ok()
            && observation["runAttempt"].as_u64() == input.attempt.parse::<u64>().ok()
            && observation["software"]["archive"] == subject.artifact_name
            && observation["software"]["archiveSha256"] == subject.digest
            && observation["smoke"]["status"] == "passed"
            && has_retained_digest("smoke.log", &observation["smoke"]["logSha256"])
            && (!subject.target.ends_with("-linux-gnu")
                || (observation["selfTest"]["status"] == "passed"
                    && has_retained_digest(
                        "selftest.json",
                        &observation["selfTest"]["resultSha256"],
                    ))),
    )
}

#[implements("FR-186-AC-9")]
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
    let release_signer = verify
        .get("signer")
        .ok_or_else(|| "release_handoff_verify_policy_invalid".to_owned())?;
    let package_signer = statement
        .get("signer")
        .ok_or_else(|| "release_handoff_verify_policy_invalid".to_owned())?;
    let release_reference = release_signer
        .get("references")
        .and_then(Value::as_array)
        .is_some_and(|references| {
            references
                .iter()
                .any(|reference| reference.as_str() == Some("refs/tags/v0.21.0"))
        });
    let package_reference = package_signer
        .get("references")
        .and_then(Value::as_array)
        .is_some_and(|references| {
            references
                .iter()
                .any(|reference| reference.as_str() == Some(format!("refs/tags/{tag}").as_str()))
        });
    if policy.get("protocol").and_then(Value::as_str)
        != Some("engineering-assurance.assurance-package-verify-request/v2")
        || policy.get("version").and_then(Value::as_u64) != Some(2)
        || policy.get("operation").and_then(Value::as_str) != Some("verify")
        || verify.get("trusted_root_path").and_then(Value::as_str)
            != Some(".engineering-assurance/trusted-root.json")
        || release_signer.get("repository").and_then(Value::as_str)
            != Some("agent-ix/engineering-assurance")
        || release_signer.get("workflow_path").and_then(Value::as_str)
            != Some(".github/workflows/release-attestation.yml")
        || release_signer.get("issuer").and_then(Value::as_str)
            != Some("https://token.actions.githubusercontent.com")
        || release_signer.get("transparency").and_then(Value::as_str) != Some("timestamp_only")
        || !release_reference
        || !package_reference
        || package_signer.get("repository").and_then(Value::as_str) != Some("agent-ix/quoin")
        || package_signer.get("workflow_path").and_then(Value::as_str)
            != Some(".github/workflows/native-release-build.yml")
        || package_signer.get("issuer").and_then(Value::as_str)
            != Some("https://token.actions.githubusercontent.com")
        || package_signer.get("transparency").and_then(Value::as_str) != Some("public_log")
        || statement.get("id").and_then(Value::as_str) != Some("execution-provenance")
        || statement.get("predicateType").and_then(Value::as_str)
            != Some("application/vnd.agent-ix.execution-provenance.v2+json")
        || statement
            .get("subject")
            .and_then(|subject| subject.get("softwareSubjects"))
            != Some(&Value::Array(
                software.iter().map(|item| json!(item.id)).collect(),
            ))
        || verify.get("required_statement_ids") != Some(&json!(["execution-provenance"]))
    {
        return Err("release_handoff_verify_policy_invalid".to_owned());
    }
    verify_expected_subjects(verify, software)
}

#[implements("FR-186-AC-9")]
fn verify_expected_subjects(verify: &Value, software: &[Software]) -> Result<()> {
    let expected = verify
        .get("expected_subjects")
        .and_then(Value::as_array)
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
fn validate_handoff(request: &HandoffRequest) -> Result<ValidatedHandoff> {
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
            .as_ref()
            .is_none_or(|value| *value == 0)
        || request
            .workflow_run_attempt
            .parse::<u64>()
            .ok()
            .as_ref()
            .is_none_or(|value| *value == 0)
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
    if policy
        .get("verify")
        .and_then(|verify| verify.get("trusted_root_path"))
        .and_then(Value::as_str)
        != request.trusted_root_path.to_str()
    {
        return Err("release_handoff_trusted_root_policy_mismatch".to_owned());
    }

    Ok(ValidatedHandoff {
        tag_version: tag_version.to_owned(),
        release_checkout,
        release_artifacts,
        evidence_dir,
        normal_suite_dir,
        renderer,
        policy,
        policy_bytes,
        trust_bytes,
        trust_source,
    })
}

#[implements("FR-186-AC-9")]
fn stage_evidence_files(
    request: &HandoffRequest,
    package: &Path,
    validated: &ValidatedHandoff,
) -> Result<(Vec<Software>, Vec<Member>, bool)> {
    fs::create_dir_all(package.join("software"))
        .map_err(|error| format!("release_handoff_output_unwritable:{error}"))?;
    fs::create_dir_all(package.join("evidence"))
        .map_err(|error| format!("release_handoff_output_unwritable:{error}"))?;
    fs::create_dir_all(package.join("attestations"))
        .map_err(|error| format!("release_handoff_output_unwritable:{error}"))?;
    fs::create_dir_all(package.join("policy"))
        .map_err(|error| format!("release_handoff_output_unwritable:{error}"))?;
    let mut members = Vec::new();
    let software = artifact_subjects(
        &validated.release_artifacts,
        package,
        &request.tag,
        &request.source_revision,
        &mut members,
    )?;
    copy_tree(
        &validated.evidence_dir,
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
    if let Some(normal_suite_dir) = &validated.normal_suite_dir {
        copy_tree(
            normal_suite_dir,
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

    Ok((software, members, has_suite_report_activity))
}

#[implements("FR-186-AC-9")]
fn stage_attestations(
    request: &HandoffRequest,
    package: &Path,
    validated: &ValidatedHandoff,
    software: &[Software],
    members: &mut Vec<Member>,
) -> Result<()> {
    let bundle = read(
        &validated
            .evidence_dir
            .join("execution-provenance.dsse.json"),
    )?;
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
    fs::write(package.join(policy_member), &validated.policy_bytes)
        .map_err(|error| format!("release_handoff_output_unwritable:{error}"))?;
    fs::write(package.join(trust_member), &validated.trust_bytes)
        .map_err(|error| format!("release_handoff_output_unwritable:{error}"))?;
    members.push(Member {
        path: policy_member.to_owned(),
        kind: "policy",
        digest: digest(&validated.policy_bytes),
        producer: "release-workflow",
    });
    members.push(Member {
        path: trust_member.to_owned(),
        kind: "policy",
        digest: digest(&validated.trust_bytes),
        producer: "release-workflow",
    });
    verify_policy(&validated.policy, software, &request.tag)
}

#[implements("FR-186-AC-9")]
fn write_evidence_set(package: &Path, input: &EvidenceSetInput<'_>) -> Result<(Value, Vec<u8>)> {
    let set = evidence_set(input)?;
    let bytes = serde_json::to_vec_pretty(&set)
        .map_err(|error| format!("release_handoff_serialize_failed:{error}"))?;
    fs::write(package.join("evidence/evidence-set.json"), &bytes)
        .map_err(|error| format!("release_handoff_output_unwritable:{error}"))?;
    Ok((set, bytes))
}

#[implements("FR-186-AC-9")]
fn validate_request_paths(request: &HandoffRequest) -> Result<()> {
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
    Ok(())
}

#[implements("FR-186-AC-9")]
fn report_request(context: &RequestContext<'_>) -> Result<Vec<u8>> {
    let inputs = report_inputs(
        &context.package.join("evidence"),
        context.software,
        &context.request.tag,
        &context.request.source_revision,
        &context.request.workflow_run_id,
    )?;
    let evidence_set_id = context
        .set
        .get("evidenceSetId")
        .and_then(Value::as_str)
        .ok_or("release_handoff_evidence_set_invalid")?;
    let subject_rows = context
        .software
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
    let first_product = context
        .software
        .iter()
        .find(|subject| subject.name == "Quoin")
        .ok_or("release_handoff_subject_invalid")?;
    let report_root = context
        .request
        .output_directory
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or("release_handoff_output_invalid")?;
    let expected_population = if context.has_suite_report_activity {
        json!({
            "declarationId": format!("quoin-{}-release", context.validated.tag_version),
            "items": [{"itemId":"quoin-source-suite","kind":"test_activity","subjectId":first_product.id}]
        })
    } else {
        Value::Null
    };
    let request = json!({
        "protocol": REPORT_PROTOCOL,
        "schemaVersion": 1,
        "operation": "generate",
        "inputRoot": format!("{report_root}/package/evidence"),
        "outputDirectory": format!("{report_root}/package/report"),
        "evidenceSetId": evidence_set_id,
        "scope": context.set.get("scope").ok_or("release_handoff_evidence_set_invalid")?,
        "subjects": subject_rows,
        "expectedPopulation": expected_population,
        "inputs": inputs,
        "priorManifest": null
    });
    serde_json::to_vec_pretty(&request)
        .map_err(|error| format!("release_handoff_serialize_failed:{error}"))
}

#[implements("FR-186-AC-9")]
fn prepare_request(context: &RequestContext<'_>, report_bytes: &[u8]) -> Result<Vec<u8>> {
    let expected_members = context
        .members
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
    let first_subject = context
        .software
        .iter()
        .find(|subject| subject.name == "Quoin")
        .ok_or("release_handoff_subject_invalid")?;
    let renderer = &context.validated.renderer;
    let prepare = json!({
        "protocol": PREPARE_PROTOCOL,
        "version": 1,
        "operation": "prepare",
        "package_root": context.request.output_directory.join("package").to_string_lossy(),
        "prepare": {
            "evidenceSetPath": "evidence/evidence-set.json",
            "reportRequestPath": context.request.report_request_path,
            "reportRequestSha256": digest(report_bytes),
            "rendererExecutable": renderer,
            "rendererSha256": digest(&read(renderer)?),
            "releaseCheckout": context.validated.release_checkout,
            "trustedRootPath": context.validated.trust_source,
            "signedStatements": [{
                "id": "execution-provenance",
                "payloadPath": "attestations/execution-provenance.json",
                "bundlePath": "attestations/execution-provenance.sigstore.json",
                "subjectKind": "sha256",
                "expectedSubject": first_subject.digest,
                "expectedSourceRevision": null,
                "expectedRunInvocationUri": null,
                "signer": {
                    "repository": "agent-ix/quoin",
                    "workflow_path": ".github/workflows/native-release-build.yml",
                    "references": [format!("refs/tags/{}", context.request.tag)],
                    "issuer": "https://token.actions.githubusercontent.com",
                    "transparency": "public_log"
                }
            }],
            "requiredStatementIds": ["execution-provenance"],
            "expectedMembers": expected_members,
            "attempt": {
                "protocol":"engineering-assurance.verification-attempt/v1",
                "version":1,
                "attemptId":format!("quoin-{}-{}-attempt-{}", context.validated.tag_version, context.request.workflow_run_id, context.request.workflow_run_attempt),
                "packageId":format!("quoin-{}-{}", context.validated.tag_version, context.request.source_revision),
                "kind":"initial",
                "predecessor":null,
                "reason":null,
                "actor":"github-actions",
                "occurredAt":OffsetDateTime::now_utc().format(&Rfc3339).map_err(|error| format!("release_handoff_time_invalid:{error}"))?,
                "predecessorReceipt":null
            }
        }
    });
    serde_json::to_vec_pretty(&prepare)
        .map_err(|error| format!("release_handoff_serialize_failed:{error}"))
}

#[implements("FR-186-AC-9")]
fn write_requests(context: &RequestContext<'_>) -> Result<()> {
    validate_request_paths(context.request)?;
    let report_bytes = report_request(context)?;
    let prepare_bytes = prepare_request(context, &report_bytes)?;
    fs::write(
        context
            .stage_handoff
            .join("package/evidence/evidence-set.json"),
        context.evidence_set_bytes,
    )
    .map_err(|error| format!("release_handoff_output_unwritable:{error}"))?;
    fs::write(
        context.stage_handoff.join("report-request.json"),
        report_bytes,
    )
    .map_err(|error| format!("release_handoff_output_unwritable:{error}"))?;
    fs::write(
        context.stage_handoff.join("prepare-request.json"),
        prepare_bytes,
    )
    .map_err(|error| format!("release_handoff_output_unwritable:{error}"))?;
    Ok(())
}

#[implements("FR-186-AC-9")]
fn build(request: &HandoffRequest, stage_handoff: &Path) -> Result<()> {
    let validated = validate_handoff(request)?;
    let package = stage_handoff.join("package");
    let (software, mut members, has_suite_report_activity) =
        stage_evidence_files(request, &package, &validated)?;
    stage_attestations(request, &package, &validated, &software, &mut members)?;
    let policy_member = "policy/assurance-package-verify-request-v2.json";
    let trust_member = "policy/trusted-root.json";
    let policy_digest = digest(&validated.policy_bytes);
    let trust_digest = digest(&validated.trust_bytes);
    let set_input = EvidenceSetInput {
        package: &package,
        software: &software,
        members: &members,
        policy_path: policy_member,
        policy_digest: &policy_digest,
        root_path: trust_member,
        root_digest: &trust_digest,
        tag: &request.tag,
        run_id: &request.workflow_run_id,
        attempt: &request.workflow_run_attempt,
    };
    let (set, evidence_set_bytes) = write_evidence_set(&package, &set_input)?;
    members.push(Member {
        path: "evidence/evidence-set.json".to_owned(),
        kind: "evidence",
        digest: digest(&evidence_set_bytes),
        producer: "release-workflow",
    });
    let context = RequestContext {
        request,
        validated: &validated,
        package: &package,
        stage_handoff,
        software: &software,
        members: &members,
        set: &set,
        evidence_set_bytes: &evidence_set_bytes,
        has_suite_report_activity,
    };
    write_requests(&context)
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
    staged_request.output_directory.clone_from(&output);
    build(&staged_request, &stage)?;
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
