// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Real FSL-to-store-to-Dossier qualification for FR-277.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use ix_trace_rs::trace;
use quoin_core::runtime::{RuntimeSettings, dispatch};
use quoin_evidence::adapters::{is_canonical_semver, validate_monitor_log};
use serde_json::{Value, json};

const FIXTURE_DIR: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../quoin-evidence/tests/fixtures/fsl-monitor"
);
const MODULE_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/quire-repo");
const CASE_1: &str = include_str!("../../quoin-evidence/tests/fixtures/fsl-monitor/case-1.jsonl");
const CASE_2: &str = include_str!("../../quoin-evidence/tests/fixtures/fsl-monitor/case-2.jsonl");

fn required_binary(name: &str) -> PathBuf {
    std::env::var_os(name)
        .map(PathBuf::from)
        .unwrap_or_else(|| panic!("{name} must name the required executable"))
}

fn fsl_version(binary: &Path) -> String {
    let output = Command::new(binary)
        .arg("--version")
        .output()
        .expect("FSL version command starts");
    assert!(output.status.success(), "FSL --version failed");
    let text = format!(
        "{} {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let version = text
        .split_whitespace()
        .find(|part| is_canonical_semver(part))
        .expect("FSL --version has a canonical semver");
    format!("fsl monitor {version}")
}

fn run_monitor(binary: &Path, request: &str, log: &str) -> Output {
    validate_monitor_log(log).expect("FR-055 preflight succeeds before starting FSL");
    let directory = tempfile::tempdir().expect("temporary FSL input directory");
    let log_path = directory.path().join("records.jsonl");
    std::fs::write(&log_path, log).expect("write exact input log");
    Command::new(binary)
        .current_dir(FIXTURE_DIR)
        .arg("monitor")
        .arg(Path::new(FIXTURE_DIR).join(request))
        .arg("--input")
        .arg(log_path)
        .args(["--format", "json"])
        .output()
        .expect("FSL monitor runs")
}

fn summary(output: &Output) -> Value {
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .find(|value| {
            value.get("format").and_then(Value::as_str) == Some("filament.monitor-summary/1")
        })
        .expect("FSL output contains its monitor summary")
}

fn category_code(category: &str) -> i32 {
    match category {
        "success" | "pending" => 0,
        "violation" | "undefined" => 10,
        "indeterminate" => 11,
        "refusal" => 20,
        "unsupported" => 21,
        "incomplete" | "inconclusive" => 22,
        "internal-failure" => 30,
        other => panic!("unknown FR-285 category {other}"),
    }
}

fn severity(code: i32) -> u8 {
    match code {
        30 => 7,
        20 => 6,
        21 => 5,
        22 => 4,
        10 => 3,
        11 => 2,
        _ => 1,
    }
}

fn aggregate_exit(summary: &Value) -> i32 {
    summary["clauses"]
        .as_array()
        .expect("clauses array")
        .iter()
        .map(|clause| category_code(clause["category"].as_str().expect("category")))
        .max_by_key(|code| severity(*code))
        .unwrap_or(0)
}

fn record_if_status_matches(
    repo: &Path,
    suite: &str,
    timestamp: &str,
    tool: &str,
    output: &Output,
    log: &str,
) -> Result<Value, String> {
    let summary = summary(output);
    if output.status.code() != Some(aggregate_exit(&summary)) {
        return Err("FSL status disagrees with FR-285 aggregate".to_owned());
    }
    let response = dispatch(
        "evidence.record",
        &json!({
            "repo": repo,
            "suite": suite,
            "tool": tool,
            "timestamp": timestamp,
            "adapter": "fsl-monitor",
            "results": String::from_utf8_lossy(&output.stdout),
            "log": log,
            "discharges": ["FR-277-AC-6"],
            "obligations": [{
                "id": "FR-277-AC-6",
                "statement": "A failed monitor run is retained and a later passing run discharges this criterion."
            }]
        }),
        &RuntimeSettings::default(),
    )
    .map_err(|error| error.to_string())?;
    Ok(response.payload)
}

#[trace("FR-277-AC-6", "FR-277-AC-7")]
#[test]
fn real_fsl_runs_are_recorded_and_dossier_reads_failure_then_pass() {
    let fsl = required_binary("FSL_BIN");
    let dossier = required_binary("DOSSIER_BIN");
    let tool = fsl_version(&fsl);
    assert!(tool.starts_with("fsl monitor "));

    let repository = tempfile::tempdir().expect("fresh evidence repo");
    let failed_output = run_monitor(&fsl, "request.json", CASE_2);
    assert_eq!(failed_output.status.code(), Some(10));
    let failed = record_if_status_matches(
        repository.path(),
        "fsl-monitor",
        "2026-12-22T00:00:00Z",
        &tool,
        &failed_output,
        CASE_2,
    )
    .expect("case 2 output agrees with FR-285 and records");
    assert_eq!(failed["bound"], json!([]));

    let assurance_after_failure = Command::new(&dossier)
        .args(["assurance", "--repo"])
        .arg(repository.path())
        .arg("--module")
        .arg(MODULE_DIR)
        .args(["--json", "--no-project-config"])
        .output()
        .expect("Dossier assurance starts");
    assert!(
        assurance_after_failure.status.success(),
        "{}",
        String::from_utf8_lossy(&assurance_after_failure.stderr)
    );
    let failure_view = String::from_utf8_lossy(&assurance_after_failure.stdout);
    assert!(failure_view.contains("FR-277-AC-6"), "{failure_view}");
    assert!(failure_view.contains("violation"), "{failure_view}");

    let passed_output = run_monitor(&fsl, "request.json", CASE_1);
    assert_eq!(passed_output.status.code(), Some(0));
    let passed = record_if_status_matches(
        repository.path(),
        "fsl-monitor",
        "2026-12-22T00:01:00Z",
        &tool,
        &passed_output,
        CASE_1,
    )
    .expect("case 1 output agrees with FR-285 and records");
    assert_eq!(passed["bound"], json!(["FR-277-AC-6"]));

    let assurance_after_pass = Command::new(&dossier)
        .args(["assurance", "--repo"])
        .arg(repository.path())
        .arg("--module")
        .arg(MODULE_DIR)
        .args(["--json", "--no-project-config"])
        .output()
        .expect("Dossier assurance starts");
    assert!(
        assurance_after_pass.status.success(),
        "{}",
        String::from_utf8_lossy(&assurance_after_pass.stderr)
    );
    let pass_view = String::from_utf8_lossy(&assurance_after_pass.stdout);
    assert!(pass_view.contains("FR-277-AC-6"), "{pass_view}");
    assert!(pass_view.contains("success"), "{pass_view}");
    assert!(
        pass_view.contains("violation"),
        "earlier failure was lost: {pass_view}"
    );
}
