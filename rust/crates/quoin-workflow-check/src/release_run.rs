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
    package_id: String,
    manifest_sha256: String,
    archive_sha256: String,
    policy_sha256: String,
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
        || run.head_branch != tag
        || !is_sha256_git_commit(&run.head_sha)
        || run.head_sha != tag_commit
    {
        return Err("release_run_invalid:identity".to_owned());
    }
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
        "verification-receipt.json".to_owned(),
    ]);
    if release_files.keys().cloned().collect::<BTreeSet<_>>() != expected_release_files
        || package_files.keys().cloned().collect::<BTreeSet<_>>() != expected_package_files
    {
        return Err("release_run_invalid:artifacts".to_owned());
    }

    let context_path = required_file(&package_files, "release-context.json")?;
    let context_bytes =
        fs::read(context_path).map_err(|_| "release_run_invalid:artifacts".to_owned())?;
    let context: ReleaseContext = serde_json::from_slice(&context_bytes)
        .map_err(|_| "release_run_invalid:release_context".to_owned())?;
    if context.protocol != "engineering-assurance.release-package-binding/v1"
        || context.repository != expected.repository
        || context.tag != expected.tag
        || context.commit != expected.commit
        || context.run_id != expected.run_id
        || context.run_attempt != expected.attempt
        || context.package_id.is_empty()
        || !is_sha256_digest(&context.policy_sha256)
    {
        return Err("release_run_invalid:release_context".to_owned());
    }
    let manifest_path = required_file(&package_files, "manifest.json")?;
    let manifest_bytes =
        fs::read(manifest_path).map_err(|_| "release_run_invalid:artifacts".to_owned())?;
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
    let members = manifest
        .get("members")
        .ok_or_else(|| "release_run_invalid:manifest".to_owned())?;
    validate_release_members(&release_files, members)?;
    extract_report_html(archive_path, report_html_path, members)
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
fn is_sha256_git_commit(value: &str) -> bool {
    value.len() == 40 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}
