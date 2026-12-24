// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Multiplicity and mutation score — the two checks keyed on criticality.

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;

use crate::jsvalue::number_text;
use quoin_evidence::parse_timestamp;
use quoin_evidence::types::{Binding, Outcome, RunEntry, RunRecord, RunSource};
use quoin_finding_types::{Finding, FindingKind, Severity};
use quoin_quire_types::Obligation;

use super::class::with_class;
use super::input::AuditInput;

/// The mutation score an entry records, if it records one.
///
/// **Filtered on the entry's own `metric`, never on the tool name.**
/// `RunEntry::score` is deliberately generic — its own contract says "a
/// mutation score, a coverage percentage, a measured latency" — so reading
/// every scored entry would compare a p95 latency in milliseconds against a
/// floor of `0.8` and report the obligation as failing. The adapter names what
/// it measured at the point of recording (agent-ix/quoin#138), and an entry
/// without a `metric` is not a mutation score — no fallback read of the tool
/// string. `skip` carries no measurement: a skipped symbol's absent score is
/// not a zero.
fn mutation_score(entry: &RunEntry) -> Option<f64> {
    (entry.metric.as_deref() == Some(quoin_evidence::types::MUTATION_SCORE_METRIC)
        && entry.outcome != Outcome::Skip)
        .then_some(entry.score)
        .flatten()
}

/// Why a run with mutation scores measures nothing for an obligation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotCounted<'a> {
    /// It names no measured suite, and its own suite is not bound.
    NamesNoSuite,
    /// The measured suite has no recorded run.
    NoRun(&'a str),
    /// The measured suite is not bound to the obligation.
    NotBound(&'a str),
    /// The measured suite ran again, on other source or unknown, since.
    Older(&'a str),
}

/// Which runs measure an obligation.
#[derive(Debug, Default)]
pub struct MutationRuns<'a> {
    /// The runs whose mutation scores are the obligation's.
    pub counted: Vec<&'a RunRecord>,
    /// The suites whose mutation scores are not, in suite order.
    pub uncounted: Vec<(&'a str, NotCounted<'a>)>,
}

/// Whether both runs read the same, fully stated source (FR-296).
fn is_same_source(left: &RunRecord, right: &RunRecord) -> bool {
    match (&left.source, &right.source) {
        (
            Some(RunSource::Read {
                objects, unstated, ..
            }),
            Some(RunSource::Read {
                objects: other,
                unstated: other_unstated,
                ..
            }),
        ) => {
            !objects.is_empty()
                && objects == other
                && unstated.is_empty()
                && other_unstated.is_empty()
        }
        _ => false,
    }
}

/// The one place that decides which runs measure an obligation (FR-039): the
/// floor, the surviving mutants and the advisor all read it.
///
/// `runs` holds the newest run of each suite. `bindings` are those of the
/// obligation; one of a suite whose newest run is a mutation run binds nothing.
#[implements("FR-039-AC-18", "FR-039-AC-19", "FR-039-AC-21", "FR-039-AC-23")]
#[must_use]
pub fn mutation_runs<'a>(bindings: &[&Binding], runs: &[&'a RunRecord]) -> MutationRuns<'a> {
    let newest: BTreeMap<&str, &RunRecord> =
        runs.iter().map(|run| (run.suite.as_str(), *run)).collect();
    let bound: BTreeSet<&str> = bindings
        .iter()
        .map(|binding| binding.suite.as_str())
        .filter(|suite| {
            newest
                .get(suite)
                .is_some_and(|run| run.measured_suite.is_none())
        })
        .collect();
    let mut found = MutationRuns::default();
    for (&suite, &run) in &newest {
        let not_counted = match &run.measured_suite {
            None if bound.contains(suite) => None,
            None => Some(NotCounted::NamesNoSuite),
            Some(measured) => {
                let measured = measured.as_str();
                match newest.get(measured) {
                    None => Some(NotCounted::NoRun(measured)),
                    Some(_) if !bound.contains(measured) => Some(NotCounted::NotBound(measured)),
                    Some(tests)
                        if parse_timestamp(&run.timestamp) < parse_timestamp(&tests.timestamp)
                            && !is_same_source(run, tests) =>
                    {
                        Some(NotCounted::Older(measured))
                    }
                    Some(_) => None,
                }
            }
        };
        match not_counted {
            None => found.counted.push(run),
            Some(why) => {
                if run
                    .entries
                    .iter()
                    .any(|entry| mutation_score(entry).is_some())
                {
                    found.uncounted.push((suite, why));
                }
            }
        }
    }
    found
}

/// Fault-detection scores of the runs that measure this obligation.
///
/// Public for the advisor (agent-ix/quoin#158), which needs the same answer to
/// decide whether anything has measured that the tests discriminate. One
/// definition, so the auditor's finding and the advisor's recommendation
/// cannot disagree about what a score is.
#[must_use]
pub fn scores_for(bindings: &[&Binding], runs: &[&RunRecord]) -> Vec<f64> {
    mutation_runs(bindings, runs)
        .counted
        .iter()
        .flat_map(|run| run.entries.iter().filter_map(mutation_score))
        .collect()
}

/// Most uncounted mutation runs one summary names.
const MAX_UNCOUNTED_NAMED: usize = 5;

/// Why the mutation runs there are measure nothing for the obligation.
fn why_not_counted(uncounted: &[(&str, NotCounted<'_>)]) -> String {
    let reasons: Vec<String> = uncounted
        .iter()
        .take(MAX_UNCOUNTED_NAMED)
        .map(|(suite, why)| match why {
            NotCounted::NamesNoSuite => format!("{suite} names no measured suite"),
            NotCounted::NoRun(measured) => {
                format!("{suite} measured {measured}, which has no recorded run")
            }
            NotCounted::NotBound(measured) => {
                format!("{suite} measured {measured}, which is not bound to this criterion")
            }
            NotCounted::Older(measured) => {
                format!("{suite} is older than the newest run of {measured}, which it measured")
            }
        })
        .collect();
    let named = if reasons.is_empty() {
        String::new()
    } else {
        format!(" Not counted: {}.", reasons.join("; "))
    };
    format!(
        "{named} Record the mutation run in a suite of its own with --measured-suite naming the \
         suite of the tests."
    )
}

/// `Math.min(...values)` over a list the caller has already found non-empty.
///
/// `Math.min` propagates `NaN`, and every comparison against a `NaN` is false,
/// so a `NaN` score leaves the floor unmet-but-unreported rather than minting
/// a finding from a number nobody recorded.
fn math_min(values: &[f64]) -> f64 {
    values.iter().fold(f64::INFINITY, |smallest, &value| {
        if value.is_nan() || smallest.is_nan() {
            f64::NAN
        } else if value < smallest {
            value
        } else {
            smallest
        }
    })
}

/// Criticality can demand two independent methods.
///
/// "Independent" means two different suites: two symbols in one suite share a
/// harness, a fixture set and a failure mode, so counting them as two methods
/// would let one broken assumption look like corroboration. A suite in whose newest run
/// no bound test passed says nothing, so it is no method, and neither is a scan.
#[implements("FR-032-AC-8")]
#[must_use]
pub fn multiplicity_finding(
    obligation: &Obligation,
    bindings: &[(&Binding, &RunRecord)],
    input: &AuditInput,
) -> Option<Finding> {
    let demanding = input.multiplicity_requires.as_deref().unwrap_or_default();
    if demanding.is_empty() {
        return None;
    }
    let criticality = obligation
        .criticality
        .as_deref()
        .filter(|value| !value.is_empty())?;
    if !demanding.iter().any(|value| value == criticality) {
        return None;
    }

    // A real measurement. While `bind()` keyed on the obligation alone this set
    // could never hold more than one suite, so the finding fired on every
    // demanding obligation and no amount of evidence could clear it (#102).
    //
    // `new Set(...)` preserves insertion order, and the summary joins it: the
    // suites are listed in binding order, which the caller has already sorted.
    let mut suites: Vec<&str> = Vec::new();
    for (binding, _) in bindings.iter().filter(|(it, run)| it.has_passed(run)) {
        if !suites.contains(&binding.suite.as_str()) {
            suites.push(binding.suite.as_str());
        }
    }
    if suites.len() >= 2 {
        return None;
    }

    Some(Finding::new(
        FindingKind::INSUFFICIENT_MULTIPLICITY,
        &obligation.id,
        Severity::medium(),
        format!(
            "{id} is criticality {criticality}, which requires two independent methods, but \
             all its evidence comes from {suites}.",
            id = obligation.id,
            suites = suites.join(", ")
        ),
    ))
}

/// Criticality can demand that the tests have been shown to detect faults.
///
/// **Why this check exists at all.** Every other quality signal in this
/// program is a proxy — does the criterion use a vague verb, does it name a
/// concrete object. Those are word lists over an open vocabulary, and the
/// corpus already showed what that is worth: 1,201 distinct verb stems, of
/// which a built-in list of 13 covered 14.5%.
///
/// A mutation score is the direct answer to the question those proxies
/// approximate — *does the test discriminate the behaviour the criterion
/// describes?*
///
/// **quoin does not run the mutation tool** (ADR-0011: the consumer's CI
/// does). This reads a score somebody else recorded, which is why the absence
/// of one is reported rather than filled in.
#[must_use]
pub fn mutation_finding(
    obligation: &Obligation,
    bindings: &[&Binding],
    runs: &[&RunRecord],
    input: &AuditInput,
    class_floor: Option<(&str, f64)>,
) -> Option<Finding> {
    let Floor {
        ratio: floor,
        source,
    } = floor_for(obligation, input, class_floor)?;

    // A finding a class floor caused names the class, so a project that makes
    // class findings gate can tell it from one criticality caused.
    let named = |finding: Finding| match source {
        FloorSource::Class(class) => with_class(finding, class),
        FloorSource::Criticality(_) => finding,
    };
    let scores = scores_for(bindings, runs);
    if scores.is_empty() {
        let why = why_not_counted(&mutation_runs(bindings, runs).uncounted);
        // Distinct from `undischarged`: this obligation may be thoroughly
        // tested and still have nothing saying the tests detect anything. A
        // demanded threshold that cannot be evaluated is not a threshold met.
        return Some(named(Finding::new(
            FindingKind::UNMEASURED_MUTATION_SCORE,
            &obligation.id,
            Severity::medium(),
            format!(
                "{id} is {source}, which demands a mutation score of at \
                 least {floor}, and no run bound to it records one.{why}",
                id = obligation.id,
                floor = number_text(floor)
            ),
        )));
    }

    // The WORST score, not the mean. Averaging lets a well-tested symbol carry
    // a symbol whose mutants all survive, which is the case the threshold
    // exists to find.
    let worst = math_min(&scores);
    if worst >= floor {
        return None;
    }
    Some(named(Finding::new(
        FindingKind::INSUFFICIENT_MUTATION_SCORE,
        &obligation.id,
        Severity::medium(),
        format!(
            "{id} is {source}, which demands a mutation score of at least \
             {floor}; its weakest bound symbol scores {worst}.",
            id = obligation.id,
            floor = number_text(floor),
            worst = number_text(worst)
        ),
    )))
}

/// Who set a mutation ratio: the obligation's criticality or its software
/// safety class (FR-160). Displays as the sentence fragment a finding uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FloorSource<'a> {
    /// The obligation's FR-053 criticality value.
    Criticality(&'a str),
    /// The software safety class its requirement states.
    Class(&'a str),
}

impl std::fmt::Display for FloorSource<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Criticality(value) => write!(formatter, "criticality {value}"),
            Self::Class(value) => write!(formatter, "class {value}"),
        }
    }
}

/// The mutation ratio an obligation must reach, and what set it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Floor<'a> {
    /// The ratio, in `[0, 1]`.
    pub ratio: f64,
    /// Who set it.
    pub source: FloorSource<'a>,
}

/// The mutation floor an obligation's criticality or class demands, if either
/// declares one.
///
/// The two axes are separate and each selects its own floor. When both apply
/// the higher ratio is evaluated and the finding names the source that set it;
/// a tie goes to criticality, which is the floor that was there first.
#[must_use]
pub fn floor_for<'a>(
    obligation: &'a Obligation,
    input: &'a AuditInput,
    class_floor: Option<(&'a str, f64)>,
) -> Option<Floor<'a>> {
    let by_criticality = obligation
        .criticality
        .as_deref()
        .filter(|value| !value.is_empty())
        .and_then(|criticality| {
            let ratio = *input.mutation_floor.as_ref()?.get(criticality)?;
            Some(Floor {
                ratio,
                source: FloorSource::Criticality(criticality),
            })
        });
    let by_class = class_floor.map(|(class, ratio)| Floor {
        ratio,
        source: FloorSource::Class(class),
    });
    match (by_criticality, by_class) {
        (Some(criticality), Some(class)) if class.ratio > criticality.ratio => Some(class),
        (Some(criticality), _) => Some(criticality),
        (None, class) => class,
    }
}

/// Most `surviving-mutant` findings one obligation reports.
const MAX_SURVIVOR_FINDINGS: usize = 25;

/// One `surviving-mutant` finding per recorded survivor of each mutation-scored
/// symbol, in a suite bound to this obligation, whose score is below `floor`.
///
/// **Attribution is by suite, not by test.** A survivor here sits in code
/// exercised by a suite bound to the obligation; the evidence does not say which
/// test in that suite covers the obligation's behaviour. The finding carries the
/// locus (`path`, `line`, `symbol`) and the mutation so `spec-correctness` can
/// aim a regenerated property at it. Symbols that meet the floor report nothing.
/// Failing symbols come first, worst score first, so the cap cuts the least
/// informative survivors. Read from the same entries as [`scores_for`], on the
/// same `metric`; a skipped entry counts for nothing.
#[must_use]
pub fn surviving_mutant_findings(
    obligation: &Obligation,
    bindings: &[&Binding],
    runs: &[&RunRecord],
    floor: f64,
) -> Vec<Finding> {
    let mut failing: Vec<(f64, &RunEntry)> = Vec::new();
    for run in mutation_runs(bindings, runs).counted {
        for entry in &run.entries {
            if let Some(score) = mutation_score(entry)
                && score < floor
            {
                failing.push((score, entry));
            }
        }
    }
    failing.sort_by(|left, right| {
        left.0
            .total_cmp(&right.0)
            .then_with(|| left.1.symbol.as_str().cmp(right.1.symbol.as_str()))
    });

    let mut found = Vec::new();
    for (score, entry) in failing {
        let symbol = entry.symbol.as_str();
        for survivor in entry.survivors.as_deref().unwrap_or_default() {
            if found.len() >= MAX_SURVIVOR_FINDINGS {
                return found;
            }
            let mut finding = Finding::new(
                FindingKind::SURVIVING_MUTANT,
                &obligation.id,
                Severity::medium(),
                format!(
                    "`{mutation}` in {symbol} (score {score}, floor {floor}) survived the tests \
                     of a suite bound to {id}.",
                    mutation = survivor.mutation,
                    score = number_text(score),
                    floor = number_text(floor),
                    id = obligation.id
                ),
            );
            finding.path.clone_from(&entry.path);
            finding.line = survivor.line;
            finding.symbol = Some(symbol.to_owned());
            finding.remedy = Some(format!(
                "Check whether {id}'s tests exercise this behaviour; strengthen them or the \
                 criterion's wording so this mutation fails.",
                id = obligation.id
            ));
            found.push(finding);
        }
    }
    found
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]
mod tests {
    use super::math_min;

    #[test]
    fn the_minimum_propagates_a_nan_rather_than_ignoring_it() {
        assert!(math_min(&[0.9, f64::NAN]).is_nan());
        assert!((math_min(&[0.9, 0.4, 1.0]) - 0.4).abs() < f64::EPSILON);
    }
}
#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]
mod measured_tests {
    use ix_trace_rs::trace;
    use quoin_evidence::types::{Binding, RunRecord};
    use serde_json::json;

    use super::{is_same_source, mutation_runs, scores_for};

    fn run(suite: &str, second: u32, measured: Option<&str>, object: Option<&str>) -> RunRecord {
        let mut value = json!({
            "schemaVersion": 1, "suite": suite, "tool": "t 1.0.0",
            "timestamp": format!("2026-12-22T00:00:0{second}Z"),
            "entries": [{"symbol": "s", "outcome": "pass", "score": 0.5, "metric": "mutation-score"}],
        });
        if let Some(measured) = measured {
            value["measuredSuite"] = json!(measured);
        }
        if let Some(id) = object {
            value["source"] = json!({"state": "read", "unstated": {},
                "objects": {"src": {"mode": "040000", "id": id}}});
        }
        serde_json::from_value(value).unwrap()
    }

    fn binding() -> Binding {
        serde_json::from_value(json!({"obligation": "O", "suite": "T", "symbols": ["s"]})).unwrap()
    }

    #[test]
    #[trace("FR-039-AC-19")]
    fn an_older_mutation_run_counts_only_on_the_same_source() {
        let binding = binding();
        let tests = run("T", 2, None, Some("aa"));
        for (second, object, counts) in [
            (1, Some("aa"), true),
            (1, Some("bb"), false),
            (1, None, false),
            (2, Some("bb"), true),
            (3, None, true),
        ] {
            let mutation = run("M", second, Some("T"), object);
            let found = mutation_runs(&[&binding], &[&tests, &mutation]);
            assert_eq!(
                found.counted.iter().any(|run| run.suite.as_str() == "M"),
                counts,
                "second {second}, object {object:?}"
            );
        }
        let none = run("T", 2, None, None);
        assert!(!is_same_source(&none, &none));
    }

    #[test]
    #[trace("FR-039-AC-21", "FR-039-AC-23")]
    fn a_suite_whose_newest_run_is_a_mutation_run_binds_nothing() {
        let binding = binding();
        let turned = run("T", 2, Some("X"), None);
        let other = run("M", 3, Some("T"), None);
        assert_eq!(scores_for(&[&binding], &[&turned, &other]), [] as [f64; 0]);
        let tests = run("T", 2, None, None);
        assert_eq!(scores_for(&[&binding], &[&tests, &other]), [0.5, 0.5]);
    }
}
