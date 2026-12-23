// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `cargo-mutants` `outcomes.json` → one entry per mutated `FUNCTION`.
//!
//! The reason this format is a reference adapter: it is the only one of the
//! three original formats with a native numeric result, so it is the one that
//! proves the contract carries more than pass/fail (agent-ix/quoin#114). A
//! contract designed without exercising `score` would be designed blind.
//!
//! **What `symbol` means here is not what it means for `JUnit`.** cargo-mutants
//! exercises PRODUCTION functions, not test symbols, so an entry names
//! `src/path.rs::function` — the thing mutated. This adapter does not bind an
//! entry to a requirement. quire's `#[implements("FR-n")]` relation
//! (`implements` in `quire coverage --json`) links production symbols to
//! requirements, but only a few are annotated, and survivor attribution
//! (FR-039) works at suite level and does not read it.

use std::collections::BTreeMap;

use ix_trace_rs::implements;
use serde::Deserialize;

use super::{AdapterResult, UnrepresentedResult};
use crate::error::EvidenceError;
use crate::types::{MUTATION_SCORE_METRIC, Outcome, RunEntry, Survivor};

#[derive(Deserialize)]
struct MutantScenario {
    file: Option<String>,
    function: Option<MutantFunction>,
    /// cargo-mutants' own description, e.g. `replace f -> bool with true`.
    name: Option<String>,
    span: Option<MutantSpan>,
}

#[derive(Deserialize)]
struct MutantSpan {
    start: Option<MutantPosition>,
}

#[derive(Deserialize)]
struct MutantPosition {
    line: Option<u64>,
}

#[derive(Deserialize)]
struct MutantFunction {
    function_name: Option<String>,
}

/// `"Baseline"` (a string) or `{ "Mutant": … }` (an object).
#[derive(Deserialize)]
enum Scenario {
    Baseline,
    Mutant(MutantScenario),
}

#[derive(Deserialize)]
struct MutantOutcome {
    scenario: Scenario,
    summary: String,
}

#[derive(Deserialize)]
struct Report {
    outcomes: Option<Vec<serde_json::Value>>,
    caught: Option<u64>,
    missed: Option<u64>,
    timeout: Option<u64>,
    unviable: Option<u64>,
    /// Mutants that were only built (`--check`).
    success: Option<u64>,
    total_mutants: Option<u64>,
    /// `null` until the run ends. A version that states no such member says
    /// nothing about its end.
    #[serde(default, deserialize_with = "stated")]
    end_time: Option<serde_json::Value>,
}

/// A member that is present, `null` included.
fn stated<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<serde_json::Value>, D::Error> {
    serde_json::Value::deserialize(deserializer).map(Some)
}

fn refuse(message: impl Into<String>) -> EvidenceError {
    EvidenceError::adapter("cargo-mutants", message)
}

/// `<file>::<function>`, or the file alone for a mutant outside any function.
fn symbol_of(mutant: &MutantScenario) -> Option<String> {
    let file = mutant.file.as_deref().unwrap_or("").trim();
    let function = mutant
        .function
        .as_ref()
        .and_then(|f| f.function_name.as_deref())
        .unwrap_or("")
        .trim();
    if file.is_empty() {
        return None;
    }
    if function.is_empty() {
        return Some(file.to_owned());
    }
    Some(format!("{file}::{function}"))
}

/// `name` without its `<file>:<line>:<col>: ` locus prefix, which cargo-mutants
/// writes in front of the description (`src/lib.rs:6:7: replace + with * in add`).
/// The line is kept separately, from the span.
fn description_of<'a>(name: &'a str, file: &str) -> &'a str {
    name.strip_prefix(file)
        .and_then(|rest| rest.strip_prefix(':'))
        .and_then(|rest| rest.split_once(": "))
        .filter(|(locus, _)| {
            !locus.is_empty() && locus.chars().all(|c| c.is_ascii_digit() || c == ':')
        })
        .map_or(name, |(_, description)| description)
}

/// The line and description of a mutant the tests did not kill.
fn survivor_of(mutant: &MutantScenario, summary: &str) -> Survivor {
    let name = mutant.name.as_deref().map_or_default(str::trim);
    let file = mutant.file.as_deref().unwrap_or_default().trim();
    let described = description_of(name, file);
    Survivor::new(
        mutant
            .span
            .as_ref()
            .and_then(|span| span.start.as_ref())
            .and_then(|start| start.line),
        if described.is_empty() {
            summary
        } else {
            described
        },
    )
}

/// What the outcomes of a report say, by function.
#[derive(Default)]
struct Tally {
    caught: BTreeMap<String, u64>,
    /// Missed and timed-out mutants.
    missed: BTreeMap<String, u64>,
    survivors: BTreeMap<String, Vec<Survivor>>,
    timeouts: u64,
    /// `Unviable` mutants do not compile, so they exercised no test and belong
    /// in no denominator. Including them would depress every score by an amount
    /// that says nothing about the suite.
    unviable: u64,
    built_only: u64,
}

impl Tally {
    /// Add one outcome, or refuse one that is no result of a mutant.
    fn add(&mut self, number: usize, outcome: MutantOutcome) -> Result<(), EvidenceError> {
        let summary = outcome.summary.as_str();
        let mutant = match outcome.scenario {
            Scenario::Baseline if summary == "Success" => return Ok(()),
            Scenario::Baseline => {
                return Err(refuse(format!(
                    "the baseline ended with {summary} — the tests fail without a mutant, so no result says anything"
                )));
            }
            Scenario::Mutant(mutant) => mutant,
        };
        let symbol =
            symbol_of(&mutant).ok_or_else(|| refuse(format!("outcome {number} names no file")))?;
        match summary {
            "CaughtMutant" => *self.caught.entry(symbol).or_default() += 1,
            // A `Timeout` is a mutant the suite did not kill. Counting it as
            // caught would report a gap as coverage.
            "MissedMutant" | "Timeout" => {
                self.timeouts += u64::from(summary == "Timeout");
                self.survivors
                    .entry(symbol.clone())
                    .or_default()
                    .push(survivor_of(&mutant, summary));
                *self.missed.entry(symbol).or_default() += 1;
            }
            "Unviable" => self.unviable += 1,
            "Success" => self.built_only += 1,
            _ => {
                return Err(refuse(format!(
                    "outcome {number} ended with {summary:?}, which is no result of a mutant"
                )));
            }
        }
        Ok(())
    }

    /// Refuse a report that counts more mutants than its outcomes list.
    #[implements("FR-033-AC-23", "FR-033-AC-24")]
    fn check_complete(&self, report: &Report) -> Result<(), EvidenceError> {
        let caught: u64 = self.caught.values().sum();
        let survived: u64 = self.missed.values().sum();
        for (name, counted, listed) in [
            ("caught", report.caught, caught),
            (
                "missed",
                report.missed,
                survived.saturating_sub(self.timeouts),
            ),
            ("timeout", report.timeout, self.timeouts),
            ("unviable", report.unviable, self.unviable),
            ("success", report.success, self.built_only),
            (
                "total",
                report.total_mutants,
                caught + survived + self.unviable + self.built_only,
            ),
        ] {
            if let Some(counted) = counted.filter(|counted| *counted > listed) {
                return Err(refuse(format!(
                    "the report counts {counted} {name} but its outcomes list {listed} — the report is not complete"
                )));
            }
        }
        Ok(())
    }

    /// What the entries leave out, for the answer.
    #[implements("FR-033-AC-24")]
    fn left_out(&self, states_end: bool) -> Vec<UnrepresentedResult> {
        let mut named = Vec::new();
        let mut name = |state: &str, reason: String| {
            named.push(UnrepresentedResult {
                symbol: "cargo-mutants".to_owned(),
                state: state.to_owned(),
                reason,
            });
        };
        if !states_end {
            name(
                "no end time",
                "the report does not state that the run ended, so mutants can be missing"
                    .to_owned(),
            );
        }
        if self.unviable > 0 {
            name(
                "unviable",
                format!(
                    "mutants that did not compile and are in no score: {}",
                    self.unviable
                ),
            );
        }
        if self.built_only > 0 {
            name(
                "built only",
                format!(
                    "mutants that no test ran on and are in no score: {}",
                    self.built_only
                ),
            );
        }
        named
    }
}

/// Parse `mutants.out/outcomes.json`.
///
/// # Errors
///
/// Refuses input that is not JSON, input with no `outcomes` array, a run that
/// did not end or whose baseline did not succeed, an outcome that cannot be
/// read, a report that counts more mutants than its outcomes list, and one in
/// which no viable mutant was run.
#[implements("FR-033-AC-8", "FR-033-AC-10", "FR-033-AC-23", "FR-033-AC-24")]
pub fn parse_cargo_mutants(raw: &str) -> Result<AdapterResult, EvidenceError> {
    let mut report: Report = serde_json::from_str(raw).map_err(|error| {
        EvidenceError::adapter("cargo-mutants", format!("input is not JSON: {error}"))
    })?;
    if report.end_time == Some(serde_json::Value::Null) {
        return Err(refuse(
            "`end_time` is null — the run did not end, so mutants are missing",
        ));
    }
    let outcomes = report.outcomes.take().ok_or_else(|| {
        EvidenceError::adapter(
            "cargo-mutants",
            "no `outcomes` array — expected the contents of mutants.out/outcomes.json",
        )
    })?;

    let mut tally = Tally::default();
    for (index, mut value) in outcomes.into_iter().enumerate() {
        let number = index.saturating_add(1);
        quoin_store::drop_zero_sign(&mut value);
        let outcome = serde_json::from_value(value)
            .map_err(|error| refuse(format!("outcome {number} cannot be read: {error}")))?;
        tally.add(number, outcome)?;
    }
    tally.check_complete(&report)?;
    let left_out = tally.left_out(report.end_time.is_some());
    let Tally {
        caught,
        missed,
        mut survivors,
        ..
    } = tally;

    // `BTreeMap` keys are already in byte order, which is the sort the retained
    // `[...new Set(...)].sort()` produces for the ASCII paths cargo-mutants
    // emits.
    let mut symbols: Vec<&String> = caught.keys().chain(missed.keys()).collect();
    symbols.sort_unstable();
    symbols.dedup();
    if symbols.is_empty() {
        return Err(EvidenceError::adapter(
            "cargo-mutants",
            "no viable mutants in the report — nothing was measured",
        ));
    }

    let entries: Vec<RunEntry> = symbols
        .into_iter()
        .map(|symbol| {
            let hit = caught.get(symbol).copied().unwrap_or(0);
            let survived = missed.get(symbol).copied().unwrap_or(0);
            let viable = hit + survived;
            let mut entry = RunEntry::new(
                symbol.clone(),
                // The TOOL's own classification, not a threshold. A surviving
                // mutant is a demonstrated gap in the suite; calling it "fail"
                // reports what cargo-mutants found. Deciding whether a score is
                // ACCEPTABLE is the auditor's job, never this adapter's.
                if survived == 0 { Outcome::Pass } else { Outcome::Fail },
            );
            // `viable` is never 0: `symbols` is the union of the caught and
            // missed keys, so every symbol here has at least one mutant on one
            // side. A zero-guard would be a branch no input can reach.
            #[allow(
                clippy::cast_precision_loss,
                reason = "a mutant count large enough to lose f64 precision (2^53) is not a report cargo-mutants can produce; the retained TypeScript divides two doubles here and the store holds the same double"
            )]
            let score = hit as f64 / viable as f64;
            entry.score = Some(score);
            // The measurement is named where it is recorded (quoin#138).
            entry.metric = Some(MUTATION_SCORE_METRIC.to_owned());
            entry.survivors = survivors.remove(symbol).filter(|kept| !kept.is_empty());
            entry
        })
        .collect();

    let mut result = AdapterResult::from_entries(entries);
    if !left_out.is_empty() {
        result
            .unrepresented
            .get_or_insert_default()
            .extend(left_out);
    }
    Ok(result)
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]
mod tests {
    use super::parse_cargo_mutants;
    use crate::types::{MUTATION_SCORE_METRIC, Outcome};
    use ix_trace_rs::trace;

    const REPORT: &str = r#"{"outcomes":[
      {"scenario":"Baseline","summary":"Success"},
      {"scenario":{"Mutant":{"file":"src/a.rs","function":{"function_name":"f"}}},"summary":"CaughtMutant"},
      {"scenario":{"Mutant":{"file":"src/a.rs","function":{"function_name":"f"}}},"summary":"MissedMutant"},
      {"scenario":{"Mutant":{"file":"src/a.rs","function":{"function_name":"f"}}},"summary":"Unviable"},
      {"scenario":{"Mutant":{"file":"src/b.rs","function":{"function_name":"g"}}},"summary":"CaughtMutant"},
      {"scenario":{"Mutant":{"file":"src/c.rs","function":{"function_name":"h"}}},"summary":"Timeout"}
    ]}"#;

    #[test]
    fn scores_each_function_over_its_viable_mutants_only() {
        let result = parse_cargo_mutants(REPORT).unwrap();
        let symbols: Vec<&str> = result.entries.iter().map(|e| e.symbol.as_str()).collect();
        assert_eq!(symbols, ["src/a.rs::f", "src/b.rs::g", "src/c.rs::h"]);
        // Unviable is in neither numerator nor denominator: 1 of 2, not 1 of 3.
        assert!((result.entries[0].score.unwrap() - 0.5).abs() < f64::EPSILON);
        assert_eq!(result.entries[0].outcome, Outcome::Fail);
        assert!((result.entries[1].score.unwrap() - 1.0).abs() < f64::EPSILON);
        assert_eq!(result.entries[1].outcome, Outcome::Pass);
        // A timeout is a missed mutant.
        assert!(result.entries[2].score.unwrap().abs() < f64::EPSILON);
        assert_eq!(result.entries[2].outcome, Outcome::Fail);
        assert_eq!(
            result.entries[0].metric.as_deref(),
            Some(MUTATION_SCORE_METRIC)
        );
    }

    /// A missed mutant whose span line is `-0` still counts against the score.
    #[trace("FR-033-AC-8", "FR-033-AC-10")]
    #[test]
    fn a_missed_mutant_on_line_negative_zero_is_not_dropped() {
        let result = parse_cargo_mutants(
            r#"{"outcomes":[
              {"scenario":{"Mutant":{"file":"a.rs","function":{"function_name":"f"}}},"summary":"CaughtMutant"},
              {"scenario":{"Mutant":{"file":"a.rs","function":{"function_name":"f"},"name":"n",
                "span":{"start":{"line":-0}}}},"summary":"MissedMutant"}]}"#,
        )
        .unwrap();
        let entry = &result.entries[0];
        assert_eq!(entry.outcome, Outcome::Fail);
        assert!((entry.score.unwrap() - 0.5).abs() < f64::EPSILON);
        assert_eq!(entry.survivors.as_ref().unwrap()[0].line, Some(0));
    }

    #[test]
    fn refuses_a_report_with_no_viable_mutant() {
        let error =
            parse_cargo_mutants(r#"{"outcomes":[{"scenario":"Baseline","summary":"Success"}]}"#)
                .unwrap_err();
        assert_eq!(
            error.to_string(),
            "cargo-mutants: no viable mutants in the report — nothing was measured"
        );
    }

    #[test]
    fn refuses_a_report_with_no_outcomes_array() {
        let error = parse_cargo_mutants("{}").unwrap_err();
        assert_eq!(
            error.to_string(),
            "cargo-mutants: no `outcomes` array — expected the contents of mutants.out/outcomes.json"
        );
    }
}
