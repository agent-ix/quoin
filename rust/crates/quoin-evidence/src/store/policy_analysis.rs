// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The recorded policy analysis: a run and the result document it came from,
//! read back as one pair (FR-276, FR-030).

use std::collections::BTreeSet;

use engineering_assurance::policy_analysis::{AnalysisResult, RESULT_PROTOCOL};
use ix_trace_rs::implements;
use serde::de::DeserializeOwned;
use serde_json::Value;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::adapters::{open_entries, policy_entries, read_result};
use crate::error::EvidenceError;
use crate::ids::SuiteId;
use crate::paths::{ANALYSIS_REPORTS_DIR, RUNS_DIR, record_path, stem_timestamp};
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
#[must_use]
pub fn is_policy_analysis(companion: &Value) -> bool {
    companion.get("schema").and_then(Value::as_str) == Some(RESULT_PROTOCOL)
}

/// Whether a run's `tool` says that the run is a policy analysis.
#[must_use]
pub fn is_policy_analysis_tool(tool: &str) -> bool {
    tool.starts_with("cedar ")
}

/// The questions of a retained analysis that do not hold, as the entries they
/// would have if they held. Empty for a companion of another kind.
///
/// # Errors
///
/// [`EvidenceError`] when a policy analysis does not read.
pub(crate) fn open_questions(companion: &Value) -> Result<Vec<RunEntry>, EvidenceError> {
    if !is_policy_analysis(companion) {
        return Ok(Vec::new());
    }
    let result = read_result(companion, companion.to_string().as_bytes())?;
    Ok(open_entries(&result))
}

/// The two members of a pair, as far as each can be read.
struct Members {
    run: Result<Option<RunRecord>, EvidenceError>,
    companion: Result<Option<Value>, EvidenceError>,
}

impl Members {
    fn read<S: EvidenceSource + ?Sized>(source: &S, run: &str, companion: &str) -> Self {
        Self {
            run: read_member(source, run),
            companion: read_member(source, companion),
        }
    }

    /// Whether a member that can be read says this is a policy analysis.
    fn is_policy_analysis(&self) -> bool {
        let run = self.run.as_ref().ok().and_then(Option::as_ref);
        let companion = self.companion.as_ref().ok().and_then(Option::as_ref);
        run.is_some_and(|run| is_policy_analysis_tool(&run.tool))
            || companion.is_some_and(is_policy_analysis)
    }

    /// The pair at these paths, when both members are there and agree.
    fn check(
        self,
        suite: &SuiteId,
        run_path: &str,
        companion_path: &str,
    ) -> Result<PolicyAnalysisRecord, EvidenceError> {
        let refuse = |detail: &str| EvidenceError::AnalysisPair {
            at: run_path.to_owned(),
            detail: detail.to_owned(),
        };
        let (Some(run), Some(companion)) = (self.run?, self.companion?) else {
            return Err(refuse("one member of the run and result pair is missing"));
        };
        validate_run_record(&run)?;
        if &run.suite != suite || record_path(RUNS_DIR, suite, &run.timestamp) != run_path {
            return Err(refuse("the run names another suite or timestamp"));
        }
        let result = check_pair(companion_path, &run, &companion)?;
        Ok(PolicyAnalysisRecord { run, result })
    }
}

fn read_member<S: EvidenceSource + ?Sized, T: DeserializeOwned>(
    source: &S,
    path: &str,
) -> Result<Option<T>, EvidenceError> {
    source
        .read(path)?
        .map(|text| decode(path, &text))
        .transpose()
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
    let members = Members::read(source, &run_path, &companion_path);
    if members.is_policy_analysis() {
        return members.check(suite, &run_path, &companion_path).map(Some);
    }
    members.run?;
    members.companion?;
    Ok(None)
}

/// Whether the record file `earlier` names an instant before the one `later`
/// names; `false` when a name spells none, because then nothing is known.
#[must_use]
pub fn is_earlier_record(earlier: &str, later: &str) -> bool {
    let named = |file: &str| {
        stem_timestamp(file.strip_suffix(".json")?).and_then(|timestamp| instant(&timestamp))
    };
    matches!((named(earlier), named(later)), (Some(earlier), Some(later)) if earlier < later)
}

/// The instant a timestamp names. A key whose pair is refused for its spelling
/// is listed too, so this reads every RFC 3339 form and not only the stored one.
fn instant(timestamp: &str) -> Option<OffsetDateTime> {
    OffsetDateTime::parse(timestamp, &Rfc3339).ok()
}

/// One key of the store that holds a policy analysis.
#[derive(Debug, Clone, PartialEq)]
pub struct PolicyAnalysisEntry {
    /// The suite it was recorded for.
    pub suite: SuiteId,
    /// The timestamp it was recorded at.
    pub timestamp: String,
    /// The checked pair, or why it cannot be used.
    pub record: Result<PolicyAnalysisRecord, EvidenceError>,
}

/// Every policy analysis of a store, by suite and then by time.
///
/// A key counts when a run or a companion is there. A broken pair is an entry
/// with its error, so it hides neither itself nor another. A member that can be
/// read decides whether the key is a policy analysis; a companion that cannot
/// be read and has no run could be one, and its entry says so.
///
/// # Errors
///
/// [`EvidenceError::StoreIo`] when a directory of the store cannot be listed.
#[implements("FR-276-AC-21")]
pub fn read_policy_analyses<S: EvidenceSource + ?Sized>(
    source: &S,
) -> Result<Vec<PolicyAnalysisEntry>, EvidenceError> {
    let mut keys = BTreeSet::new();
    for family in [RUNS_DIR, ANALYSIS_REPORTS_DIR] {
        for suite in source.list_directories(family)? {
            for file in source.list_files(&format!("{family}/{suite}"))? {
                keys.insert((suite.clone(), file));
            }
        }
    }
    let mut entries: Vec<PolicyAnalysisEntry> = keys
        .into_iter()
        .filter_map(|(suite, file)| {
            let run_path = format!("{RUNS_DIR}/{suite}/{file}");
            let companion_path = format!("{ANALYSIS_REPORTS_DIR}/{suite}/{file}");
            let suite = SuiteId::new(suite);
            let members = Members::read(source, &run_path, &companion_path);
            let record = if members.is_policy_analysis() {
                members.check(&suite, &run_path, &companion_path)
            } else if let (Ok(None), Err(error)) = (&members.run, &members.companion) {
                Err(EvidenceError::AnalysisPair {
                    at: companion_path,
                    detail: format!(
                        "the kind of this analysis could not be determined: it has no run, and {error}"
                    ),
                })
            } else {
                return None;
            };
            let stem = file.strip_suffix(".json").unwrap_or(&file);
            Some(PolicyAnalysisEntry {
                suite,
                timestamp: stem_timestamp(stem).unwrap_or_else(|| stem.to_owned()),
                record,
            })
        })
        .collect();
    entries.sort_by(|a, b| {
        a.suite
            .as_str()
            .cmp(b.suite.as_str())
            .then_with(|| instant(&a.timestamp).cmp(&instant(&b.timestamp)))
            .then_with(|| a.timestamp.cmp(&b.timestamp))
    });
    Ok(entries)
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
