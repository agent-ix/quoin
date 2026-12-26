// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The FR-116 premises of one passing candidate, each read from a supplied
//! observation: the analysis act (FR-184), and the premises it shares with the
//! gate and doctest acts. Nothing here runs a solver, reads a clock or touches
//! a file (FR-184-CON-2).

use std::collections::BTreeSet;
use std::path::Path;

use ix_trace_rs::implements;
use serde_json::Value;

use super::acts::{self, ActKind};
use super::{
    Cause, CiExecution, ExecutionAssociation, HostObservations, POSITIVE_USE_DECISION, Premise,
    Refusal, RetainedRun, RunLocator,
};
use crate::observation::InvocationResult;
use crate::paths::{RUNS_DIR, record_path};
use crate::trust::assess_trust;
use crate::types::{TrustDecision, TrustStatus};

/// The Quoin repository, the only one whose workflow runs the analysis act
/// (FR-184).
const ANALYSIS_REPOSITORY: &str = "agent-ix/quoin";
/// The analysis producer's workflow (FR-184).
const ANALYSIS_WORKFLOW: &str = ".github/workflows/evidence-observation.yml";
/// The only refs whose workflow definition is trusted: a `v*` tag.
const TRUSTED_REF_PREFIX: &str = "refs/tags/v";
/// The runner label of the accepted analysis environment (FR-184).
const ANALYSIS_RUNNER_LABEL: &str = "ubuntu-24.04";
/// The invocation procedure of the analysis act.
const ANALYSIS_PROCEDURE: &str = "run-package";
/// The analyzer that runs it.
const ANALYZER: &str = "filament-analyze";
/// The arguments filament-analyze FR-009 gives the act.
const ANALYSIS_ARGUMENTS: [&str; 5] = [
    "run-package",
    "--z3",
    "--cvc5",
    "--producer-execute",
    "--output",
];

/// The two engines a `filament.differential-report/v2` agreement names.
const ENGINES: [&str; 2] = ["z3", "cvc5"];

/// What one candidate's premises are evaluated over. Every observation read is
/// the run's own, so none can belong to another record (FR-116).
pub(super) struct Probe<'a> {
    pub(super) obligation: &'a str,
    pub(super) target: Option<&'a quoin_quire_types::TargetLocus>,
    pub(super) host: &'a HostObservations,
    pub(super) run: &'a RetainedRun,
    pub(super) locator: &'a RunLocator,
}

pub(super) fn refusal(
    cause: Cause,
    premise: Premise,
    locator: &RunLocator,
    reason: &str,
) -> Refusal {
    Refusal {
        cause,
        premise: Some(premise),
        locator: Some(locator.clone()),
        detail: premise.detail(reason),
    }
}

/// Evaluate every premise of one passing candidate judged as `act`, and name
/// the asserting actor when one is admitted.
///
/// The analysis act's actor is the signer of the record (FR-184). A CI gate or
/// doctest is performed by the run, so its actor is the dispatching principal,
/// admitted only as an organization owner.
pub(super) fn evaluate(
    probe: &Probe<'_>,
    act: ActKind,
    provenance: &mut Vec<String>,
    refusals: &mut Vec<Refusal>,
) -> Option<String> {
    let ci = match &probe.run.observation.execution {
        Some(ExecutionAssociation::Ci(ci)) => Some(ci.as_ref()),
        _ => None,
    };
    let producer = match act {
        ActKind::Analysis => report_premises(probe, provenance, refusals),
        ActKind::Gate(definition) => acts::gate_premises(
            definition,
            ci,
            probe.host.workspace_members.as_ref(),
            probe.locator,
            provenance,
            refusals,
        )
        .map(|tool| (tool.name.as_str(), tool.version.as_str())),
        ActKind::Doctest => acts::doctest_premises(
            ci,
            probe.host.workspace_members.as_ref(),
            probe.locator,
            provenance,
            refusals,
        )
        .map(|tool| (tool.name.as_str(), tool.version.as_str())),
    };
    reliance(
        probe.host.reliance_for(act.use_decision()),
        act.use_decision(),
        producer,
        probe.locator,
        provenance,
        refusals,
    );
    let actor = match act {
        ActKind::Analysis => actor(probe, provenance, refusals),
        ActKind::Gate(_) | ActKind::Doctest => ci_actor(probe, ci, provenance, refusals),
    };
    revision(probe, act, provenance, refusals);
    association(probe, act, provenance, refusals);
    actor
}

/// The FR-093 premise: a decision for this exact producer and positive use.
///
/// A decision that states any limitation is `unevaluated`: limitations are free
/// text and cannot be shown not to exclude the target or the act. It stays so
/// until an owner ruling or a structured limitation scope says otherwise.
pub(super) fn reliance(
    decision: Option<&TrustDecision>,
    use_decision: &str,
    producer: Option<(&str, &str)>,
    locator: &RunLocator,
    provenance: &mut Vec<String>,
    refusals: &mut Vec<Refusal>,
) {
    let mut refuse = |cause, reason: &str| {
        refusals.push(refusal(cause, Premise::BoundedReliance, locator, reason));
    };
    let Some(decision) = decision else {
        refuse(
            Cause::Unevaluated,
            &if use_decision == POSITIVE_USE_DECISION {
                "no FR-093 assessment of filament-analyze and the solvers exists for this positive use"
                    .to_owned()
            } else {
                format!("no FR-093 assessment exists for the {use_decision} use")
            },
        );
        return;
    };
    let assessment = match assess_trust(decision) {
        Ok(assessment) => assessment,
        Err(error) => {
            refuse(
                Cause::Unevaluated,
                &format!("the decision is invalid: {error}"),
            );
            return;
        }
    };
    match assessment.status {
        TrustStatus::Invalidated => {
            refuse(
                Cause::Stale,
                "the assessment is invalidated by a changed producer context",
            );
            return;
        }
        TrustStatus::NotAccepted => {
            refuse(
                Cause::QualificationRejected,
                "the producer is not relied upon for this use",
            );
            return;
        }
        TrustStatus::Unobserved => {
            refuse(
                Cause::Unevaluated,
                "the assessment has no observed context to compare",
            );
            return;
        }
        TrustStatus::Accepted | TrustStatus::AcceptedWithLimitations => {}
    }
    if !assessment
        .permitted_decisions
        .iter()
        .any(|permitted| permitted == use_decision)
    {
        refuse(
            Cause::QualificationRejected,
            &format!("the assessed use does not permit {use_decision}"),
        );
        return;
    }
    let accepted = &decision.accepted_context;
    match producer {
        None => {
            refuse(
                Cause::Unevaluated,
                "the report names no producer to compare with the assessed context",
            );
            return;
        }
        Some((name, version)) if name != accepted.name || version != accepted.version => {
            refuse(
                Cause::QualificationRejected,
                &format!(
                    "the assessment is for {} {}, not the report's producer {name} {version}",
                    accepted.name, accepted.version
                ),
            );
            return;
        }
        Some(_) => {}
    }
    // Fail closed (FR-116, FR-116-AC-6): limitations are free text, so a
    // limitation cannot be shown not to exclude this target or this act. Any
    // limitation leaves the use unevaluated, with the text kept in the detail.
    if !assessment.limitations.is_empty() {
        refuse(
            Cause::Unevaluated,
            &format!(
                "the decision states limitations that cannot be shown not to exclude this use: {}",
                assessment.limitations.join("; ")
            ),
        );
        return;
    }
    provenance.push(format!(
        "reliance:{}:{}",
        assessment.id,
        assessment.status.as_str()
    ));
}

fn actor(
    probe: &Probe<'_>,
    provenance: &mut Vec<String>,
    refusals: &mut Vec<Refusal>,
) -> Option<String> {
    let locator = probe.locator;
    let mut refuse = |cause, reason: &str| {
        refusals.push(refusal(cause, Premise::ActorAuthority, locator, reason));
    };
    let Some(admission) = &probe.run.observation.actor else {
        if let Some(reason) = &probe.run.observation.actor_rejection {
            refuse(Cause::QualificationRejected, reason);
        } else {
            refuse(Cause::Unevaluated, "no signer admitted for the record");
        }
        return None;
    };
    if admission.actor.is_empty() || admission.admission_ref.is_empty() {
        refuse(
            Cause::Unevaluated,
            "the actor has no host authority-admission reference",
        );
    } else if !admission
        .authorized
        .iter()
        .any(|authorized| authorized == probe.obligation)
    {
        refuse(
            Cause::QualificationRejected,
            &format!("the admitted authority does not cover {}", probe.obligation),
        );
    } else {
        provenance.push(format!(
            "actor-authority:{}:{}",
            admission.actor, admission.admission_ref
        ));
        return Some(admission.actor.clone());
    }
    None
}

fn ci_actor(
    probe: &Probe<'_>,
    ci: Option<&CiExecution>,
    provenance: &mut Vec<String>,
    refusals: &mut Vec<Refusal>,
) -> Option<String> {
    let mut refuse = |cause, reason: &str| {
        refusals.push(refusal(
            cause,
            Premise::ActorAuthority,
            probe.locator,
            reason,
        ));
    };
    let Some(ci) = ci.filter(|ci| !ci.dispatcher.is_empty()) else {
        refuse(Cause::Unevaluated, "no dispatching principal was observed");
        return None;
    };
    if !ci.dispatcher_is_owner {
        refuse(
            Cause::QualificationRejected,
            &format!(
                "the dispatching principal {} is not an organization owner",
                ci.dispatcher
            ),
        );
        return None;
    }
    provenance.push(format!(
        "actor-authority:{}:org-owner:{}/{}",
        ci.dispatcher, ci.association.project, ci.association.run
    ));
    Some(ci.dispatcher.clone())
}

#[implements("FR-116-AC-7", "FR-184-AC-27")]
fn revision(
    probe: &Probe<'_>,
    act: ActKind,
    provenance: &mut Vec<String>,
    refusals: &mut Vec<Refusal>,
) {
    let locator = probe.locator;
    let performed = probe
        .run
        .observation
        .performed_revision
        .as_deref()
        .filter(|sha| !sha.is_empty());
    let head = probe
        .host
        .selected_head
        .as_deref()
        .filter(|sha| !sha.is_empty());
    match (performed, head) {
        (None, _) => refusals.push(refusal(
            Cause::Unevaluated,
            Premise::PerformedRevision,
            locator,
            "no signed observation states the performed revision of this record",
        )),
        (Some(_), None) => refusals.push(refusal(
            Cause::Unevaluated,
            Premise::PerformedRevision,
            locator,
            "no source HEAD was measured in the checkout to compare with",
        )),
        (Some(performed), Some(head)) if performed != head => {
            let mut detail =
                format!("performed revision {performed} is not the selected HEAD {head}");
            if matches!(act, ActKind::Analysis) {
                detail.push_str(concat!(
                    ". Analysis requires an exact HEAD match. Committing the evidence ",
                    "after the run advances HEAD, even if only evidence files change"
                ));
            }
            refusals.push(refusal(
                Cause::WrongRevision,
                Premise::PerformedRevision,
                locator,
                &detail,
            ));
        }
        (Some(performed), Some(head)) => {
            provenance.push(format!("performed-revision:{performed}"));
            provenance.push(format!("selected-head:{head}"));
        }
    }
}

fn association(
    probe: &Probe<'_>,
    act: ActKind,
    provenance: &mut Vec<String>,
    refusals: &mut Vec<Refusal>,
) {
    let locator = probe.locator;
    match &probe.run.observation.execution {
        None => {
            let (cause, reason) = probe.run.observation.execution_refusal.as_ref().map_or(
                (
                    Cause::Unevaluated,
                    "no execution association supplied for this record",
                ),
                |(cause, reason)| (*cause, reason.as_str()),
            );
            refusals.push(refusal(
                cause,
                Premise::ExecutionAssociation,
                locator,
                reason,
            ));
        }
        Some(ExecutionAssociation::Manual { .. }) => refusals.push(refusal(
            Cause::QualificationRejected,
            Premise::ExecutionAssociation,
            locator,
            "this act admits a CI association only; a manual run is not admitted",
        )),
        Some(ExecutionAssociation::Ci(execution)) => {
            let ci = &execution.association;
            let parts = [
                &ci.system,
                &ci.project,
                &ci.run,
                &ci.attempt,
                &ci.job,
                &ci.invocation,
            ];
            if parts.iter().any(|part| part.is_empty()) {
                refusals.push(refusal(
                    Cause::Unevaluated,
                    Premise::ExecutionAssociation,
                    locator,
                    "the CI association omits its system, project, run, attempt, job or invocation",
                ));
                return;
            }
            let before = refusals.len();
            ci_correlation(probe, act, execution, refusals);
            if act == ActKind::Analysis {
                analysis_context(probe, execution, refusals);
            }
            if refusals.len() == before {
                provenance.push(format!(
                    "execution:ci:{}/{}/{}/{}/{}/{}",
                    ci.system, ci.project, ci.run, ci.attempt, ci.job, ci.invocation
                ));
                provenance.push(format!(
                    "workflow:{}@{}",
                    execution.workflow_path, execution.reference
                ));
            }
        }
    }
}

/// The observation is this act's: its repository, trusted ref, job, invocation
/// and selected target (FR-116-AC-8, AC-9).
#[implements("FR-116-AC-9")]
fn ci_correlation(
    probe: &Probe<'_>,
    act: ActKind,
    execution: &CiExecution,
    refusals: &mut Vec<Refusal>,
) {
    let ci = &execution.association;
    let mut refuse = |cause, reason: &str| {
        refusals.push(refusal(
            cause,
            Premise::ExecutionAssociation,
            probe.locator,
            reason,
        ));
    };
    let targets = &execution.observation.selection.targets;
    let selected = |target: &quoin_quire_types::TargetLocus| {
        target.id == probe.obligation
            && probe.target.is_none_or(|asked| {
                target.source == asked.source
                    && target.document == asked.document
                    && target.origin == asked.origin
                    && target.row == asked.row
            })
    };
    if !targets.iter().any(selected) {
        if targets.is_empty() {
            refuse(Cause::Unevaluated, "the observation selects no target");
        } else {
            refuse(
                Cause::SelectionMismatch,
                "the observation was selected for other targets",
            );
        }
    }
    if execution.observation.job != ci.job {
        refuse(
            Cause::QualificationRejected,
            "the observation was made by another job",
        );
    }
    if !execution
        .observation
        .invocations
        .iter()
        .any(|invocation| invocation.id == ci.invocation)
    {
        refuse(
            Cause::QualificationRejected,
            "the associated invocation is not in the observation",
        );
    }
    if ci.system != "github" || !execution.reference.starts_with(TRUSTED_REF_PREFIX) {
        refuse(
            Cause::QualificationRejected,
            "the workflow is not a GitHub workflow at a refs/tags/v* ref",
        );
    }
    let repository = match act {
        ActKind::Analysis => Some(ANALYSIS_REPOSITORY),
        ActKind::Gate(definition) => Some(definition.repository),
        ActKind::Doctest => probe.host.repository.as_deref(),
    };
    if repository != Some(ci.project.as_str()) {
        refuse(
            Cause::QualificationRejected,
            "the run belongs to another repository than the act's",
        );
    }
    // The analysis act's own context is stricter; see `analysis_context`. A
    // gate or doctest is credited to the run's actor, so a trigger without one
    // (a schedule, for one) is refused.
    let workflow = match act {
        ActKind::Analysis => return,
        ActKind::Gate(definition) => definition.workflow,
        ActKind::Doctest => acts::OBSERVATION_WORKFLOW,
    };
    if execution.workflow_path != workflow {
        refuse(
            Cause::QualificationRejected,
            "another workflow produced the run",
        );
    }
    if execution.event != "push" {
        refuse(
            Cause::QualificationRejected,
            "the run was not started by a tag push",
        );
    }
}

/// The accepted FR-093 context of the analysis producer (FR-184): workflow,
/// tag push by an organization owner, runner, and the run-package
/// invocation. No tool or workflow version is prescribed.
#[implements("FR-184-AC-20", "FR-184-AC-24")]
fn analysis_context(probe: &Probe<'_>, execution: &CiExecution, refusals: &mut Vec<Refusal>) {
    let locator = probe.locator;
    let mut refuse = |premise, cause, reason: &str| {
        refusals.push(refusal(cause, premise, locator, reason));
    };
    let association = Premise::ExecutionAssociation;
    let tool = Premise::ToolAndConfiguration;
    let rejected = Cause::QualificationRejected;
    if execution.workflow_path != ANALYSIS_WORKFLOW {
        refuse(association, rejected, "another workflow produced the run");
    }
    if execution.event != "push" {
        refuse(
            association,
            rejected,
            "the run was not started by a tag push",
        );
    }
    if !execution.dispatcher_is_owner {
        refuse(
            association,
            rejected,
            "the principal that pushed the tag is not an organization owner",
        );
    }
    if execution.runner_labels.is_empty() {
        refuse(tool, Cause::Unevaluated, "no runner label was observed");
    } else if !execution
        .runner_labels
        .iter()
        .any(|label| label == ANALYSIS_RUNNER_LABEL)
    {
        refuse(tool, rejected, "the job ran on another runner");
    }
    let mut runs = execution
        .observation
        .invocations
        .iter()
        .filter(|invocation| invocation.procedure == ANALYSIS_PROCEDURE);
    let Some(invocation) = runs.next() else {
        refuse(
            tool,
            Cause::Unevaluated,
            "no run-package invocation was observed",
        );
        return;
    };
    if runs.next().is_some() || invocation.id != execution.association.invocation {
        refuse(
            association,
            rejected,
            "the job has more than one run-package invocation, or another one is associated",
        );
    }
    // The report's producer is what the assessed context is compared with, so
    // the version the binary itself reported must be that same one.
    let reported = probe
        .run
        .report
        .as_ref()
        .and_then(|report| report.get("producer"))
        .and_then(|producer| text(producer, "version"));
    if invocation.tool.name != ANALYZER {
        refuse(
            tool,
            rejected,
            "the invocation did not run filament-analyze",
        );
    } else if invocation.tool.version.is_empty() {
        refuse(
            tool,
            Cause::Unevaluated,
            "the filament-analyze that ran reports no version of its own",
        );
    } else if reported.is_some_and(|reported| reported != invocation.tool.version) {
        refuse(
            tool,
            rejected,
            "the observed binary and the report state different producer versions",
        );
    }
    if !ANALYSIS_ARGUMENTS
        .iter()
        .all(|wanted| invocation.argv.iter().any(|argument| argument == wanted))
    {
        refuse(tool, rejected, "the invocation lacks a required argument");
    }
    if invocation.result != InvocationResult::Pass {
        refuse(
            tool,
            Cause::RecordConflict,
            "the entry passed but the observed invocation did not",
        );
    }
}

fn text<'a>(value: &'a Value, member: &str) -> Option<&'a str> {
    value
        .get(member)
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
}

/// What the report retains of one engine, or why it is not an observation of a
/// solver started through `producer-execute`.
fn engine_fact(report: &Value, engine: &str) -> Result<String, String> {
    let record = report
        .get("engines")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find(|record| text(record, "engine") == Some(engine))
        .ok_or_else(|| format!("no {engine} engine record"))?;
    let executable = text(record, "configured_executable")
        .filter(|path| Path::new(path).is_absolute())
        .ok_or_else(|| format!("{engine} has no absolute configured executable"))?;
    let path = text(record, "identity_path");
    let version = text(record, "identity_version");
    let (Some(_path), Some(version)) = (path, version) else {
        return Err(format!(
            "{engine} has no observed identity path and version"
        ));
    };
    if text(record, "status").is_none() || text(record, "outcome").is_none() {
        return Err(format!("{engine} has no status and outcome"));
    }
    Ok(format!("engine:{engine}:{version}:{executable}"))
}

/// The tool and configuration premise, and the report's own agreement with the
/// passing entry it is supplied for.
fn report_premises<'a>(
    probe: &Probe<'a>,
    provenance: &mut Vec<String>,
    refusals: &mut Vec<Refusal>,
) -> Option<(&'a str, &'a str)> {
    let locator = probe.locator;
    let tool = Premise::ToolAndConfiguration;
    let run: &'a RetainedRun = probe.run;
    let Some(report) = run.report.as_ref() else {
        refusals.push(refusal(
            Cause::Unevaluated,
            tool,
            locator,
            "no report observation supplied for the record",
        ));
        return None;
    };
    if run.file != record_path(RUNS_DIR, &run.record.suite, &run.record.timestamp)
        || !valid_projection(report, &run.record)
    {
        refusals.push(refusal(
            Cause::RecordConflict,
            tool,
            locator,
            "the supplied projection does not match the retained run",
        ));
        return None;
    }
    let expected_kind = run.observation.run_kind.as_deref().unwrap_or("analysis");
    let projected_kind = text(report, "run_kind").unwrap_or("analysis");
    if expected_kind == "formal_rule" && projected_kind != "formal_rule" {
        refusals.push(refusal(
            Cause::QualificationRejected,
            Premise::ApprovedFormalRules,
            locator,
            "draft_rule_in_judgement: the host's expected formal-rule projection is missing",
        ));
        return None;
    }
    if expected_kind == "analysis" && projected_kind != "analysis" {
        refusals.push(refusal(
            Cause::RecordConflict,
            Premise::ToolAndConfiguration,
            locator,
            "the host's expected run_kind differs from the retained projection",
        ));
        return None;
    }
    if expected_kind == "formal_rule"
        && !formal_rule_selection_is_currently_approved(run, locator, report, refusals)
    {
        return None;
    }
    let agreed = text(report, "disposition") == Some("agreement")
        && text(report, "agreed_status") == Some("satisfied");
    if !agreed {
        refusals.push(Refusal {
            cause: Cause::RecordConflict,
            premise: Some(tool),
            locator: Some(locator.clone()),
            detail: tool.detail("the entry passed but the report is not a satisfied agreement"),
        });
        return None;
    }
    let producer = report.get("producer");
    let (Some(name), Some(version)) = (
        producer.and_then(|producer| text(producer, "name")),
        producer.and_then(|producer| text(producer, "version")),
    ) else {
        refusals.push(refusal(
            Cause::Unevaluated,
            tool,
            locator,
            "the report has no producer name and version",
        ));
        return None;
    };
    let mut facts = vec![format!("tool:{name}:{version}")];
    for engine in ENGINES {
        match engine_fact(report, engine) {
            Ok(fact) => facts.push(fact),
            Err(reason) => refusals.push(refusal(Cause::Unevaluated, tool, locator, &reason)),
        }
    }
    if facts.len() == ENGINES.len() + 1 {
        provenance.extend(facts);
    }
    Some((name, version))
}

/// Validate the exact allowlisted projection and its one-to-one run mapping.
fn valid_projection(report: &Value, run: &crate::types::RunRecord) -> bool {
    let Some(root) = report.as_object() else {
        return false;
    };
    if !valid_projection_header(root)
        || text(report, "protocol") != Some("quoin.analysis-report-projection/v1")
        || !matches!(
            text(report, "disposition"),
            Some("agreement" | "inconclusive" | "unavailable" | "disagreement")
        )
    {
        return false;
    }
    if root.contains_key("selection") && !root.get("selection").is_some_and(valid_selection) {
        return false;
    }
    let Some(producer) = root.get("producer").and_then(Value::as_object) else {
        return false;
    };
    if producer.len() != 2
        || text(&Value::Object(producer.clone()), "name").is_none()
        || text(&Value::Object(producer.clone()), "version").is_none()
    {
        return false;
    }
    let disposition = text(report, "disposition");
    let agreed = report.get("agreed_status");
    match (disposition, agreed.and_then(Value::as_str), agreed) {
        (Some("agreement"), Some("satisfied" | "refuted"), _)
        | (Some("inconclusive" | "unavailable" | "disagreement"), None, Some(Value::Null)) => {}
        _ => return false,
    }
    let Some(engines) = report.get("engines").and_then(Value::as_array) else {
        return false;
    };
    if engines.len() != 2 {
        return false;
    }
    for (index, engine) in engines.iter().enumerate() {
        let Some(object) = engine.as_object() else {
            return false;
        };
        let expected_name = if index == 0 { "z3" } else { "cvc5" };
        if text(engine, "engine") != Some(expected_name)
            || text(engine, "configured_executable").is_none()
            || text(engine, "status").is_none()
            || text(engine, "outcome").is_none()
            || object.keys().any(|key| {
                !matches!(
                    key.as_str(),
                    "engine"
                        | "configured_executable"
                        | "identity_path"
                        | "identity_version"
                        | "status"
                        | "outcome"
                )
            })
            || ["identity_path", "identity_version"]
                .iter()
                .any(|key| object.get(*key).is_some_and(|value| !value.is_string()))
        {
            return false;
        }
    }
    match disposition {
        Some("disagreement") => run.entries.is_empty(),
        Some("agreement") => run.entries.first().is_some_and(|entry| {
            run.entries.len() == 1
                && entry.outcome
                    == match agreed.and_then(Value::as_str) {
                        Some("satisfied") => crate::types::Outcome::Pass,
                        Some("refuted") => crate::types::Outcome::Fail,
                        _ => return false,
                    }
        }),
        Some("inconclusive" | "unavailable") => run.entries.first().is_some_and(|entry| {
            run.entries.len() == 1 && entry.outcome == crate::types::Outcome::Error
        }),
        _ => false,
    }
}

fn valid_projection_header(root: &serde_json::Map<String, Value>) -> bool {
    if !(5..=8).contains(&root.len())
        || root.keys().any(|key| {
            !matches!(
                key.as_str(),
                "protocol"
                    | "disposition"
                    | "agreed_status"
                    | "selection"
                    | "run_kind"
                    | "formal_rule_selection"
                    | "producer"
                    | "engines"
            )
        })
    {
        return false;
    }
    let run_kind = root.get("run_kind").and_then(Value::as_str);
    if root.contains_key("run_kind") && !matches!(run_kind, Some("analysis" | "formal_rule")) {
        return false;
    }
    let has_formal_selection = root.contains_key("formal_rule_selection");
    !matches!(
        (run_kind, has_formal_selection),
        (Some("analysis") | None, true)
    )
}

/// A selected report has a non-empty, duplicate-free partition of its claims.
fn valid_selection(selection: &Value) -> bool {
    let Some(object) = selection.as_object() else {
        return false;
    };
    if object.len() != 2 {
        return false;
    }
    let Some(selected) = object.get("selected").and_then(Value::as_array) else {
        return false;
    };
    let Some(excluded) = object.get("excluded").and_then(Value::as_array) else {
        return false;
    };
    if selected.is_empty() {
        return false;
    }
    let Some(selected_ids) = selection_ids(selected) else {
        return false;
    };
    let Some(excluded_ids) = selection_ids(excluded) else {
        return false;
    };
    selected_ids.is_disjoint(&excluded_ids)
}

fn selection_ids(items: &[Value]) -> Option<BTreeSet<&str>> {
    let mut values = BTreeSet::new();
    for item in items {
        let value = item.as_str().filter(|value| !value.is_empty())?;
        if !values.insert(value) {
            return None;
        }
    }
    Some(values)
}

#[implements("FR-184-AC-17")]
#[implements("FR-184-AC-25")]
fn formal_rule_selection_is_currently_approved(
    run: &RetainedRun,
    locator: &RunLocator,
    report: &Value,
    refusals: &mut Vec<Refusal>,
) -> bool {
    let Some(claims) = selected_formal_rule_claims(report, locator, refusals) else {
        return false;
    };
    let Some(rules) = current_formal_rules(run, locator, refusals) else {
        return false;
    };
    claims
        .iter()
        .all(|claim| formal_rule_claim_is_currently_approved(claim, rules, locator, refusals))
}

#[implements("FR-184-AC-17")]
fn selected_formal_rule_claims<'a>(
    report: &'a Value,
    locator: &RunLocator,
    refusals: &mut Vec<Refusal>,
) -> Option<&'a [Value]> {
    let Some(mapping) = report.get("formal_rule_selection") else {
        refuse_formal_selection(
            locator,
            refusals,
            Cause::QualificationRejected,
            "draft_rule_in_judgement: formal-rule selection mapping is missing",
        );
        return None;
    };
    let Some(claims) = mapping.get("claims").and_then(Value::as_array) else {
        refuse_formal_selection(
            locator,
            refusals,
            Cause::QualificationRejected,
            "draft_rule_in_judgement: formal-rule selection mapping is malformed",
        );
        return None;
    };
    if !valid_formal_rule_selection(Some(mapping), report.get("selection")) {
        refuse_formal_selection(
            locator,
            refusals,
            Cause::SelectionMismatch,
            "formal-rule selection differs from the selected report claims or source spans",
        );
        return None;
    }
    Some(claims)
}

#[implements("FR-184-AC-17")]
fn current_formal_rules<'a>(
    run: &'a RetainedRun,
    locator: &RunLocator,
    refusals: &mut Vec<Refusal>,
) -> Option<&'a [Value]> {
    let Some(current) = run.observation.current_formal_rule_status.as_ref() else {
        refuse_formal_selection(
            locator,
            refusals,
            Cause::Unevaluated,
            "current FR-188 status is unavailable because the host verifier or result was not available",
        );
        return None;
    };
    if current.get("protocol").and_then(Value::as_str) != Some("quoin.formal-rule-status/v1") {
        refuse_formal_selection(
            locator,
            refusals,
            Cause::Unevaluated,
            "current FR-188 status has an unsupported protocol",
        );
        return None;
    }
    let Some(rules) = current.get("rules").and_then(Value::as_array) else {
        refuse_formal_selection(
            locator,
            refusals,
            Cause::Unevaluated,
            "current FR-188 status has no rules result",
        );
        return None;
    };
    Some(rules)
}

#[implements("FR-184-AC-25")]
fn formal_rule_claim_is_currently_approved(
    claim: &Value,
    rules: &[Value],
    locator: &RunLocator,
    refusals: &mut Vec<Refusal>,
) -> bool {
    let Some(symbol) = claim.get("symbol").and_then(Value::as_str) else {
        refuse_formal_selection(
            locator,
            refusals,
            Cause::SelectionMismatch,
            "formal-rule selection has no matching symbol",
        );
        return false;
    };
    let mut matching = rules
        .iter()
        .filter(|rule| rule.get("symbol").and_then(Value::as_str) == Some(symbol));
    let Some(current_rule) = matching.next() else {
        refuse_formal_selection(
            locator,
            refusals,
            Cause::SelectionMismatch,
            "formal-rule selection names a symbol absent from the current FR-188 selection",
        );
        return false;
    };
    if matching.next().is_some() {
        refuse_formal_selection(
            locator,
            refusals,
            Cause::SelectionMismatch,
            "current FR-188 selection contains duplicate symbol identities",
        );
        return false;
    }
    if !formal_rule_source_matches(claim, current_rule) {
        refuse_formal_selection(
            locator,
            refusals,
            Cause::SelectionMismatch,
            "current FR-188 declaration path or span differs from the retained selected source span",
        );
        return false;
    }
    if current_rule.get("state").and_then(Value::as_str) != Some("approved") {
        let reason = current_rule
            .get("reason")
            .and_then(Value::as_str)
            .unwrap_or("not_approved");
        refuse_formal_selection(
            locator,
            refusals,
            Cause::QualificationRejected,
            &format!("draft_rule_in_judgement: current FR-188 status is {reason}"),
        );
        return false;
    }
    true
}

#[implements("FR-184-AC-17")]
fn formal_rule_source_matches(claim: &Value, current_rule: &Value) -> bool {
    let Some(source) = claim.get("source") else {
        return false;
    };
    let source_document = source.get("document").and_then(Value::as_str);
    let source_start = source.pointer("/start/byte").and_then(Value::as_u64);
    let source_end = source.pointer("/end/byte").and_then(Value::as_u64);
    let current_path = current_rule.get("path").and_then(Value::as_str);
    let current_start = current_rule
        .pointer("/declaration_range/start")
        .and_then(Value::as_u64);
    let current_end = current_rule
        .pointer("/declaration_range/end")
        .and_then(Value::as_u64);
    (source_document, source_start, source_end) == (current_path, current_start, current_end)
}

#[implements("FR-184-AC-25")]
fn refuse_formal_selection(
    locator: &RunLocator,
    refusals: &mut Vec<Refusal>,
    cause: Cause,
    reason: &str,
) {
    refusals.push(refusal(
        cause,
        Premise::ApprovedFormalRules,
        locator,
        reason,
    ));
}

fn valid_formal_rule_selection(mapping: Option<&Value>, selection: Option<&Value>) -> bool {
    let Some(mapping) = mapping.and_then(Value::as_object) else {
        return false;
    };
    if mapping.len() != 1 {
        return false;
    }
    let Some(claims) = mapping.get("claims").and_then(Value::as_array) else {
        return false;
    };
    let Some(selection) = selection.and_then(Value::as_object) else {
        return false;
    };
    let Some(selected) = selection.get("selected").and_then(Value::as_array) else {
        return false;
    };
    if selected.len() != claims.len() {
        return false;
    }
    let mut symbols = BTreeSet::new();
    for (selected_id, claim) in selected.iter().zip(claims) {
        let Some(selected_id) = selected_id.as_str() else {
            return false;
        };
        let Some(claim) = claim.as_object().filter(|claim| claim.len() == 4) else {
            return false;
        };
        if claim.get("claim_id").and_then(Value::as_str) != Some(selected_id) {
            return false;
        }
        let Some(symbol) = claim.get("symbol").and_then(Value::as_str) else {
            return false;
        };
        if !symbol.starts_with("qsl:") || !symbols.insert(symbol) {
            return false;
        }
        if !matches!(
            claim.get("state").and_then(Value::as_str),
            Some("approved" | "draft")
        ) || !valid_source(claim.get("source"))
        {
            return false;
        }
    }
    true
}

fn valid_source(source: Option<&Value>) -> bool {
    let Some(source) = source.and_then(Value::as_object) else {
        return false;
    };
    if source.len() != 4
        || source.get("document").and_then(Value::as_str).is_none()
        || source.get("revision").and_then(Value::as_u64).is_none()
    {
        return false;
    }
    ["start", "end"].iter().all(|point| {
        let Some(point) = source.get(*point).and_then(Value::as_object) else {
            return false;
        };
        point.len() == 3
            && ["byte", "column", "line"]
                .iter()
                .all(|member| point.get(*member).and_then(Value::as_u64).is_some())
    })
}
