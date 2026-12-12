// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Bind manual native-release publication to a completed tag-attestation run (FR-112).

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Read,
    path::{Path, PathBuf},
};

use ix_trace_rs::implements;
use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

type Result<T> = std::result::Result<T, String>;

const EA_TOOLING_TAG: &str = "v0.17.2";

#[derive(Clone, Copy)]
pub(crate) struct RunArguments<'a> {
    pub(crate) run_json_path: &'a str,
    pub(crate) tag_commit_sha_path: &'a str,
    pub(crate) tag: &'a str,
    pub(crate) expected_run_id: &'a str,
    pub(crate) expected_attempt: &'a str,
    pub(crate) repository: &'a str,
    pub(crate) artifact_root: &'a str,
    pub(crate) report_html_path: &'a str,
    pub(crate) expected_workflow_id_path: &'a str,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct WorkflowRun {
    database_id: u64,
    event: String,
    conclusion: String,
    status: String,
    head_branch: String,
    head_sha: String,
    workflow_name: String,
    attempt: u32,
    workflow_database_id: u64,
    path: String,
    #[serde(rename = "api_head_sha")]
    api_head_sha: String,
    #[serde(rename = "api_attempt")]
    api_attempt: u32,
    #[serde(rename = "referenced_workflows")]
    referenced_workflows: Vec<ReferencedWorkflow>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReferencedWorkflow {
    path: String,
    r#ref: String,
    sha: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReleaseContext {
    protocol: String,
    repository: String,
    tag: String,
    commit: String,
    run_id: String,
    run_attempt: String,
    tooling_tag: String,
    package_id: String,
    manifest_sha256: String,
    manifest_signature_sha256: String,
    receipt_sha256: String,
    archive_sha256: String,
    policy_sha256: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct VerificationReceipt {
    protocol: String,
    version: u32,
    package_id: String,
    manifest_digest: String,
    #[serde(rename = "historical")]
    _historical: Option<VerificationOutcome>,
    current: VerificationOutcome,
    checks: Vec<VerificationCheck>,
    required_check_ids: Vec<String>,
    verified_at: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct VerificationCheck {
    check_id: String,
    code: VerificationCheckCode,
    state: VerificationCheckState,
    message: String,
    paths: Vec<String>,
}

#[derive(Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
enum VerificationOutcome {
    Satisfied,
    NegativeOrIncomplete,
    InvalidOrUnavailable,
}

#[derive(Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
enum VerificationCheckState {
    Satisfied,
    Failed,
    Incomplete,
    Unavailable,
    Invalid,
}

#[derive(Clone, Copy, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
enum VerificationCheckCode {
    EvidenceComplete,
    EvidenceIncomplete,
    FactsPassed,
    FactsFailed,
    PolicyRejected,
    DecisionInvalid,
    SubjectVerified,
    SubjectMismatch,
    PackageIntegrityVerified,
    PackageIntegrityFailure,
    TrustEstablished,
    TrustPolicyLoaded,
    TrustUntrusted,
    VerificationUnavailable,
}

struct ExpectedBinding<'a> {
    tag: &'a str,
    repository: &'a str,
    commit: &'a str,
    run_id: &'a str,
    attempt: &'a str,
}

#[implements("FR-112-AC-7")]
pub(crate) fn run(arguments: &RunArguments<'_>) -> Result<()> {
    let RunArguments {
        run_json_path,
        tag_commit_sha_path,
        tag,
        expected_run_id,
        expected_attempt,
        repository,
        artifact_root,
        report_html_path,
        expected_workflow_id_path,
    } = *arguments;
    let run_bytes = read_bounded(run_json_path, 64 * 1024)?;
    let run: WorkflowRun = serde_json::from_slice(&run_bytes)
        .map_err(|_| "release_run_invalid:metadata".to_owned())?;
    let tag_commit = read_bounded(tag_commit_sha_path, 128)?;
    let tag_commit = std::str::from_utf8(&tag_commit)
        .map_err(|_| "release_run_invalid:tag_commit".to_owned())?
        .trim();
    let run_id = expected_run_id
        .parse::<u64>()
        .map_err(|_| "release_run_invalid:run_id".to_owned())?;
    let attempt = expected_attempt
        .parse::<u32>()
        .map_err(|_| "release_run_invalid:attempt".to_owned())?;
    let expected_workflow_id = read_bounded(expected_workflow_id_path, 32)?;
    let expected_workflow_id = std::str::from_utf8(&expected_workflow_id)
        .map_err(|_| "release_run_invalid:workflow_id".to_owned())?
        .trim()
        .parse::<u64>()
        .map_err(|_| "release_run_invalid:workflow_id".to_owned())?;

    if !is_release_tag(tag)
        || run_id == 0
        || attempt == 0
        || run.database_id != run_id
        || run.attempt != attempt
        || run.event != "push"
        || run.status != "completed"
        || run.conclusion != "success"
        || run.workflow_name != "Tag attestation"
        || run.workflow_database_id != expected_workflow_id
        || run.path != ".github/workflows/tag-attestation.yml"
        || run.api_head_sha != run.head_sha
        || run.api_attempt != run.attempt
        || run.head_branch != tag
        || !is_sha256_git_commit(&run.head_sha)
        || run.head_sha != tag_commit
    {
        return Err("release_run_invalid:identity".to_owned());
    }
    validate_referenced_workflows(&run.referenced_workflows, tag, &run.head_sha)?;
    validate_artifacts(
        Path::new(artifact_root),
        &ExpectedBinding {
            tag,
            repository,
            commit: &run.head_sha,
            run_id: expected_run_id,
            attempt: expected_attempt,
        },
        Path::new(report_html_path),
    )?;
    Ok(())
}

#[implements("FR-112-AC-7")]
fn validate_artifacts(
    root: &Path,
    expected: &ExpectedBinding<'_>,
    report_html_path: &Path,
) -> Result<()> {
    let release_root = root.join("release-artifacts");
    let package_root = root.join("sealed-assurance-package");
    let release_files = regular_file_map(&release_root)?;
    let package_files = regular_file_map(&package_root)?;
    let expected_release_files = release_asset_names(expected.tag)?;
    let expected_package_files = BTreeSet::from([
        "manifest.json".to_owned(),
        "package-manifest.sigstore.json".to_owned(),
        "release-assurance-package.tar.gz".to_owned(),
        "release-context.json".to_owned(),
        "release-context.sigstore.json".to_owned(),
        "verification-receipt.json".to_owned(),
    ]);
    if release_files.keys().cloned().collect::<BTreeSet<_>>() != expected_release_files
        || package_files.keys().cloned().collect::<BTreeSet<_>>() != expected_package_files
    {
        return Err("release_run_invalid:artifacts".to_owned());
    }

    let context_path = required_file(&package_files, "release-context.json")?;
    let context_bytes = read_bounded_file(context_path, 64 * 1024)?;
    let context: ReleaseContext = serde_json::from_slice(&context_bytes)
        .map_err(|_| "release_run_invalid:release_context".to_owned())?;
    if context.protocol != "engineering-assurance.release-package-binding/v2"
        || context.repository != expected.repository
        || context.tag != expected.tag
        || context.commit != expected.commit
        || context.run_id != expected.run_id
        || context.run_attempt != expected.attempt
        || context.tooling_tag != EA_TOOLING_TAG
        || context.package_id.is_empty()
        || !is_sha256_digest(&context.policy_sha256)
    {
        return Err("release_run_invalid:release_context".to_owned());
    }
    let manifest_path = required_file(&package_files, "manifest.json")?;
    let manifest_bytes = read_bounded_file(manifest_path, 1024 * 1024)?;
    let archive_path = required_file(&package_files, "release-assurance-package.tar.gz")?;
    if sha256_hex(&manifest_bytes) != context.manifest_sha256
        || digest_file(archive_path)? != context.archive_sha256
    {
        return Err("release_run_invalid:release_context_digest".to_owned());
    }
    let manifest: Value = serde_json::from_slice(&manifest_bytes)
        .map_err(|_| "release_run_invalid:manifest".to_owned())?;
    if manifest.get("protocol").and_then(Value::as_str)
        != Some("engineering-assurance.package-manifest/v1")
        || manifest.get("version").and_then(Value::as_u64) != Some(1)
        || manifest.get("packageId").and_then(Value::as_str) != Some(context.package_id.as_str())
    {
        return Err("release_run_invalid:manifest".to_owned());
    }
    let signature_path = required_file(&package_files, "package-manifest.sigstore.json")?;
    let signature_bytes = read_bounded_file(signature_path, 16 * 1024 * 1024)?;
    let context_signature_path = required_file(&package_files, "release-context.sigstore.json")?;
    let context_signature_bytes = read_bounded_file(context_signature_path, 16 * 1024 * 1024)?;
    let receipt_path = required_file(&package_files, "verification-receipt.json")?;
    let receipt_bytes = read_bounded_file(receipt_path, 1024 * 1024)?;
    if sha256_hex(&signature_bytes) != context.manifest_signature_sha256
        || sha256_hex(&receipt_bytes) != context.receipt_sha256
    {
        return Err("release_run_invalid:release_context_digest".to_owned());
    }
    validate_package_signature(&signature_bytes, &manifest, &context)?;
    validate_context_signature(&context_signature_bytes, &context_bytes, &context)?;
    validate_verification_receipt(&receipt_bytes, &context)?;
    let members = manifest
        .get("members")
        .ok_or_else(|| "release_run_invalid:manifest".to_owned())?;
    validate_release_members(&release_files, members)?;
    extract_report_html(archive_path, report_html_path, members)
}

#[implements("FR-112-AC-7")]
/// Check that the context bundle names the exact context bytes and protocol.
/// The publisher separately verifies its Sigstore signature with GitHub CLI.
fn validate_context_signature(
    bytes: &[u8],
    context_bytes: &[u8],
    context: &ReleaseContext,
) -> Result<()> {
    let bundle: Value = serde_json::from_slice(bytes)
        .map_err(|_| "release_run_invalid:context_signature".to_owned())?;
    if bundle.get("mediaType").and_then(Value::as_str)
        != Some("application/vnd.dev.sigstore.bundle.v0.3+json")
    {
        return Err("release_run_invalid:context_signature".to_owned());
    }
    let envelope = bundle
        .get("dsseEnvelope")
        .ok_or_else(|| "release_run_invalid:context_signature".to_owned())?;
    let signatures = envelope
        .get("signatures")
        .and_then(Value::as_array)
        .filter(|signatures| !signatures.is_empty())
        .ok_or_else(|| "release_run_invalid:context_signature".to_owned())?;
    if envelope.get("payloadType").and_then(Value::as_str) != Some("application/vnd.in-toto+json")
        || signatures.iter().any(|signature| {
            signature
                .get("sig")
                .and_then(Value::as_str)
                .and_then(|encoded| {
                    base64::Engine::decode(&base64::engine::general_purpose::STANDARD, encoded).ok()
                })
                .is_none_or(|decoded| decoded.is_empty())
        })
    {
        return Err("release_run_invalid:context_signature".to_owned());
    }
    let verification_material = bundle
        .get("verificationMaterial")
        .ok_or_else(|| "release_run_invalid:context_signature".to_owned())?;
    let has_certificate = verification_material
        .pointer("/certificate/rawBytes")
        .and_then(Value::as_str)
        .and_then(|encoded| {
            base64::Engine::decode(&base64::engine::general_purpose::STANDARD, encoded).ok()
        })
        .is_some_and(|decoded| !decoded.is_empty());
    let has_transparency_entry = verification_material
        .get("tlogEntries")
        .and_then(Value::as_array)
        .is_some_and(|entries| !entries.is_empty());
    if !has_certificate && !has_transparency_entry {
        return Err("release_run_invalid:context_signature".to_owned());
    }
    let payload = envelope
        .get("payload")
        .and_then(Value::as_str)
        .ok_or_else(|| "release_run_invalid:context_signature".to_owned())?;
    let payload = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, payload)
        .map_err(|_| "release_run_invalid:context_signature".to_owned())?;
    let statement: Value = serde_json::from_slice(&payload)
        .map_err(|_| "release_run_invalid:context_signature".to_owned())?;
    let subject = statement
        .get("subject")
        .and_then(Value::as_array)
        .and_then(|subjects| (subjects.len() == 1).then(|| subjects.first()).flatten())
        .ok_or_else(|| "release_run_invalid:context_signature".to_owned())?;
    if subject.get("name").and_then(Value::as_str) != Some("release-context.json")
        || subject.pointer("/digest/sha256").and_then(Value::as_str)
            != Some(sha256_hex(context_bytes).as_str())
        || statement.get("predicateType").and_then(Value::as_str)
            != Some("https://schemas.agent-ix.ai/attestation/release-assurance-context/v1")
        || statement
            .pointer("/predicate/protocol")
            .and_then(Value::as_str)
            != Some("engineering-assurance.release-context-predicate/v1")
        || context.protocol != "engineering-assurance.release-package-binding/v2"
    {
        return Err("release_run_invalid:context_signature".to_owned());
    }
    Ok(())
}

#[implements("FR-112-AC-7")]
fn validate_referenced_workflows(
    workflows: &[ReferencedWorkflow],
    tag: &str,
    commit: &str,
) -> Result<()> {
    let local_path = format!("agent-ix/quoin/.github/workflows/native-release-build.yml@{commit}");
    let external_path = format!(
        "agent-ix/engineering-assurance/.github/workflows/release-attestation.yml@{EA_TOOLING_TAG}"
    );
    let mut local = false;
    let mut external = false;
    for workflow in workflows {
        if workflow.path == local_path {
            if workflow.r#ref != format!("refs/tags/{tag}") || workflow.sha != commit || local {
                return Err("release_run_invalid:workflow_source".to_owned());
            }
            local = true;
        } else if workflow.path == external_path {
            // This immutable annotated-tag object identifies the reviewed v0.17.2 reusable workflow.
            if workflow.r#ref != format!("refs/tags/{EA_TOOLING_TAG}")
                || workflow.sha != "192296317b5913c9dcfd88f3ae90687318dedb38"
                || external
            {
                return Err("release_run_invalid:workflow_source".to_owned());
            }
            external = true;
        } else {
            return Err("release_run_invalid:workflow_source".to_owned());
        }
    }
    if local && external {
        Ok(())
    } else {
        Err("release_run_invalid:workflow_source".to_owned())
    }
}

/// Bind the Sigstore envelope's DSSE statement to the exact manifest. This is
/// structural validation only; the signature bytes still need independent
/// verification under the publisher's configured trust policy.
#[implements("FR-112-AC-7")]
fn validate_package_signature(
    bytes: &[u8],
    manifest: &Value,
    context: &ReleaseContext,
) -> Result<()> {
    let bundle: Value = serde_json::from_slice(bytes)
        .map_err(|_| "release_run_invalid:package_signature".to_owned())?;
    if bundle.get("mediaType").and_then(Value::as_str)
        != Some("application/vnd.dev.sigstore.bundle.v0.3+json")
    {
        return Err("release_run_invalid:package_signature".to_owned());
    }
    let envelope = bundle
        .get("dsseEnvelope")
        .ok_or_else(|| "release_run_invalid:package_signature".to_owned())?;
    let signatures = envelope
        .get("signatures")
        .and_then(Value::as_array)
        .filter(|signatures| !signatures.is_empty())
        .ok_or_else(|| "release_run_invalid:package_signature".to_owned())?;
    if envelope.get("payloadType").and_then(Value::as_str) != Some("application/vnd.in-toto+json")
        || signatures.iter().any(|signature| {
            signature
                .get("sig")
                .and_then(Value::as_str)
                .and_then(|encoded| {
                    base64::Engine::decode(&base64::engine::general_purpose::STANDARD, encoded).ok()
                })
                .is_none_or(|decoded| decoded.is_empty())
        })
    {
        return Err("release_run_invalid:package_signature".to_owned());
    }
    let verification_material = bundle
        .get("verificationMaterial")
        .ok_or_else(|| "release_run_invalid:package_signature".to_owned())?;
    let has_certificate = verification_material
        .pointer("/certificate/rawBytes")
        .and_then(Value::as_str)
        .and_then(|encoded| {
            base64::Engine::decode(&base64::engine::general_purpose::STANDARD, encoded).ok()
        })
        .is_some_and(|decoded| !decoded.is_empty());
    let has_transparency_entry = verification_material
        .get("tlogEntries")
        .and_then(Value::as_array)
        .is_some_and(|entries| !entries.is_empty());
    if !has_certificate && !has_transparency_entry {
        return Err("release_run_invalid:package_signature".to_owned());
    }
    let payload = envelope
        .get("payload")
        .and_then(Value::as_str)
        .ok_or_else(|| "release_run_invalid:package_signature".to_owned())?;
    let payload = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, payload)
        .map_err(|_| "release_run_invalid:package_signature".to_owned())?;
    let statement: Value = serde_json::from_slice(&payload)
        .map_err(|_| "release_run_invalid:package_signature".to_owned())?;
    let subject = statement
        .get("subject")
        .and_then(Value::as_array)
        .and_then(|subjects| {
            if subjects.len() == 1 {
                subjects.first()
            } else {
                None
            }
        })
        .ok_or_else(|| "release_run_invalid:package_signature".to_owned())?;
    let manifest_sha256 = &context.manifest_sha256;
    if subject.get("name").and_then(Value::as_str) != Some("manifest.json")
        || subject.pointer("/digest/sha256").and_then(Value::as_str)
            != Some(manifest_sha256.as_str())
        || statement
            .pointer("/predicate/protocol")
            .and_then(Value::as_str)
            != Some("engineering-assurance.package-predicate/v1")
        || statement
            .pointer("/predicate/packageId")
            .and_then(Value::as_str)
            != Some(context.package_id.as_str())
        || statement
            .pointer("/predicate/manifestSha256")
            .and_then(Value::as_str)
            != Some(manifest_sha256.as_str())
        || manifest.get("packageId").and_then(Value::as_str) != Some(context.package_id.as_str())
    {
        return Err("release_run_invalid:package_signature".to_owned());
    }
    Ok(())
}

#[implements("FR-112-AC-7")]
fn validate_verification_receipt(bytes: &[u8], context: &ReleaseContext) -> Result<()> {
    let receipt: VerificationReceipt = serde_json::from_slice(bytes)
        .map_err(|_| "release_run_invalid:verification_receipt".to_owned())?;
    if receipt.protocol != "engineering-assurance.verification-receipt/v1"
        || receipt.version != 1
        || receipt.package_id != context.package_id
        || receipt.manifest_digest != context.manifest_sha256
        || receipt.current != VerificationOutcome::Satisfied
        || receipt.verified_at.is_empty()
        || receipt.required_check_ids.is_empty()
    {
        return Err("release_run_invalid:verification_receipt".to_owned());
    }
    let expected_required_checks = BTreeSet::from([
        "package_inventory",
        "frozen_evidence_set",
        "report_consistency",
        "factual_outcomes",
        "subject_identity",
        "producer_attestations",
        "trust_policy",
        "package_signature",
    ]);
    let actual_required_checks = receipt
        .required_check_ids
        .iter()
        .map(String::as_str)
        .collect::<BTreeSet<_>>();
    if actual_required_checks != expected_required_checks {
        return Err("release_run_invalid:verification_receipt".to_owned());
    }
    let mut checks = BTreeMap::new();
    for check in &receipt.checks {
        if check.check_id.is_empty()
            || check.message.is_empty()
            || checks.insert(check.check_id.as_str(), check).is_some()
        {
            return Err("release_run_invalid:verification_receipt".to_owned());
        }
        let code_reports_success = matches!(
            check.code,
            VerificationCheckCode::EvidenceComplete
                | VerificationCheckCode::FactsPassed
                | VerificationCheckCode::SubjectVerified
                | VerificationCheckCode::PackageIntegrityVerified
                | VerificationCheckCode::TrustPolicyLoaded
                | VerificationCheckCode::TrustEstablished
        );
        if code_reports_success != (check.state == VerificationCheckState::Satisfied) {
            return Err("release_run_invalid:verification_receipt".to_owned());
        }
    }
    for required in &receipt.required_check_ids {
        let check = checks
            .get(required.as_str())
            .ok_or_else(|| "release_run_invalid:verification_receipt".to_owned())?;
        if check.state != VerificationCheckState::Satisfied {
            return Err("release_run_invalid:verification_receipt".to_owned());
        }
        let expected_trust_code = match required.as_str() {
            "package_signature" => Some(VerificationCheckCode::TrustEstablished),
            "trust_policy" => Some(VerificationCheckCode::TrustPolicyLoaded),
            _ => None,
        };
        if expected_trust_code.is_some_and(|expected| check.code != expected) {
            return Err("release_run_invalid:verification_receipt".to_owned());
        }
        if required == "package_signature"
            && !check
                .paths
                .iter()
                .any(|path| path == "attestations/package-manifest.sigstore.json")
        {
            return Err("release_run_invalid:verification_receipt".to_owned());
        }
    }
    if !receipt
        .required_check_ids
        .iter()
        .any(|id| id == "package_signature")
    {
        return Err("release_run_invalid:verification_receipt".to_owned());
    }
    Ok(())
}

#[implements("FR-112-AC-7")]
fn validate_release_members(
    release_files: &BTreeMap<String, PathBuf>,
    members: &Value,
) -> Result<()> {
    let members = members
        .as_array()
        .ok_or_else(|| "release_run_invalid:manifest".to_owned())?;
    for (name, path) in release_files {
        let metadata =
            fs::metadata(path).map_err(|_| "release_run_invalid:artifacts".to_owned())?;
        let actual_digest = digest_file(path)?;
        let matches = members.iter().any(|member| {
            member.get("path").and_then(Value::as_str) == Some(format!("software/{name}").as_str())
                && member.get("kind").and_then(Value::as_str) == Some("software_archive")
                && member.get("byteLength").and_then(Value::as_u64) == Some(metadata.len())
                && member.get("digest").and_then(Value::as_str) == Some(actual_digest.as_str())
        });
        if !matches {
            return Err("release_run_invalid:artifact_mismatch".to_owned());
        }
    }
    Ok(())
}

#[implements("FR-112-AC-7")]
fn extract_report_html(archive_path: &Path, output_path: &Path, members: &Value) -> Result<()> {
    use flate2::read::GzDecoder;
    use std::io::Read as _;

    let members = members
        .as_array()
        .ok_or_else(|| "release_run_invalid:manifest".to_owned())?;
    let expected = members
        .iter()
        .filter(|member| {
            member.get("path").and_then(Value::as_str) == Some("report/index.html")
                && member.get("kind").and_then(Value::as_str) == Some("html_report")
        })
        .collect::<Vec<_>>();
    let expected = match expected.as_slice() {
        [member] => *member,
        _ => return Err("release_run_invalid:report".to_owned()),
    };
    let expected_size = expected
        .get("byteLength")
        .and_then(Value::as_u64)
        .filter(|size| *size <= 33 * 1024 * 1024)
        .ok_or_else(|| "release_run_invalid:report".to_owned())?;
    let expected_digest = expected
        .get("digest")
        .and_then(Value::as_str)
        .filter(|digest| is_sha256_digest(digest))
        .ok_or_else(|| "release_run_invalid:report".to_owned())?;
    let decoder = GzDecoder::new(
        fs::File::open(archive_path).map_err(|_| "release_run_invalid:artifacts".to_owned())?,
    );
    let mut archive = tar::Archive::new(decoder);
    let entries = archive
        .entries()
        .map_err(|_| "release_run_invalid:report_archive".to_owned())?;
    let mut found = None;
    for entry in entries {
        let entry = entry.map_err(|_| "release_run_invalid:report_archive".to_owned())?;
        let path = entry
            .path()
            .map_err(|_| "release_run_invalid:report_archive".to_owned())?;
        if path.as_ref() == Path::new("report/index.html") {
            if found.is_some() || !entry.header().entry_type().is_file() {
                return Err("release_run_invalid:report_archive".to_owned());
            }
            if entry.size() != expected_size {
                return Err("release_run_invalid:report_digest".to_owned());
            }
            let mut bytes = Vec::new();
            entry
                .take(expected_size.saturating_add(1))
                .read_to_end(&mut bytes)
                .map_err(|_| "release_run_invalid:report_archive".to_owned())?;
            if u64::try_from(bytes.len()).ok() != Some(expected_size)
                || sha256_hex(&bytes) != expected_digest
            {
                return Err("release_run_invalid:report_digest".to_owned());
            }
            found = Some(bytes);
        }
    }
    let bytes = found.ok_or_else(|| "release_run_invalid:report_missing".to_owned())?;
    let parent = output_path
        .parent()
        .ok_or_else(|| "release_run_invalid:report_output".to_owned())?;
    fs::create_dir_all(parent).map_err(|_| "release_run_invalid:report_output".to_owned())?;
    let mut output = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output_path)
        .map_err(|_| "release_run_invalid:report_output".to_owned())?;
    std::io::Write::write_all(&mut output, &bytes)
        .map_err(|_| "release_run_invalid:report_output".to_owned())
}

#[implements("FR-112-AC-7")]
fn release_asset_names(tag: &str) -> Result<BTreeSet<String>> {
    let version = tag
        .strip_prefix('v')
        .filter(|_| is_release_tag(tag))
        .ok_or_else(|| "release_run_invalid:tag".to_owned())?;
    Ok(BTreeSet::from([
        format!("quoin-v{version}-x86_64-unknown-linux-gnu.tar.gz"),
        format!("quoin-v{version}-aarch64-unknown-linux-gnu.tar.gz"),
        format!("quoin-v{version}-aarch64-apple-darwin.tar.gz"),
        format!("quoin-v{version}-x86_64-pc-windows-msvc.zip"),
        format!("quoin-selftest-runner-v{version}-x86_64-unknown-linux-gnu.tar.gz"),
        format!("quoin-selftest-runner-v{version}-aarch64-unknown-linux-gnu.tar.gz"),
        "quoin-update-manifest.json".to_owned(),
    ]))
}

#[implements("FR-112-AC-7")]
fn is_release_tag(value: &str) -> bool {
    let Some(version) = value.strip_prefix('v') else {
        return false;
    };
    let components = version.split('.').collect::<Vec<_>>();
    components.len() == 3
        && components.iter().all(|component| {
            !component.is_empty()
                && component.bytes().all(|byte| byte.is_ascii_digit())
                && (component == &"0" || !component.starts_with('0'))
        })
}

#[implements("FR-112-AC-7")]
fn regular_file_map(root: &Path) -> Result<BTreeMap<String, PathBuf>> {
    let entries = fs::read_dir(root).map_err(|_| "release_run_invalid:artifacts".to_owned())?;
    let mut files = BTreeMap::new();
    for entry in entries {
        let entry = entry.map_err(|_| "release_run_invalid:artifacts".to_owned())?;
        let kind = entry
            .file_type()
            .map_err(|_| "release_run_invalid:artifacts".to_owned())?;
        if !kind.is_file() {
            return Err("release_run_invalid:artifacts".to_owned());
        }
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| "release_run_invalid:artifacts".to_owned())?;
        if files.insert(name, entry.path()).is_some() {
            return Err("release_run_invalid:artifacts".to_owned());
        }
    }
    Ok(files)
}

fn required_file<'a>(files: &'a BTreeMap<String, PathBuf>, name: &str) -> Result<&'a Path> {
    files
        .get(name)
        .map(PathBuf::as_path)
        .ok_or_else(|| "release_run_invalid:artifacts".to_owned())
}

#[implements("FR-112-AC-7")]
fn digest_file(path: &Path) -> Result<String> {
    let mut file = fs::File::open(path).map_err(|_| "release_run_invalid:artifacts".to_owned())?;
    if file
        .metadata()
        .map_err(|_| "release_run_invalid:artifacts".to_owned())?
        .len()
        > 1024 * 1024 * 1024
    {
        return Err("release_run_invalid:artifact_size".to_owned());
    }
    let mut digest = Sha256::new();
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        let bytes_read = file
            .read(&mut buffer)
            .map_err(|_| "release_run_invalid:artifacts".to_owned())?;
        if bytes_read == 0 {
            break;
        }
        let chunk = buffer
            .get(..bytes_read)
            .ok_or_else(|| "release_run_invalid:artifacts".to_owned())?;
        digest.update(chunk);
    }
    Ok(format!("{:x}", digest.finalize()))
}

#[implements("FR-112-AC-7")]
fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

#[implements("FR-112-AC-7")]
fn is_sha256_digest(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

#[implements("FR-112-AC-7")]
fn read_bounded(path: &str, max_bytes: u64) -> Result<Vec<u8>> {
    let metadata = fs::metadata(Path::new(path))
        .map_err(|_| "release_run_invalid:input_unavailable".to_owned())?;
    if !metadata.is_file() || metadata.len() > max_bytes {
        return Err("release_run_invalid:input_size".to_owned());
    }
    fs::read(path).map_err(|_| "release_run_invalid:input_unavailable".to_owned())
}

#[implements("FR-112-AC-7")]
fn read_bounded_file(path: &Path, max_bytes: u64) -> Result<Vec<u8>> {
    let metadata = fs::metadata(path).map_err(|_| "release_run_invalid:artifacts".to_owned())?;
    if !metadata.is_file() || metadata.len() > max_bytes {
        return Err("release_run_invalid:artifact_size".to_owned());
    }
    fs::read(path).map_err(|_| "release_run_invalid:artifacts".to_owned())
}

#[implements("FR-112-AC-7")]
fn is_sha256_git_commit(value: &str) -> bool {
    value.len() == 40 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}
