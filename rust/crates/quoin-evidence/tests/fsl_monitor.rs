// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Real FSL producer qualification for FR-277 (explicit feature lane).

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use ix_trace_rs::trace;
use quoin_evidence::adapters::{is_canonical_semver, parse_fsl_monitor, validate_monitor_log};
use quoin_evidence::types::Outcome;
use serde_json::Value;

const FIXTURE_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/fsl-monitor");
const CASE_1: &str = include_str!("fixtures/fsl-monitor/case-1.jsonl");
const CASE_2: &str = include_str!("fixtures/fsl-monitor/case-2.jsonl");
const CASE_5: &str = include_str!("fixtures/fsl-monitor/case-5.jsonl");
const CASE_15: &str = include_str!("fixtures/fsl-monitor/case-15.jsonl");

fn fsl_binary() -> PathBuf {
    std::env::var_os("FSL_BIN")
        .map(PathBuf::from)
        .unwrap_or_else(|| panic!("FSL_BIN must name the filament-driver fsl executable"))
}

fn run_monitor(binary: &Path, request_name: &str, log: &str) -> Result<Output, String> {
    validate_monitor_log(log).map_err(|error| error.to_string())?;
    let directory = tempfile::tempdir().map_err(|error| error.to_string())?;
    let input_path = directory.path().join("records.jsonl");
    std::fs::write(&input_path, log).map_err(|error| error.to_string())?;
    let request_path = Path::new(FIXTURE_DIR).join(request_name);
    Command::new(binary)
        .current_dir(FIXTURE_DIR)
        .args(["monitor"])
        .arg(request_path)
        .args(["--input"])
        .arg(input_path)
        .args(["--format", "json"])
        .output()
        .map_err(|error| error.to_string())
}

fn summary(output: &Output) -> Value {
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .find(|value| {
            value.get("format").and_then(Value::as_str) == Some("filament.monitor-summary/1")
        })
        .unwrap_or_else(|| {
            panic!(
                "FSL output has no monitor summary: {}\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            )
        })
}

fn category_code(category: &str) -> Option<i32> {
    match category {
        "success" | "pending" => Some(0),
        "violation" | "undefined" => Some(10),
        "refusal" => Some(20),
        "unsupported" => Some(21),
        "incomplete" | "inconclusive" => Some(22),
        "indeterminate" => Some(11),
        "internal-failure" => Some(30),
        _ => None,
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
        .expect("summary clauses are an array")
        .iter()
        .map(|clause| {
            category_code(
                clause["category"]
                    .as_str()
                    .expect("clause category is a string"),
            )
            .expect("FSL category has an FR-285 exit")
        })
        .max_by_key(|code| severity(*code))
        .unwrap_or(0)
}

fn checked_result(output: &Output, log: &str) -> quoin_evidence::adapters::AdapterResult {
    let summary = summary(output);
    assert_eq!(
        output.status.code(),
        Some(aggregate_exit(&summary)),
        "FSL process exit disagrees with FR-285 aggregate: {summary}"
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    parse_fsl_monitor(&stdout, log).expect("real FSL output and log are admitted")
}

fn whole_log_pass(log: &str, output: &Output) -> bool {
    if validate_monitor_log(log).is_err() || output.status.code() != Some(0) {
        return false;
    }
    let summary = summary(output);
    summary["refused"] == 0
        && summary["records"] == log.lines().count()
        && summary["clauses"].as_array().is_some_and(|clauses| {
            !clauses.is_empty() && clauses.iter().all(|clause| clause["category"] == "success")
        })
}

fn tool_identity(binary: &Path) -> String {
    let output = Command::new(binary)
        .arg("--version")
        .output()
        .expect("read FSL version");
    assert!(output.status.success(), "FSL --version failed");
    let version_text = format!(
        "{} {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let version = version_text
        .split_whitespace()
        .find(|part| is_canonical_semver(part))
        .expect("FSL --version prints one canonical semver");
    format!("fsl monitor {version}")
}

#[trace("FR-277-AC-7")]
#[test]
fn fsl_bin_is_required_and_the_unset_guard_is_not_skipped() {
    let _binary = fsl_binary();
}

#[trace("FR-277-AC-1", "FR-277-AC-2", "FR-277-AC-3", "FR-277-AC-7")]
#[test]
fn real_fsl_cases_1_2_and_5_have_their_clause_verdicts_and_exit_codes() {
    let binary = fsl_binary();
    assert_eq!(
        tool_identity(&binary).split_once(' ').map(|(name, _)| name),
        Some("fsl")
    );

    let case_1_output = run_monitor(&binary, "request.json", CASE_1).expect("case 1 runs");
    assert_eq!(case_1_output.status.code(), Some(0));
    let case_1 = checked_result(&case_1_output, CASE_1);
    assert_eq!(case_1.entries.len(), 1);
    assert_eq!(case_1.entries[0].outcome, Outcome::Pass);
    assert!(whole_log_pass(CASE_1, &case_1_output));

    let case_2_output = run_monitor(&binary, "request.json", CASE_2).expect("case 2 runs");
    assert_eq!(case_2_output.status.code(), Some(10));
    let case_2 = checked_result(&case_2_output, CASE_2);
    assert_eq!(case_2.entries.len(), 1);
    assert_eq!(case_2.entries[0].outcome, Outcome::Fail);
    assert!(!whole_log_pass(CASE_2, &case_2_output));

    let case_5_output = run_monitor(&binary, "request.json", CASE_5).expect("case 5 runs");
    assert_eq!(case_5_output.status.code(), Some(0));
    let case_5 = checked_result(&case_5_output, CASE_5);
    assert!(case_5.entries.is_empty());
    let unrepresented = case_5.unrepresented.expect("pending has no RunEntry");
    assert_eq!(unrepresented.len(), 1);
    assert_eq!(unrepresented[0].state, "pending");
    assert!(!whole_log_pass(CASE_5, &case_5_output));
}

#[trace("FR-277-AC-7")]
#[test]
fn case_15_is_refused_before_the_fsl_process_is_started() {
    let error = run_monitor(
        Path::new("/this-path-must-not-be-started"),
        "request.json",
        CASE_15,
    )
    .expect_err("invalid FR-055 case 15 must fail preflight");
    assert!(error.contains("observation"), "{error}");
}

#[trace("FR-277-AC-7", "FR-277-AC-8")]
#[test]
fn producer_generated_mixed_clauses_are_both_retained_and_use_ranked_exit() {
    let binary = fsl_binary();
    let output = run_monitor(&binary, "mixed-request.json", CASE_1).expect("mixed case runs");
    let final_summary = summary(&output);
    assert_eq!(
        final_summary["clauses"]
            .as_array()
            .expect("clauses")
            .iter()
            .map(|clause| clause["category"].as_str().expect("category"))
            .collect::<Vec<_>>(),
        ["success", "violation"]
    );
    assert_eq!(aggregate_exit(&final_summary), 10);
    assert_eq!(output.status.code(), Some(10));
    let parsed = checked_result(&output, CASE_1);
    assert_eq!(parsed.entries.len(), 2);
    assert_eq!(
        parsed.entries[0].symbol.as_str(),
        "fsl-monitor:AccessIsAudited"
    );
    assert_eq!(parsed.entries[0].outcome, Outcome::Pass);
    assert_eq!(
        parsed.entries[1].symbol.as_str(),
        "fsl-monitor:AccessHasNoClose"
    );
    assert_eq!(parsed.entries[1].outcome, Outcome::Fail);
    assert!(!whole_log_pass(CASE_1, &output));
}
