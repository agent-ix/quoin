// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Bind per-platform release checks to the exact packaged Quoin bytes (FR-112).

use std::{fs, path::Path};

use ix_trace_rs::implements;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

type Result<T> = std::result::Result<T, String>;

pub(crate) struct Arguments<'a> {
    pub(crate) target: &'a str,
    pub(crate) tag: &'a str,
    pub(crate) commit: &'a str,
    pub(crate) run_id: &'a str,
    pub(crate) attempt: &'a str,
    pub(crate) binary: &'a str,
    pub(crate) archive: &'a str,
    pub(crate) smoke_status: &'a str,
    pub(crate) smoke_log: &'a str,
    pub(crate) selftest_status: &'a str,
    pub(crate) selftest_result: &'a str,
    pub(crate) output: &'a str,
}

#[implements("FR-112-AC-11")]
pub(crate) fn run(arguments: &Arguments<'_>) -> Result<()> {
    let target = arguments.target;
    let tag = arguments.tag;
    let commit = arguments.commit;
    let run_id = parse_positive(arguments.run_id, "run_id")?;
    let attempt = parse_positive(arguments.attempt, "attempt")?;
    if !matches!(
        target,
        "x86_64-unknown-linux-gnu"
            | "aarch64-unknown-linux-gnu"
            | "aarch64-apple-darwin"
            | "x86_64-pc-windows-msvc"
    ) || !is_release_tag(tag)
        || !is_sha256_commit(commit)
    {
        return Err("platform_evidence_invalid:identity".to_owned());
    }

    let archive = Path::new(arguments.archive);
    let binary = Path::new(arguments.binary);
    let archive_extension = if target == "x86_64-pc-windows-msvc" {
        "zip"
    } else {
        "tar.gz"
    };
    let expected_archive = format!("quoin-{tag}-{target}.{archive_extension}");
    let expected_binary = if target == "x86_64-pc-windows-msvc" {
        "quoin.exe"
    } else {
        "quoin"
    };
    if archive.file_name().and_then(|name| name.to_str()) != Some(expected_archive.as_str())
        || binary.file_name().and_then(|name| name.to_str()) != Some(expected_binary)
    {
        return Err("platform_evidence_invalid:software_identity".to_owned());
    }
    let archive_bytes = read_required(archive)?;
    let binary_bytes = read_required(binary)?;
    let smoke = check_record(arguments.smoke_status, arguments.smoke_log, "smoke")?;
    let selftest = selftest_record(target, arguments.selftest_status, arguments.selftest_result)?;
    let value = json!({
        "protocol": "quoin.platform-release-evidence/v1",
        "target": target,
        "tag": tag,
        "commit": commit,
        "runId": run_id,
        "runAttempt": attempt,
        "software": {
            "archive": archive.file_name().and_then(|name| name.to_str()).ok_or_else(|| "platform_evidence_invalid:archive".to_owned())?,
            "archiveSha256": sha256(&archive_bytes),
            "executable": binary.file_name().and_then(|name| name.to_str()).ok_or_else(|| "platform_evidence_invalid:binary".to_owned())?,
            "executableSha256": sha256(&binary_bytes),
        },
        "smoke": smoke,
        "selfTest": selftest,
    });
    let bytes = serde_json::to_vec_pretty(&value)
        .map_err(|_| "platform_evidence_invalid:serialize".to_owned())?;
    if let Some(parent) = Path::new(arguments.output).parent() {
        fs::create_dir_all(parent).map_err(|_| "platform_evidence_invalid:output".to_owned())?;
    }
    fs::write(arguments.output, bytes).map_err(|_| "platform_evidence_invalid:output".to_owned())
}

#[implements("FR-112-AC-11")]
fn check_record(status: &str, log_path: &str, name: &str) -> Result<Value> {
    match status {
        "passed" | "failed" => {
            let bytes = read_required(Path::new(log_path))?;
            Ok(json!({"status": status, "logSha256": sha256(&bytes)}))
        }
        "not_run" if log_path == "-" => Ok(json!({"status": "not_run", "logSha256": Value::Null})),
        _ => Err(format!("platform_evidence_invalid:{name}_status")),
    }
}

#[implements("FR-112-AC-11")]
fn selftest_record(target: &str, status: &str, result_path: &str) -> Result<Value> {
    let linux = target.ends_with("-linux-gnu");
    if status == "not_run" && result_path == "-" {
        return Ok(
            json!({"status": "not_run", "resultSha256": Value::Null, "passedCases": 0, "totalCases": 0}),
        );
    }
    if !linux || !matches!(status, "passed" | "failed") {
        return Err("platform_evidence_invalid:selftest_status".to_owned());
    }
    if status == "failed" && !Path::new(result_path).is_file() {
        return Ok(
            json!({"status": "failed", "resultSha256": Value::Null, "passedCases": 0, "totalCases": 0}),
        );
    }
    let bytes = read_required(Path::new(result_path))?;
    let value = match serde_json::from_slice::<Value>(&bytes) {
        Ok(value) => value,
        Err(_) if status == "failed" => {
            return Ok(json!({
                "status": "failed",
                "resultSha256": sha256(&bytes),
                "passedCases": Value::Null,
                "totalCases": Value::Null,
            }));
        }
        Err(_) => return Err("platform_evidence_invalid:selftest_result".to_owned()),
    };
    let results = value
        .get("results")
        .and_then(Value::as_array)
        .ok_or_else(|| "platform_evidence_invalid:selftest_result".to_owned())?;
    if results.is_empty() {
        return Err("platform_evidence_invalid:selftest_result".to_owned());
    }
    let passed = results
        .iter()
        .filter(|result| result.get("status").and_then(Value::as_str) == Some("pass"))
        .count();
    if status == "passed" && passed != results.len() {
        return Err("platform_evidence_invalid:selftest_result".to_owned());
    }
    Ok(json!({
        "status": status,
        "resultSha256": sha256(&bytes),
        "passedCases": passed,
        "totalCases": results.len(),
    }))
}

#[implements("FR-112-AC-11")]
fn read_required(path: &Path) -> Result<Vec<u8>> {
    let metadata = fs::metadata(path).map_err(|_| "platform_evidence_invalid:input".to_owned())?;
    if !metadata.is_file() || metadata.len() > 128 * 1024 * 1024 {
        return Err("platform_evidence_invalid:input".to_owned());
    }
    fs::read(path).map_err(|_| "platform_evidence_invalid:input".to_owned())
}

#[implements("FR-112-AC-11")]
fn parse_positive(input: &str, name: &str) -> Result<u64> {
    input
        .parse::<u64>()
        .ok()
        .filter(|value| *value > 0)
        .ok_or_else(|| format!("platform_evidence_invalid:{name}"))
}

#[implements("FR-112-AC-11")]
fn is_release_tag(tag: &str) -> bool {
    tag.strip_prefix('v')
        .is_some_and(|version| semver::Version::parse(version).is_ok())
}

#[implements("FR-112-AC-11")]
fn is_sha256_commit(commit: &str) -> bool {
    commit.len() == 40 && commit.bytes().all(|byte| byte.is_ascii_hexdigit())
}

#[implements("FR-112-AC-11")]
fn sha256(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
