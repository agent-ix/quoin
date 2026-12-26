// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Failures that still stand (FR-032): the one rule, for every adapter.
//!
//! Only a passing symbol binds, so a failing entry is invisible to the ladder,
//! which starts from bindings. This reads the runs themselves.

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;
use quoin_evidence::is_unclear_path;
use quoin_evidence::join::ObligationJoin;
use quoin_evidence::monitoring::is_session_run;
use quoin_evidence::origin::SourceState;
use quoin_evidence::parse_timestamp;
use quoin_evidence::types::Outcome;
use quoin_finding_types::RecordedFailure;

use super::AuditInput;

/// Every failure no strictly later run of its suite has passed, in obligation,
/// suite and symbol order.
///
/// Two tests of one name in two files are told apart by the paths of their entries. An
/// entry without a path matches every other one while the history names one file at most
/// for the name, and a pass at the same unclear path ends a failure only while the history
/// names no other file. Failures are ordered by instant and then outcome, so neither the order
/// of the input nor two spellings of one instant changes the answer.
#[implements("FR-032-AC-24", "FR-032-AC-25", "FR-032-AC-26", "FR-032-AC-61")]
pub(super) fn standing(input: &AuditInput) -> Vec<RecordedFailure> {
    let join = ObligationJoin::new(&input.obligations, &[], &SourceState::default());
    let history = input.run_history.as_ref().unwrap_or(&input.runs);
    let entries = || {
        // No later pass ends a violation of a monitoring session. It is listed
        // from the state of the sessions instead.
        let runs = history
            .iter()
            .filter(|run| !is_session_run(run) && run.measured_suite.is_none());
        runs.flat_map(|run| {
            let at = parse_timestamp(&run.timestamp);
            run.entries.iter().map(move |entry| (run, at, entry))
        })
    };
    let mut passes: BTreeMap<_, BTreeMap<_, _>> = BTreeMap::new();
    for (run, at, entry) in entries().filter(|(.., entry)| entry.outcome == Outcome::Pass) {
        let paths = passes.entry((&run.suite, &entry.symbol)).or_default();
        let last = paths.entry(entry.path.as_ref()).or_insert(at);
        *last = (*last).max(at);
    }
    let mut files: BTreeMap<_, BTreeSet<&String>> = BTreeMap::new();
    for (run, _, entry) in entries().filter(|(.., entry)| entry.outcome != Outcome::Skip) {
        let named = files.entry((&run.suite, &entry.symbol)).or_default();
        named.extend(&entry.path);
    }
    let mut standing = BTreeMap::new();
    for (run, at, entry) in entries() {
        if !matches!(entry.outcome, Outcome::Fail | Outcome::Error) {
            continue;
        }
        let (symbol, own) = ((&run.suite, &entry.symbol), entry.path.as_ref());
        let is_one_file = files.get(&symbol).is_none_or(|files| files.len() < 2);
        let is_same_ends = is_one_file || !own.is_some_and(|path| is_unclear_path(path));
        let superseded = passes
            .get(&symbol)
            .into_iter()
            .flatten()
            .any(|(path, pass)| {
                let is_nameless = path.is_none() || own.is_none();
                *pass > at
                    && ((is_nameless && is_one_file)
                        || *path == own && !is_nameless && is_same_ends)
            });
        if superseded {
            continue;
        }
        let failure = (at, entry.outcome, run.timestamp.as_str());
        for obligation in join.obligations_of(entry) {
            let (last, _) = standing
                .entry((obligation, symbol))
                .or_insert((failure, false));
            *last = (*last).max(failure);
        }
    }
    // A failure that stands keeps its effect, whatever is only listed beside it.
    for run in &input.listed_history {
        let at = parse_timestamp(&run.timestamp);
        for entry in &run.entries {
            let failure = (at, entry.outcome, run.timestamp.as_str());
            for obligation in join.obligations_of(entry) {
                let (last, _) = standing
                    .entry((obligation, (&run.suite, &entry.symbol)))
                    .or_insert((failure, true));
                *last = (*last).max(failure);
            }
        }
    }
    standing
        .into_iter()
        .map(
            |((obligation, (suite, symbol)), ((_, outcome, timestamp), is_listed_only))| {
                RecordedFailure {
                    obligation: obligation.to_owned(),
                    suite: suite.as_str().to_owned(),
                    symbol: symbol.as_str().to_owned(),
                    outcome: outcome.as_str().to_owned(),
                    timestamp: timestamp.to_owned(),
                    no_longer_in_source: input
                        .gone_tests
                        .iter()
                        .any(|test| test.suite == *suite && test.symbol == *symbol),
                    is_listed_only,
                }
            },
        )
        .collect()
}
