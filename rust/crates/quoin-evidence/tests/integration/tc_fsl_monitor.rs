// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! FSL monitor log and summary admission (FR-277).

use ix_trace_rs::trace;
use quoin_evidence::SymbolId;
use quoin_evidence::adapters::{parse_fsl_monitor, validate_monitor_log};
use serde_json::{Value, json};
use std::process::Command;

const LOG: &str = "{\"observation\":{\"sample\":{}},\"stamp\":\"0\"}\n{\"end\":true}\n";

fn clause(name: &str, category: &str) -> Value {
    json!({
        "clause": name,
        "settled": true,
        "category": category,
        "basis": "closed-scope",
        "disposition": { "category": category },
        "settlement": { "step": "1", "trigger": "finish" }
    })
}

fn summary(clauses: Vec<Value>) -> String {
    json!({
        "format": "filament.monitor-summary/1",
        "clauses": clauses,
        "records": 2,
        "refused": 0
    })
    .to_string()
}

#[trace("FR-277-AC-4")]
#[test]
fn producer_unrepresentable_categories_are_errors() {
    let parsed = parse_fsl_monitor(&summary(vec![clause("Limited", "incomplete")]), LOG)
        .expect("incomplete is a category generated outside the request trace");

    assert_eq!(parsed.entries.len(), 1);
    assert_eq!(
        parsed.entries[0].symbol,
        SymbolId::new("fsl-monitor:Limited")
    );
    assert_eq!(
        parsed.entries[0].outcome,
        quoin_evidence::types::Outcome::Error
    );
}

#[trace("FR-277-AC-5", "FR-277-AC-8")]
#[test]
fn malformed_logs_and_summaries_are_refused() {
    let valid_summary = summary(vec![clause("Access", "success")]);
    let cases = [
        (
            valid_summary.as_str(),
            "{\"observation\":{\"sample\":{}},\"stamp\":\"0\"}\n",
            "end",
        ),
        (
            valid_summary.as_str(),
            "{\"end\":true}\n{\"observation\":{\"sample\":{}},\"stamp\":\"0\"}\n",
            "end",
        ),
        (
            valid_summary.as_str(),
            "{\"checkpoint\":\"state.json\"}\n{\"end\":true}\n",
            "observation",
        ),
        ("", LOG, "summary"),
        (
            "{\"format\":\"wrong\",\"clauses\":[],\"records\":2,\"refused\":0}",
            LOG,
            "format",
        ),
        (
            "{\"format\":\"filament.monitor-summary/1\",\"clauses\":[],\"records\":2,\"refused\":1}",
            LOG,
            "refused",
        ),
        (
            "{\"format\":\"filament.monitor-summary/1\",\"clauses\":[],\"records\":3,\"refused\":0}",
            LOG,
            "line count",
        ),
        (
            "{\"format\":\"filament.monitor-summary/1\",\"clauses\":[],\"records\":2,\"refused\":0,\"items\":[],\"registry\":[]}",
            LOG,
            "provider-item",
        ),
        (
            "{\"format\":\"filament.monitor-summary/1\",\"clauses\":[],\"records\":2,\"refused\":0,\"registry\":[]}",
            LOG,
            "provider-item",
        ),
    ];

    for (output, log, expected) in cases {
        let error = parse_fsl_monitor(output, log).expect_err("malformed input is refused");
        assert!(error.to_string().contains(expected), "{error}");
    }
    let duplicate = summary(vec![
        clause("Access", "success"),
        clause("Access", "violation"),
    ]);
    assert!(parse_fsl_monitor(&duplicate, LOG).is_err());
}

#[trace("FR-277-AC-7")]
#[test]
fn fsl_binary_guard_names_the_environment_variable_when_unset() {
    let missing =
        resolve_fsl_binary(None).expect_err("missing FSL_BIN must refuse the integration run");
    assert!(missing.contains("FSL_BIN"));
}

#[trace("FR-277-AC-5", "FR-277-AC-7")]
#[test]
fn malformed_log_preflight_refuses_before_a_monitor_process_can_be_invoked() {
    let invalid_log = "{\"checkpoint\":\"case-15\"}\n{\"end\":true}\n";
    let mut invoked = false;
    if validate_monitor_log(invalid_log).is_ok() {
        invoked = true;
    }
    assert!(!invoked, "invalid FR-055 input must not reach FSL");
}

/// Exercise the real producer using the caller's Rust-1.100 build. This test
/// fails with the FSL_BIN diagnostic when that executable is unavailable; the
/// unset-variable guard above remains an ordinary test too.
#[trace("FR-277-AC-1", "FR-277-AC-7")]
#[test]
fn configured_fsl_binary_runs_a_monitor_and_emits_a_parseable_summary() {
    let configured_binary = std::env::var("FSL_BIN").ok();
    let binary =
        resolve_fsl_binary(configured_binary.as_deref()).unwrap_or_else(|error| panic!("{error}"));
    let directory = tempfile::tempdir().expect("temporary FSL fixture directory");
    let request_path = directory.path().join("monitor.json");
    let input_path = directory.path().join("records.jsonl");
    std::fs::write(
        &request_path,
        json!({"format":"native-monitor/1","request":{
            "models":[],
            "program":{"source":{"file":"monitor.native","authority":"agent-ix",
                "identity":"test:fsl-monitor","document":"FslMonitorEvidence","formal_revision":1}},
            "clauses":[{"name":"Never"}],"trace":{"kind":"finite"}
        }})
        .to_string(),
    )
    .expect("monitor request");
    let log = "{\"observation\":{\"sample\":{\"level\":{\"integer\":\"0\"}}}}\n{\"end\":true}\n";
    std::fs::write(&input_path, log).expect("observation log");
    let output = Command::new(binary)
        .args([
            "monitor",
            request_path.to_str().expect("UTF-8 request path"),
            "--input",
            input_path.to_str().expect("UTF-8 input path"),
            "--format",
            "json",
        ])
        .output()
        .expect("run configured FSL monitor");
    let stdout = String::from_utf8(output.stdout).expect("FSL stdout is UTF-8");
    assert_eq!(output.status.code(), Some(0), "{stdout}");
    let parsed = parse_fsl_monitor(&stdout, log).expect("FSL output matches the supplied log");
    assert_eq!(parsed.entries.len(), 1);
    assert_eq!(parsed.entries[0].symbol, SymbolId::new("fsl-monitor:Never"));
}

fn resolve_fsl_binary(value: Option<&str>) -> Result<&str, String> {
    value
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| "FSL_BIN must name the filament-driver fsl executable".to_owned())
}
