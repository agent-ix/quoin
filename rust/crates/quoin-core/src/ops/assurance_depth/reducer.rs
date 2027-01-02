// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! FR-312 single transition authority. Every external read is supplied by the host.
use super::model::{
    Actor, Coordinate, Cut, Deadline, DecisionPayload, Duty, DutyResult, EffectResult, EventId,
    FrozenRequest, MODEL, Observation, Peer, Phase, Plan, Policy, Publication, Reference,
    RequiredMethod, ResultKind, Retirement, Selection, Settlement, Subject,
};
use super::qualification::{self, Fit};
use super::wire::{self, Decision, Input};
use crate::ops::design_approval::model::{
    BOARD, Occurrence, QUOIN, coordinate, event_identity, reference, token, uuid,
};
use Phase::{
    Accepted, Agreed, Chosen, Enough, Gathering, Held, Proposed, Rejected, RetirePending,
    Superseded,
};
use ix_factory_contracts::machine::MachineUnknownDisposition as Disposition;
use ix_trace_rs::implements;
use serde::Serialize;
use std::collections::BTreeSet;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

#[derive(Debug, Serialize)]
pub(crate) struct Rejection {
    pub(crate) disposition: Disposition,
    pub(crate) source: &'static str,
}

pub(crate) fn refuse(source: &'static str) -> Rejection {
    Rejection {
        disposition: Disposition::Refuse,
        source,
    }
}
fn wait(source: &'static str) -> Rejection {
    Rejection {
        disposition: Disposition::WaitForEvidence,
        source,
    }
}
fn require(ok: bool, reason: Rejection) -> Result<(), Rejection> {
    if ok { Ok(()) } else { Err(reason) }
}

#[implements("FR-312-AC-1")]
pub(crate) fn authority(cut: &Cut) -> bool {
    let grant = &cut.grant;
    let subject = match &cut.scope.subject {
        Subject::Design(revision) => {
            token(&revision.specification.repository)
                && token(&revision.specification.specification_id)
                && token(&revision.revision)
        }
        Subject::Candidate(head) => coordinate(head),
        Subject::Batch(batch, anchor, members) => {
            coordinate(batch)
                && members.contains(anchor)
                && members.iter().all(coordinate)
                && members
                    .iter()
                    .map(|m| &m.subject)
                    .collect::<BTreeSet<_>>()
                    .len()
                    == members.len()
        }
    };
    subject
        && grant.scope == cut.scope.subject
        && coordinate(&grant.role)
        && coordinate(&grant.task)
        && coordinate(&grant.authority)
        && token(&grant.principal.issuer)
        && token(&grant.principal.id)
        && !cut.scope.authors.is_empty()
        && cut
            .scope
            .authors
            .iter()
            .all(|p| token(&p.id) && token(&p.issuer))
        && !cut.scope.pins.is_empty()
        && cut.scope.pins.iter().all(reference)
        && event_identity(&cut.original)
        && coordinate(&cut.plan)
        && coordinate(&cut.id)
        && ((cut.plan.subject.issuer == QUOIN && cut.plan.subject.kind == "assurance_plan")
            || (cut.kind == "E331" && cut.plan == cut.id))
        && !cut.bytes.is_empty()
        && reference(&cut.clock)
        && OffsetDateTime::parse(&cut.timestamp, &Rfc3339).is_ok()
}

fn policy(cut: &Cut) -> Result<&Policy, Rejection> {
    cut.policy
        .as_ref()
        .filter(|p| coordinate(&p.revision) && valid_methods(&p.mandatory))
        .ok_or_else(|| refuse("M70/policy"))
}

fn valid_methods(methods: &[RequiredMethod]) -> bool {
    let mut unique = BTreeSet::new();
    methods
        .iter()
        .all(|m| coordinate(&m.method) && unique.insert(&m.method.subject))
}

#[implements("FR-312-AC-1")]
pub(crate) fn admission(cut: &Cut) -> Result<(Plan, Selection), Rejection> {
    require(authority(cut), refuse("M70/admission-authority"))?;
    let id = match (&cut.scope.subject, cut.kind.as_str(), cut.grant.actor) {
        (Subject::Design(_), "E015" | "E016", Actor::SourceReader)
            if cut.original.issuer == QUOIN =>
        {
            "T01"
        }
        (Subject::Candidate(_) | Subject::Batch(..), "E189", Actor::ReviewReader)
            if cut.original.issuer == BOARD =>
        {
            "T02"
        }
        _ => return Err(refuse("M70/founding-original")),
    };
    let plan = Plan {
        key: cut.plan.clone(),
        scope: cut.scope.clone(),
        policy: policy(cut)?.revision.clone(),
        version: 1,
        phase: Proposed,
        proposal: None,
        agreement_deadline: None,
        risk: None,
        methods: vec![],
        agreement: None,
        duties: vec![],
        evidence: vec![],
        hold: None,
        retirement: None,
        accepted: None,
    };
    let selection = Rule::new(id, "Admission", Proposed).selection(&plan, cut);
    Ok((plan, selection))
}

struct Rule {
    id: String,
    guard: &'static str,
    next: Phase,
    diagnostics: Vec<Coordinate>,
}

impl Rule {
    fn new(id: &str, guard: &'static str, next: Phase) -> Self {
        Self {
            id: id.into(),
            guard,
            next,
            diagnostics: vec![],
        }
    }
    fn from_phase(id: &str, guard: &'static str, next: Phase, source: Phase) -> Self {
        Self::new(&format!("{id}-{source:?}"), guard, next)
    }
    fn refusal(id: &str, guard: &'static str, phase: Phase, missing: Vec<Coordinate>) -> Self {
        let mut rule = if id == "T05" {
            Self::new(id, guard, phase)
        } else {
            Self::from_phase(id, guard, phase, phase)
        };
        rule.diagnostics = missing;
        rule
    }
    fn selection(&self, plan: &Plan, cut: &Cut) -> Selection {
        let operation = match self.id.as_str() {
            "Retirement-Progress" => "recordRetirementProgress".into(),
            "Retirement-Finalize" => "finalizeRetirement".into(),
            id => {
                let prefix = if id.starts_with("T20") || id.starts_with("T22") {
                    "capture"
                } else if !self.diagnostics.is_empty() {
                    "refuse"
                } else {
                    "apply"
                };
                format!("{prefix}{}", id.replace('-', ""))
            }
        };
        let mut evidence = vec![cut.id.subject.clone(), cut.grant.authority.subject.clone()];
        evidence.extend(cut.record.iter().map(|r| r.subject.clone()));
        evidence.extend(cut.proof.iter().map(|p| p.receipt.clone()));
        Selection {
            row: format!("M70-{}", self.id),
            operation,
            guard: self.guard.into(),
            phase: self.next,
            plan: plan.key.clone(),
            version: plan.version,
            evidence,
            permitted_effects: vec![],
            emitted_events: vec![],
            diagnostics: self.diagnostics.clone(),
            agreement_deadline: plan.agreement_deadline.clone(),
            handoffs: if self.id == "T06" {
                plan.duties
                    .iter()
                    .filter(|d| d.plan == plan.key)
                    .cloned()
                    .collect()
            } else {
                vec![]
            },
            settlement_requests: if self.next == RetirePending && self.id != "Retirement-Progress" {
                plan.duties
                    .iter()
                    .map(|duty| FrozenRequest {
                        duty: duty.clone(),
                        winner: cut.original.clone(),
                        frozen: cut.id.clone(),
                    })
                    .collect()
            } else {
                vec![]
            },
        }
    }
}

#[implements("FR-312-AC-1")]
fn propose(plan: &mut Plan, cut: &Cut, input: Input) -> Result<Rule, Rejection> {
    let policy = policy(cut)?;
    require(
        cut.grant.actor == Actor::DepthProposer,
        refuse("M70/proposer"),
    )?;
    let phase = plan.phase;
    match input {
        Input::Risk(_) if phase == Proposed => {
            let Err(missing) = &policy.risk else {
                return Err(refuse("M70/risk-known"));
            };
            require(
                !missing.is_empty() && missing.iter().all(coordinate),
                refuse("M70/risk-sources"),
            )?;
            Ok(Rule::refusal(
                "T05",
                "RiskUnverified",
                phase,
                missing.clone(),
            ))
        }
        Input::Proposed(risk, methods) if matches!(phase, Proposed | Gathering | Held | Enough) => {
            require(
                coordinate(&risk)
                    && policy.risk.as_ref() == Ok(&risk)
                    && valid_methods(&methods)
                    && policy.mandatory.iter().all(|m| methods.contains(m)),
                refuse("M70/current-risk-methods"),
            )?;
            let rule = if phase == Proposed {
                require(
                    cut.predecessor.is_none(),
                    refuse("M70/unexpected-predecessor"),
                )?;
                Rule::new("T04", "DepthCurrent", Chosen)
            } else {
                require(
                    cut.predecessor.as_ref() == Some(&plan.key)
                        && cut.plan.subject == plan.key.subject
                        && cut.plan != plan.key,
                    refuse("M70/predecessor"),
                )?;
                plan.key.clone_from(&cut.plan);
                plan.policy.clone_from(&policy.revision);
                plan.hold = None;
                plan.agreement = None;
                plan.evidence.clear();
                Rule::from_phase("T14", "DepthCurrent", Chosen, phase)
            };
            plan.methods = methods;
            plan.risk = Some(risk);
            plan.proposal = Some((cut.original.clone(), cut.grant.principal.clone()));
            plan.agreement_deadline = deadline(cut, policy.agreement_duration.as_ref())?;
            Ok(rule)
        }
        _ => Err(refuse("M70/depth-state")),
    }
}

#[implements("FR-312-AC-5")]
pub(crate) fn deadline(
    cut: &Cut,
    duration: Option<&(u64, Reference)>,
) -> Result<Option<Deadline>, Rejection> {
    let Some((seconds, clock)) = duration else {
        return Ok(None);
    };
    let unavailable = || refuse("M68/clock");
    let (domain, armed) = cut.committed_at.as_ref().ok_or_else(unavailable)?;
    require(
        *seconds > 0 && domain == clock && reference(clock),
        unavailable(),
    )?;
    let start = OffsetDateTime::parse(armed, &Rfc3339).map_err(|_| unavailable())?;
    let elapsed = time::Duration::seconds(i64::try_from(*seconds).map_err(|_| unavailable())?);
    let due = start
        .checked_add(elapsed)
        .ok_or_else(unavailable)?
        .format(&Rfc3339)
        .map_err(|_| unavailable())?;
    Ok(Some(Deadline {
        cause: cut.original.clone(),
        clock: clock.clone(),
        armed: armed.clone(),
        due,
    }))
}

#[implements("FR-312-AC-1", "FR-312-AC-5")]
fn respond(plan: &mut Plan, cut: &Cut, input: Input) -> Result<Rule, Rejection> {
    let policy = policy(cut)?;
    let (proposal, proposer) = plan
        .proposal
        .as_ref()
        .ok_or_else(|| refuse("M70/proposal"))?;
    require(
        plan.phase == Chosen
            && cut.grant.actor == Actor::IndependentReviewer
            && proposer != &cut.grant.principal
            && !plan.scope.authors.contains(&cut.grant.principal)
            && plan.risk.as_ref() == policy.risk.as_ref().ok()
            && plan.risk.is_some()
            && policy.mandatory.iter().all(|m| plan.methods.contains(m)),
        refuse("M70/independent-reviewer"),
    )?;
    match input {
        Input::Disputed(cause) if &cause == proposal => {
            plan.proposal = None;
            plan.agreement_deadline = None;
            plan.risk = None;
            plan.methods.clear();
            Ok(Rule::new("T07", "DepthDispute", Proposed))
        }
        Input::Agreed(record, cause) if &cause == proposal => {
            let agreement = (cut.original.clone(), record);
            let deadline = deadline(cut, policy.duration.as_ref())?;
            for method in &plan.methods {
                let key = crate::protocol::canonical_json(&(&plan.key, &method.method))
                    .map_err(|_| refuse("M68/request-key"))?;
                plan.duties.push(Duty {
                    request: Coordinate {
                        subject: Reference {
                            kind: "assessment_request".into(),
                            issuer: QUOIN.into(),
                            issued_id: crate::ops::design_approval::model::digest(key.as_bytes()),
                        },
                        revision: plan.key.revision.clone(),
                    },
                    program: cut.program.clone(),
                    scope: plan.scope.clone(),
                    methods: plan.methods.clone(),
                    plan: plan.key.clone(),
                    method: method.method.clone(),
                    agreement: agreement.clone(),
                    policy: plan.policy.clone(),
                    deadline: deadline.clone(),
                });
            }
            plan.agreement = Some(agreement);
            Ok(Rule::new("T06", "DepthAgreement", Agreed))
        }
        _ => Err(refuse("M70/original-proposal")),
    }
}

#[implements("FR-312-AC-2")]
fn evidence(plan: &mut Plan, cut: &Cut, claim: Option<Fit>) -> Result<Rule, Rejection> {
    let phase = plan.phase;
    require(
        matches!(phase, Agreed | Gathering | Held | Enough)
            && cut.grant.actor == Actor::EvidenceProducer,
        refuse("M70/evidence-state"),
    )?;
    let proof = cut.proof.as_ref().ok_or_else(|| wait("E282/receipt"))?;
    let fit = qualification::classify(plan, proof).ok_or_else(|| wait("E282/method-fit"))?;
    if fit == Fit::Adverse {
        return Ok(Rule::from_phase("T25", "BoundFailure", Rejected, phase));
    }
    require(
        claim.is_none_or(|v| v == fit),
        wait("E282/contradictory-disposition"),
    )?;
    let insufficient = || Rule::from_phase("T27", "InsufficientOrStillHeld", phase, phase);
    if fit == Fit::Insufficient {
        return Ok(insufficient());
    }
    if phase == Held {
        let (_, cleared) = cut
            .clearance
            .as_ref()
            .filter(|(id, _)| Some(id) == plan.hold.as_ref())
            .ok_or_else(|| wait("M70/hold-clearance"))?;
        if !cleared {
            return Ok(insufficient());
        }
    }
    require(
        qualification::adverse(plan, cut).is_none(),
        wait("M76/current-adverse"),
    )?;
    let missing = qualification::missing(plan, cut, Some(proof))
        .ok_or_else(|| wait("M70/current-coverage"))?;
    plan.evidence.push(proof.clone());
    plan.hold = None;
    Ok(match (phase == Held, missing.is_empty()) {
        (false, true) => Rule::from_phase("T08", "EligibleComplete", Enough, phase),
        (false, false) => Rule::from_phase("T09", "EligiblePartial", Gathering, phase),
        (true, true) => Rule::new("T13", "HeldEligibleComplete", Enough),
        (true, false) => Rule::new("T26", "HeldEligiblePartial", Gathering),
    })
}

#[implements("FR-312-AC-1", "FR-312-AC-4")]
fn evaluate(plan: &mut Plan, cut: &Cut, request: Decision) -> Result<Rule, Rejection> {
    let phase = plan.phase;
    require(
        cut.grant.actor == Actor::AssessmentDecider
            && !plan.scope.authors.contains(&cut.grant.principal),
        refuse("M70/independent-decider"),
    )?;
    match (request, phase) {
        (Decision::Held, Gathering) => {
            plan.hold = Some(cut.original.clone());
            Ok(Rule::new("T12", "HoldRequested", Held))
        }
        (Decision::Accepted, Enough) => {
            qualification::eligible(plan, cut).map_err(wait)?;
            Ok(Rule::new("T15", "DecideAccepted", Accepted))
        }
        (Decision::Rejected, Enough | Gathering) => {
            require(
                qualification::adverse(plan, cut).is_some()
                    || matches!(&cut.current.findings, Some((index,open)) if coordinate(index)&&open.iter().any(reference)),
                wait("M70/rejection-basis"),
            )?;
            Ok(Rule::from_phase("T16", "DecideRejected", Rejected, phase))
        }
        (Decision::Accepted, Gathering | Held) => {
            let missing = qualification::missing(plan, cut, None)
                .ok_or_else(|| wait("M70/stored-coverage"))?;
            require(
                !missing.is_empty()
                    && qualification::adverse(plan, cut).is_none()
                    && qualification::indexes_known(plan, cut),
                wait("M70/missing-methods"),
            )?;
            Ok(Rule::refusal("T17", "DecideIncomplete", phase, missing))
        }
        (Decision::CoverageCheck, Agreed) => {
            require(
                plan.methods.is_empty()
                    && policy(cut)?.mandatory.is_empty()
                    && qualification::missing(plan, cut, None).is_some_and(|m| m.is_empty())
                    && qualification::qualified(plan, cut),
                wait("M70/empty-coverage"),
            )?;
            Ok(Rule::new("T28", "VerifiedEmptyCoverage", Enough))
        }
        (Decision::Superseded, _) => capture(plan, cut, "T22", "DecisionSupersedes"),
        _ => Err(refuse("M70/decision-state")),
    }
}

#[implements("FR-312-AC-5")]
fn capture(plan: &mut Plan, cut: &Cut, row: &str, guard: &'static str) -> Result<Rule, Rejection> {
    let Some(Observation::Retirement(source, cause)) = &cut.observation else {
        return Err(wait("M70/retirement-source"));
    };
    require(
        plan.retirement.is_none()
            && !plan.phase.terminal()
            && coordinate(cause)
            && event_identity(source)
            && if row == "T22" {
                matches!(&cut.peer,Some(Peer::Retirement(record)) if source!=&cut.original&&record.event==*source&&record.reason==*cause&&record.scope==plan.scope
                && !record.bytes.is_empty()&&record.bytes!=cut.bytes&&OffsetDateTime::parse(&record.occurred_at,&Rfc3339).is_ok()
                && match (record.kind.as_str(),source.issuer.as_str()){
                    ("E196",BOARD)=>record.successor.as_ref().is_some_and(coordinate),
                    ("E020"|"E331",QUOIN)=>matches!(plan.scope.subject,Subject::Design(_))&&record.successor.as_ref().is_none_or(coordinate),
                    _=>false,
                })
            } else {
                source == &cut.original
            },
        wait("M70/first-candidate"),
    )?;
    plan.retirement = Some(Retirement {
        first: cut.original.clone(),
        phase: plan.phase,
        frozen: cut.id.clone(),
        requests: plan.duties.clone(),
        settlement: None,
    });
    Ok(Rule::from_phase(row, guard, RetirePending, plan.phase))
}

#[implements("FR-312-AC-5")]
fn settled(request: &Duty, proof: &Settlement, winner: &EventId, frozen: &Coordinate) -> bool {
    if request != &proof.duty || !coordinate(&proof.effect) {
        return false;
    }
    let key = FrozenRequest {
        duty: request.clone(),
        winner: winner.clone(),
        frozen: frozen.clone(),
    };
    let Some(effect) = proof.effect_proof.as_ref().filter(|bound| bound.key == key) else {
        return false;
    };
    let finality = match &effect.outcome {
        EffectResult::FinalNonapplication(id, fence) => {
            id == &proof.effect && coordinate(fence) && fence != id
        }
        EffectResult::Settled(intent, attempt, id) | EffectResult::Custody(intent, attempt, id) => {
            id == &proof.effect
                && coordinate(intent)
                && coordinate(attempt)
                && intent != attempt
                && intent != id
                && attempt != id
        }
    };
    if !finality {
        return false;
    }
    if request.deadline.is_none() {
        return matches!(proof.disposition, DutyResult::LocalOnly)
            && proof.duty_proof.is_none()
            && matches!(effect.outcome, EffectResult::FinalNonapplication(..));
    }
    if !proof
        .duty_proof
        .as_ref()
        .is_some_and(|bound| bound.key == key && bound.outcome == proof.disposition)
    {
        return false;
    }
    match (&proof.disposition, &request.deadline) {
        (DutyResult::Closed(id, acceptance, clock, custody), Some(_)) => {
            coordinate(id)
                && id.subject.issuer == BOARD
                && reference(acceptance)
                && reference(clock)
                && reference(custody)
                && acceptance != clock
                && clock != custody
                && custody != acceptance
        }
        (DutyResult::NeverAdmitted(key, scope, fence), Some(_)) => {
            [key, scope, fence]
                .iter()
                .all(|v| coordinate(v) && v.subject.issuer == BOARD && v.revision == key.revision)
                && key.subject != scope.subject
                && scope.subject != fence.subject
                && key.subject != fence.subject
        }
        _ => false,
    }
}

#[implements("FR-312-AC-5")]
fn retirement(plan: &mut Plan, cut: &Cut) -> Result<Rule, Rejection> {
    require(
        cut.kind == "M70-ScopedReadback" && cut.grant.actor == Actor::SourceReader,
        refuse("M70/retirement-fenced"),
    )?;
    let frozen = plan
        .retirement
        .as_mut()
        .ok_or_else(|| wait("M70/first-candidate"))?;
    match &cut.observation {
        Some(Observation::Progress(winner, proof))
            if winner == &frozen.first && reference(proof) =>
        {
            Ok(Rule::new(
                "Retirement-Progress",
                "RetirementProgress",
                RetirePending,
            ))
        }
        Some(Observation::Settled(winner, scope, results))
            if winner == &frozen.first
                && scope == &frozen.frozen
                && frozen.requests == plan.duties
                && results.len() == plan.duties.len()
                && results
                    .iter()
                    .map(|s| &s.effect.subject)
                    .collect::<BTreeSet<_>>()
                    .len()
                    == results.len()
                && plan
                    .duties
                    .iter()
                    .zip(results)
                    .all(|(d, s)| settled(d, s, winner, scope)) =>
        {
            let record = cut
                .record
                .as_ref()
                .filter(|r| coordinate(r))
                .ok_or_else(|| wait("M70/actual-settlement"))?;
            frozen.settlement = Some((record.clone(), results.clone()));
            Ok(Rule::new(
                "Retirement-Finalize",
                "RetirementSettled",
                Superseded,
            ))
        }
        _ => Err(wait("M68/M31/frozen-custody")),
    }
}

#[implements("FR-312-AC-2")]
fn readback(plan: &Plan, cut: &Cut) -> bool {
    match &cut.observation {
        Some(Observation::Source(id, proof)) => {
            source_event_identity(id, proof)
                && reference(proof)
                && if cut.kind == "M70-ScopedReadback" {
                    matches!(proof.kind.as_str(), "E017" | "E191" | "E194")
                        || matches!(&cut.peer,Some(Peer::WorkflowAssured(key,scope,method,run,gate,receipt,invocation,definition_hash,definition_id,admission))
                        if proof.kind=="workflow"&&receipt==proof&&key==&plan.key&&scope.as_ref()==&plan.scope
                        &&plan.methods.iter().any(|m|m.method==*method)&&coordinate(run)&&gate==id
                        && !invocation.is_empty() && !definition_hash.is_empty()
                        && admission.issuer=="ix-flow" && admission.event_kind=="E284"
                        && !admission.id.is_empty() && !admission.kind.is_empty()
                        && !admission.schema_version.is_empty() && !admission.hash.is_empty()
                        && !admission.canonical_bytes.is_empty()
                        && admission.subject_id==run.subject.issued_id
                        && admission.correlation_id==*invocation
                        && admission.definition_id==*definition_id
                        && admission.definition_hash==*definition_hash
                        && admission.effect_intent_kind=="effect_intent"
                        && admission.effect_intent_issuer=="Board"
                        && admission.effect_intent_id==*invocation)
                } else {
                    id == &cut.original && proof.kind == cut.kind
                }
        }
        Some(Observation::Expired(duty, admission, instance, deadline)) => {
            cut.kind == "M70-ScopedReadback"
                && plan.duties.contains(duty)
                && duty.plan == plan.key
                && coordinate(admission)
                && coordinate(instance)
                && duty.deadline.as_ref() == Some(deadline.as_ref())
                && matches!(&cut.peer,Some(Peer::Expiry(original,admitted,current,due,fence))
                    if original==duty&&admitted==admission&&current==instance&&due==deadline
                    &&coordinate(fence)&&fence.subject.issuer==BOARD&&fence.revision==instance.revision)
        }
        Some(Observation::Scheduled(watch)) => {
            cut.kind == "M70-ScopedReadback"
                && plan.duties.contains(&watch.duty)
                && event_identity(&watch.event)
                && coordinate(&watch.job)
                && coordinate(&watch.registration)
                && coordinate(&watch.watch)
                && reference(&watch.missing)
                && watch.duty.plan == plan.key
                && coordinate(&watch.instance)
                && OffsetDateTime::parse(&watch.deadline, &Rfc3339).is_ok()
                && matches!(&cut.peer,Some(Peer::Scheduled(e248,registration)) if e248==watch&&registration==watch)
        }
        _ => false,
    }
}

fn source_event_identity(id: &EventId, proof: &Reference) -> bool {
    if proof.kind == "workflow" {
        id.issuer == "ix-flow" && id.event_id.strip_prefix("evt_").is_some_and(uuid)
    } else {
        event_identity(id)
    }
}

#[cfg(test)]
mod workflow_identity_tests {
    use super::source_event_identity;
    use crate::ops::assurance_depth::model::{EventId, Reference};

    #[test]
    fn tc_m70_flow_event_identity_is_issuer_specific() {
        let proof = Reference {
            kind: "workflow".into(),
            issuer: "ix-flow".into(),
            issued_id: "evt_0123e456-e89b-12d3-a456-426614174000".into(),
        };
        let valid = EventId {
            issuer: "ix-flow".into(),
            event_id: "evt_0123e456-e89b-12d3-a456-426614174000".into(),
        };
        let bare = EventId {
            issuer: "ix-flow".into(),
            event_id: "0123e456-e89b-12d3-a456-426614174000".into(),
        };
        let foreign = EventId {
            issuer: "quoin".into(),
            event_id: "evt_0123e456-e89b-12d3-a456-426614174000".into(),
        };
        assert!(source_event_identity(&valid, &proof));
        assert!(!source_event_identity(&bare, &proof));
        assert!(!source_event_identity(&foreign, &proof));
    }
}

#[implements("FR-312-AC-2", "FR-312-AC-5")]
fn observe(plan: &mut Plan, cut: &Cut) -> Result<Rule, Rejection> {
    let phase = plan.phase;
    match (cut.kind.as_str(), cut.grant.actor, phase) {
        ("E019", Actor::DesignReviewReader, Gathering | Held | Enough)
            if matches!(plan.scope.subject, Subject::Design(_)) && readback(plan, cut) =>
        {
            plan.hold = Some(cut.original.clone());
            Ok(Rule::from_phase("T19", "DesignChanges", Held, phase))
        }
        ("E196", Actor::ReviewReader, _) if cut.original.issuer == BOARD => {
            capture(plan, cut, "T20-Review", "OriginalReviewSupersedes")
        }
        ("M70-ScopedReadback", Actor::SourceReader, _)
            if matches!(cut.observation, Some(Observation::Retirement(..))) =>
        {
            capture(plan, cut, "T20-Design", "OriginalRetirement")
        }
        ("E018", Actor::ApprovalReader, Accepted)
            if readback(plan, cut) && matches!(plan.scope.subject, Subject::Design(_)) =>
        {
            Ok(Rule::new("T21", "GroundedApprovalObservation", Accepted))
        }
        ("E192" | "E193" | "E195", Actor::FindingReader, Gathering | Held | Enough)
            if cut.original.issuer == BOARD && readback(plan, cut) =>
        {
            Ok(Rule::from_phase(
                &format!("T18-{}", cut.kind),
                "BoardFindingObservation",
                phase,
                phase,
            ))
        }
        ("M70-ScopedReadback", Actor::SourceReader, Gathering | Held | Enough)
            if readback(plan, cut) =>
        {
            Ok(Rule::from_phase(
                "T18-Readback",
                "SourceObservation",
                phase,
                phase,
            ))
        }
        ("E319", Actor::QualificationReader, Agreed | Gathering | Held | Enough) => {
            let run = cut.run.as_ref().ok_or_else(|| wait("M76/original"))?;
            require(
                run.recorded == cut.original
                    && qualification::classify_run(
                        plan,
                        &run.method,
                        if matches!(run.basis, super::model::Basis::Legacy) {
                            1
                        } else {
                            2
                        },
                        run,
                    )
                    .is_some(),
                wait("M76/basis"),
            )?;
            Ok(Rule::from_phase(
                "T29",
                "QualificationObservation",
                phase,
                phase,
            ))
        }
        _ => Err(wait("M70/owner-observation")),
    }
}

fn decide(plan: &mut Plan, cut: &Cut) -> Result<Rule, Rejection> {
    if plan.phase == RetirePending {
        return retirement(plan, cut);
    }
    if plan.phase.terminal() && !(plan.phase == Accepted && cut.kind == "E018") {
        return Err(refuse("M70-T24/terminal"));
    }
    if !matches!(
        cut.kind.as_str(),
        "E280" | "E281" | "E501" | "E282" | "M70-DecisionEvaluation" | "M70-DepthRequest"
    ) {
        return observe(plan, cut);
    }
    let input = wire::decode(cut).ok_or_else(|| match cut.kind.as_str() {
        "E282" => wait("E282/original"),
        _ => refuse("M70/original-payload"),
    })?;
    match input {
        Input::Proposed(..) | Input::Risk(_) => propose(plan, cut, input),
        Input::Agreed(..) | Input::Disputed(_) => respond(plan, cut, input),
        Input::Evidence(claim) => evidence(plan, cut, claim),
        Input::Evaluation(request, _) => evaluate(plan, cut, request),
    }
}

#[implements("FR-312-AC-3")]
fn publication(
    plan: &Plan,
    cut: &Cut,
    event_id: EventId,
    result: ResultKind,
    evidence: Vec<Reference>,
) -> Publication {
    let cause = if result == ResultKind::Superseded {
        plan.retirement.as_ref().map(|r| r.first.clone())
    } else {
        Some(cut.original.clone())
    };
    Publication {
        event_id,
        event_kind: "E283".into(),
        schema_version: "1".into(),
        producer: "Assessment authority".into(),
        producer_identity: cut.grant.principal.clone(),
        subject_kind: "assurance_plan".into(),
        subject_id: plan.key.subject.clone(),
        subject_revision: plan.key.clone(),
        occurred_at: Occurrence {
            clock: cut.clock.clone(),
            timestamp: cut.timestamp.clone(),
        },
        observed_at: cut.timestamp.clone(),
        authority_reference: cut.grant.authority.clone(),
        model_revision: Coordinate {
            subject: Reference {
                issuer: QUOIN.into(),
                kind: "machine".into(),
                issued_id: "M70".into(),
            },
            revision: MODEL.into(),
        },
        correlation_id: cut.original.event_id.clone(),
        causation_event_id: cause,
        evidence_references: evidence,
        program_revision: cut.program.clone(),
        case_revision: None,
        assignment_epoch: None,
        session_generation: None,
        provider_generation: None,
        effect_intent_id: None,
        payload: DecisionPayload {
            occurred_at: cut.timestamp.clone(),
            result,
        },
    }
}

#[implements("FR-312-AC-3", "FR-312-AC-7")]
pub(crate) fn transition(
    state: &Plan,
    cut: &Cut,
    expected: u64,
    output: EventId,
) -> Result<(Plan, Selection), Rejection> {
    require(
        authority(cut) && state.scope == cut.scope && state.version == expected,
        refuse("M70-T23/scope-version"),
    )?;
    let successor = cut.kind == "E280" && matches!(state.phase, Gathering | Held | Enough);
    require(successor || cut.plan == state.key, refuse("M70-T23/plan"))?;
    if !successor
        && matches!(
            cut.kind.as_str(),
            "E280" | "E281" | "E501" | "M70-DepthRequest" | "M70-DecisionEvaluation" | "E282"
        )
    {
        require(
            cut.policy
                .as_ref()
                .is_some_and(|p| p.revision == state.policy),
            if matches!(cut.kind.as_str(), "E282" | "M70-DecisionEvaluation") {
                wait("M70/policy")
            } else {
                refuse("M70/policy")
            },
        )?;
    }
    let mut plan = state.clone();
    let rule = decide(&mut plan, cut)?;
    plan.phase = rule.next;
    if rule.diagnostics.is_empty() && rule.id != "T21" {
        plan.version = plan
            .version
            .checked_add(1)
            .ok_or_else(|| refuse("M70/version"))?;
    }
    let mut selection = rule.selection(&plan, cut);
    let decision = match rule.id.as_str() {
        "T12" => Some(ResultKind::Held),
        "T15" => {
            plan.accepted = Some(output.clone());
            Some(ResultKind::Accepted)
        }
        "Retirement-Finalize" => Some(ResultKind::Superseded),
        id if id.starts_with("T16-") || id.starts_with("T25-") => Some(ResultKind::Rejected),
        _ => None,
    };
    if let Some(result) = decision {
        require(
            event_identity(&output) && output.issuer == QUOIN && output != cut.original,
            refuse("M70/publication-identity"),
        )?;
        selection.emitted_events.push(publication(
            &plan,
            cut,
            output,
            result,
            selection.evidence.clone(),
        ));
    }
    Ok((plan, selection))
}
