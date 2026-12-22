// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The runs an audit reads: each suite's newest, and what its failed symbols
//! did over time.

use std::collections::BTreeSet;

use ix_trace_rs::implements;

use super::{list_recorded_suites, read_runs};
use crate::error::EvidenceError;
use crate::source::EvidenceSource;
use crate::types::{Outcome, RunEntry, RunRecord};

/// What one pass over the recorded runs answers.
#[derive(Debug, Default)]
pub struct AuditRuns {
    /// The newest run of every suite, as [`super::latest_runs`] selects it.
    pub newest: Vec<RunRecord>,
    /// Every run, oldest first within a suite, holding only the entries of
    /// symbols that have failed or errored in that suite. Reduced so an audit's
    /// size follows the failures in the store, not its number of runs.
    pub failed_symbols: Vec<RunRecord>,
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
        let mut runs = read_runs(source, &suite, skipped)?;
        if skipped.len() != skipped_before {
            continue;
        }
        let failed: BTreeSet<_> = runs
            .iter()
            .flat_map(|run| &run.entries)
            .filter(|entry| matches!(entry.outcome, Outcome::Fail | Outcome::Error))
            .map(|entry| &entry.symbol)
            .collect();
        for run in &runs {
            let entries: Vec<RunEntry> = run
                .entries
                .iter()
                .filter(|entry| failed.contains(&entry.symbol))
                .map(|entry| RunEntry {
                    path: entry.path.clone(),
                    trace_ids: entry.trace_ids.clone(),
                    ..RunEntry::new(entry.symbol.as_str(), entry.outcome)
                })
                .collect();
            if !entries.is_empty() {
                found.failed_symbols.push(RunRecord {
                    schema_version: run.schema_version,
                    suite: run.suite.clone(),
                    tool: run.tool.clone(),
                    evidence_kind: run.evidence_kind.clone(),
                    timestamp: run.timestamp.clone(),
                    entries,
                });
            }
        }
        found.newest.extend(runs.pop());
    }
    Ok(found)
}
