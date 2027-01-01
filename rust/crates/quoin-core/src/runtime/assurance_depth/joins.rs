// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! FR-312 current-use, original withdrawal and M68 admission comparisons.
use super::{
    Basis, Coordinate, CoreError, Cut, Duty, EventId, Guard, Locator, Phase, Plan, Reference,
    Response, ResultRecord, Snapshot, Subject, Writer, failure, response,
};
use crate::ops::assurance_depth::qualification;
use crate::ops::design_approval::model::{QUOIN, digest};
use crate::runtime::design_approval::owners::{self as m02, FenceOwner};
use ix_trace_rs::implements;
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Serialize)]
struct Use<'a> {
    verdict: &'static str,
    source: Option<&'static str>,
    plan: &'a Coordinate,
    protected_version: u64,
    cut: &'a Coordinate,
    original: &'a EventId,
    scope: &'a super::Scope,
    policy: &'a Coordinate,
    current_policy: Option<&'a super::Policy>,
    agreement: &'a Option<(EventId, Coordinate)>,
    methods: &'a [super::RequiredMethod],
    comparison: &'a super::Current,
    adverse: Option<&'a super::Run>,
    original_outbox: &'a crate::ops::assurance_depth::model::Publication,
    withdrawal: Option<&'a EventId>,
}

fn assessed<'a>(state: &'a Snapshot, cut: &Cut) -> Result<(&'a Plan, &'a EventId), CoreError> {
    let plan = state
        .plan(&cut.plan)
        .filter(|p| p.phase == Phase::Accepted && p.scope == cut.scope)
        .ok_or_else(|| failure("M70/accepted-plan"))?;
    let decision = plan
        .accepted
        .as_ref()
        .ok_or_else(|| failure("M70/original-E283"))?;
    let event = state
        .history
        .iter()
        .find_map(|r| {
            let ResultRecord::Transition(m) = &r.result else {
                return None;
            };
            m.emitted_events.iter().find(|e| {
                e.event_id == *decision && e.subject_revision == plan.key && m.row == "M70-T15"
            })
        })
        .ok_or_else(|| failure("M70/original-outbox"))?;
    Ok((plan, &event.event_id))
}

#[implements("FR-312-AC-4")]
pub(super) fn current(state: &Snapshot, cut: &Cut, expected: u64) -> Result<Response, CoreError> {
    let (plan, event) = assessed(state, cut)?;
    if plan.version != expected {
        return Err(failure("M70-T23/current-version"));
    }
    let (verdict, source) = if state.denied(plan) {
        ("denied", Some("M70/withdrawn"))
    } else if qualification::adverse(plan, cut).is_some() {
        ("denied", Some("M76/applicable-adverse"))
    } else if matches!(cut.current.status, Some((_, false))) {
        ("denied", Some("subject/withdrawn"))
    } else if let Err(source) = qualification::eligible(plan, cut) {
        ("unknown", Some(source))
    } else {
        ("allowed", None)
    };
    response(&Use {
        verdict,
        source,
        plan: &plan.key,
        protected_version: plan.version,
        cut: &cut.id,
        original: event,
        scope: &plan.scope,
        policy: &plan.policy,
        current_policy: cut.policy.as_ref(),
        agreement: &plan.agreement,
        methods: &plan.methods,
        comparison: &cut.current,
        adverse: qualification::adverse(plan, cut),
        original_outbox: state
            .history
            .iter()
            .find_map(|r| {
                let ResultRecord::Transition(t) = &r.result else {
                    return None;
                };
                t.emitted_events.iter().find(|e| e.event_id == *event)
            })
            .ok_or_else(|| failure("M70/original-outbox"))?,
        withdrawal: state
            .history
            .iter()
            .find(|r| r.cut.scope.subject == plan.scope.subject && r.cut.kind == "E331")
            .map(|r| &r.cut.original),
    })
}

fn scope<A>(plan: &Plan, cut: &Coordinate, agreement: A) -> Option<m02::PlanScope<A>> {
    let Subject::Design(subject) = &plan.scope.subject else {
        return None;
    };
    Some(m02::PlanScope {
        plan: plan.key.clone(),
        protected_version: plan.version.to_string(),
        subject: subject.clone(),
        pins: plan.scope.pins.clone(),
        policy: plan.policy.clone(),
        agreement,
        cut: cut.revision.clone(),
    })
}

#[implements("FR-312-AC-4", "FR-311-AC-3")]
fn approval(state: &Snapshot, cut: &Cut) -> Option<m02::ApprovalReadback> {
    let (plan, event) = assessed(state, cut).ok()?;
    let agreement = &plan.agreement.as_ref()?.1;
    let scope = scope(plan, &cut.id, agreement.clone())?;
    let adverse = qualification::adverse(plan, cut);
    if adverse.is_none() && (state.denied(plan) || qualification::eligible(plan, cut).is_err()) {
        return None;
    }
    let mut read = m02::ApprovalReadback {
        scope: scope.clone(),
        decision: plan.accepted.clone()?,
        original_outbox: event.clone(),
        findings: cut.id.clone(),
        subject_status: cut.id.clone(),
        subject_live: false,
        methods: Some(plan.methods.clone()),
        evidence: vec![],
        qualification: None,
        adverse: vec![],
        fences: BTreeMap::new(),
    };
    if let Some(run) = adverse {
        read.adverse.push(m02::Adverse {
            scope,
            original: run.recorded.clone(),
            proof: run.id.subject.clone(),
        });
        return Some(read);
    }
    let current = &cut.current;
    read.findings = current.findings.as_ref()?.0.clone();
    (read.subject_status, read.subject_live) = current.status.clone()?;
    let (evidence, index) = current.fences.as_ref()?;
    read.fences = BTreeMap::from([
        (FenceOwner::Plan, plan.key.clone()),
        (FenceOwner::Policy, plan.policy.clone()),
        (FenceOwner::Agreement, agreement.clone()),
        (FenceOwner::Subject, read.subject_status.clone()),
        (FenceOwner::Findings, read.findings.clone()),
        (FenceOwner::Evidence, evidence.clone()),
        (FenceOwner::Qualification, index.clone()),
        (FenceOwner::Withdrawal, cut.id.clone()),
    ]);
    for p in current.receipts.as_ref()? {
        read.evidence.push(m02::MethodEvidence {
            original: p.original.clone(),
            version: p.version,
            scope: scope.clone(),
            method: p.method.clone(),
            receipt: p.receipt.clone(),
            references: p.references.clone(),
            result: if p.version == 1 {
                m02::EvidenceResult::OriginalV1Sufficient
            } else {
                m02::EvidenceResult::OriginalV2Accepted
            },
        });
    }
    read.qualification = Some(qualification_readback(current, scope, index)?);
    Some(read)
}

#[implements("FR-312-AC-4")]
fn qualification_readback(
    current: &super::Current,
    scope: m02::PlanScope,
    index: &Coordinate,
) -> Option<m02::Qualification> {
    let mut latest_indexes = vec![];
    let mut runs = vec![];
    for entry in current.latest.as_ref()? {
        let run = entry.run.as_ref()?;
        let basis = match &run.basis {
            Basis::Sealed { comparison, .. } => comparison.clone(),
            Basis::Legacy => current
                .receipts
                .as_ref()?
                .iter()
                .find(|item| item.qualification.as_ref() == Some(run))?
                .original
                .clone(),
            Basis::Interrupted(..) => return None,
        };
        latest_indexes.push(m02::QualificationIndex {
            scope: scope.clone(),
            index: entry.index.clone(),
            latest: entry.selected.clone()?,
            method: entry.method.clone(),
        });
        runs.push(m02::QualificationRun {
            scope: scope.clone(),
            method: entry.method.clone(),
            run: run.id.clone(),
            recorded: run.recorded.clone(),
            basis,
            custody: run.custody.clone(),
            passed: true,
        });
    }
    Some(if runs.is_empty() {
        m02::Qualification::NotRequired {
            scope,
            applicability: index.subject.clone(),
        }
    } else {
        m02::Qualification::Required {
            scope,
            latest_indexes,
            current: runs,
        }
    })
}

fn fence(original: &Coordinate, kind: &str) -> Coordinate {
    Coordinate {
        subject: Reference {
            kind: kind.into(),
            issuer: QUOIN.into(),
            issued_id: original.subject.issued_id.clone(),
        },
        revision: original.revision.clone(),
    }
}

#[implements("FR-312-AC-5")]
fn withdrawal(state: &Snapshot, id: &EventId) -> Option<m02::WithdrawalLookup> {
    let original = state.find(id)?;
    if original.cut.kind != "E331" {
        return None;
    }
    if let ResultRecord::NoMatch(index) = &original.result {
        return Some(m02::WithdrawalLookup::NoMatch {
            lookup: index.clone(),
            admission_fence: fence(index, "withdrawal_fence"),
        });
    }
    let plan = state.plan(&original.cut.plan)?;
    let retirement = plan.retirement.as_ref()?;
    let Some((receipt, results)) = &retirement.settlement else {
        return Some(m02::WithdrawalLookup::CapturedPending);
    };
    let frozen = &retirement.frozen;
    let agreement = match (&plan.agreement, retirement.phase) {
        (None, Phase::Proposed | Phase::Chosen)
            if !retirement.requests.iter().any(|d| d.plan == plan.key)
                && !state.history.iter().any(|r| {
                    r.cut.plan == plan.key
                        && matches!(&r.result,ResultRecord::Transition(t) if t.row=="M70-T06")
                }) =>
        {
            m02::WithdrawalAgreement::BeforeAgreement {
                phase: if retirement.phase == Phase::Chosen {
                    m02::EarlyPhase::Chosen
                } else {
                    m02::EarlyPhase::Proposed
                },
                index: fence(frozen, "agreement_index"),
                fence: fence(frozen, "agreement_fence"),
            }
        }
        (Some((event, record)), Phase::Agreed | Phase::Gathering | Phase::Held | Phase::Enough) => {
            m02::WithdrawalAgreement::Agreed {
                record: record.clone(),
                original: event.clone(),
            }
        }
        _ => return None,
    };
    let winner = retirement.first.clone();
    Some(m02::WithdrawalLookup::Settled {
        scope: Box::new(scope(plan, frozen, agreement)?),
        first_candidate: winner.clone(),
        source_to_winner: Box::new(m02::WithdrawalWinnerBinding {
            source: id.clone(),
            winner: winner.clone(),
            proof: original.cut.id.subject.clone(),
        }),
        owner_proofs: results.iter().map(|r| r.effect.subject.clone()).collect(),
        settlement: Box::new(m02::WithdrawalSettlement {
            winner,
            frozen_scope: frozen.clone(),
            receipt: receipt.subject.clone(),
        }),
        frozen_scope: frozen.clone(),
    })
}

impl Writer<'_> {
    /// Complete M02's `OwnerSource::compare` inside its already-held peer
    /// comparison. The callback publishes M02 while the M70 writer is locked.
    ///
    /// # Errors
    /// Propagates unavailable original sources, changed enrollments and commit failures.
    #[implements("FR-312-AC-4", "FR-312-AC-5")]
    pub fn compare_design(
        &self,
        query: &m02::OwnerQuery,
        mut peers: m02::OwnerCut,
        visit: &mut dyn FnMut(&m02::OwnerCut) -> Result<(), CoreError>,
    ) -> Result<(), CoreError> {
        self.validate()?;
        if query.program_revision != self.program {
            return Err(failure("M02/program"));
        }
        let locator = Locator {
            subject: Subject::Design(query.revision.clone()),
            original: query.original.clone(),
            expected_version: 0,
        };
        peers.approval = None;
        if let Some(join) = peers.withdrawal.as_mut() {
            let (_guard, state) = Guard::open(self)?;
            let record = state
                .find(&query.original)
                .filter(|r| r.cut.scope.subject == locator.subject && r.cut.kind == "E331");
            let Some(original) = record else {
                return Ok(());
            };
            if join.original != query.original
                || join.revision != query.revision
                || join.source_digest != digest(&original.cut.bytes)
            {
                return Ok(());
            }
            let Some(value) = withdrawal(&state, &query.original) else {
                return Ok(());
            };
            join.lookup = value;
            return visit(&peers);
        }
        self.sources.compare(&locator, &mut |cut| {
            self.authenticated(&locator, cut)?;
            let (_guard, state) = Guard::open(self)?;
            peers.approval = approval(&state, cut);
            visit(&peers)
        })
    }

    /// Admit only the original timed intent under the plan's retirement lock.
    /// The embedder holds M68's scope reservation throughout this callback.
    ///
    /// # Errors
    /// Refuses unknown, stale, untimed or retired requests and propagates owner failure.
    #[implements("FR-312-AC-5")]
    pub fn compare_duty(
        &self,
        query: &Locator,
        request_key: &Coordinate,
        visit: &mut dyn FnMut(&Duty) -> Result<(), CoreError>,
    ) -> Result<(), CoreError> {
        self.validate()?;
        let mut called = false;
        self.sources.compare(query, &mut |cut| {
            self.authenticated(query, cut)?;
            let (_guard, state) = Guard::open(self)?;
            let original = state
                .find(&query.original)
                .filter(|r| {
                    r.cut.kind == "E281"
                        && cut.kind == "E281"
                        && r.cut.bytes == cut.bytes
                        && r.cut.scope == cut.scope
                        && r.cut.grant == cut.grant
                        && r.cut.plan == cut.plan
                })
                .ok_or_else(|| failure("M68/original-agreement"))?;
            let ResultRecord::Transition(selected) = &original.result else {
                return Err(failure("M68/original-agreement"));
            };
            let request = selected
                .handoffs
                .iter()
                .find(|d| &d.request == request_key && selected.row == "M70-T06")
                .ok_or_else(|| failure("M68/request-key"))?;
            let plan = state
                .live(&query.subject)
                .filter(|p| {
                    p.version == query.expected_version
                        && p.key == request.plan
                        && p.scope == cut.scope
                        && p.retirement.is_none()
                        && p.agreement.as_ref() == Some(&request.agreement)
                        && p.duties.contains(request)
                })
                .ok_or_else(|| failure("M68/current-agreement-fence"))?;
            let issuance = self
                .sources
                .issuance(request_key)
                .ok_or_else(|| failure("M68/issuance-authority"))?;
            let mut authorized = cut.clone();
            authorized.grant = issuance.grant;
            if issuance.duty != *request
                || authorized.grant.actor != super::Actor::DutyIssuer
                || !crate::ops::assurance_depth::reducer::authority(&authorized)
                || authorized.grant.authority == cut.grant.authority
                || !crate::ops::design_approval::model::coordinate(&issuance.binding)
                || !crate::ops::design_approval::model::coordinate(&issuance.receiver)
            {
                return Err(failure("M68/issuance-authority"));
            }
            if called
                || cut.plan != plan.key
                || request.deadline.is_none()
                || state.fenced(&query.subject)
                || query.original != request.agreement.0
                || cut.current.agreement.as_ref()
                    != Some(&(request.agreement.1.clone(), request.methods.clone()))
                || !matches!(cut.current.status, Some((_, true)))
                || cut.policy.as_ref().map(|p| &p.revision) != Some(&plan.policy)
            {
                return Err(failure("M68/issuance-unavailable"));
            }
            called = true;
            visit(request)
        })?;
        if !called {
            return Err(failure("M68/owner-cut"));
        }
        Ok(())
    }
}
