// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `filament.monitor-summary/1` and the matching observation log (FR-277).
//!
//! The command boundary supplies both files as text. This adapter never reads
//! files or starts FSL; it checks their relationship and transcribes the final
//! clause categories into run entries.

use std::collections::BTreeSet;

use ix_trace_rs::implements;
use serde_json::Value;

use super::{AdapterResult, UnrepresentedResult};
use crate::error::EvidenceError;
use crate::types::{Outcome, RunEntry};

const ADAPTER: &str = "fsl-monitor";
const SUMMARY_FORMAT: &str = "filament.monitor-summary/1";
const EVENT_FORMAT: &str = "filament.monitor-event/1";
const END_LINE: &str = r#"{"end":true}"#;

fn refuse(message: impl Into<String>) -> EvidenceError {
    EvidenceError::adapter(ADAPTER, message)
}

/// Refuse a summary parsed without the accompanying log.
pub fn parse_summary_without_log(_output: &str) -> Result<AdapterResult, EvidenceError> {
    Err(refuse(
        "--log <file> is required to validate the monitor summary",
    ))
}

/// Transcribe FSL monitor output against the exact log supplied to it.
///
/// # Errors
///
/// Refuses a malformed or non-observation log, an absent or invalid monitor
/// summary, any refused record, a record-count mismatch, provider-item output,
/// or duplicate clause names.
#[implements(
    "FR-277-AC-1",
    "FR-277-AC-2",
    "FR-277-AC-3",
    "FR-277-AC-4",
    "FR-277-AC-5",
    "FR-277-AC-8"
)]
pub fn parse_fsl_monitor(output: &str, log: &str) -> Result<AdapterResult, EvidenceError> {
    let log_lines = log.lines().collect::<Vec<_>>();
    validate_monitor_log(log)?;

    let output_lines = output
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect::<Vec<_>>();
    let summary_line = output_lines
        .last()
        .copied()
        .ok_or_else(|| refuse("monitor output has no final summary line"))?;
    for (index, line) in output_lines.iter().enumerate() {
        if index + 1 == output_lines.len() {
            break;
        }
        let event = parse_object(line, "monitor event")?;
        if event.get("format").and_then(Value::as_str) != Some(EVENT_FORMAT) {
            return Err(refuse(format!(
                "monitor output line {} is not a {EVENT_FORMAT} event",
                index + 1
            )));
        }
    }

    let summary = parse_object(summary_line, "monitor summary")?;
    validate_summary_members(&summary)?;
    let records = summary
        .get("records")
        .and_then(Value::as_u64)
        .ok_or_else(|| refuse("monitor summary records is not a non-negative integer"))?;
    let refused = summary
        .get("refused")
        .and_then(Value::as_u64)
        .ok_or_else(|| refuse("monitor summary refused is not a non-negative integer"))?;
    if refused != 0 {
        return Err(refuse(format!("monitor summary reports refused={refused}")));
    }
    let expected_records = u64::try_from(log_lines.len())
        .map_err(|_| refuse("observation log line count exceeds the supported range"))?;
    if records != expected_records {
        return Err(refuse(format!(
            "monitor summary records={records} does not match observation log line count {expected_records}"
        )));
    }

    let clauses = summary
        .get("clauses")
        .and_then(Value::as_array)
        .ok_or_else(|| refuse("monitor summary clauses is not an array"))?;
    let mut names = BTreeSet::new();
    let mut entries = Vec::new();
    let mut unrepresented = Vec::new();
    for clause in clauses {
        validate_clause_members(clause)?;
        let name = clause
            .get("clause")
            .and_then(Value::as_str)
            .filter(|name| !name.is_empty())
            .ok_or_else(|| refuse("monitor summary clause has no non-empty clause name"))?;
        if !names.insert(name) {
            return Err(refuse(format!(
                "monitor summary repeats clause name {name:?}"
            )));
        }
        let category = clause
            .get("category")
            .and_then(Value::as_str)
            .filter(|category| !category.is_empty())
            .ok_or_else(|| refuse(format!("monitor summary clause {name:?} has no category")))?;
        let symbol = format!("fsl-monitor:{name}");
        match category {
            "success" => entries.push(RunEntry::new(symbol, Outcome::Pass)),
            "violation" => entries.push(RunEntry::new(symbol, Outcome::Fail)),
            "pending" => unrepresented.push(UnrepresentedResult {
                symbol,
                state: "pending".to_owned(),
                reason: "trace ended with the clause still pending".to_owned(),
            }),
            _ => entries.push(RunEntry::new(symbol, Outcome::Error)),
        }
    }

    let mut result = AdapterResult::from_entries(entries);
    result.unrepresented = (!unrepresented.is_empty()).then_some(unrepresented);
    Ok(result)
}

/// Validate the FR-055 observation log before a caller invokes FSL.
///
/// # Errors
///
/// Refuses any non-observation line, or a missing or misplaced end marker.
pub fn validate_monitor_log(log: &str) -> Result<(), EvidenceError> {
    let lines = log.lines().collect::<Vec<_>>();
    if lines.is_empty() || lines.last().copied() != Some(END_LINE) {
        return Err(refuse(format!(
            "observation log must end with exactly one {END_LINE} line"
        )));
    }
    for (index, line) in lines.iter().enumerate() {
        if line.is_empty() {
            return Err(refuse(format!(
                "observation log line {} is empty",
                index + 1
            )));
        }
        if index + 1 == lines.len() {
            continue;
        }
        let value = parse_object(line, "observation log line")?;
        let members = value.as_object().ok_or_else(|| {
            refuse(format!(
                "observation log line {} is not an object",
                index + 1
            ))
        })?;
        if members.len() != 2
            || !members.contains_key("observation")
            || !members.contains_key("stamp")
            || !members.get("observation").is_some_and(Value::is_object)
            || !members.get("stamp").is_some_and(Value::is_string)
        {
            return Err(refuse(format!(
                "observation log line {} is not an FR-055 observation",
                index + 1
            )));
        }
    }
    Ok(())
}

fn parse_object(raw: &str, what: &str) -> Result<Value, EvidenceError> {
    let value: Value = serde_json::from_str(raw)
        .map_err(|error| refuse(format!("{what} is not valid JSON: {error}")))?;
    if !value.is_object() {
        return Err(refuse(format!("{what} is not a JSON object")));
    }
    Ok(value)
}

fn validate_summary_members(summary: &Value) -> Result<(), EvidenceError> {
    if summary.get("format").and_then(Value::as_str) != Some(SUMMARY_FORMAT) {
        return Err(refuse(format!("summary format is not {SUMMARY_FORMAT}")));
    }
    if summary.get("items").is_some() || summary.get("registry").is_some() {
        return Err(refuse(
            "provider-item summaries are not supported by the fsl-monitor adapter",
        ));
    }
    let allowed = [
        "format",
        "clauses",
        "records",
        "refused",
        "ledger",
        "cancelled",
    ];
    let members = summary
        .as_object()
        .ok_or_else(|| refuse("monitor summary is not a JSON object"))?;
    if let Some(member) = members
        .keys()
        .find(|member| !allowed.contains(&member.as_str()))
    {
        return Err(refuse(format!(
            "monitor summary has unknown member {member:?}"
        )));
    }
    for required in ["format", "clauses", "records", "refused"] {
        if !members.contains_key(required) {
            return Err(refuse(format!(
                "monitor summary lacks required member {required}"
            )));
        }
    }
    if members
        .get("ledger")
        .is_some_and(|ledger| !ledger.is_null() && !ledger.is_object())
    {
        return Err(refuse(
            "monitor summary ledger is neither null nor an object",
        ));
    }
    if members
        .get("cancelled")
        .is_some_and(|cancelled| !matches!(cancelled.as_str(), Some("requested" | "deadline")))
    {
        return Err(refuse(
            "monitor summary cancelled is not requested or deadline",
        ));
    }
    Ok(())
}

fn validate_clause_members(clause: &Value) -> Result<(), EvidenceError> {
    let members = clause
        .as_object()
        .ok_or_else(|| refuse("monitor summary clause is not an object"))?;
    let allowed = [
        "clause",
        "settled",
        "category",
        "basis",
        "disposition",
        "settlement",
    ];
    if let Some(member) = members
        .keys()
        .find(|member| !allowed.contains(&member.as_str()))
    {
        return Err(refuse(format!(
            "monitor summary clause has unknown member {member:?}"
        )));
    }
    for required in [
        "clause",
        "settled",
        "category",
        "basis",
        "disposition",
        "settlement",
    ] {
        if !members.contains_key(required) {
            return Err(refuse(format!(
                "monitor summary clause lacks required member {required}"
            )));
        }
    }
    if !members.get("settled").is_some_and(Value::is_boolean)
        || !members.get("basis").is_some_and(Value::is_string)
        || !members.get("disposition").is_some_and(Value::is_object)
        || !members.get("settlement").is_some_and(Value::is_object)
    {
        return Err(refuse("monitor summary clause has a malformed field"));
    }
    Ok(())
}
