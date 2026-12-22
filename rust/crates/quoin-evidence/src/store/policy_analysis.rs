// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The recorded policy analysis: a run and the result document it came from,
//! read back as one pair (FR-276, FR-030).

use engineering_assurance::policy_analysis::{AnalysisResult, RESULT_PROTOCOL};
use ix_trace_rs::implements;
use serde_json::Value;

use crate::adapters::{policy_entries, read_result};
use crate::error::EvidenceError;
use crate::ids::SuiteId;
use crate::paths::{ANALYSIS_REPORTS_DIR, RUNS_DIR, record_path};
use crate::source::EvidenceSource;
use crate::store::codec::decode;
use crate::store::records::validate_run_record;
use crate::types::{RunEntry, RunRecord};

/// One recorded policy analysis, checked as a pair.
#[derive(Debug, Clone, PartialEq)]
pub struct PolicyAnalysisRecord {
    /// The run record.
    pub run: RunRecord,
    /// The complete result, with every verdict as the producer stated it.
    pub result: AnalysisResult,
}

/// Whether a retained companion is a policy-analysis result.
pub(crate) fn is_policy_analysis(companion: &Value) -> bool {
    companion.get("schema").and_then(Value::as_str) == Some(RESULT_PROTOCOL)
}

/// Read the policy analysis recorded at a suite and timestamp, or `None` when
/// that key holds none.
///
/// The verdicts come from the retained result, so a consumer can tell the three
/// verdicts that a run entry states as `error` apart.
///
/// # Errors
///
/// [`EvidenceError::AnalysisPair`] when one member is missing or the two
/// disagree on a verdict, the trace ids, the stated limits or the Cedar
/// release; [`EvidenceError::StoreRead`] and [`EvidenceError::StoreIo`] when a
/// member cannot be read.
#[implements(
    "FR-276-AC-9",
    "FR-276-AC-15",
    "FR-276-AC-17",
    "FR-276-AC-18",
    "FR-276-AC-19"
)]
pub fn read_policy_analysis<S: EvidenceSource + ?Sized>(
    source: &S,
    suite: &SuiteId,
    timestamp: &str,
) -> Result<Option<PolicyAnalysisRecord>, EvidenceError> {
    let run_path = record_path(RUNS_DIR, suite, timestamp);
    let companion_path = record_path(ANALYSIS_REPORTS_DIR, suite, timestamp);
    let run: Option<RunRecord> = source
        .read(&run_path)?
        .map(|text| decode(&run_path, &text))
        .transpose()?;
    let companion: Option<Value> = source
        .read(&companion_path)?
        .map(|text| decode(&companion_path, &text))
        .transpose()?;
    let is_cedar_run = run
        .as_ref()
        .is_some_and(|run| run.tool.starts_with("cedar "));
    if !is_cedar_run && !companion.as_ref().is_some_and(is_policy_analysis) {
        return Ok(None);
    }
    let (Some(run), Some(companion)) = (run, companion) else {
        return Err(EvidenceError::AnalysisPair {
            at: run_path,
            detail: "one member of the run and result pair is missing".to_owned(),
        });
    };
    validate_run_record(&run)?;
    if &run.suite != suite || run.timestamp != timestamp {
        return Err(EvidenceError::AnalysisPair {
            at: run_path,
            detail: "the run names another suite or timestamp".to_owned(),
        });
    }
    let result = check_pair(&companion_path, &run, &companion)?;
    Ok(Some(PolicyAnalysisRecord { run, result }))
}

/// Check that a run says exactly what its result document says.
///
/// The entries are derived again from the document, so a verdict, a trace id or
/// a stated limit that was changed on either side is found.
#[implements("FR-276-AC-15", "FR-276-AC-17", "FR-030-AC-45")]
pub(crate) fn check_pair(
    at: &str,
    run: &RunRecord,
    companion: &Value,
) -> Result<AnalysisResult, EvidenceError> {
    let refuse = |detail: String| EvidenceError::AnalysisPair {
        at: at.to_owned(),
        detail,
    };
    let bytes = serde_json::to_vec(companion).map_err(|error| refuse(error.to_string()))?;
    let result = read_result(companion, &bytes).map_err(|error| refuse(error.to_string()))?;
    let tool = format!("cedar {}", result.cedar_version);
    if run.tool != tool {
        return Err(refuse(format!(
            "cedar_version {:?} does not match the run's tool {:?}",
            result.cedar_version, run.tool
        )));
    }
    let expected = policy_entries(&result);
    if expected.len() != run.entries.len() {
        return Err(refuse(format!(
            "the result states {} entries and the run has {}",
            expected.len(),
            run.entries.len()
        )));
    }
    for (index, (expected, stored)) in expected.iter().zip(&run.entries).enumerate() {
        if let Some(member) = differing_member(expected, stored) {
            return Err(refuse(format!(
                "entries[{index}].{member} does not match the result of {}",
                expected.symbol.as_str()
            )));
        }
    }
    Ok(result)
}

fn differing_member(expected: &RunEntry, stored: &RunEntry) -> Option<&'static str> {
    if expected == stored {
        None
    } else if expected.symbol != stored.symbol {
        Some("symbol")
    } else if expected.outcome != stored.outcome {
        Some("outcome")
    } else if expected.trace_ids != stored.trace_ids {
        Some("traceIds")
    } else if expected.config != stored.config {
        Some("config")
    } else {
        Some("content")
    }
}
