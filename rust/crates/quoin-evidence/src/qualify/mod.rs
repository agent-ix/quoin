// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The owner qualifier (FR-116) for the analysis act (producer definition
//! FR-184), the executed gate and doctest acts, the manual Inspection and
//! waiver records, and the counting rules of FR-153.
//!
//! [`qualify`] answers one question for one obligation: does the retained
//! evidence supply a positive decision for this exact target and its declared
//! method? It is a pure reader of what the host supplies (FR-116-CON-1): the
//! retained runs, the binding graph, the reports the runs transcribe and the
//! host's admitted observations. It runs no solver, reads no clock and writes
//! nothing (FR-153-CON-2, FR-184-CON-2).
//!
//! A positive decision is rare by design. The credit is consistency evidence
//! only, and while no FR-093 assessment exists or no signed observation states
//! the performed revision, every analysis-backed obligation is `unevaluated`.

pub mod acts;
pub mod manual;
mod premises;
mod runs;

pub use runs::latest_per_suite;

use ix_trace_rs::implements;
use serde_json::Value;

use crate::observation::ExecutionObservation;
use crate::types::{RunRecord, TrustDecision};

/// The declared method an analysis act can discharge.
pub const ANALYSIS_METHOD: &str = "Analysis";

/// The identity of the producer definition the owner approved (FR-184).
pub const PRODUCER_DEFINITION: &str = "analysis-act/2";

/// The decision an FR-093 assessment must permit for the positive use.
pub const POSITIVE_USE_DECISION: &str = "qualify-analysis-act";
/// The same, for a manual Inspection.
pub const INSPECTION_USE_DECISION: &str = "qualify-inspection-act";
/// The same, for an executed gate.
pub const GATE_USE_DECISION: &str = "qualify-gate-act";
/// The same, for an executed doctest.
pub const DOCTEST_USE_DECISION: &str = "qualify-doctest-act";
/// Every positive-use decision a qualification can consult.
pub const USE_DECISIONS: [&str; 4] = [
    POSITIVE_USE_DECISION,
    INSPECTION_USE_DECISION,
    GATE_USE_DECISION,
    DOCTEST_USE_DECISION,
];

/// The stable non-qualified categories of the FR-116 output table that this
/// qualifier can reach.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Cause {
    /// A required act reported failure.
    Failed,
    /// A required act or its producer reported an error.
    Errored,
    /// A required act was skipped; not a waiver.
    Skipped,
    /// A required retained record or act result is absent.
    Absent,
    /// A required premise was not supplied or evaluated.
    Unevaluated,
    /// The performed revision is not the selected HEAD.
    WrongRevision,
    /// The retained selection identifies a different selected corpus or target.
    SelectionMismatch,
    /// Newer evidence or an invalidated reliance supersedes the pass.
    Stale,
    /// Observations contradict each other.
    RecordConflict,
    /// An evaluated premise refuses the act.
    QualificationRejected,
    /// An admitted owner waived the act. It is never a pass.
    Waived,
}

/// The FR-116 premise a refusal names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Premise {
    /// The FR-032 audit of the latest run (FR-153 credit step 2).
    Audit,
    /// The declared method and the act kind pair (FR-116-AC-11).
    MethodActPairing,
    /// The FR-093 assessment for the positive use.
    BoundedReliance,
    /// The signer admitted as the asserting actor.
    ActorAuthority,
    /// The performed revision against the selected HEAD.
    PerformedRevision,
    /// The CI run, attempt, job and invocation.
    ExecutionAssociation,
    /// The producer, solver identities and `producer-execute` observation.
    ToolAndConfiguration,
    /// The selected claims came only from approved formal-rule declarations.
    ApprovedFormalRules,
    /// One report states one obligation (FR-184 owner answer 8).
    ActScope,
}

impl Premise {
    /// The premise's stable name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Audit => "FR-032 audit",
            Self::MethodActPairing => "method and act pairing",
            Self::BoundedReliance => "bounded reliance",
            Self::ActorAuthority => "actor authority",
            Self::PerformedRevision => "performed revision",
            Self::ExecutionAssociation => "execution association",
            Self::ToolAndConfiguration => "tool and configuration",
            Self::ApprovedFormalRules => "approved formal-rule selection",
            Self::ActScope => "act scope",
        }
    }

    /// A refusal's detail text naming this premise.
    pub(crate) fn detail(self, reason: &str) -> String {
        format!("{} premise: {reason}", self.as_str())
    }
}

/// Where a retained entry lives.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct RunLocator {
    /// The run record's store-relative file.
    pub record: String,
    /// The run: its suite and timestamp.
    pub run: String,
    /// The entry within the run: its symbol.
    pub entry: String,
}

/// One retained run, as the host read it, with the report it transcribes.
#[derive(Debug, Clone)]
pub struct RetainedRun {
    /// The record's store-relative file name; the tie-breaker of the run order.
    pub file: String,
    /// The record as the store holds it.
    pub record: RunRecord,
    /// The exact `quoin.analysis-report-projection/v1` companion read for this
    /// run. The source report bytes are deliberately not retained.
    pub report: Option<Value>,
    /// What the host observed of the act that produced this record. It belongs
    /// to this record alone (FR-116 exact correlation): another record's
    /// checkout SHA, CI invocation or actor never qualifies it.
    pub observation: RunObservation,
}

/// The host's admitted observations of one retained run (FR-116 Inputs).
#[derive(Debug, Clone, Default)]
pub struct RunObservation {
    /// The host's expected report purpose for this run.
    pub run_kind: Option<String>,
    /// The commit the signing certificate of the run that produced the record
    /// states.
    pub performed_revision: Option<String>,
    /// The execution association of that run.
    pub execution: Option<ExecutionAssociation>,
    /// Why a supplied CI observation was not admitted, as the cause the
    /// execution-association premise reports.
    pub execution_refusal: Option<(Cause, String)>,
    /// The signer admitted as the asserting actor for the record.
    pub actor: Option<ActorAdmission>,
    /// A verified signature result that failed actor admission.
    pub actor_rejection: Option<String>,
    /// The host's FR-188 result freshly obtained at qualification time.
    /// `None` means no current verifier result was available.
    pub current_formal_rule_status: Option<Value>,
    /// The exact FR-078 target the host admitted this observation for.
    pub selected_target: Option<quoin_quire_types::TargetLocus>,
}

/// An actor and the host's admission of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActorAdmission {
    /// The signer mapped to a person through the signed-records feature.
    pub actor: String,
    /// The host's authority-admission reference.
    pub admission_ref: String,
    /// The obligation ids the actor is authorized to assert.
    pub authorized: Vec<String>,
}

/// The CI invocation an act ran in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CiAssociation {
    /// The CI system.
    pub system: String,
    /// The project.
    pub project: String,
    /// The run.
    pub run: String,
    /// The attempt.
    pub attempt: String,
    /// The job.
    pub job: String,
    /// The `run-package` step's invocation.
    pub invocation: String,
}

/// What the host's evidence collector admitted of one CI execution: the signed
/// predicate, the certificate's claims and the live reads of the run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CiExecution {
    /// The run, attempt, job and invocation.
    pub association: CiAssociation,
    /// The signing workflow file.
    pub workflow_path: String,
    /// The signing workflow's ref.
    pub reference: String,
    /// The trigger event the certificate states.
    pub event: String,
    /// The principal that triggered the run.
    pub dispatcher: String,
    /// Whether that principal is an owner of the repository's organization.
    pub dispatcher_is_owner: bool,
    /// The producing job's runner labels.
    pub runner_labels: Vec<String>,
    /// The signed predicate.
    pub observation: ExecutionObservation,
}

/// How the act was executed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExecutionAssociation {
    /// A CI invocation the collector admitted.
    Ci(Box<CiExecution>),
    /// A manual run, which the analysis act does not admit.
    Manual {
        /// The accountable attester.
        attester: String,
        /// Why CI is not applicable.
        reason: String,
    },
}

/// The observations that are not tied to one record (FR-116 Inputs).
#[derive(Debug, Clone, Default)]
pub struct HostObservations {
    /// The FR-093 decision for `filament-analyze` and the solvers for the positive
    /// use, when one exists. The qualifier assesses it and compares its
    /// accepted context with the report's producer.
    pub reliance: Option<TrustDecision>,
    /// The source HEAD the host measured in the checkout.
    pub selected_head: Option<String>,
    /// The FR-093 decisions for the inspection, gate and doctest uses.
    pub act_reliance: Vec<TrustDecision>,
    /// The repository being qualified, as `owner/name`.
    pub repository: Option<String>,
    /// The admitted Inspection attestations.
    pub inspections: Vec<manual::AdmittedInspection>,
    /// The targets a failing signed attestation holds (FR-116-AC-34).
    pub held_inspections: Vec<manual::HeldInspection>,
    /// The FR-093 decision for the inspection use that covers
    /// [`manual::SIGNED_INSPECTION_PROTOCOL`]; [`Self::act_reliance`] holds the
    /// one that covers [`manual::INSPECTION_PROTOCOL`].
    pub signed_inspection_reliance: Option<TrustDecision>,
    /// The admitted waivers.
    pub waivers: Vec<manual::AdmittedWaiver>,
    /// The workspace members `cargo metadata` lists at the observed commit; a
    /// gate or doctest is unevaluated without them.
    pub workspace_members: Option<std::collections::BTreeSet<String>>,
    /// The state of the monitoring sessions, which can keep a criterion from
    /// being qualified and never qualifies one (FR-280).
    pub monitoring: Option<crate::monitoring::MonitoringReport>,
}

impl HostObservations {
    /// The decision for one positive use.
    #[must_use]
    pub fn reliance_for(&self, use_decision: &str) -> Option<&TrustDecision> {
        if use_decision == POSITIVE_USE_DECISION {
            return self.reliance.as_ref();
        }
        self.act_reliance
            .iter()
            .find(|decision| decision.r#use.id == use_decision)
    }
}

impl HostObservations {
    /// The decision that covers Inspection attestations of `protocol`.
    fn inspection_reliance(&self, protocol: &str) -> Option<&TrustDecision> {
        if protocol == manual::SIGNED_INSPECTION_PROTOCOL {
            return self.signed_inspection_reliance.as_ref();
        }
        self.reliance_for(INSPECTION_USE_DECISION)
    }
}

/// One reason the FR-032 audit does not establish the obligation as healthy:
/// a finding, or a check the audit could not evaluate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditFinding {
    /// The finding kind, or the name of the unevaluated check.
    pub kind: String,
    /// The audit's own summary or reason.
    pub summary: String,
}

/// What the shared FR-032 audit says about one obligation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditOutcome {
    /// Whether the audit lists the obligation as healthy.
    pub healthy: bool,
    /// Every finding and unevaluated check about it.
    pub details: Vec<AuditFinding>,
}

/// One obligation's qualification question.
#[derive(Debug, Clone, Copy)]
pub struct Request<'a> {
    /// The obligation id.
    pub obligation: &'a str,
    /// The obligation's declared method.
    pub declared_method: Option<&'a str>,
    /// Every retained run, in any order.
    pub runs: &'a [RetainedRun],
    /// The shared FR-032 audit about this obligation, run by the bridge over
    /// the same latest runs; absent when no audit ran.
    pub audit: Option<&'a AuditOutcome>,
    /// The requested FR-078 target identity, when the caller supplied one; a
    /// signed observation must have selected exactly it.
    pub target: Option<&'a quoin_quire_types::TargetLocus>,
    /// The host's admitted observations.
    pub host: &'a HostObservations,
}

/// A positive decision for one retained entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decision {
    /// The retained entry.
    pub locator: RunLocator,
    /// The declared method, preserved.
    pub method: String,
    /// The asserting actor.
    pub actor: String,
    /// The evaluated premises and references the decision relies on.
    pub provenance: Vec<String>,
}

/// A non-qualified result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    /// The category.
    pub cause: Cause,
    /// The premise, when one is the reason.
    pub premise: Option<Premise>,
    /// The retained entry, absent when none exists.
    pub locator: Option<RunLocator>,
    /// The cause's detail, naming the premise.
    pub detail: String,
}

/// The answer for one obligation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Qualification {
    /// Every premise holds for every bound entry.
    Qualified(Vec<Decision>),
    /// Nothing is counted; every applicable cause is retained.
    NotQualified(Vec<Refusal>),
}

/// Qualify one obligation.
///
/// All or nothing across the obligation's bound entries: one failing,
/// erroring, superseded or unqualified entry leaves the obligation uncounted
/// (FR-032, FR-153-AC-6).
#[must_use]
#[implements("FR-116", "FR-116-AC-7", "FR-116-AC-8", "FR-116-AC-13", "FR-116-AC-15")]
pub fn qualify(request: &Request<'_>) -> Qualification {
    let runs::Disposition {
        candidates,
        mut refusals,
    } = runs::dispositions(request.obligation, request.runs);
    if !candidates.is_empty() {
        let audit_refusal = |reason: String| Refusal {
            cause: Cause::Unevaluated,
            premise: Some(Premise::Audit),
            locator: None,
            detail: Premise::Audit.detail(&reason),
        };
        match request.audit {
            None => refusals.push(audit_refusal(
                "no audit of the latest runs was supplied".into(),
            )),
            Some(audit) => {
                refusals.extend(
                    audit.details.iter().map(|detail| {
                        audit_refusal(format!("{}: {}", detail.kind, detail.summary))
                    }),
                );
                if !audit.healthy && audit.details.is_empty() {
                    refusals.push(audit_refusal(
                        "the audit does not list the obligation as healthy".into(),
                    ));
                }
            }
        }
    }
    let mut decisions = Vec::new();
    for candidate in &candidates {
        let act = acts::act_kind(
            request.obligation,
            request.declared_method,
            request.host.repository.as_deref(),
            &candidate.run.observation,
        );
        let method = match act {
            acts::ActKind::Doctest => acts::DOCTEST_METHOD,
            acts::ActKind::Analysis | acts::ActKind::Gate(_) => ANALYSIS_METHOD,
        };
        let mut provenance = vec![format!("producer-definition:{}", act.definition())];
        if act == acts::ActKind::Analysis {
            provenance.push("credit:consistency-evidence-only".to_owned());
        }
        provenance.push("basis:conditional-on-host-admitted-observations".to_owned());
        if request.declared_method != Some(method) {
            refusals.push(Refusal {
                cause: Cause::QualificationRejected,
                premise: Some(Premise::MethodActPairing),
                locator: Some(candidate.locator.clone()),
                detail: Premise::MethodActPairing.detail(&format!(
                    "the analysis act discharges {method}; the obligation declares {}",
                    request.declared_method.unwrap_or("no method")
                )),
            });
        }
        if act == acts::ActKind::Analysis
            && candidate
                .entry
                .trace_ids
                .as_deref()
                .is_some_and(|ids| ids.len() > 1)
        {
            refusals.push(Refusal {
                cause: Cause::Unevaluated,
                premise: Some(Premise::ActScope),
                locator: Some(candidate.locator.clone()),
                detail: Premise::ActScope
                    .detail("one report states more than one obligation, so it qualifies none"),
            });
        }
        let actor = premises::evaluate(
            &premises::Probe {
                obligation: request.obligation,
                target: request.target,
                host: request.host,
                run: candidate.run,
                locator: &candidate.locator,
            },
            act,
            &mut provenance,
            &mut refusals,
        );
        decisions.push(Decision {
            locator: candidate.locator.clone(),
            method: method.to_owned(),
            actor: actor.unwrap_or_default(),
            provenance,
        });
    }
    if refusals.is_empty() && !decisions.is_empty() {
        Qualification::Qualified(decisions)
    } else {
        sort_refusals(&mut refusals);
        Qualification::NotQualified(refusals)
    }
}

/// FR-116 order: target (one per call), then the record/entry locus, then the
/// cause category, with the premise and detail as stable tie-breakers.
fn sort_refusals(refusals: &mut Vec<Refusal>) {
    refusals.sort_by(|a, b| {
        (&a.locator, a.cause, a.premise, &a.detail)
            .cmp(&(&b.locator, b.cause, b.premise, &b.detail))
    });
    refusals.dedup();
}
