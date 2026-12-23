// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `filament.monitor-summary/1` and the matching observation log (FR-277).
//!
//! The command boundary supplies both files as text. This adapter never reads
//! files or starts FSL; it checks their relationship and transcribes the final
//! clause categories into run entries.

use std::collections::BTreeSet;

use ix_trace_rs::implements;
use quoin_store::{JsonValue, parse_strict_json_str};

use super::{AdapterResult, UnrepresentedResult};
use crate::error::EvidenceError;
use crate::monitoring::SESSION_ADAPTER;
use crate::types::{Outcome, RunEntry};

const SUMMARY_FORMAT: &str = "filament.monitor-summary/1";
const EVENT_FORMAT: &str = "filament.monitor-event/1";
const END_LINE: &str = r#"{"end":true}"#;
/// The FR-055 kind of an access. The others are its audit and a window close.
const ACCESS_KIND: &str = "0";
/// The spec-objects-security FR-023 categories, which FR-055 matches exactly.
const CATEGORIES: [&str; 4] = ["health", "personal", "financial", "physical_operation"];

fn refuse(message: impl Into<String>) -> EvidenceError {
    EvidenceError::adapter("fsl-monitor", message)
}

/// The final category of one monitored clause (FSL FR-644).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MonitorCategory {
    /// The clause holds.
    Success,
    /// The clause does not hold.
    Violation,
    /// The log ended before the clause was decided.
    Pending,
    /// The clause has no value on this log.
    Undefined,
    /// The observations do not decide the clause.
    Indeterminate,
    /// The clause was refused.
    Refusal,
    /// The clause needs something this `fsl` does not support.
    Unsupported,
    /// A limit of `fsl` was reached.
    Incomplete,
    /// The method used cannot decide the clause.
    Inconclusive,
    /// Any category this version does not know.
    Other,
}

impl MonitorCategory {
    /// Read a category as the summary spells it.
    #[must_use]
    pub fn from_code(code: &str) -> Self {
        match code {
            "success" => Self::Success,
            "violation" => Self::Violation,
            "pending" => Self::Pending,
            "undefined" => Self::Undefined,
            "indeterminate" => Self::Indeterminate,
            "refusal" => Self::Refusal,
            "unsupported" => Self::Unsupported,
            "incomplete" => Self::Incomplete,
            "inconclusive" => Self::Inconclusive,
            _ => Self::Other,
        }
    }

    /// The process exit status FSL FR-285 gives a run of one such clause.
    #[must_use]
    pub const fn exit_status(self) -> i32 {
        match self {
            Self::Success | Self::Pending => 0,
            Self::Violation | Self::Undefined => 10,
            Self::Indeterminate => 11,
            Self::Refusal => 20,
            Self::Unsupported => 21,
            Self::Incomplete | Self::Inconclusive => 22,
            Self::Other => 30,
        }
    }
}

/// One clause of a checked monitor summary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonitorClause {
    /// The clause name.
    pub name: String,
    /// Its final category.
    pub category: MonitorCategory,
    /// The stamp of the observation at which it was decided, when `fsl` names one.
    pub position: Option<u64>,
}

/// The exit status FSL FR-285 gives a run whose clauses ended in these
/// categories, or `None` for no clause.
#[must_use]
#[implements("FR-277-AC-7")]
pub fn monitor_exit_status(categories: &[MonitorCategory]) -> Option<i32> {
    const MOST_SEVERE_FIRST: [i32; 7] = [30, 20, 21, 22, 10, 11, 0];
    MOST_SEVERE_FIRST.into_iter().find(|status| {
        categories
            .iter()
            .any(|category| category.exit_status() == *status)
    })
}

/// Refuse a summary parsed without the accompanying log.
///
/// # Errors
///
/// Always: the registry's one-input parser cannot check the log.
pub fn parse_summary_without_log(_output: &str) -> Result<AdapterResult, EvidenceError> {
    Err(refuse(
        "--log <file> is required to validate the monitor summary",
    ))
}

/// Refuse the result document of a session as entries.
///
/// # Errors
///
/// Always: a session is stored as a run with its document, which the recorder
/// writes, and the document names no criterion.
pub fn parse_session_without_store(_document: &str) -> Result<AdapterResult, EvidenceError> {
    Err(EvidenceError::adapter(
        SESSION_ADAPTER,
        "a session document is read only when it is recorded, with --suite, --timestamp and --discharges",
    ))
}

/// Transcribe FSL monitor output against the exact log supplied to it.
///
/// `fsl` answers `success` for a log in which its rule had nothing to check, so a
/// clause over a log that holds no access is a skip and not a pass.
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
    "FR-277-AC-8",
    "FR-277-AC-9"
)]
pub fn parse_fsl_monitor(output: &str, log: &str) -> Result<AdapterResult, EvidenceError> {
    let holds = if count_accesses(log)? == 0 {
        Outcome::Skip
    } else {
        Outcome::Pass
    };
    let mut entries = Vec::new();
    let mut unrepresented = Vec::new();
    for clause in read_monitor_summary(output, log.lines().count())? {
        let symbol = format!("fsl-monitor:{}", clause.name);
        match clause.category {
            MonitorCategory::Success => entries.push(RunEntry::new(symbol, holds)),
            MonitorCategory::Violation => entries.push(RunEntry::new(symbol, Outcome::Fail)),
            MonitorCategory::Pending => unrepresented.push(UnrepresentedResult {
                symbol,
                state: "pending".to_owned(),
                reason: "trace ended with the clause still pending".to_owned(),
            }),
            MonitorCategory::Undefined
            | MonitorCategory::Indeterminate
            | MonitorCategory::Refusal
            | MonitorCategory::Unsupported
            | MonitorCategory::Incomplete
            | MonitorCategory::Inconclusive
            | MonitorCategory::Other => entries.push(RunEntry::new(symbol, Outcome::Error)),
        }
    }

    let mut result = AdapterResult::from_entries(entries);
    result.unrepresented = (!unrepresented.is_empty()).then_some(unrepresented);
    Ok(result)
}

/// The clauses of the final summary of one run over a log of `lines` lines, its
/// end line included.
///
/// # Errors
///
/// Refuses an absent or invalid summary, any refused record, a record count
/// other than `lines`, provider-item output, and duplicate clause names.
#[implements("FR-277-AC-5", "FR-277-AC-8")]
pub fn read_monitor_summary(
    output: &str,
    lines: usize,
) -> Result<Vec<MonitorClause>, EvidenceError> {
    let summary = read_window_summary(output, lines)?;
    if summary.has_refused {
        return Err(refuse("monitor summary refused is not 0"));
    }
    Ok(summary.clauses)
}

/// The final summary of one run over a window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowSummary {
    /// Its clauses.
    pub clauses: Vec<MonitorClause>,
    /// Whether the monitor refused a line of the log.
    pub has_refused: bool,
}

/// As [`read_monitor_summary`], but a summary that states refused records is read,
/// so that a violation found beside them is kept.
///
/// `fsl` does not count a refused line in a position. The position of a clause is
/// then the stamp of the line that the event at that position is about, and
/// `None` when no event says which line that is.
///
/// # Errors
///
/// Refuses what [`read_monitor_summary`] refuses, apart from a `refused` count.
#[implements("FR-292-AC-14")]
pub fn read_window_summary(output: &str, lines: usize) -> Result<WindowSummary, EvidenceError> {
    let (summary, events) = read_output(output)?;
    let [clauses, records, refused] = members(
        "monitor summary",
        &summary,
        ["clauses", "records", "refused"],
        &["format", "ledger", "cancelled"],
    )?;
    if !matches!(refused, JsonValue::Number(_)) {
        return Err(refuse("monitor summary refused is not a number"));
    }
    if !is_count(records, lines) {
        return Err(refuse(format!(
            "monitor summary records is not the observation log line count {lines}"
        )));
    }
    let JsonValue::Array(clauses) = clauses else {
        return Err(refuse("monitor summary clauses is not an array"));
    };
    let mut names = BTreeSet::new();
    let mut read = Vec::with_capacity(clauses.len());
    for clause in clauses {
        let clause = read_clause(clause)?;
        if !names.insert(clause.name.clone()) {
            return Err(refuse(format!(
                "monitor summary repeats clause name {:?}",
                clause.name
            )));
        }
        read.push(clause);
    }
    let has_refused = !is_count(refused, 0);
    if has_refused {
        for clause in &mut read {
            clause.position = clause
                .position
                .and_then(|position| line_of(&events, &clause.name, position));
        }
    }
    Ok(WindowSummary {
        clauses: read,
        has_refused,
    })
}

/// Validate the FR-055 observation log before a caller invokes FSL.
///
/// # Errors
///
/// Refuses any non-observation line, a classification that is neither empty nor
/// an FR-023 category, or a missing or misplaced end marker.
#[implements("FR-277-AC-5", "FR-277-AC-7")]
pub fn validate_monitor_log(log: &str) -> Result<(), EvidenceError> {
    count_accesses(log).map(|_| ())
}

/// Validate the log and count its observations of an access.
fn count_accesses(log: &str) -> Result<usize, EvidenceError> {
    let mut lines: Vec<&str> = log.lines().collect();
    if lines.pop() != Some(END_LINE) {
        return Err(refuse(format!(
            "observation log must end with one {END_LINE} line"
        )));
    }
    let mut accesses = 0;
    for (position, line) in lines.into_iter().enumerate() {
        accesses += usize::from(is_access(position, line)?);
    }
    Ok(accesses)
}

/// Validate one FR-055 observation, stamped with its zero-based line position,
/// and say whether it is an access.
fn is_access(position: usize, line: &str) -> Result<bool, EvidenceError> {
    let what = &format!("observation log line {}", position + 1);
    let line = read(what, line)?;
    let [observation, stamp] = members(what, &line, ["observation", "stamp"], &[])?;
    let [sample] = members(what, observation, ["sample"], &[])?;
    let [kind, actor, item, action, classification] = members(
        what,
        sample,
        ["kind", "actor", "item", "action", "classification"],
        &[],
    )?;
    // A kind outside FR-055's range is the monitor's to refuse.
    let [kind] = members(what, kind, ["integer"], &[])?;
    let kind = text(what, kind)?;
    for field in [actor, item, action] {
        string_field(what, field)?;
    }
    // The rule does not watch an unknown category, so the monitor would pass it.
    let category = string_field(what, classification)?;
    if !category.is_empty() && !CATEGORIES.contains(&category) {
        let known = CATEGORIES.join(", ");
        return Err(refuse(format!(
            "{what} classification {category:?} is neither empty nor one of {known}"
        )));
    }
    if text(what, stamp)? != position.to_string() {
        return Err(refuse(format!("{what} stamp is not {position}")));
    }
    Ok(kind == ACCESS_KIND)
}

/// The text of one `{"kind":"string","text":…}` observation field.
fn string_field<'a>(what: &str, field: &'a JsonValue) -> Result<&'a str, EvidenceError> {
    let [kind, value] = members(what, field, ["kind", "text"], &[])?;
    if text(what, kind)? != "string" {
        return Err(refuse(format!("{what} has a field that is not a string")));
    }
    text(what, value)
}

/// The final output line, which must be the summary, and the lines before it,
/// each of which is an event.
fn read_output(output: &str) -> Result<(JsonValue, Vec<JsonValue>), EvidenceError> {
    let mut lines = Vec::new();
    for line in output.lines().filter(|line| !line.trim().is_empty()) {
        lines.push(read("monitor output line", line)?);
    }
    let summary = lines.pop();
    if lines
        .iter()
        .any(|line| format_of(line) != Some(EVENT_FORMAT))
    {
        return Err(refuse(format!(
            "a line before the final output line is not a {EVENT_FORMAT} object"
        )));
    }
    let summary = summary
        .filter(|summary| format_of(summary) == Some(SUMMARY_FORMAT))
        .ok_or_else(|| {
            refuse(format!(
                "the final output line is not a {SUMMARY_FORMAT} object"
            ))
        })?;
    Ok((summary, lines))
}

/// The line of the log, counted from 0, that the event of `clause` at `position`
/// is about. The event of a refused line names no clause.
fn line_of(events: &[JsonValue], clause: &str, position: u64) -> Option<u64> {
    let number = |value: &JsonValue| match value {
        JsonValue::Number(number) => number.to_string().parse::<u64>().ok(),
        _ => None,
    };
    events.iter().find_map(|event| {
        let event = event.as_object().ok()?;
        let is_it = event.get("clause")?.as_str() == Some(clause)
            && number(event.get("position")?) == Some(position);
        number(event.get("record")?).filter(|_| is_it)
    })
}

fn format_of(line: &JsonValue) -> Option<&str> {
    line.as_object().ok()?.get("format")?.as_str()
}

/// One FSL FR-644 summary clause.
fn read_clause(clause: &JsonValue) -> Result<MonitorClause, EvidenceError> {
    let what = "monitor summary clause";
    let [name, settled, category, basis, disposition, settlement] = members(
        what,
        clause,
        [
            "clause",
            "settled",
            "category",
            "basis",
            "disposition",
            "settlement",
        ],
        &[],
    )?;
    text(what, basis)?;
    let category = text(what, category)?;
    // Members beyond these two depend on the outcome and carry its detail.
    let disposition = disposition
        .as_object()
        .map_err(|error| refuse(format!("{what} disposition: {error}")))?;
    if disposition
        .get("stage")
        .and_then(JsonValue::as_str)
        .is_none_or(str::is_empty)
    {
        return Err(refuse(format!("{what} disposition has no stage")));
    }
    if disposition.get("category").and_then(JsonValue::as_str) != Some(category) {
        return Err(refuse(format!(
            "{what} category differs from its disposition category"
        )));
    }
    let (settled_early, position) = read_settlement(settlement)?;
    if *settled != JsonValue::Bool(settled_early) {
        return Err(refuse(format!(
            "{what} settled flag disagrees with its settlement trigger"
        )));
    }
    Ok(MonitorClause {
        name: text(what, name)?.to_owned(),
        category: MonitorCategory::from_code(category),
        position,
    })
}

/// Check one FSL FR-644 settlement, whose members depend on its trigger, and
/// say whether the clause settled before the stream ended, and at which
/// observation.
fn read_settlement(settlement: &JsonValue) -> Result<(bool, Option<u64>), EvidenceError> {
    let what = "monitor summary settlement";
    let trigger = settlement
        .as_object()
        .ok()
        .and_then(|settlement| settlement.get("trigger")?.as_str());
    let mut decided_at = None;
    let (step, settled) = match trigger {
        Some("decided") => {
            let [step, basis, horizon, position] = members(
                what,
                settlement,
                ["step", "basis", "horizon", "position"],
                &["trigger", "through"],
            )?;
            text(what, basis)?;
            text(what, horizon)?;
            if *position != JsonValue::Null {
                decided_at = Some(decimal(what, position)?);
            }
            (step, true)
        }
        Some("limit" | "finish") => {
            let [step] = members(what, settlement, ["step"], &["trigger"])?;
            (step, trigger == Some("limit"))
        }
        Some("cancelled") => {
            let [step, cause] = members(what, settlement, ["step", "cause"], &["trigger"])?;
            text(what, cause)?;
            (step, false)
        }
        _ => return Err(refuse(format!("{what} has no known trigger"))),
    };
    decimal(what, step)?;
    Ok((settled, decided_at))
}

/// Read one line, refusing duplicate member names at every depth.
fn read(what: &str, line: &str) -> Result<JsonValue, EvidenceError> {
    parse_strict_json_str(line).map_err(|error| refuse(format!("{what} is not JSON: {error}")))
}

/// The `required` members of an object that holds no member outside `required`
/// and `optional`.
fn members<'a, const N: usize>(
    what: &str,
    value: &'a JsonValue,
    required: [&str; N],
    optional: &[&str],
) -> Result<[&'a JsonValue; N], EvidenceError> {
    let object = value
        .as_object()
        .map_err(|error| refuse(format!("{what}: {error}")))?;
    if let Some(unknown) = object
        .names()
        .find(|name| !required.contains(name) && !optional.contains(name))
    {
        return Err(refuse(format!("{what} has unknown member {unknown:?}")));
    }
    let found: Vec<&JsonValue> = required
        .iter()
        .filter_map(|name| object.get(name))
        .collect();
    found
        .try_into()
        .map_err(|_| refuse(format!("{what} lacks one of {}", required.join(", "))))
}

fn text<'a>(what: &str, value: &'a JsonValue) -> Result<&'a str, EvidenceError> {
    value
        .as_str()
        .ok_or_else(|| refuse(format!("{what} has a member that is not a string")))
}

fn decimal(what: &str, value: &JsonValue) -> Result<u64, EvidenceError> {
    let digits = text(what, value)?;
    digits
        .parse::<u64>()
        .ok()
        .filter(|number| number.to_string() == digits)
        .ok_or_else(|| refuse(format!("{what} has a count that is not decimal")))
}

fn is_count(value: &JsonValue, expected: usize) -> bool {
    matches!(value, JsonValue::Number(number) if number.to_string() == expected.to_string())
}
