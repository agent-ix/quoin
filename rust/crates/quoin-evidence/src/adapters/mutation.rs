// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! From the mutants of a report to one scored entry for each mutated unit.
//!
//! The one place where a mutation score is computed (FR-033, "Mutation
//! reports"). It knows no tool and no format: an adapter reads its report, says
//! what each status word of its tool means, and adds the mutants one by one.

use std::collections::BTreeMap;

use ix_trace_rs::implements;

use super::AdapterResult;
use crate::error::EvidenceError;
use crate::types::{MUTATION_SCORE_METRIC, Outcome, RunEntry, Survivor};

/// What a status word of a mutation tool means.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MutantStatus {
    /// A test failed because of the mutant.
    Killed,
    /// The mutant could run and no test failed because of it.
    Survived,
    /// The mutant says nothing about the tests, so it is in no ratio.
    Outside,
    /// The mutant has no result, so the run is not complete.
    Unfinished,
}

/// The code that one score is about.
#[derive(Debug, Clone, Copy)]
pub(super) struct Unit<'a> {
    /// The symbol of the entry.
    pub(super) symbol: &'a str,
    /// The file, where the report names one.
    pub(super) path: Option<&'a str>,
}

#[derive(Debug, Default)]
struct Mutants {
    path: Option<String>,
    killed: u64,
    survived: u64,
    survivors: Vec<Survivor>,
}

/// The mutants in the ratio, by the symbol of their unit.
#[derive(Debug)]
pub(super) struct Tally {
    adapter: &'static str,
    units: BTreeMap<String, Mutants>,
}

impl Tally {
    pub(super) const fn new(adapter: &'static str) -> Self {
        Self {
            adapter,
            units: BTreeMap::new(),
        }
    }

    /// Add one mutant of `unit`. `written` is the status word of the report and
    /// `status` its meaning, `None` for a word that the adapter does not know.
    /// `mutant` says which mutant it is, for a refusal.
    ///
    /// # Errors
    ///
    /// Refuses an unknown status and a mutant without a result.
    #[implements("FR-033-AC-32")]
    pub(super) fn add(
        &mut self,
        unit: Unit<'_>,
        written: &str,
        status: Option<MutantStatus>,
        mutant: impl FnOnce() -> String,
        survivor: impl FnOnce() -> Survivor,
    ) -> Result<(), EvidenceError> {
        let Some(status) = status else {
            return Err(EvidenceError::adapter(
                self.adapter,
                format!("{}: unknown status {written:?}", mutant()),
            ));
        };
        match status {
            MutantStatus::Outside => {}
            MutantStatus::Unfinished => {
                return Err(EvidenceError::adapter(
                    self.adapter,
                    format!(
                        "{}: the status is {written:?}, so the run is not complete",
                        mutant()
                    ),
                ));
            }
            MutantStatus::Killed => self.unit(unit).killed += 1,
            MutantStatus::Survived => {
                let mutants = self.unit(unit);
                mutants.survived += 1;
                // All of them: `AdapterResult::from_entries` bounds the list and
                // counts what it leaves out.
                mutants.survivors.push(survivor());
            }
        }
        Ok(())
    }

    fn unit(&mut self, unit: Unit<'_>) -> &mut Mutants {
        let mutants = self.units.entry(unit.symbol.to_owned()).or_default();
        if mutants.path.is_none() {
            mutants.path = unit.path.map(str::to_owned);
        }
        mutants
    }

    /// Whether no mutant was killed.
    pub(super) fn is_without_kill(&self) -> bool {
        self.units.values().all(|mutants| mutants.killed == 0)
    }

    /// One entry for each unit with a mutant in the ratio, in symbol order.
    ///
    /// # Errors
    ///
    /// Refuses a report without a mutant in the ratio.
    #[implements("FR-033-AC-30", "FR-033-AC-31", "FR-033-AC-32", "FR-033-AC-36")]
    pub(super) fn into_result(self) -> Result<AdapterResult, EvidenceError> {
        if self.units.is_empty() {
            return Err(EvidenceError::adapter(
                self.adapter,
                "no mutant in the report was killed or survived — nothing was measured",
            ));
        }
        let entries = self.units.into_iter().map(entry_of).collect();
        Ok(AdapterResult::from_entries(entries))
    }
}

fn entry_of((symbol, mutants): (String, Mutants)) -> RunEntry {
    // What the tool found, not a threshold: whether a score is good enough is
    // the auditor's question.
    let outcome = if mutants.survived == 0 {
        Outcome::Pass
    } else {
        Outcome::Fail
    };
    let mut entry = RunEntry::new(symbol, outcome);
    entry.path = mutants.path;
    // A unit is created with its first mutant, so the divisor is never 0.
    #[allow(
        clippy::cast_precision_loss,
        reason = "each mutant takes bytes of a bounded report, so a count stays far below 2^53"
    )]
    let score = mutants.killed as f64 / (mutants.killed + mutants.survived) as f64;
    entry.score = Some(score);
    entry.metric = Some(MUTATION_SCORE_METRIC.to_owned());
    entry.survivors = Some(mutants.survivors).filter(|kept| !kept.is_empty());
    entry
}
