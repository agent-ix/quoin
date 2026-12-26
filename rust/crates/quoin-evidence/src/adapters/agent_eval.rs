// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `cli-agent-evals` reports → run entries, one per scenario (FR-042).
//!
//! **Why this is worth an adapter at all.** An eval drives the real agent
//! through the real CLI, which makes it the most convincing verification this
//! project has — and until FR-042 the least recorded. `quire coverage`
//! reconciles matrix rows against test symbols in code; eval scenarios are data
//! in `evals/scenarios/index.mjs`, so they mint no symbol and can never back a
//! row. Measured at the time of writing: **71 unbacked rows** across
//! `spec/evals.md`, FR-028 and FR-038, every one of them a criterion whose ✅
//! rested on somebody having run the evals (SR-008 FND-001).
//!
//! **The scenario id IS the symbol.** `TC-EV-054` is what the matrix row names
//! and what the report keys on, so no mapping is needed and none is invented.

use ix_trace_rs::implements;
use serde_json::Value;

use super::shape::{Members, no_repeated_member};
use super::{AdapterResult, UnrepresentedResult};
use crate::error::EvidenceError;
use crate::types::{Outcome, RunEntry};

const EVAL: Members<'static> = Members::of("agent-eval");

/// Parse a `cli-agent-evals` report.
///
/// # Errors
///
/// Refuses input that is not JSON, a document with no `results` array or an
/// empty one, a result without an `id` or without a run, a pass rate that is no
/// share of the runs or contradicts `ok`, a member of another type than the
/// harness writes, and a report whose own totals do not match its results.
#[implements("FR-033-AC-23", "FR-033-AC-25", "FR-033-AC-26", "FR-033-AC-45")]
pub fn parse_agent_eval(raw: &str) -> Result<AdapterResult, EvidenceError> {
    no_repeated_member(raw, refuse)?;
    let report: Value = serde_json::from_str(raw)
        .map_err(|error| EvidenceError::adapter("agent-eval", format!("not JSON: {error}")))?;
    let results = EVAL
        .list(&report, "results")?
        .ok_or_else(|| refuse(r#"expected a cli-agent-evals report with a "results" array"#))?;

    let mut entries: Vec<RunEntry> = Vec::new();
    let mut unrepresented: Vec<UnrepresentedResult> = Vec::new();
    for (index, result) in results.iter().enumerate() {
        let label = format!("result {}", index.saturating_add(1));
        let members = EVAL.at(&label);
        let id = members
            .name(result, "id")?
            .ok_or_else(|| refuse(format!("{label} has no `id`")))?;
        let ok = members.flag(result, "ok")? == Some(true);
        let mut entry = RunEntry::new(
            id,
            // `ok` is the suite's own verdict over `repeats` runs — a scenario
            // that passed 1 of 3 is NOT a pass, and recomputing that here would
            // be a second opinion on a question the harness already answered.
            if ok { Outcome::Pass } else { Outcome::Fail },
        );
        // The scenario id is also the trace id. Stated rather than mapped.
        entry.trace_ids = Some(vec![id.to_owned()]);
        match result.get("passRate").filter(|rate| !rate.is_null()) {
            None => {}
            Some(rate) => match rate.as_str().and_then(ratio) {
                Some((_, 0.0)) => {
                    return Err(refuse(format!(
                        "scenario {id} ran 0 times, so it proves nothing"
                    )));
                }
                Some((passed, total)) => {
                    if passed < 0.0 || passed > total || (ok && passed < total) {
                        return Err(refuse(format!(
                            "the pass rate {rate} of scenario {id} is no share of its runs, or contradicts `ok: {ok}`"
                        )));
                    }
                    entry.score = Some(passed / total);
                }
                None => unrepresented.push(UnrepresentedResult {
                    symbol: id.to_owned(),
                    state: "passRate".to_owned(),
                    reason: format!("{rate} is no pass rate, so the scenario has no score"),
                }),
            },
        }
        entries.push(entry);
    }

    if entries.is_empty() {
        // A report with no results is a suite that ran nothing. Recording it
        // would manufacture evidence from a file proving only that the harness
        // started.
        return Err(EvidenceError::adapter(
            "agent-eval",
            "no scenario results in the report — did the suite run?",
        ));
    }
    check_totals(&report, &entries)?;
    Ok(AdapterResult {
        unrepresented: (!unrepresented.is_empty()).then_some(unrepresented),
        ..AdapterResult::from_entries(entries)
    })
}

fn refuse(message: impl Into<String>) -> EvidenceError {
    EvidenceError::adapter("agent-eval", message)
}

/// Compare the totals of the report with its results. The harness computes
/// `successRate` and `ok` from the same list, so a difference means that
/// results are missing or changed.
#[implements("FR-033-AC-25")]
fn check_totals(report: &Value, entries: &[RunEntry]) -> Result<(), EvidenceError> {
    let passed = entries
        .iter()
        .filter(|entry| entry.outcome == Outcome::Pass)
        .count();
    let read = format!("{passed}/{}", entries.len());
    if let Some(aggregates) = EVAL.object(report, "aggregates")?
        && let Some(stated) = EVAL.text(aggregates, "aggregates.successRate")?
        && stated.trim() != read
    {
        return Err(refuse(format!(
            "`successRate` is {stated:?} but the results give {read} — the report is not complete"
        )));
    }
    if EVAL.flag(report, "ok")? == Some(false) && passed == entries.len() {
        return Err(refuse(
            "the report says `ok: false` but lists no failed scenario — the report is not complete",
        ));
    }
    Ok(())
}

/// The two numbers of a `passRate` such as `"2/3"`: the runs that passed and
/// the runs that were made.
///
/// The ratio is recorded as the score because a scenario that passes two runs
/// in three is flaky rather than passing, and `outcome` alone cannot say so —
/// but note this is NOT a mutation score: agent-ix/quoin#138 is why `score`
/// needs a metric discriminator before any threshold reads it, and this adapter
/// sets none.
fn ratio(rate: &str) -> Option<(f64, f64)> {
    let (passed, total) = rate.split_once('/')?;
    let number = |text: &str| {
        text.trim()
            .parse::<f64>()
            .ok()
            .filter(|number| number.is_finite())
    };
    Some((number(passed)?, number(total)?))
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]
mod tests {
    use super::parse_agent_eval;
    use crate::types::Outcome;
    use ix_trace_rs::trace;

    /// One entry per scenario, keyed on the scenario id, which is its own
    /// trace id — and the harness's own verdict is taken rather than recomputed
    /// from the pass rate, which is kept because "flaky" and "failing" are
    /// different facts.
    ///
    /// Provenance: quoin#458
    #[trace("FR-042-AC-1", "FR-042-AC-2", "FR-042-AC-3", "FR-042-CON-2")]
    #[test]
    fn tc_458_220_keys_each_entry_on_the_scenario_id_and_traces_it_to_itself() {
        let result = parse_agent_eval(
            r#"{"results":[
                {"id":"TC-EV-054","ok":true,"passRate":"3/3"},
                {"id":"TC-EV-055","ok":false,"passRate":"2/3"},
                {"id":"TC-EV-056","ok":true}
            ]}"#,
        )
        .unwrap();
        let symbols: Vec<&str> = result.entries.iter().map(|e| e.symbol.as_str()).collect();
        assert_eq!(symbols, ["TC-EV-054", "TC-EV-055", "TC-EV-056"]);
        assert_eq!(
            result.entries[0].trace_ids.as_deref(),
            Some(["TC-EV-054".to_owned()].as_slice())
        );
        assert_eq!(result.entries[1].outcome, Outcome::Fail);
        assert!((result.entries[1].score.unwrap() - 2.0 / 3.0).abs() < f64::EPSILON);
        assert!(result.entries[2].score.is_none());
        // `metric` stays unset: a pass rate is not a mutation score (quoin#138).
        assert!(result.entries[0].metric.is_none());
    }

    #[trace("FR-034-AC-39")]
    #[test]
    fn an_absent_ok_is_a_failure_and_another_type_is_refused() {
        let result = parse_agent_eval(r#"{"results":[{"id":"a"}]}"#).unwrap();
        assert_eq!(result.entries[0].outcome, Outcome::Fail);
        let error = parse_agent_eval(r#"{"results":[{"id":"a","ok":"true"}]}"#).unwrap_err();
        assert!(error.to_string().contains("`ok` is not true or false"));
    }

    /// A suite that ran nothing. Recording it would manufacture evidence from
    /// a file proving only that the harness started.
    ///
    /// Provenance: quoin#458
    #[trace("FR-042-AC-4")]
    #[test]
    fn tc_458_221_refuses_a_report_with_no_results() {
        assert_eq!(
            parse_agent_eval(r#"{"results":[]}"#)
                .unwrap_err()
                .to_string(),
            "agent-eval: no scenario results in the report — did the suite run?"
        );
        assert_eq!(
            parse_agent_eval("{}").unwrap_err().to_string(),
            "agent-eval: expected a cli-agent-evals report with a \"results\" array"
        );
        assert!(
            parse_agent_eval("{{")
                .unwrap_err()
                .to_string()
                .contains("not JSON")
        );
    }
}
