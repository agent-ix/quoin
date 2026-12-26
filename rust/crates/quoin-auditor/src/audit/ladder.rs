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
use quoin_evidence::monitoring::is_session_run;
use quoin_evidence::types::{
    Binding, FindingRecord, IndependenceStatus, MockInjection, Outcome, RetestState, RunRecord,
    SecurityTestEvidence,
};
use quoin_finding_types::{
    Finding, FindingKind, OtherMembers, Severity, StaleCause, UnbackedReason, UnevaluatedCheck,
};
use quoin_quire_types::Obligation;

use super::class::{SOURCE_PROFILE, independence_finding, with_class};
use super::expired::expired_evidence;
use super::input::AuditInput;
use super::method::{method_conformance, unknown_method_finding};
use super::mocks::{mocked_bindings, mocked_finding, uninspected};
use super::scores::{
    FloorSource, floor_for, multiplicity_finding, mutation_finding, surviving_mutant_findings,
};
use super::sessions;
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

    if let Some(stale) = indexed
        .uncounted(&obligation.id)
        .find(|test| test.reason == UnbackedReason::ExternalRunSuperseded)
    {
        pass.findings.push(Finding::new(
            FindingKind::STALE_EVIDENCE,
            &obligation.id,
            Severity::high(),
            stale.to_string(),
        ));
    }

    if bindings.is_empty() {
        without_binding(input, indexed, obligation, &mut pass);
        return Ok(pass);
    }
    pass.unevaluated
        .extend(undecided_origin(indexed, obligation, true));
    if let Some(finding) = sessions::finding(input.monitoring.as_ref(), obligation) {
        pass.findings.push(finding);
        return Ok(pass);
    }
    let paired: Vec<Paired<'_>> = bindings
        .iter()
        .filter_map(|binding| {
            let run = indexed.runs_by_suite.get(binding.suite.as_str())?;
            Some((*binding, *run))
        })
        .collect();
    // Whatever the tests say, they do not answer what a scan found.
    if !paired.is_empty() {
        let open = open_scan_findings(indexed, obligation, bindings);
        pass.unevaluated.extend(open);
    }
    if let Some(finding) = unusable_run(input, indexed, obligation, bindings) {
        pass.findings.push(finding);
        return Ok(pass);
    }

    // ── Mocked confirmation (#204) ──
    if let Some(check) = uninspected(indexed, obligation, bindings) {
        pass.unevaluated.push(check);
    }
    let mocked = mocked_bindings(
        obligation,
        bindings,
        indexed.injections,
        &indexed.runs_by_suite,
    );
    // Not reported when another suite passed without a stand-in. One suite standing in
    // a dependency while another exercises the real path is ordinary test design.
    if !mocked.is_empty()
        && !paired.iter().any(|paired| is_real(*paired, &mocked))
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
    // by a scan has nothing more to answer here. When no other binding has, that is
    // said, or the obligation would be in no list of the report.
    if paired.is_empty() {
        pass.unevaluated
            .push(scan_only(indexed, obligation, bindings));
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
    if let Some(finding) = multiplicity_finding(obligation, &paired, input) {
        pass.findings.push(finding);
        return Ok(pass);
    }
    let run_bindings: Vec<&Binding> = paired.iter().map(|(binding, _)| *binding).collect();
    // Every newest run: a mutation run that measured a bound suite is in none
    // of the bindings.
    let runs: Vec<&RunRecord> = indexed.runs_by_suite.values().copied().collect();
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
    complete(input, obligation, bindings, &mut pass);
    Ok(pass)
}

/// Why a bound run cannot be relied on: it is missing or failed, a test failed
/// last (which counts also when another test of the criterion passes), or it is
/// too old.
fn unusable_run(
    input: &AuditInput,
    indexed: &Indexed<'_>,
    obligation: &Obligation,
    bindings: &[&Binding],
) -> Option<Finding> {
    stale_evidence(indexed, obligation, bindings)
        .or_else(|| failed_last(input, indexed, obligation))
        .or_else(|| expired_evidence(input, indexed, obligation, bindings))
}

/// The first test that failed last and is still there (FR-032-AC-24). A failure of a
/// monitoring session is judged by the state of its sessions instead.
#[implements("FR-032-AC-24", "FR-032-AC-61")]
fn failed_last(
    input: &AuditInput,
    indexed: &Indexed<'_>,
    obligation: &Obligation,
) -> Option<Finding> {
    let monitoring = input.monitoring.as_ref();
    let failure = indexed.failures.iter().find(|failure| {
        failure.obligation == obligation.id
            && !failure.no_longer_in_source
            && !failure.is_listed_only
            && !sessions::is_monitoring(monitoring, failure)
    })?;
    let summary = format!(
        "{} has a test that failed last: {failure}. It clears when a later run of that suite \
         passes the test, or when the test is gone from the source.",
        obligation.id
    );
    let finding = Finding::new(
        FindingKind::STALE_EVIDENCE,
        &obligation.id,
        Severity::high(),
        summary,
    );
    Some(finding.with_cause(StaleCause::FailedRun))
}

/// The ladder ran to its end. When the run history did not fit, or a run record
/// cannot be read, a failure of the criterion may stand unseen, so that is said.
#[implements("FR-032-AC-31", "FR-032-AC-62")]
fn complete(input: &AuditInput, obligation: &Obligation, bindings: &[&Binding], pass: &mut Pass) {
    pass.completed = true;
    let why = if !input.unreadable_runs.is_empty() {
        format!(
            "the run record {} cannot be read or is dated ahead of the clock",
            input.unreadable_runs.join(", ")
        )
    } else if input.history_left_out {
        "the run history does not fit the audit request".to_owned()
    } else {
        return;
    };
    let suites: BTreeSet<&str> = bindings.iter().map(|it| it.suite.as_str()).collect();
    pass.unevaluated.push(UnevaluatedCheck {
        check: UnevaluatedCheck::RECORDED_FAILURES.to_owned(),
        obligation: obligation.id.clone(),
        suites: suites.into_iter().map(str::to_owned).collect(),
        reason: format!("{why}, so a test that failed last cannot be seen"),
        other: OtherMembers::new(),
    });
}

/// Whether the suite exercised the behaviour itself: none of its bound tests has a
/// stand-in in `mocked`, and one passed. A scan or a skipped suite exercised nothing.
#[implements("FR-032-AC-15")]
fn is_real((binding, run): Paired<'_>, mocked: &[&MockInjection]) -> bool {
    binding.has_passed(run) && !mocked.iter().any(|it| it.suite == binding.suite)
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

/// What is said of an obligation that nothing counts for. A session that does not
/// support it is a finding also when a test of it is undecided, so an open
/// violation is never left out.
#[implements("FR-032-AC-33", "FR-032-AC-51", "FR-032-AC-53")]
fn without_binding(
    input: &AuditInput,
    indexed: &Indexed<'_>,
    obligation: &Obligation,
    pass: &mut Pass,
) {
    let undecided = undecided_origin(indexed, obligation, false);
    let sessions = sessions::undischarged(input.monitoring.as_ref(), &obligation.id);
    let stale = pass
        .findings
        .iter()
        .any(|finding| finding.kind == FindingKind::STALE_EVIDENCE);
    if (undecided.is_none() && !stale) || sessions.is_some() {
        pass.findings.push(undischarged(input, indexed, obligation));
    }
    pass.unevaluated.extend(undecided);
}

/// Undecided external tests stay visible alongside a surviving binding. With
/// no binding, undecided local tests are also reported.
#[implements("FR-032-AC-33", "FR-032-AC-66")]
fn undecided_origin(
    indexed: &Indexed<'_>,
    obligation: &Obligation,
    external_only: bool,
) -> Option<UnevaluatedCheck> {
    let tests: Vec<_> = indexed
        .uncounted(&obligation.id)
        .filter(|test| test.is_not_evaluated())
        .filter(|test| !external_only || test.reason == UnbackedReason::ExternalSourceUnevaluated)
        .collect();
    tests.first()?;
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
fn undischarged(input: &AuditInput, indexed: &Indexed<'_>, obligation: &Obligation) -> Finding {
    let monitoring = input.monitoring.as_ref();
    let failures: Vec<String> = indexed
        .failures
        .iter()
        .filter(|failure| failure.obligation == obligation.id)
        // Named with the sessions, which say more of it.
        .filter(|failure| !sessions::is_monitoring(monitoring, failure))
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
    if let Some(sessions) = sessions::undischarged(monitoring, &obligation.id) {
        summary = format!("{summary}; {sessions}");
    }
    for test in indexed.uncounted(&obligation.id) {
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

/// The check of an obligation that only scans speak for. A scan holds no pass or fail,
/// so neither a clean one nor one with findings makes the obligation healthy.
#[implements("FR-032-AC-59")]
fn scan_only(
    indexed: &Indexed<'_>,
    obligation: &Obligation,
    bindings: &[&Binding],
) -> UnevaluatedCheck {
    let scans = scans_of(indexed, bindings);
    let said: Vec<String> = scans
        .iter()
        .map(|scan| {
            let words = scan.findings.iter().map(|it| it.severity.as_deref());
            let found = counted("finding", words.collect());
            format!("{} ({}) reported {found}", scan.suite, scan.tool)
        })
        .collect();
    let reason = format!(
        "only a scan is bound, and a scan does not say whether the criterion holds: {}. \
         Record a test run for it",
        said.join("; ")
    );
    let suites = bindings.iter().map(|it| it.suite.as_str()).collect();
    scan_result(obligation, suites, reason)
}

/// The check of an obligation with a test run and a scan that found something. The test
/// does not answer the finding, so it stays until a newer scan is clean.
#[implements("FR-032-AC-59")]
fn open_scan_findings(
    indexed: &Indexed<'_>,
    obligation: &Obligation,
    bindings: &[&Binding],
) -> Option<UnevaluatedCheck> {
    let mut suites = BTreeSet::new();
    let mut said = Vec::new();
    for scan in scans_of(indexed, bindings) {
        let open = open_findings(scan);
        if !open.is_empty() {
            suites.insert(scan.suite.as_str());
            let found = counted("open finding", open);
            said.push(format!("{} ({}) reported {found}", scan.suite, scan.tool));
        }
    }
    (!said.is_empty()).then(|| {
        let reason = format!(
            "a passing test does not answer what a scan found: {}. Correct it and record \
             the scan again",
            said.join("; ")
        );
        scan_result(obligation, suites, reason)
    })
}

/// The scans of the bound suites, in the order of their names.
fn scans_of<'a>(indexed: &Indexed<'a>, bindings: &[&Binding]) -> Vec<&'a FindingRecord> {
    let suites: BTreeSet<&str> = bindings.iter().map(|it| it.suite.as_str()).collect();
    let scans = suites.iter();
    scans
        .filter_map(|suite| indexed.scans_by_suite.get(suite).copied())
        .collect()
}

/// The severity word of each finding that neither the scanner nor a retest closed.
fn open_findings(scan: &FindingRecord) -> Vec<Option<&str>> {
    let retests = match &scan.security_test {
        Some(SecurityTestEvidence::PenTest { findings, .. }) => findings.as_slice(),
        _ => &[],
    };
    let is_closed = |at: usize| {
        let retest = retests.get(at).map(|finding| finding.retest);
        retest == Some(RetestState::Closed)
    };
    let findings = scan.findings.iter().enumerate();
    let open = findings.filter(|(at, it)| it.closed.is_none() && !is_closed(*at));
    open.map(|(_, it)| it.severity.as_deref()).collect()
}

/// `2 findings (error, warning)`, with the tool's own severity words.
fn counted(noun: &str, words: Vec<Option<&str>>) -> String {
    let count = words.len();
    let words: BTreeSet<&str> = words.into_iter().flatten().collect();
    let words = words.into_iter().collect::<Vec<_>>().join(", ");
    let count = match count {
        0 => format!("no {noun}s"),
        1 => format!("1 {noun}"),
        count => format!("{count} {noun}s"),
    };
    if words.is_empty() {
        count
    } else {
        format!("{count} ({words})")
    }
}

fn scan_result(
    obligation: &Obligation,
    suites: BTreeSet<&str>,
    reason: String,
) -> UnevaluatedCheck {
    UnevaluatedCheck {
        check: UnevaluatedCheck::SCAN_RESULT.to_owned(),
        obligation: obligation.id.clone(),
        suites: suites.into_iter().map(str::to_owned).collect(),
        reason,
        other: quoin_finding_types::OtherMembers::new(),
    }
}

/// Whether an entry of `run` carries the criterion.
fn names(run: &RunRecord, criterion: &str) -> bool {
    let mut ids = run
        .entries
        .iter()
        .flat_map(|it| it.trace_ids.iter().flatten());
    ids.any(|id| id == criterion)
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
        // A session about another criterion says nothing about this one, and the
        // sessions of this one are judged before (FR-280-AC-70).
        if is_session_run(run) && !names(run, &obligation.id) {
            continue;
        }
        for symbol in &binding.symbols {
            // A symbol the run never reported is vacuous in the strongest
            // sense: the binding names evidence the suite did not produce.
            if matches!(binding.outcome(symbol, run), None | Some(Outcome::Skip)) {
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
///
/// Only a passed result of a bound test reaches a combination.
#[implements("FR-035-AC-10", "FR-035-AC-13")]
fn combinatorial_gap(
    obligation: &Obligation,
    paired: &[Paired<'_>],
) -> Result<Option<Finding>, AuditorError> {
    let Some(space) = parse_space(&obligation.statement) else {
        return Ok(None);
    };
    let configs: Vec<Configuration> = paired
        .iter()
        .flat_map(|(binding, run)| {
            let symbols = binding.symbols.iter();
            symbols.flat_map(|symbol| binding.results(symbol, run))
        })
        .filter(|entry| entry.outcome == Outcome::Pass)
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
            "{id} demands {demanded} {strength}-way combinations and its bound tests passed \
             in {covered}. Without a pass: {gaps}{tail}",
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
