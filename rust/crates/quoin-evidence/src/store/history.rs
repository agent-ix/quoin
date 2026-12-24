// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The runs an audit reads: each suite's newest, and what the standing-failure
//! rule needs of the older ones.

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;

use super::{list_recorded_suites, read_runs};
use crate::error::EvidenceError;
use crate::ids::SymbolId;
use crate::monitoring::is_session_run;
use crate::source::EvidenceSource;
use crate::timestamp::parse_timestamp;
use crate::types::{Outcome, RunEntry, RunRecord, STORE_SCHEMA_VERSION};

/// The passes and files of one suite's runs, for the rule that ends a failure
/// (FR-032-AC-25) on the paths as the runs store them.
pub(super) struct Endings<'a, At> {
    /// The latest pass per path of each symbol, with the position of its run.
    pub(super) passes: BTreeMap<&'a SymbolId, BTreeMap<Option<&'a str>, (At, usize)>>,
    /// The latest run that names each file of a symbol.
    pub(super) files: BTreeMap<&'a SymbolId, BTreeMap<&'a str, usize>>,
    /// The latest run in which each file of a symbol stood beside another one.
    pub(super) shared: BTreeMap<&'a SymbolId, BTreeMap<&'a str, usize>>,
}

impl<'a, At: Ord + Copy> Endings<'a, At> {
    /// Over `runs`, each with its instant, the oldest first.
    pub(super) fn of(runs: impl Iterator<Item = (At, &'a RunRecord)>) -> Self {
        let mut found = Self {
            passes: BTreeMap::new(),
            files: BTreeMap::new(),
            shared: BTreeMap::new(),
        };
        for (index, (at, run)) in runs.enumerate() {
            let mut beside = BTreeMap::<&SymbolId, BTreeSet<&str>>::new();
            for entry in run.entries.iter().filter(|it| it.outcome != Outcome::Skip) {
                let files = found.files.entry(&entry.symbol).or_default();
                if let Some(path) = entry.path.as_deref() {
                    files.insert(path, index);
                    beside.entry(&entry.symbol).or_default().insert(path);
                }
                if entry.outcome == Outcome::Pass {
                    let paths = found.passes.entry(&entry.symbol).or_default();
                    let last = paths.entry(entry.path.as_deref()).or_insert((at, index));
                    *last = (*last).max((at, index));
                }
            }
            for (symbol, paths) in beside.into_iter().filter(|(_, paths)| paths.len() > 1) {
                let shared = found.shared.entry(symbol).or_default();
                shared.extend(paths.into_iter().map(|path| (path, index)));
            }
        }
        found
    }

    /// The position of the run of the latest pass that ends `failure` of the instant
    /// `at`: a strictly later pass of the symbol, at the same path when both entries
    /// carry one, and without a path while the runs name at most one file for it.
    pub(super) fn ending(&self, at: At, failure: &RunEntry) -> Option<usize> {
        let own = failure.path.as_deref();
        let is_one_file = self
            .files
            .get(&failure.symbol)
            .is_none_or(|it| it.len() < 2);
        let paths = self.passes.get(&failure.symbol).into_iter().flatten();
        paths
            .filter(|(path, (pass, _))| {
                let is_nameless = path.is_none() || own.is_none();
                *pass > at && ((is_nameless && is_one_file) || **path == own && !is_nameless)
            })
            .map(|(_, last)| *last)
            .max()
            .map(|(_, index)| index)
    }

    /// The runs of the latest passes of `symbol` after the instant `at`, one per path.
    pub(super) fn passes_after(&self, at: At, symbol: &SymbolId) -> impl Iterator<Item = usize> {
        let paths = self.passes.get(symbol).into_iter().flatten();
        paths
            .filter(move |(_, (pass, _))| *pass > at)
            .map(|(_, (_, index))| *index)
    }
}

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
/// each symbol that failed. Where a file of such a symbol stood beside another one in
/// a run, the latest such run keeps its results, since the audit reads from it that
/// the two are not one test that moved.
///
/// An older failure stands only if the kept one does, and an older pass ends no
/// failure the kept one does not, so the rule answers as over all the runs.
#[implements("FR-032-AC-28")]
#[must_use]
pub fn failure_history(runs: &[RunRecord]) -> Vec<RunRecord> {
    let instants = runs
        .iter()
        .map(|run| (parse_timestamp(&run.timestamp), run));
    let endings = Endings::of(instants);
    let mut latest = BTreeMap::new();
    // The criteria whose tag the test of each pass carried, and of each failure that
    // no pass has ended.
    let mut carried: BTreeMap<_, BTreeSet<String>> = BTreeMap::new();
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
            if let Some(tagged) = &entry.found_in_source
                && (entry.outcome == Outcome::Pass || endings.ending(at, entry).is_none())
            {
                let held = carried.entry(key.clone()).or_default();
                held.extend(tagged.iter().cloned());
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
            let key = (symbol, path, ids.clone());
            let held = carried.get(&key).cloned();
            kept.entry(index).or_default().push(RunEntry {
                found_in_source: held,
                path: path.map(str::to_owned),
                trace_ids: ids.map(|ids| ids.into_iter().map(str::to_owned).collect()),
                ..RunEntry::new(symbol.as_str(), outcome)
            });
        }
    }
    for symbol in failed {
        let shared = endings.shared.get(symbol).into_iter().flatten();
        for index in shared.map(|(_, index)| *index).collect::<BTreeSet<_>>() {
            let Some(run) = runs.get(index) else {
                continue;
            };
            let held = kept.entry(index).or_default();
            for entry in &run.entries {
                let is_result = entry.symbol == *symbol && entry.outcome != Outcome::Skip;
                if is_result
                    && !held
                        .iter()
                        .any(|it| it.symbol == *symbol && it.path == entry.path)
                {
                    held.push(RunEntry {
                        path: entry.path.clone(),
                        trace_ids: entry.trace_ids.clone(),
                        ..RunEntry::new(entry.symbol.as_str(), entry.outcome)
                    });
                }
            }
        }
    }
    let runs = runs.iter().enumerate();
    runs.filter_map(|(index, run)| {
        let has_source = run.source.is_some();
        Some(RunRecord {
            // Without its source it has the form of a run that states none.
            schema_version: if has_source && run.measured_suite.is_none() {
                STORE_SCHEMA_VERSION
            } else {
                run.schema_version
            },
            suite: run.suite.clone(),
            tool: run.tool.clone(),
            evidence_kind: None,
            measured_suite: run.measured_suite.clone(),
            timestamp: run.timestamp.clone(),
            entries: kept.remove(&index)?,
            source: None,
        })
    })
    .collect()
}
