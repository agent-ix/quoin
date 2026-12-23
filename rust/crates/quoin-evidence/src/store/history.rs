// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The runs an audit reads: each suite's newest, and what the standing-failure
//! rule needs of the older ones.

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;

use super::{list_recorded_suites, read_runs};
use crate::error::EvidenceError;
use crate::monitoring::is_session_run;
use crate::source::EvidenceSource;
use crate::timestamp::parse_timestamp;
use crate::types::{Outcome, RunEntry, RunRecord, STORE_SCHEMA_VERSION};

/// What one pass over the recorded runs answers.
#[derive(Debug, Default)]
pub struct AuditRuns {
    /// The newest run of every suite, as [`super::latest_runs`] selects it.
    pub newest: Vec<RunRecord>,
    /// Every suite's [`failure_history`]. Its size follows the tests that have
    /// failed, not the number of runs.
    pub failure_history: Vec<RunRecord>,
}

/// Read every suite's runs once.
///
/// A suite with an unreadable run answers neither question: the unreadable
/// record may be the newest, or the pass that ended a failure (FR-030-AC-29).
///
/// # Errors
///
/// [`EvidenceError::StoreIo`] when the store cannot be read.
#[implements("FR-032-AC-28")]
pub fn audit_runs<S: EvidenceSource + ?Sized>(
    source: &S,
    skipped: &mut Vec<String>,
) -> Result<AuditRuns, EvidenceError> {
    let mut found = AuditRuns::default();
    for suite in list_recorded_suites(source)? {
        let skipped_before = skipped.len();
        let runs = read_runs(source, &suite, skipped)?;
        if skipped.len() != skipped_before {
            continue;
        }
        // A violation of a monitoring session is not ended by a later pass, and
        // the audit is told about it with the sessions (FR-032-AC-52).
        let mut history = failure_history(&runs);
        history.retain(|run| !is_session_run(run));
        found.failure_history.extend(history);
        // A suite of sessions speaks through its newest session, also when
        // another run was put into it.
        let newest = runs.iter().rposition(is_session_run);
        let newest = newest.unwrap_or(runs.len().saturating_sub(1));
        found.newest.extend(runs.into_iter().nth(newest));
    }
    Ok(found)
}

/// One suite's runs, reduced to what decides which failures stand: the latest
/// failure per symbol, path and trace-id set, and the latest pass per path of
/// each symbol that failed.
///
/// An older failure stands only if the kept one does, and an older pass ends no
/// failure the kept one does not, so the rule answers as over all the runs.
#[implements("FR-032-AC-28")]
#[must_use]
pub fn failure_history(runs: &[RunRecord]) -> Vec<RunRecord> {
    let mut latest = BTreeMap::new();
    let mut found: BTreeMap<_, BTreeSet<String>> = BTreeMap::new();
    for (index, run) in runs.iter().enumerate() {
        let at = parse_timestamp(&run.timestamp);
        for entry in &run.entries {
            let ids: Option<BTreeSet<&str>> = match entry.outcome {
                Outcome::Skip => continue,
                Outcome::Pass => None,
                Outcome::Fail | Outcome::Error => Some(
                    entry
                        .trace_ids
                        .iter()
                        .flatten()
                        .map(String::as_str)
                        .collect(),
                ),
            };
            let key = (&entry.symbol, entry.path.as_deref(), ids.clone());
            if let Some(tagged) = &entry.found_in_source {
                let all = found.entry(key.clone()).or_default();
                all.extend(tagged.iter().cloned());
            }
            let seen = (at, entry.outcome, run.timestamp.as_str(), index);
            let last = latest.entry(key).or_insert(seen);
            *last = (*last).max(seen);
        }
    }
    let failed: BTreeSet<_> = latest
        .keys()
        .filter(|(_, _, ids)| ids.is_some())
        .map(|(symbol, ..)| *symbol)
        .collect();
    let mut kept: BTreeMap<usize, Vec<RunEntry>> = BTreeMap::new();
    for ((symbol, path, ids), (_, outcome, _, index)) in latest {
        if failed.contains(symbol) {
            let held = found.get(&(symbol, path, ids.clone())).cloned();
            kept.entry(index).or_default().push(RunEntry {
                found_in_source: held,
                path: path.map(str::to_owned),
                trace_ids: ids.map(|ids| ids.into_iter().map(str::to_owned).collect()),
                ..RunEntry::new(symbol.as_str(), outcome)
            });
        }
    }
    let runs = runs.iter().enumerate();
    runs.filter_map(|(index, run)| {
        let has_source = run.source.is_some();
        Some(RunRecord {
            // Without its source it has the form of a run that states none.
            schema_version: if has_source {
                STORE_SCHEMA_VERSION
            } else {
                run.schema_version
            },
            suite: run.suite.clone(),
            tool: run.tool.clone(),
            evidence_kind: None,
            timestamp: run.timestamp.clone(),
            entries: kept.remove(&index)?,
            source: None,
        })
    })
    .collect()
}
