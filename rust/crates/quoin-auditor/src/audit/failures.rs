// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Failures that still stand (FR-032): the one rule, for every adapter.
//!
//! Only a passing symbol binds, so a failing entry is invisible to the ladder,
//! which starts from bindings. This reads the runs themselves.

use std::collections::BTreeMap;

use ix_trace_rs::implements;
use quoin_evidence::join::ObligationJoin;
use quoin_evidence::parse_timestamp;
use quoin_evidence::types::Outcome;
use quoin_finding_types::RecordedFailure;

use super::AuditInput;

/// Every failure no strictly later run of its suite has passed, in obligation,
/// suite and symbol order.
///
/// Ordered by instant and then outcome, so neither the order of the input nor
/// two spellings of one instant changes the answer.
#[implements("FR-032-AC-24", "FR-032-AC-25", "FR-032-AC-26")]
pub(super) fn standing(input: &AuditInput) -> Vec<RecordedFailure> {
    let matrix = input.coverage_matrix.as_deref().unwrap_or_default();
    let join = ObligationJoin::new(&input.obligations, matrix);
    let mut passed = BTreeMap::new();
    let mut failed = BTreeMap::new();
    for run in input.run_history.as_ref().unwrap_or(&input.runs) {
        let at = parse_timestamp(&run.timestamp);
        for entry in &run.entries {
            let symbol = (&run.suite, &entry.symbol);
            match entry.outcome {
                Outcome::Pass => {
                    let last = passed.entry(symbol).or_insert(at);
                    *last = (*last).max(at);
                }
                Outcome::Fail | Outcome::Error => {
                    let failure = (at, entry.outcome, run.timestamp.as_str());
                    for obligation in join.obligations_of(entry) {
                        let last = failed.entry((obligation, symbol)).or_insert(failure);
                        *last = (*last).max(failure);
                    }
                }
                Outcome::Skip => {}
            }
        }
    }
    failed
        .into_iter()
        .filter(|((_, symbol), (at, ..))| passed.get(symbol).is_none_or(|pass| pass <= at))
        .map(
            |((obligation, (suite, symbol)), (_, outcome, timestamp))| RecordedFailure {
                obligation: obligation.to_owned(),
                suite: suite.as_str().to_owned(),
                symbol: symbol.as_str().to_owned(),
                outcome: outcome.as_str().to_owned(),
                timestamp: timestamp.to_owned(),
            },
        )
        .collect()
}
