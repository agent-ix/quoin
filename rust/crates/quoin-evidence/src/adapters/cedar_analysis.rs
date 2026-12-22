// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `authorization-policy-analysis-result/v1` — the verdicts of Cedar symbolic
//! analysis, one entry per question (FR-276).
//!
//! Engineering Assurance owns the document: its `AnalysisResult::parse` decides
//! whether one is well formed and agrees with itself. This module words the
//! refusal and maps each question's verdict. It runs no Cedar, and it copies no
//! counterexample into an entry; those stay in the retained document.

use std::collections::BTreeMap;

use engineering_assurance::policy_analysis::{
    AnalysisResult, DocumentError, QuestionKind, QuestionResult, RESULT_PROTOCOL, Verdict,
};
use ix_trace_rs::implements;
use serde::Deserialize;
use serde_json::Value;

use super::registry::AdapterSelection;
use super::tool_identity::is_canonical_semver;
use super::{AdapterResult, UnrepresentedResult};
use crate::error::EvidenceError;
use crate::types::{Outcome, RunEntry};

/// The registry name, and the only way to select this adapter.
pub const CEDAR_ANALYSIS: &str = "cedar-analysis";

/// The entry `config` key that says which entities a `holds` covers.
pub const HOLDS_SCOPE: &str = "holds_scope";
/// The entry `config` key that says what a `holds` means for its question.
pub const HOLDS_MEANING: &str = "holds_meaning";

const SCOPE: &str = "Covers only requests and entities that conform to the supplied schema. It says nothing about a service that does not validate against that schema.";
const NEVER_PERMITS: &str = "In this environment, no request is permitted by both the application policy and the question's own policy. For a set written by quoin policy-analysis generate, this means that the role alone gives no access to a person who holds none of the granting roles separately.";
const ACTION_CLOSED: &str = "In this environment, the application policy permits no request.";
const CHANGE_IMPACT: &str = "In this environment, the later policy permits no request that the earlier policy does not permit. It does not say that the earlier policy is correct.";

/// Longest part of a validator's own words that a refusal repeats.
const MAX_DETAIL_CHARS: usize = 300;

fn refuse(message: impl Into<String>) -> EvidenceError {
    EvidenceError::adapter(CEDAR_ANALYSIS, message)
}

/// The release in a `cedar <semver>` tool identity, or `None` for any other
/// spelling.
fn cedar_release(tool: &str) -> Option<&str> {
    tool.strip_prefix("cedar ")
        .filter(|version| is_canonical_semver(version))
}

/// Refuse a selection that names Cedar analysis by halves: the adapter without
/// the exact `cedar <semver>` tool, or that tool with another adapter or none.
///
/// # Errors
///
/// [`EvidenceError::Adapter`] naming what was given.
#[implements("FR-276-AC-6")]
pub fn check_cedar_selection(selection: AdapterSelection<'_>) -> Result<(), EvidenceError> {
    let tool = selection.tool.unwrap_or("");
    let adapter = selection.adapter.unwrap_or("");
    let named = tool.split([' ', '@']).next().unwrap_or("");
    if adapter == CEDAR_ANALYSIS {
        return match cedar_release(tool) {
            Some(_) => Ok(()),
            None => Err(refuse(format!(
                "--tool must be exactly 'cedar <semver>', not {tool:?}"
            ))),
        };
    }
    if named.eq_ignore_ascii_case("cedar") {
        return Err(refuse(format!(
            "--tool {tool:?} needs an explicit --adapter {CEDAR_ANALYSIS}, not {adapter:?}"
        )));
    }
    Ok(())
}

/// Transcribe a policy-analysis result.
///
/// # Errors
///
/// [`EvidenceError::Adapter`] for a document that does not have the protocol's
/// shape, [`EvidenceError::AnalysisPair`] for one that contradicts itself.
#[implements("FR-276-AC-1", "FR-276-AC-3", "FR-276-AC-4")]
pub fn parse_cedar_analysis(raw: &str) -> Result<AdapterResult, EvidenceError> {
    let document: Value = quoin_store::parse_strict_json_str(raw)
        .map_err(|error| refuse(format!("the result is not one JSON document: {error}")))
        .and_then(|_| {
            serde_json::from_str(raw).map_err(|error| refuse(format!("invalid JSON: {error}")))
        })?;
    let result = read_result(&document, raw.as_bytes())?;
    let mut transcribed = AdapterResult::from_entries(policy_entries(&result));
    let unrepresented: Vec<UnrepresentedResult> = result
        .questions
        .iter()
        .filter(|question| question.verdict == Verdict::UnrecognizedOutput)
        .map(|question| UnrepresentedResult {
            symbol: symbol(question),
            state: "unrecognized_output".to_owned(),
            reason: "Cedar ended without one readable verdict, which no run-entry outcome states"
                .to_owned(),
        })
        .collect();
    transcribed.unrepresented = (!unrepresented.is_empty()).then_some(unrepresented);
    transcribed.analysis_projection = Some(document);
    Ok(transcribed)
}

/// Read a result document, with a refusal that locates its first fault.
#[implements(
    "FR-276-AC-4",
    "FR-276-AC-8",
    "FR-276-AC-10",
    "FR-276-AC-14",
    "FR-276-AC-16"
)]
pub(crate) fn read_result(document: &Value, bytes: &[u8]) -> Result<AnalysisResult, EvidenceError> {
    AnalysisResult::parse(bytes).map_err(|error| match error {
        DocumentError::Unreadable => refuse("the result is not one JSON document"),
        DocumentError::Shape { detail, .. } => refuse(shape_fault(document, &detail)),
        DocumentError::Inconsistent { field, value } => EvidenceError::AnalysisPair {
            at: format!("{CEDAR_ANALYSIS}: {}", pointer(document, field, &value)),
            detail: match field {
                "questions.id" => format!("question id {value:?} occurs twice"),
                "steps.id" => format!("step id {value:?} occurs twice"),
                _ => format!(
                    "question {value:?} contradicts its steps, its classification or its trace binding"
                ),
            },
        },
    })
}

fn questions(document: &Value) -> impl Iterator<Item = (usize, &Value)> {
    document
        .get("questions")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .enumerate()
}

fn steps(question: &Value) -> impl Iterator<Item = (usize, &Value)> {
    question
        .get("steps")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .enumerate()
}

fn has_id(value: &Value, id: &str) -> bool {
    value.get("id").and_then(Value::as_str) == Some(id)
}

/// The JSON pointer of the last place that carries the id at fault, which for
/// a duplicate is the repetition.
fn pointer(document: &Value, field: &str, id: &str) -> String {
    let at = if field == "steps.id" {
        questions(document)
            .flat_map(|(index, question)| {
                steps(question).map(move |(step, value)| (index, step, value))
            })
            .filter(|(_, _, value)| has_id(value, id))
            .last()
            .map(|(index, step, _)| format!("/questions/{index}/steps/{step}/id"))
    } else {
        questions(document)
            .filter(|(_, question)| has_id(question, id))
            .last()
            .map(|(index, _)| format!("/questions/{index}"))
    };
    at.unwrap_or_else(|| "/questions".to_owned())
}

/// Why the document does not have the protocol's shape, naming the value at
/// fault. The generated schema is a union over question kinds, so its own
/// message for a question says only that no kind fits.
fn shape_fault(document: &Value, detail: &str) -> String {
    let schema = document.get("schema");
    if schema.and_then(Value::as_str) != Some(RESULT_PROTOCOL) {
        let found = schema.map_or_else(|| "absent".to_owned(), Value::to_string);
        return format!("/schema: {found} is not {RESULT_PROTOCOL}");
    }
    for (index, question) in questions(document) {
        let id = question.get("id").and_then(Value::as_str).unwrap_or("");
        for (member, known) in [
            ("kind", is_known::<QuestionKind>(question, "kind")),
            ("verdict", is_known::<Verdict>(question, "verdict")),
        ] {
            if !known {
                let value = question
                    .get(member)
                    .map_or_else(|| "absent".to_owned(), Value::to_string);
                return format!(
                    "/questions/{index}/{member}: question {id:?} has unknown {member} {value}"
                );
            }
        }
        for (step, value) in steps(question) {
            if value.get("id").and_then(Value::as_str).is_none() {
                return format!(
                    "/questions/{index}/steps/{step}/id: question {id:?} has a step without an id"
                );
            }
            if !is_known::<Verdict>(value, "verdict") {
                return format!(
                    "/questions/{index}/steps/{step}/verdict: question {id:?} has a step without a known verdict"
                );
            }
        }
        if let Err(error) = QuestionResult::deserialize(question) {
            return format!("/questions/{index}: question {id:?}: {error}");
        }
    }
    if detail.chars().count() <= MAX_DETAIL_CHARS {
        return detail.to_owned();
    }
    let at = detail.split(": ").next().unwrap_or("");
    format!("{at}: the value does not satisfy {RESULT_PROTOCOL}")
}

fn is_known<'a, T: Deserialize<'a>>(value: &'a Value, member: &str) -> bool {
    value
        .get(member)
        .is_some_and(|value| T::deserialize(value).is_ok())
}

fn symbol(question: &QuestionResult) -> String {
    format!("cedar:{}", question.id)
}

/// The run entries of a result: one for each question whose verdict a run entry
/// can state.
#[implements(
    "FR-276-AC-1",
    "FR-276-AC-2",
    "FR-276-AC-7",
    "FR-276-AC-12",
    "FR-276-AC-19"
)]
pub(crate) fn policy_entries(result: &AnalysisResult) -> Vec<RunEntry> {
    result
        .questions
        .iter()
        .filter_map(|question| {
            let outcome = match question.verdict {
                Verdict::Holds => Outcome::Pass,
                Verdict::DoesNotHold => Outcome::Fail,
                Verdict::AnalysisFailed | Verdict::Unavailable | Verdict::TimedOut => {
                    Outcome::Error
                }
                Verdict::UnrecognizedOutput => return None,
            };
            let mut entry = RunEntry::new(symbol(question), outcome);
            entry.trace_ids = (!question.traces.is_empty()).then(|| question.traces.clone());
            entry.config = (question.verdict == Verdict::Holds).then(|| limits(question.kind));
            Some(entry)
        })
        .collect()
}

/// The entries that the questions which do not hold would have if they held.
/// What these would discharge is what this result leaves open.
#[implements("FR-276-AC-20")]
pub(crate) fn open_entries(result: &AnalysisResult) -> Vec<RunEntry> {
    result
        .questions
        .iter()
        .filter(|question| question.verdict != Verdict::Holds)
        .map(|question| {
            let mut entry = RunEntry::new(symbol(question), Outcome::Pass);
            entry.trace_ids = Some(question.traces.clone());
            entry
        })
        .collect()
}

/// What a `holds` covers, stated on the entry that would otherwise read as an
/// unlimited pass.
fn limits(kind: QuestionKind) -> BTreeMap<String, String> {
    let meaning = match kind {
        QuestionKind::NeverPermits => NEVER_PERMITS,
        QuestionKind::ActionClosed => ACTION_CLOSED,
        QuestionKind::ChangeImpact => CHANGE_IMPACT,
    };
    BTreeMap::from([
        (HOLDS_SCOPE.to_owned(), SCOPE.to_owned()),
        (HOLDS_MEANING.to_owned(), meaning.to_owned()),
    ])
}
