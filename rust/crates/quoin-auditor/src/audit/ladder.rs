// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! One obligation's pass down the check ladder.
//!
//! The ladder is **one finding per obligation**, in a fixed order, with one
//! exception the retained source makes deliberately: the pre-guard
//! `unknown-method` check does not stop it.
//! An unbound obligation with an uncatalogued method is BOTH undischarged AND
//! unknown-method, and hiding either behind the other cost a reader the
//! ability to see both facts (agent-ix/quoin#165).
//!
//! Each rung is its own function returning `Option<Finding>`, so the order is
//! readable in one screen of [`run`] and no rung can silently fall through
//! into the next one's data.

use std::collections::BTreeSet;

use ix_trace_rs::implements;
use quoin_combinatorial::js;
use quoin_combinatorial::{
    Configuration, DimensionName, DimensionValue, parse_space, tway_coverage,
};
use quoin_evidence::types::{Binding, IndependenceStatus, Outcome, RunRecord};
use quoin_finding_types::{Finding, FindingKind, Severity, UnevaluatedCheck};
use quoin_quire_types::Obligation;

use super::class::{SOURCE_PROFILE, independence_finding, with_class};
use super::input::AuditInput;
use super::method::{method_conformance, unknown_method_finding};
use super::mocks::{mocked_bindings, mocked_finding};
use super::scores::{
    FloorSource, floor_for, multiplicity_finding, mutation_finding, surviving_mutant_findings,
};
use super::stale::stale_evidence;
use super::{ClassIndependenceAssessment, Indexed, Pass, is_insufficient};
use crate::error::AuditorError;

/// One binding and the run that records its suite.
pub(super) type Paired<'a> = (&'a Binding, &'a RunRecord);

/// Run one obligation down the ladder.
pub(super) fn run(
    input: &AuditInput,
    indexed: &Indexed<'_>,
    obligation: &Obligation,
    bindings: &[&Binding],
    class_assessment: Option<&ClassIndependenceAssessment>,
) -> Result<Pass, AuditorError> {
    let mut pass = Pass {
        findings: Vec::new(),
        unevaluated: Vec::new(),
        independence: Vec::new(),
        completed: false,
    };
    let catalog = input.catalog.as_ref();

    // ── 0. Unknown method ──
    // A pure statement-vs-catalog comparison: it needs no bindings, no runs and
    // no evidence store, so it is asked BEFORE the binding guard. Behind it,
    // the one check that pays off on day one of adoption could never fire on an
    // unadopted repository, whose every obligation is unbound.
    if let Some(unknown) = unknown_method_finding(obligation, catalog) {
        pass.findings.push(unknown);
    }

    if bindings.is_empty() {
        match undecided_origin(indexed, obligation) {
            Some(check) => pass.unevaluated.push(check),
            None => pass.findings.push(undischarged(indexed, obligation)),
        }
        return Ok(pass);
    }
    if let Some(finding) = stale_evidence(indexed, obligation, bindings) {
        pass.findings.push(finding);
        return Ok(pass);
    }

    // ── Mocked confirmation (#204) ──
    if let Some(check) = uninspected_suites(indexed, obligation, bindings) {
        pass.unevaluated.push(check);
    }
    let mocked = mocked_bindings(obligation, bindings, indexed.injections);
    // Reported only when EVERY binding is mocked. One suite standing in a
    // dependency while another exercises the real path is ordinary test design.
    if !mocked.is_empty()
        && mocked.len() == bindings.len()
        && let Some(finding) = mocked_finding(obligation, &mocked)
    {
        pass.findings.push(finding);
        return Ok(pass);
    }

    if let Some(finding) = vacuous_scan(indexed, obligation, bindings) {
        pass.findings.push(finding);
        return Ok(pass);
    }

    // ── Independence: the profile's, then the class's ──
    if independence_failed(input, indexed, obligation, class_assessment, &mut pass) {
        return Ok(pass);
    }

    // Every remaining check reasons over run entries, so a binding backed only
    // by a scan has nothing more to answer here.
    let paired: Vec<Paired<'_>> = bindings
        .iter()
        .filter_map(|binding| {
            indexed
                .runs_by_suite
                .get(binding.suite.as_str())
                .map(|run| (*binding, *run))
        })
        .collect();
    if paired.is_empty() {
        return Ok(pass);
    }

    // Does NOT stop the ladder: an older run is a fact about freshness, and the
    // checks below are facts about content.
    if let Some(finding) = vacuous_run(obligation, &paired) {
        pass.findings.push(finding);
        return Ok(pass);
    }
    if let Some(finding) = combinatorial_gap(obligation, &paired)? {
        pass.findings.push(finding);
        return Ok(pass);
    }
    if let Some(finding) = method_conformance(obligation, &paired, catalog) {
        pass.findings.push(finding);
        return Ok(pass);
    }
    if let Some(finding) = multiplicity_finding(obligation, bindings, input) {
        pass.findings.push(finding);
        return Ok(pass);
    }
    let run_bindings: Vec<&Binding> = paired.iter().map(|(binding, _)| *binding).collect();
    let runs: Vec<&RunRecord> = paired.iter().map(|(_, run)| *run).collect();
    let class_floor = indexed
        .class
        .as_ref()
        .and_then(|class| class.mutation_floor(&obligation.id));
    if let Some(finding) = mutation_finding(obligation, &run_bindings, &runs, input, class_floor) {
        let missed_floor = finding.kind == FindingKind::INSUFFICIENT_MUTATION_SCORE;
        pass.findings.push(finding);
        if missed_floor && let Some(floor) = floor_for(obligation, input, class_floor) {
            let survivors =
                surviving_mutant_findings(obligation, &run_bindings, &runs, floor.ratio);
            pass.findings
                .extend(survivors.into_iter().map(|finding| match floor.source {
                    FloorSource::Class(class) => with_class(finding, class),
                    FloorSource::Criticality(_) => finding,
                }));
        }
        return Ok(pass);
    }
    pass.completed = true;
    Ok(pass)
}

/// Profile-selected independence, then the class's own (FR-094, FR-160).
///
/// A property of the obligation→evidence relationships, not a guessed property
/// of roles, method names, or tool vendors. The profile is asked only for exact
/// obligations it projected into the policy; the class for obligations whose
/// requirement states a class that lists dimensions. The two are assessed on
/// their own dimensions and never united: each failure is its own finding.
/// True when either failed.
fn independence_failed(
    input: &AuditInput,
    indexed: &Indexed<'_>,
    obligation: &Obligation,
    class_assessment: Option<&ClassIndependenceAssessment>,
    pass: &mut Pass,
) -> bool {
    let assessment = indexed
        .independence_by_obligation
        .get(obligation.id.as_str())
        .and_then(|id| indexed.assessed_requirements.get(*id).copied())
        .filter(|_| input.independence_policy.is_some());
    let mut failed = false;
    if let Some(assessment) = assessment {
        pass.independence.push(assessment.clone());
        if is_insufficient(assessment) {
            let mut finding = Finding::new(
                FindingKind::INSUFFICIENT_INDEPENDENCE,
                &obligation.id,
                Severity::medium(),
                assessment.summary.clone(),
            );
            // Two sources can now fail one obligation, so each finding says
            // which (FR-160-AC-10). Without a class policy there is one source
            // and the finding is what it always was.
            if indexed.class.is_some() {
                finding
                    .other
                    .insert("source".to_owned(), serde_json::json!(SOURCE_PROFILE));
            }
            pass.findings.push(finding);
            failed = true;
        }
    }
    if let Some(assessment) = class_assessment
        && assessment.status == IndependenceStatus::Insufficient
    {
        pass.findings
            .push(independence_finding(obligation, assessment));
        failed = true;
    }
    failed
}

/// The stored tests of an obligation that nothing counts for, when at least one
/// of them is undecided. "No evidence is bound" would be false for it.
#[implements("FR-032-AC-33")]
fn undecided_origin(indexed: &Indexed<'_>, obligation: &Obligation) -> Option<UnevaluatedCheck> {
    let tests: Vec<_> = indexed
        .uncounted
        .get(obligation.id.as_str())?
        .iter()
        .filter(|test| test.is_not_evaluated())
        .collect();
    if tests.is_empty() {
        return None;
    }
    let suites: BTreeSet<&str> = tests.iter().map(|test| test.suite.as_str()).collect();
    let reasons: Vec<String> = tests.iter().map(ToString::to_string).collect();
    Some(UnevaluatedCheck {
        check: UnevaluatedCheck::TEST_ORIGIN.to_owned(),
        obligation: obligation.id.clone(),
        suites: suites.into_iter().map(str::to_owned).collect(),
        reason: reasons.join("; "),
        other: quoin_finding_types::OtherMembers::new(),
    })
}

/// Nothing is bound to this obligation: it never ran, it ran and failed, or the
/// source withdrew every test that was bound.
#[implements("FR-032-AC-22", "FR-032-AC-23", "FR-032-AC-33")]
fn undischarged(indexed: &Indexed<'_>, obligation: &Obligation) -> Finding {
    let failures: Vec<String> = indexed
        .failures
        .iter()
        .filter(|failure| failure.obligation == obligation.id)
        .map(ToString::to_string)
        .collect();
    let mut summary = if failures.is_empty() {
        format!("no evidence is bound to {}", obligation.id)
    } else {
        format!(
            "{} ran and failed, and no passing run is bound: {}",
            obligation.id,
            failures.join("; ")
        )
    };
    for test in indexed
        .uncounted
        .get(obligation.id.as_str())
        .into_iter()
        .flatten()
    {
        summary = format!("{summary}; {test}");
    }
    Finding::new(
        FindingKind::UNDISCHARGED,
        &obligation.id,
        // Medium, not high: an unwritten test is ordinary work in progress.
        // What is high is evidence that *claims* to exist and does not hold.
        Severity::medium(),
        summary,
    )
}

/// Run-backed suites with no current mock inspection.
///
/// An absent inspection means "nobody looked", never "nothing was mocked", so
/// the result is recorded under `unevaluated` rather than granting a clean
/// bill (#204).
fn uninspected_suites(
    indexed: &Indexed<'_>,
    obligation: &Obligation,
    bindings: &[&Binding],
) -> Option<UnevaluatedCheck> {
    let mut uninspected: Vec<&str> = bindings
        .iter()
        // Finding-shaped scans do not execute test source and therefore cannot
        // inject the behavior under verification.
        .filter(|binding| indexed.runs_by_suite.contains_key(binding.suite.as_str()))
        .map(|binding| binding.suite.as_str())
        .filter(|suite| !indexed.inspected_suites.iter().any(|seen| seen == suite))
        .collect::<BTreeSet<&str>>()
        .into_iter()
        .collect();
    if uninspected.is_empty() {
        return None;
    }
    uninspected.sort_by(|left, right| js::compare(left, right));
    Some(UnevaluatedCheck {
        check: UnevaluatedCheck::MOCKED_CONFIRMATION.to_owned(),
        obligation: obligation.id.clone(),
        suites: uninspected
            .iter()
            .map(|suite| (*suite).to_owned())
            .collect(),
        reason: format!(
            "no current mock inspection exists for {suites}. Run quoin evidence \
             inspect-mocks for each suite.",
            suites = uninspected.join(", ")
        ),
        // The auditor writes exactly the four members it declares; the map is
        // `quoin-finding-types`' passthrough for a member added upstream.
        other: quoin_finding_types::OtherMembers::new(),
    })
}

/// ── Finding-shaped vacuity ──
///
/// A scan that ran every rule and reported nothing is a CLEAN RESULT, and is
/// precisely the evidence FR-034 exists to preserve. What proves nothing is a
/// scan that evaluated NO RULES: it reports zero findings too, and from the
/// findings list alone the two are identical.
fn vacuous_scan(
    indexed: &Indexed<'_>,
    obligation: &Obligation,
    bindings: &[&Binding],
) -> Option<Finding> {
    let mut named: Vec<String> = bindings
        .iter()
        .filter_map(|binding| indexed.scans_by_suite.get(binding.suite.as_str()))
        .filter(|scan| {
            indexed
                .vacuous_suites
                .iter()
                .any(|suite| suite == scan.suite.as_str())
        })
        .map(|scan| format!("{suite} ({tool})", suite = scan.suite, tool = scan.tool))
        .collect();
    if named.is_empty() {
        return None;
    }
    named.sort_by(|left, right| js::compare(left, right));
    Some(Finding::new(
        FindingKind::VACUOUS_EVIDENCE,
        &obligation.id,
        Severity::high(),
        format!(
            "{id} rests on a scan that evaluated no rules: {list}. It reported no finding \
             because it looked for nothing.",
            id = obligation.id,
            list = named.join(", ")
        ),
    ))
}

/// ── 3. Vacuous evidence ──
///
/// Vacuous only when EVERY symbol in EVERY suite was skipped or absent. One
/// suite that genuinely ran is evidence; reporting the obligation as vacuous
/// because a second suite skipped would be the false alarm that gets the check
/// switched off.
fn vacuous_run(obligation: &Obligation, paired: &[Paired<'_>]) -> Option<Finding> {
    let mut vacuous: Vec<String> = Vec::new();
    let mut bound_symbols = 0usize;
    for (binding, run) in paired {
        bound_symbols += binding.symbols.len();
        for symbol in &binding.symbols {
            let entry = run
                .entries
                .iter()
                .find(|entry| entry.symbol.as_str() == symbol.as_str());
            // A symbol the run never reported is vacuous in the strongest
            // sense: the binding names evidence the suite did not produce.
            if entry.is_none_or(|entry| entry.outcome == Outcome::Skip) {
                vacuous.push(format!("{suite}:{symbol}", suite = binding.suite));
            }
        }
    }
    if vacuous.is_empty() || vacuous.len() != bound_symbols {
        return None;
    }
    vacuous.sort_by(|left, right| js::compare(left, right));
    Some(Finding::new(
        FindingKind::VACUOUS_EVIDENCE,
        &obligation.id,
        Severity::high(),
        format!(
            "every symbol bound to {id} was skipped or absent from its run: {list}. The row \
             reads as covered and nothing was verified.",
            id = obligation.id,
            list = vacuous.join(", ")
        ),
    ))
}

/// ── Combinatorial coverage ──
///
/// Only for an obligation whose statement declares a configuration space
/// (quire-rs requirement 61, the combinatorial grammar). [`parse_space`] returning [`None`] IS the test for that,
/// so there is no second flag to keep in agreement with the first.
fn combinatorial_gap(
    obligation: &Obligation,
    paired: &[Paired<'_>],
) -> Result<Option<Finding>, AuditorError> {
    let Some(space) = parse_space(&obligation.statement) else {
        return Ok(None);
    };
    let configs: Vec<Configuration> = paired
        .iter()
        .flat_map(|(_, run)| run.entries.iter())
        .filter_map(|entry| entry.config.as_ref())
        .map(|config| {
            config
                .iter()
                .map(|(name, value)| {
                    (
                        DimensionName::new(name.clone()),
                        DimensionValue::new(value.clone()),
                    )
                })
                .collect()
        })
        .collect();
    let coverage = tway_coverage(&space, &configs)?;
    if coverage.covered >= coverage.demanded {
        return Ok(None);
    }
    let more = coverage.gaps.len().saturating_sub(10);
    Ok(Some(Finding::new(
        FindingKind::COMBINATORIAL_GAP,
        &obligation.id,
        // Medium: an incomplete covering array is ordinary work in progress.
        // What would be high is a run claiming completeness it does not have,
        // which is what the gap list makes impossible to do quietly.
        Severity::medium(),
        format!(
            "{id} demands {demanded} {strength}-way combinations and its runs reached \
             {covered}. Never run: {gaps}{tail}",
            id = obligation.id,
            demanded = coverage.demanded,
            strength = coverage.strength,
            covered = coverage.covered,
            // Named, not counted. A percentage says how much is missing; the
            // list says which combinations to run, which is the difference
            // between a number and an action.
            gaps = coverage
                .gaps
                .iter()
                .take(10)
                .map(quoin_combinatorial::TupleKey::as_str)
                .collect::<Vec<_>>()
                .join("; "),
            tail = if more > 0 {
                format!(" (and {more} more)")
            } else {
                String::new()
            }
        ),
    )))
}
