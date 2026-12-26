// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Counting an analysis result as retained evidence (FR-153; quire-rs FR-078).
//!
//! The bridge asks the Quoin qualifier ([`quoin_evidence::qualify`]) about
//! each requested obligation and hands the answer to the engine's retained
//! evidence reconciliation. The only coverage credit an analysis result earns
//! is the engine's `qualified-record` status, and only from a positive
//! qualifier decision. A binding, a passing entry or a healthy audit is not
//! one (FR-153-AC-8).
//!
//! It reads the supplied observations and nothing else: no solver runs, no
//! report is re-read from outside them, nothing is written (FR-153-CON-2). It
//! adds no field, status or report member to the engine (FR-153-CON-1), and a
//! record claim never becomes a source symbol: the retained entry's
//! `analysisKind` identity is a locator, not a symbol
//! (FR-153-AC-9).

use std::borrow::Cow;

use ix_trace_rs::implements;
use quire_rs::evidence::{
    ActResult, BackingInput, CauseCode, EvidenceTarget, RecordBinder, RecordClaim, RecordLocator,
    TraceQuery,
};
use quire_rs::obligation::inventory::{
    CriterionEntry, InventoryOptions, SelectedInventory, inventory,
};
use quoin_evidence::qualify::manual::{
    AdmittedInspection, Finding, SIGNED_INSPECTION_PROTOCOL, Signer,
};
use quoin_evidence::qualify::{
    self, AuditFinding, AuditOutcome, Cause, Decision, ExecutionAssociation, HostObservations,
    Premise, Qualification, Refusal, RetainedRun, RunLocator, RunObservation,
};
use quoin_evidence::types::{Binding, MockInjection, SuiteUninspected};

use crate::coverage::{self, Request as ScopeRequest, Walked};
use crate::error::{Error, Result};
use crate::modules::Notice;

/// One counting run.
#[derive(Debug)]
pub struct Request {
    /// The scope and modules whose obligations are counted.
    pub scope: ScopeRequest,
    /// The obligation ids to count, as the caller requests them.
    pub requested: Vec<String>,
    /// Exact FR-078 identity for each requested ID when supplied by the host.
    /// Kept parallel to `requested`; absent identities retain ID-only behavior.
    pub requested_targets: Vec<Option<quoin_quire_types::TargetLocus>>,
    /// Every retained run, in any order, with its own host observations.
    pub runs: Vec<RetainedRun>,
    /// The counted bindings, read by the FR-032 audit.
    pub bindings: Vec<Binding>,
    /// The stored tests that the source no longer backs, from the same count.
    pub unbacked_tests: Vec<quoin_finding_types::UnbackedTest>,
    /// What each suite's tests inject in place of real behaviour, as the host
    /// inspected it. Absent means nobody looked, so the audit cannot call an
    /// obligation healthy (FR-032, #204).
    pub injections: Option<Vec<MockInjection>>,
    /// The suites with a current completed mock inspection.
    pub mock_inspection_suites: Option<Vec<String>>,
    /// The tests that a suite's newest inspection does not answer for.
    pub uninspected_tests: Vec<SuiteUninspected>,
    /// The host's observations that belong to no one record.
    pub host: HostObservations,
}

/// What a counting run produced.
#[derive(Debug)]
pub struct Outcome {
    /// The engine's report, with `record_binders` and `evidence_results`.
    pub report: quire_rs::CoverageReport,
    /// Advisory notices from the walks.
    pub notices: Vec<Notice>,
    inventory: SelectedInventory,
    accepted: Vec<(usize, Decision)>,
}

/// A non-qualified result held until the engine borrows it.
struct Pending {
    entry: Option<usize>,
    requested: String,
    cause: CauseCode,
    locator: Option<RunLocator>,
    detail: String,
}

impl Pending {
    fn unresolved(requested: &str, cause: CauseCode, detail: &str) -> Self {
        Self {
            entry: None,
            requested: requested.to_owned(),
            cause,
            locator: None,
            detail: detail.to_owned(),
        }
    }

    fn refused(entry: usize, requested: &str, refusal: Refusal) -> Self {
        Self {
            entry: Some(entry),
            requested: requested.to_owned(),
            cause: cause_code(refusal.cause),
            locator: refusal.locator,
            detail: refusal.detail,
        }
    }
}

/// The engine's cause category of a qualifier cause.
#[must_use]
pub fn cause_code(cause: Cause) -> CauseCode {
    match cause {
        Cause::Failed => CauseCode::Failed,
        Cause::Errored => CauseCode::Errored,
        Cause::Skipped => CauseCode::Skipped,
        Cause::Absent => CauseCode::Absent,
        Cause::Unevaluated => CauseCode::Unevaluated,
        Cause::WrongRevision => CauseCode::WrongRevision,
        Cause::SelectionMismatch => CauseCode::SelectionMismatch,
        Cause::Stale => CauseCode::Stale,
        Cause::RecordConflict => CauseCode::RecordConflict,
        Cause::QualificationRejected => CauseCode::QualificationRejected,
        Cause::Waived => CauseCode::Waived,
    }
}

fn locator_of(locator: &RunLocator) -> RecordLocator<'_> {
    RecordLocator {
        record: &locator.record,
        run: &locator.run,
        entry: &locator.entry,
    }
}

/// The inventory entries that state `id`, as their ordinals.
fn ordinals_stating(entries: &[CriterionEntry<'_>], id: &str) -> Vec<usize> {
    entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| entry.obligation().id == id)
        .map(|(ordinal, _)| ordinal)
        .collect()
}

fn target_locus(
    identity: quire_rs::obligation::inventory::CriterionIdentity<'_>,
) -> quoin_quire_types::TargetLocus {
    let (id, origin, row) = match identity.origin() {
        quire_rs::obligation::inventory::CriterionOrigin::AuthoredRow { authored_id } => {
            (authored_id, "authored-row", None)
        }
        quire_rs::obligation::inventory::CriterionOrigin::RenderedRow { rendered_id, row } => {
            (rendered_id, "rendered-row", Some(row))
        }
        quire_rs::obligation::inventory::CriterionOrigin::CombinatorialTable { rendered_id } => {
            (rendered_id, "combinatorial-table", None)
        }
    };
    quoin_quire_types::TargetLocus {
        source: identity.source_name().to_owned(),
        document: identity.document().to_owned(),
        id: id.to_owned(),
        origin: origin.to_owned(),
        row,
        line: None,
    }
}

fn same_target_identity(
    left: &quoin_quire_types::TargetLocus,
    right: &quoin_quire_types::TargetLocus,
) -> bool {
    left.source == right.source
        && left.document == right.document
        && left.id == right.id
        && left.origin == right.origin
        && left.row == right.row
}

/// The shared FR-032 audit, run over the newest run of every suite the
/// qualifier also reads, for the requested obligations.
fn audit_report(
    request: &Request,
    entries: &[CriterionEntry<'_>],
) -> Result<quoin_finding_types::AuditReport> {
    let obligations = request
        .requested
        .iter()
        .filter_map(|id| {
            let found = ordinals_stating(entries, id);
            // An unresolved or ambiguous id is refused before any audit.
            match found.as_slice() {
                [ordinal] => entries.get(*ordinal).map(|entry| {
                    let source = entry.obligation();
                    quoin_quire_types::Obligation {
                        id: source.id.clone(),
                        identity: None,
                        document: None,
                        statement: source.statement.clone(),
                        target_ids: None,
                        method: source.method.clone(),
                        criticality: source.criticality.clone(),
                        parameters: (!source.parameters.is_empty())
                            .then(|| source.parameters.clone()),
                    }
                }),
                _ => None,
            }
        })
        .collect();
    quoin_auditor::audit(&quoin_auditor::AuditInput {
        obligations,
        bindings: request.bindings.clone(),
        unbacked_tests: request.unbacked_tests.clone(),
        runs: qualify::latest_per_suite(&request.runs)
            .into_iter()
            .map(|run| run.record.clone())
            .collect(),
        injections: request.injections.clone(),
        mock_inspection_suites: request.mock_inspection_suites.clone(),
        uninspected_tests: request.uninspected_tests.clone(),
        ..quoin_auditor::AuditInput::default()
    })
    .map_err(|error| Error::AuditFailed {
        code: error.code,
        reason: error.message.into_string(),
    })
}

/// What the audit says about one obligation: healthy or not, with every
/// finding and every check it could not evaluate.
fn audit_outcome(report: &quoin_finding_types::AuditReport, id: &str) -> AuditOutcome {
    let findings = report
        .findings
        .iter()
        .filter(|finding| finding.obligation == id)
        .map(|finding| AuditFinding {
            kind: finding.kind.clone(),
            summary: finding.summary.clone(),
        });
    let unevaluated = report
        .unevaluated
        .iter()
        .filter(|check| check.obligation == id)
        .map(|check| AuditFinding {
            kind: check.check.clone(),
            summary: check.reason.clone(),
        });
    AuditOutcome {
        healthy: report.healthy.iter().any(|healthy| healthy == id),
        details: findings.chain(unevaluated).collect(),
    }
}

/// Count the requested obligations.
///
/// # Errors
/// As [`coverage::compute`], and [`Error::AuditFailed`] when the FR-032 audit
/// of the retained runs cannot be built.
#[implements("FR-153", "FR-116-AC-7", "FR-116-AC-8", "FR-116-AC-13", "FR-116-AC-15")]
pub fn compute(request: &Request) -> Result<Outcome> {
    compute_with(request, CoveragePurpose::Strict, |_, _, _| Ok(())).map(|(outcome, ())| outcome)
}

/// Count the requested obligations and derive design rows from the same coverage.
///
/// # Errors
/// As [`compute`], plus errors in the declared design relations.
#[implements("FR-165-AC-21")]
pub fn compute_for_matrix(
    request: &Request,
) -> Result<(Outcome, crate::design_matrix::DesignMatrix)> {
    compute_with(
        request,
        CoveragePurpose::DesignMatrix,
        |spec, registry, report| {
            crate::design_matrix::for_coverage(
                request.scope.scope.as_path(),
                spec,
                registry,
                report,
            )
        },
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CoveragePurpose {
    Strict,
    DesignMatrix,
}

#[implements(
    "FR-165-AC-21",
    "FR-116-AC-7",
    "FR-116-AC-8",
    "FR-116-AC-13",
    "FR-116-AC-15"
)]
fn compute_with<T>(
    request: &Request,
    purpose: CoveragePurpose,
    finish: impl FnOnce(&quire_rs::Spec, &quire_rs::Registry, &quire_rs::CoverageReport) -> Result<T>,
) -> Result<(Outcome, T)> {
    let Walked {
        registry,
        spec,
        graph,
        notices,
        ..
    } = match purpose {
        CoveragePurpose::Strict => coverage::walk(&request.scope)?,
        CoveragePurpose::DesignMatrix => coverage::walk_for_design_matrix(&request.scope)?,
    };
    // The shared walk checked this registry already; the model is read again
    // here, so ask again before reading it (FR-029).
    match purpose {
        CoveragePurpose::Strict => crate::modules::require_complete_model(&registry)?,
        CoveragePurpose::DesignMatrix => {
            crate::modules::require_design_matrix_compatible_model(&registry)?;
        }
    }
    let model = registry
        .traceability()
        .ok_or(Error::TraceabilityModelUndeclared)?;
    let sources: Vec<&str> = model
        .obligations
        .iter()
        .map(|source| source.name.as_str())
        .collect();
    let selected = inventory(
        request.scope.scope.as_path(),
        model,
        &sources,
        InventoryOptions {
            model_policy: match purpose {
                CoveragePurpose::Strict => {
                    quire_rs::obligation::inventory::InventoryModelPolicy::Strict
                }
                CoveragePurpose::DesignMatrix => {
                    quire_rs::obligation::inventory::InventoryModelPolicy::DesignMatrix
                }
            },
            ..InventoryOptions::default()
        },
    );
    let entries: Vec<CriterionEntry<'_>> = selected.entries().collect();
    let audit = audit_report(request, &entries)?;

    let (mut accepted, mut pending) = resolve_requests(request, &entries, &audit);
    resolve_manual_acts(request, &entries, &mut accepted, &mut pending);
    withhold_monitored(request, &entries, &mut accepted, &mut pending);

    let report = with_backing(&selected, &entries, &accepted, &pending, |backing| {
        quire_rs::coverage::compute_with_evidence(
            &spec,
            &registry,
            &graph,
            request.scope.scope.as_path(),
            backing,
            match purpose {
                CoveragePurpose::Strict => quire_rs::coverage::EvidenceCoverageMode::Strict,
                CoveragePurpose::DesignMatrix => {
                    quire_rs::coverage::EvidenceCoverageMode::DesignMatrix
                }
            },
        )
        .map_err(coverage::coverage_error)
    })?;
    drop(entries);
    let extra = finish(&spec, &registry, &report)?;
    Ok((
        Outcome {
            report,
            notices,
            inventory: selected,
            accepted,
        },
        extra,
    ))
}

#[implements("FR-153-AC-1")]
#[implements("FR-153-AC-2")]
fn resolve_requests(
    request: &Request,
    entries: &[CriterionEntry<'_>],
    audit: &quoin_finding_types::AuditReport,
) -> (Vec<(usize, Decision)>, Vec<Pending>) {
    let mut accepted = Vec::new();
    let mut pending = Vec::new();
    for (index, id) in request.requested.iter().enumerate() {
        let (decisions, refusals) = resolve_request(request, entries, audit, index, id);
        accepted.extend(decisions);
        pending.extend(refusals);
    }
    (accepted, pending)
}

#[implements("FR-153-AC-1")]
#[implements("FR-153-AC-2")]
fn resolve_request(
    request: &Request,
    entries: &[CriterionEntry<'_>],
    audit: &quoin_finding_types::AuditReport,
    requested_index: usize,
    id: &str,
) -> (Vec<(usize, Decision)>, Vec<Pending>) {
    let identity = request
        .requested_targets
        .get(requested_index)
        .and_then(Option::as_ref);
    let (ordinal, method) = match select_requested_entry(entries, id, identity) {
        Ok(selected) => selected,
        Err(refusal) => return (Vec::new(), vec![*refusal]),
    };
    if let Some(identity) = identity
        && let Some(refusal) = conflicting_selection(request, ordinal, id, identity)
    {
        return (Vec::new(), vec![refusal]);
    }
    let about = audit_outcome(audit, id);
    let answer = qualify::qualify(&qualify::Request {
        obligation: id,
        declared_method: method.as_deref(),
        runs: &request.runs,
        audit: Some(&about),
        host: &request.host,
        target: identity,
    });
    match answer {
        Qualification::Qualified(decisions) => (
            decisions
                .into_iter()
                .map(|decision| (ordinal, decision))
                .collect(),
            Vec::new(),
        ),
        Qualification::NotQualified(refusals) => (
            Vec::new(),
            refusals
                .into_iter()
                .map(|refusal| Pending::refused(ordinal, id, refusal))
                .collect(),
        ),
    }
}

/// The selected identity of a target, without its display line.
type TargetKey<'a> = (&'a str, &'a str, &'a str, &'a str, Option<usize>);

fn target_key(target: &quoin_quire_types::TargetLocus) -> TargetKey<'_> {
    (
        &target.source,
        &target.document,
        &target.id,
        &target.origin,
        target.row,
    )
}

/// Judge the admitted manual records: each Inspection target from the
/// attestations naming it, and each waiver as its own `waived` result. A target
/// the selection does not hold keeps its resolver cause (FR-116-AC-13).
fn resolve_manual_acts(
    request: &Request,
    entries: &[CriterionEntry<'_>],
    accepted: &mut Vec<(usize, Decision)>,
    pending: &mut Vec<Pending>,
) {
    let mut inspected = std::collections::BTreeMap::new();
    for admitted in &request.host.inspections {
        for (index, target) in admitted.signed.record.targets.iter().enumerate() {
            inspected
                .entry(target_key(&target.target))
                .or_insert_with(|| (&target.target, Vec::new()))
                .1
                .push((admitted, index));
        }
    }
    for (target, attestations) in inspected.into_values() {
        let id = target.id.as_str();
        let (ordinal, method) = match select_requested_entry(entries, id, Some(target)) {
            Ok(selected) => selected,
            Err(refusal) => {
                pending.push(*refusal);
                continue;
            }
        };
        let attestations = named_exactly(entries, id, attestations);
        let attestations = attestations
            .iter()
            .map(|(admitted, index)| (admitted.as_ref(), *index))
            .collect::<Vec<_>>();
        match qualify::manual::qualify_inspection(
            id,
            method.as_deref(),
            &attestations,
            &request.host,
        ) {
            Qualification::Qualified(decisions) => {
                accepted.extend(decisions.into_iter().map(|decision| (ordinal, decision)));
            }
            Qualification::NotQualified(refusals) => pending.extend(
                refusals
                    .into_iter()
                    .map(|refusal| Pending::refused(ordinal, id, refusal)),
            ),
        }
    }
    for waiver in &request.host.waivers {
        let id = waiver.record.obligation.as_str();
        match select_requested_entry(entries, id, Some(&waiver.record.target)) {
            Ok((ordinal, _)) => pending.push(Pending::refused(
                ordinal,
                id,
                qualify::manual::waiver_result(waiver),
            )),
            Err(refusal) => pending.push(*refusal),
        }
    }
}

/// The attestations of one target, with a passing signed one admitted by nobody
/// when several selected rows state its id: the text its signer saw names the id
/// alone. A failing one keeps its signer, so it still fails the target.
#[implements("FR-116-AC-31")]
fn named_exactly<'a>(
    entries: &[CriterionEntry<'_>],
    id: &str,
    attestations: Vec<(&'a AdmittedInspection, usize)>,
) -> Vec<(Cow<'a, AdmittedInspection>, usize)> {
    let shared = ordinals_stating(entries, id).len() > 1;
    attestations
        .into_iter()
        .map(|(admitted, index)| {
            let passes = admitted
                .signed
                .record
                .targets
                .get(index)
                .is_some_and(|target| target.result() == Finding::Pass);
            let named_by_id = admitted.signed.record.protocol == SIGNED_INSPECTION_PROTOCOL;
            if !(shared && passes && named_by_id) {
                return (Cow::Borrowed(admitted), index);
            }
            let mut unnamed = admitted.clone();
            unnamed.signed.signer = Signer::Unavailable(format!(
                "more than one selected row has the id {id}, and the signed text names the id alone"
            ));
            (Cow::Owned(unnamed), index)
        })
        .collect()
}

/// Take back every decision on a criterion that its monitoring sessions keep
/// from being healthy, whatever act it came from.
#[implements("FR-116-AC-28")]
fn withhold_monitored(
    request: &Request,
    entries: &[CriterionEntry<'_>],
    accepted: &mut Vec<(usize, Decision)>,
    pending: &mut Vec<Pending>,
) {
    let Some(monitoring) = &request.host.monitoring else {
        return;
    };
    let mut withheld = std::collections::BTreeMap::new();
    accepted.retain(|(ordinal, _)| {
        let Some(entry) = entries.get(*ordinal) else {
            return true;
        };
        let id = entry.obligation().id.as_str();
        let faults: Vec<String> = monitoring.faults_of(id).map(ToString::to_string).collect();
        if faults.is_empty() {
            return true;
        }
        withheld.insert(*ordinal, (id.to_owned(), faults.join("; ")));
        false
    });
    pending.extend(
        withheld
            .into_iter()
            .map(|(ordinal, (requested, faults))| Pending {
                entry: Some(ordinal),
                requested,
                cause: cause_code(Cause::Unevaluated),
                locator: None,
                detail: format!("{} premise: {faults}", Premise::Audit.as_str()),
            }),
    );
}

#[implements("FR-116-AC-19")]
fn select_requested_entry(
    entries: &[CriterionEntry<'_>],
    id: &str,
    identity: Option<&quoin_quire_types::TargetLocus>,
) -> std::result::Result<(usize, Option<String>), Box<Pending>> {
    let found = ordinals_stating(entries, id);
    let matched = identity.and_then(|identity| {
        found.iter().copied().find(|ordinal| {
            entries.get(*ordinal).is_some_and(|entry| {
                let actual = target_locus(entry.identity());
                same_target_identity(&actual, identity)
            })
        })
    });
    let ordinal = match (identity, matched, found.as_slice()) {
        (Some(_), Some(ordinal), _) => ordinal,
        (None, _, [ordinal]) => *ordinal,
        (Some(identity), None, [ordinal]) => {
            return Err(Box::new(Pending {
                entry: Some(*ordinal),
                requested: id.to_owned(),
                cause: CauseCode::SelectionMismatch,
                locator: None,
                detail: format!(
                    "requested target {}:{}:{}:{} is not the selected FR-078 target",
                    identity.source, identity.document, identity.id, identity.origin
                ),
            }));
        }
        (Some(_), None, []) | (None, _, []) => {
            return Err(Box::new(Pending::unresolved(
                id,
                CauseCode::InvalidTarget,
                "no selected obligation has this id",
            )));
        }
        (Some(_), None, _) => {
            return Err(Box::new(Pending::unresolved(
                id,
                CauseCode::AmbiguousTarget,
                "more than one selected row has this id and no exact target identity matched",
            )));
        }
        (None, _, _) => {
            return Err(Box::new(Pending::unresolved(
                id,
                CauseCode::AmbiguousTarget,
                "more than one selected row has this id",
            )));
        }
    };
    let method = entries
        .get(ordinal)
        .and_then(|entry| entry.obligation().method.clone());
    Ok((ordinal, method))
}

#[implements("FR-116-AC-19")]
fn conflicting_selection(
    request: &Request,
    ordinal: usize,
    id: &str,
    identity: &quoin_quire_types::TargetLocus,
) -> Option<Pending> {
    let (run, admitted) = request.runs.iter().find_map(|run| {
        let states = run.record.entries.iter().any(|entry| {
            entry
                .trace_ids
                .iter()
                .flatten()
                .any(|trace_id| trace_id == id)
        });
        if !states {
            return None;
        }
        conflicting_target(&run.observation, id, identity).map(|target| (run, target))
    })?;
    Some(Pending {
        entry: Some(ordinal),
        requested: id.to_owned(),
        cause: CauseCode::SelectionMismatch,
        locator: Some(RunLocator {
            record: run.file.clone(),
            run: format!("{}/{}", run.record.suite, run.record.timestamp),
            entry: run
                .record
                .entries
                .first()
                .map_or_else(String::new, |entry| entry.symbol.to_string()),
        }),
        detail: format!(
            "requested target {}:{}:{}:{} conflicts with the admitted target {}:{}:{}:{}",
            identity.source,
            identity.document,
            identity.id,
            identity.origin,
            admitted.source,
            admitted.document,
            admitted.id,
            admitted.origin
        ),
    })
}

/// The target of this id the host admitted, or the signed observation selected,
/// when it is another one than the requested identity.
fn conflicting_target<'a>(
    observation: &'a RunObservation,
    id: &str,
    identity: &quoin_quire_types::TargetLocus,
) -> Option<&'a quoin_quire_types::TargetLocus> {
    if let Some(target) = observation
        .selected_target
        .as_ref()
        .filter(|target| target.id == id && !same_target_identity(target, identity))
    {
        return Some(target);
    }
    let Some(ExecutionAssociation::Ci(ci)) = &observation.execution else {
        return None;
    };
    let mut same_id = ci
        .observation
        .selection
        .targets
        .iter()
        .filter(|target| target.id == id)
        .peekable();
    let first = *same_id.peek()?;
    (!same_id.any(|target| same_target_identity(target, identity))).then_some(first)
}

/// Build the engine's input over borrowed views and run `use_backing` on it.
#[implements("FR-116-AC-13")]
fn with_backing<T>(
    selected: &SelectedInventory,
    entries: &[CriterionEntry<'_>],
    accepted: &[(usize, Decision)],
    pending: &[Pending],
    use_backing: impl FnOnce(&BackingInput<'_>) -> T,
) -> T {
    let target = |ordinal: usize| {
        entries
            .get(ordinal)
            .map(|entry| EvidenceTarget::from(entry.identity()))
    };
    let provenance: Vec<Vec<&str>> = accepted
        .iter()
        .map(|(_, decision)| decision.provenance.iter().map(String::as_str).collect())
        .collect();
    let claims: Vec<RecordClaim<'_>> = accepted
        .iter()
        .zip(&provenance)
        .filter_map(|((ordinal, decision), provenance)| {
            Some(RecordClaim {
                target: target(*ordinal)?,
                locator: locator_of(&decision.locator),
                method: &decision.method,
                actor: &decision.actor,
                provenance,
            })
        })
        .collect();
    let results: Vec<ActResult<'_>> = pending
        .iter()
        .map(|item| ActResult {
            target: item.entry.and_then(target),
            requested_target: &item.requested,
            locator: item.locator.as_ref().map(locator_of),
            cause: item.cause,
            detail: &item.detail,
        })
        .collect();
    use_backing(&BackingInput {
        inventory: selected,
        claims: &claims,
        results: &results,
    })
}

/// How a record claim is looked up.
#[derive(Debug, Clone, Copy)]
pub enum Query<'a> {
    /// Forward: the obligation id.
    Obligation(&'a str),
    /// Inverse: the original record, run and entry locators.
    Record(&'a RunLocator),
    /// Every entry of one run locator.
    Run(&'a str),
}

impl Outcome {
    /// The record claims the counted obligations carry (FR-153-AC-9), from the
    /// same projection the coverage report used.
    #[must_use]
    pub fn trace(&self, query: Query<'_>) -> Vec<RecordBinder> {
        let entries: Vec<CriterionEntry<'_>> = self.inventory.entries().collect();
        with_backing(
            &self.inventory,
            &entries,
            &self.accepted,
            &[],
            |backing| match query {
                Query::Obligation(id) => ordinals_stating(&entries, id)
                    .into_iter()
                    .filter_map(|ordinal| entries.get(ordinal))
                    .flat_map(|entry| {
                        quire_rs::evidence::trace(
                            backing,
                            TraceQuery::Target(EvidenceTarget::from(entry.identity())),
                        )
                    })
                    .collect(),
                Query::Record(locator) => {
                    quire_rs::evidence::trace(backing, TraceQuery::Record(locator_of(locator)))
                }
                Query::Run(run) => quire_rs::evidence::trace(backing, TraceQuery::Run(run)),
            },
        )
    }
}

/// A requested criterion id that names no single selected target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnresolvedTarget {
    /// The requested id.
    pub id: String,
    /// `invalid-target` or `ambiguous-target`.
    pub cause: &'static str,
    /// Why.
    pub detail: String,
}

/// Resolve each id against the FR-078 `SelectedInventory` the strict
/// evidence computation reads: an id that one selected row states yields that
/// row's exact identity, an id no row states is `invalid-target` and an id
/// several rows state is `ambiguous-target`. A repeated id is resolved once.
///
/// # Errors
///
/// The repository's model or corpus cannot be walked.
#[implements("FR-116-AC-13", "FR-116-AC-14")]
pub fn select_targets(
    scope: &ScopeRequest,
    ids: &[String],
) -> Result<(Vec<quoin_quire_types::TargetLocus>, Vec<UnresolvedTarget>)> {
    let Walked { registry, .. } = coverage::walk(scope)?;
    crate::modules::require_complete_model(&registry)?;
    let model = registry
        .traceability()
        .ok_or(Error::TraceabilityModelUndeclared)?;
    let sources: Vec<&str> = model
        .obligations
        .iter()
        .map(|source| source.name.as_str())
        .collect();
    let selected = inventory(
        scope.scope.as_path(),
        model,
        &sources,
        InventoryOptions {
            model_policy: quire_rs::obligation::inventory::InventoryModelPolicy::Strict,
            ..InventoryOptions::default()
        },
    );
    let entries: Vec<CriterionEntry<'_>> = selected.entries().collect();
    let mut seen = std::collections::BTreeSet::new();
    let mut targets = Vec::new();
    let mut unresolved = Vec::new();
    for id in ids.iter().filter(|id| seen.insert(id.as_str())) {
        match select_requested_entry(&entries, id, None) {
            Ok((ordinal, _)) => {
                targets.extend(
                    entries
                        .get(ordinal)
                        .map(|entry| target_locus(entry.identity())),
                );
            }
            Err(pending) => unresolved.push(UnresolvedTarget {
                id: id.clone(),
                cause: if pending.cause == CauseCode::AmbiguousTarget {
                    "ambiguous-target"
                } else {
                    "invalid-target"
                },
                detail: pending.detail,
            }),
        }
    }
    Ok((targets, unresolved))
}
