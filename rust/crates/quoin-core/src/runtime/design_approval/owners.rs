// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! In-process owner readbacks for M02. The embedding service opens these
//! projections using the original owner codecs under their protected cut.

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;
use serde_json::Value;

use crate::error::CoreError;
use crate::ops::design_approval::model::{self, Envelope, Input, Kind, QUOIN, RevisionState};
use crate::ops::design_approval::reducer::{Approval as ApprovalVerdict, Evidence, Fact, Gap};

pub use crate::ops::design_approval::model::{
    Coordinate, EventId, Finding, Object, Principal, ReadyCase, Reference, Review, Revision,
    SpecRef,
};

/// The exact subject and event the owning adapters have to compare.
#[derive(Clone, Debug)]
pub struct OwnerQuery {
    /// Immutable specification revision.
    pub revision: Revision,
    /// Exact original input, including its producer instance.
    pub original: EventId,
    /// Current enrolled scope revision.
    pub program_revision: Coordinate,
}

/// Trusted in-process access to original Board and Quoin owner readbacks.
///
/// Implementers must authenticate each original through the owning service.
/// The callback executes inside the same boundary as applicable source
/// invalidations and admission. Return without visiting when this comparison
/// cannot be established. This interface grants no new peer operation.
pub trait OwnerSource {
    /// Read an exact original from the Board M45/M46 owner.
    ///
    /// # Errors
    ///
    /// Returns a provider readback error when the original cannot be verified.
    fn event(&self, _query: &OwnerQuery) -> Result<Option<PeerEvent>, CoreError> {
        Ok(None)
    }

    /// Visit the exact current cut once under its owners' protected comparison.
    ///
    /// # Errors
    ///
    /// Returns a source error or the callback's publication error.
    fn compare(
        &self,
        query: &OwnerQuery,
        visit: &mut dyn FnMut(&OwnerCut) -> Result<(), CoreError>,
    ) -> Result<(), CoreError>;
}

/// Original Board event plus the scope joined by its owning codec.
pub struct PeerEvent {
    /// Immutable original FR-020 envelope, using the owner's own subject codec.
    pub original: Value,
    /// Exact specification subject joined from the original Board subject.
    pub revision: Revision,
    /// Original actor identity verified by the owner.
    pub principal: Principal,
    /// Exact provider receipt from the original owner readback.
    pub provider_receipt: Reference,
}

/// Readbacks from cooperating owners at one protected comparison.
#[derive(Default)]
pub struct OwnerCut {
    /// Current M45 review, or a qualified no-current-review result.
    pub review: Option<ReviewReadback>,
    /// Current M46 blocking-finding inventory and verification receipts.
    pub findings: Option<FindingsReadback>,
    /// M70's original current-use and M76 qualification join.
    pub approval: Option<ApprovalReadback>,
    /// M45 and M70 original dispositions for preapproval withdrawal.
    pub withdrawal: Option<WithdrawalReadback>,
    /// M04's complete current Ready-case coverage.
    pub ready: Option<ReadyReadback>,
    /// Original scoped E193 proposals for an E016 resubmission.
    pub proposals: Vec<VerificationProposal>,
}

/// Original Board proposal eligible for an independently authorized verification request.
pub struct VerificationProposal {
    /// Exact original E019 that requested this change.
    pub requested: EventId,
    /// Fresh E016 that answers it.
    pub resubmission: EventId,
    /// Exact original finding.
    pub finding: Reference,
    /// Exact immutable Board-reviewed proposal revision.
    pub proposal: Coordinate,
    /// Exact head the authorized verifier must examine.
    pub applicable_head: String,
}

/// Original M45 assessment with exact provider and assignment readbacks.
pub struct ReviewReadback {
    /// Current subject at the M45 owner.
    pub revision: Revision,
    /// Source returned by the protected M45 review index.
    pub current: Option<Review>,
    /// Reviewer from the original assignment in scope.
    pub assigned: Option<Principal>,
    /// Exact provider receipt matched during M45 readback.
    pub provider_receipt: Option<Reference>,
    /// Current assignment and exact-head fence.
    pub fence: Coordinate,
    /// The complete authorship from scoped admission.
    pub authors: Vec<Principal>,
    /// Original submitted event bound to this review admission.
    pub submission: EventId,
}

/// One original M46 finding opening.
pub struct OpenFinding {
    /// Original E192.
    pub original: EventId,
    /// The unchanged finding body.
    pub finding: Finding,
}

/// A verification answer bound to the original E194/E195 and correction head.
pub struct FindingAnswer {
    /// Original finding ID in E019.
    pub finding: Reference,
    /// Actual proposal revision from E193.
    pub proposal: Coordinate,
    /// Exact correction head shared by the proposal and answer.
    pub applicable_head: String,
    /// Original E194 from the scoped code lead.
    pub verification: EventId,
    /// Original E195 and owner disposition when one was required.
    pub disposition: EventId,
    /// The original owner answer says the finding is answered.
    pub answered: bool,
}

/// Complete original M46 records with current qualified scope coverage.
pub struct FindingsReadback {
    /// Exact original revision under review.
    pub revision: Revision,
    /// Original M45 review UUID.
    pub review_id: String,
    /// Positive complete index coverage and current generation.
    pub complete_index: Coordinate,
    /// Original blocking findings in the owner's order.
    pub blocking: Vec<OpenFinding>,
    /// Original verified corrections with answers for this review.
    pub answers: Vec<FindingAnswer>,
    /// Resubmitted E016 whose correction proposals were verified.
    pub resubmission: Option<EventId>,
}

/// Original retirement lookup and Board review closure.
pub struct WithdrawalReadback {
    /// Source E331 and exact scoped occurrence.
    pub original: EventId,
    /// Original specification revision.
    pub revision: Revision,
    /// Original source bytes digest from the owner readback.
    pub source_digest: String,
    /// Complete M45 index and its no-open or qualified supersession proof.
    pub review: ReviewClosure,
    /// Complete M70 lookup at the admission boundary.
    pub lookup: WithdrawalLookup,
}

/// Readback from M45 for the exact input scope.
pub enum ReviewClosure {
    /// The complete original index proves no open review.
    NoOpenReview(Coordinate),
    /// The original review is superseded by independently authorized E196.
    Superseded {
        /// The original review receipt.
        review: EventId,
        /// The original supersession occurrence.
        original: EventId,
        /// The provider's attributable supersession receipt.
        provider: Reference,
    },
}

/// The mutually exclusive settled M70 withdrawal arms.
pub enum WithdrawalLookup {
    /// A complete lookup durably fenced the exact absent admission.
    NoMatch {
        /// Complete original plan and admission index.
        lookup: Coordinate,
        /// Durable negative fence at that same boundary.
        admission_fence: Coordinate,
    },
    /// The frozen first candidate and all its custody have settled.
    Settled {
        /// Current exact matched plan, version, subject, policy and pins.
        scope: Box<PlanScope>,
        /// The first winning original candidate.
        first_candidate: EventId,
        /// Binding from E331 to the original winner cut.
        source_to_winner: Reference,
        /// Original results for each frozen duty and effect in order.
        owner_proofs: Vec<Reference>,
        /// The owner's final original settlement receipt.
        settlement: Reference,
        /// Complete original frozen duty/effect index and protected cut.
        frozen_scope: Coordinate,
    },
    /// Capture fenced fresh use and settlement still owes proof.
    CapturedPending,
}

/// Original complete M04 readback for the exact retired design.
pub struct ReadyReadback {
    /// Original governing specification revision.
    pub revision: Revision,
    /// Complete current affected-case index and provider revision.
    pub complete_index: Coordinate,
    /// One entry per current affected Ready case.
    pub cases: Vec<ReadyCase>,
}

/// Scope identities shared by each current M70 and M76 record.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PlanScope {
    /// Original plan identity and plan revision.
    pub plan: Coordinate,
    /// Current record version protected by the plan owner.
    pub protected_version: String,
    /// Exact assessed specification revision.
    pub subject: Revision,
    /// Immutable subject pins in owner order.
    pub pins: Vec<Reference>,
    /// Governing policy and its exact revision.
    pub policy: Coordinate,
    /// Original independent method agreement and its revision.
    pub agreement: Coordinate,
    /// Current evidence cut identifier.
    pub cut: String,
}

/// A required method resolved from original policy and agreement.
pub struct RequiredMethod {
    /// Exact method and method revision.
    pub method: Coordinate,
    /// This method requires M76 qualification.
    pub qualification: bool,
}

/// Original E282 evidence and recomputed method fit.
pub struct MethodEvidence {
    /// Original E282 event identity.
    pub original: EventId,
    /// Original wire version of the owner record.
    pub version: u8,
    /// Scope of the original record.
    pub scope: PlanScope,
    /// Exact method and revision.
    pub method: Coordinate,
    /// Original producer receipt with immutable attribution.
    pub receipt: Reference,
    /// Original admitted evidence reference order.
    pub references: Vec<serde_json::Map<String, serde_json::Value>>,
    /// Classified original result, whether v1 method-fit or v2 owner outcome.
    pub result: EvidenceResult,
}

/// Recomputed method evidence result from the version-aware owner codec.
pub enum EvidenceResult {
    /// Original v1 observation with proved sufficient fit.
    OriginalV1Sufficient,
    /// Original v2 accepted with independently proved sufficient fit.
    OriginalV2Accepted,
    /// Current and applicable original adverse result.
    OriginalV2Adverse,
    /// An exact qualified negative or insufficient result.
    Insufficient,
}

/// Original qualification coverage and results retained at this cut.
pub enum Qualification {
    /// Complete positive policy proof that qualification is not required.
    NotRequired {
        /// Bound scope of the policy determination.
        scope: PlanScope,
        /// Original authoritative applicability proof.
        applicability: Reference,
    },
    /// Per-method original result set from M76's applicable run index.
    Required {
        /// Scope of the disposition.
        scope: PlanScope,
        /// Complete owner indexes carrying currentness/supersession facts.
        latest_indexes: Vec<Coordinate>,
        /// Current result for each required qualification method.
        current: Vec<QualificationRun>,
    },
}

/// Independently selected latest applicable M76 result.
pub struct QualificationRun {
    /// Exact method and revision.
    pub method: Coordinate,
    /// Original run and immutable run revision.
    pub run: Coordinate,
    /// E319 and its Recorded result/outbox provenance.
    pub recorded: EventId,
    /// Same-run sealed E318 comparator basis.
    pub basis: EventId,
    /// Original qualified cleanup receipt or authorized custody transfer.
    pub custody: Reference,
    /// Exact accepted plan, subject pins and policy.
    pub scope: PlanScope,
    /// Owner codec qualified this original result as a passing applicable run.
    pub passed: bool,
}

/// Original M70 decision and protected current use.
pub struct ApprovalReadback {
    /// Current plan, pins, policy, agreement and evidence cut.
    pub scope: PlanScope,
    /// Original E283 of the immutable accepted decision.
    pub decision: EventId,
    /// Same original committed E283 outbox entry.
    pub original_outbox: EventId,
    /// Exact current finding closure record.
    pub findings: Coordinate,
    /// Current subject-owner status record.
    pub subject_status: Coordinate,
    /// Verified current no-withdrawal, retirement or replacement status.
    pub subject_live: bool,
    /// All required methods from policy and agreement in original order.
    pub methods: Option<Vec<RequiredMethod>>,
    /// Original E282 records in the current-use cut's original order.
    pub evidence: Vec<MethodEvidence>,
    /// Original latest M76 qualification disposition, when resolved.
    pub qualification: Option<Qualification>,
    /// Original applicable adverse facts verified by their exact owners.
    pub adverse: Vec<Adverse>,
    /// All applicable owner generation and source-index invalidation fences.
    pub fences: BTreeMap<FenceOwner, Coordinate>,
}

/// Scope of a required owner comparison in the current-use cut.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum FenceOwner {
    /// M70 plan and original accepted decision.
    Plan,
    /// Independent agreement and required methods.
    Agreement,
    /// Current governing policy.
    Policy,
    /// Subject owner and pins.
    Subject,
    /// Complete current Board finding disposition.
    Findings,
    /// Current eligible method evidence.
    Evidence,
    /// Original current M76 applicability and results index.
    Qualification,
    /// Subject retirement, pending retirement and withdrawal admission.
    Withdrawal,
}

/// An original adverse fact that independently denies this exact use.
pub struct Adverse {
    /// Exact current plan scope the original denial applies to.
    pub scope: PlanScope,
    /// Original adverse E282 or E319 occurrence.
    pub original: EventId,
    /// Attributable original adverse basis.
    pub proof: Reference,
}

pub(super) fn populate(
    cut: &OwnerCut,
    state: &RevisionState,
    event: &Envelope<Object>,
    source_digest: &str,
    input: &Input,
    evidence: &mut Evidence,
) {
    if let Some(review) = &cut.review {
        evidence.review = qualify_review(review, state);
        if evidence.review.as_ref().is_some() {
            evidence.references.push(review.fence.subject.clone());
        }
    }
    if let Some(finding) = &cut.findings {
        finding.apply(state, event, evidence);
    }
    if let Input::Approval(_) = input
        && let Some(approval) = &cut.approval
    {
        evidence.approval = approval.qualify(state, &mut evidence.references);
    }
    if let Input::Withdrawal(_) = input
        && let Some(withdrawal) = &cut.withdrawal
    {
        evidence.withdrawal = qualify_withdrawal(
            withdrawal,
            state,
            event,
            source_digest,
            &mut evidence.references,
        );
    }
    if let Input::Prepared(_) = input
        && let Some(ready) = &cut.ready
        && ready.revision == state.revision
        && valid_coord(&ready.complete_index)
        && ready.cases.iter().all(|case| {
            valid_ref(&case.case)
                && valid_coord(&case.case_revision)
                && valid_coord(&case.governing_plan_revision)
                && case.case_revision.subject == case.case
        })
        && ready
            .cases
            .iter()
            .map(|case| &case.case)
            .collect::<BTreeSet<_>>()
            .len()
            == ready.cases.len()
    {
        evidence.ready_cases = Fact::Known(ready.cases.clone());
        evidence
            .references
            .push(ready.complete_index.subject.clone());
    }
}

fn qualify_review(source: &ReviewReadback, state: &RevisionState) -> Fact<Option<Review>> {
    if source.revision != state.revision
        || !valid_coord(&source.fence)
        || source.authors != state.authors
        || state.submission.as_ref() != Some(&source.submission)
    {
        return Fact::missing(model::BOARD, "M45/current-exact-head-assignment-authorship");
    }
    let Some(review) = &source.current else {
        return Fact::Known(None);
    };
    if review.revision != state.revision
        || source.assigned.as_ref() != Some(&review.reviewer)
        || !super::enrollment::uuid(&review.id)
        || !valid_event(&review.original)
        || !source.provider_receipt.as_ref().is_some_and(valid_ref)
        || review.methods.is_empty()
        || review.methods.iter().any(Object::is_empty)
        || review
            .findings
            .iter()
            .any(|item| !valid_ref(&item.id) || item.record.is_empty())
    {
        return Fact::missing(model::BOARD, "M45/exact-provider-readback");
    }
    Fact::Known(Some(review.clone()))
}

impl FindingsReadback {
    fn apply(&self, state: &RevisionState, event: &Envelope<Object>, evidence: &mut Evidence) {
        if self.revision != state.revision
            || !valid_coord(&self.complete_index)
            || state
                .review
                .as_ref()
                .is_none_or(|review| review.id != self.review_id)
            || self.blocking.iter().any(|item| {
                !valid_event(&item.original)
                    || !valid_ref(&item.finding.id)
                    || item.finding.record.is_empty()
            })
            || self
                .blocking
                .iter()
                .map(|entry| &entry.finding.id)
                .collect::<BTreeSet<_>>()
                .len()
                != self.blocking.len()
        {
            return;
        }
        evidence
            .references
            .push(self.complete_index.subject.clone());
        let original_in_set = event.event_kind != Kind::E192
            || self
                .blocking
                .iter()
                .any(|item| item.original == event.event_id);
        evidence.findings = Fact::Known(original_in_set.then(|| {
            self.blocking
                .iter()
                .map(|item| item.finding.clone())
                .collect()
        }));
        let Some(changes) = &state.changes else {
            return;
        };
        if self.resubmission != state.resubmission || self.resubmission.is_none() {
            return;
        }
        let expected = changes
            .required
            .iter()
            .map(|finding| &finding.id)
            .collect::<BTreeSet<_>>();
        let proposed = self
            .answers
            .iter()
            .map(|answer| &answer.finding)
            .collect::<BTreeSet<_>>();
        if proposed != expected
            || proposed.len() != self.answers.len()
            || !self
                .answers
                .iter()
                .any(|answer| answer.verification == event.event_id)
            || self.answers.iter().any(|answer| {
                !valid_event(&answer.verification)
                    || !valid_event(&answer.disposition)
                    || answer.verification == answer.disposition
                    || !valid_coord(&answer.proposal)
                    || !super::enrollment::object_id(&answer.applicable_head)
            })
        {
            return;
        }
        evidence.findings_answered = Fact::Known(self.answers.iter().all(|answer| answer.answered));
    }
}

fn qualify_withdrawal(
    source: &WithdrawalReadback,
    state: &RevisionState,
    event: &Envelope<Object>,
    digest: &str,
    references: &mut Vec<Reference>,
) -> Fact<bool> {
    if source.revision != state.revision
        || source.original != event.event_id
        || source.source_digest != digest
    {
        return Fact::missing(QUOIN, "M70/exact-E331-identity-scope-content");
    }
    let review = match &source.review {
        ReviewClosure::NoOpenReview(index) if valid_coord(index) => Some(&index.subject),
        ReviewClosure::Superseded {
            review,
            original,
            provider,
        } if state
            .review
            .as_ref()
            .is_some_and(|expected| expected.original == *review)
            && valid_event(original)
            && original.issuer == model::BOARD
            && valid_ref(provider) =>
        {
            Some(provider)
        }
        _ => None,
    };
    let plan = match &source.lookup {
        WithdrawalLookup::NoMatch {
            lookup,
            admission_fence,
        } if valid_coord(lookup)
            && valid_coord(admission_fence)
            && lookup.subject.issuer == admission_fence.subject.issuer
            && lookup.revision == admission_fence.revision =>
        {
            Some(&admission_fence.subject)
        }
        WithdrawalLookup::Settled {
            scope,
            first_candidate,
            source_to_winner,
            owner_proofs,
            settlement,
            frozen_scope,
        } if scope.subject == state.revision
            && scope.valid()
            && valid_event(first_candidate)
            && valid_ref(source_to_winner)
            && owner_proofs.iter().all(valid_ref)
            && valid_ref(settlement)
            && valid_coord(frozen_scope) =>
        {
            Some(settlement)
        }
        _ => None,
    };
    match (review, plan) {
        (Some(review), Some(plan)) => {
            references.extend([review.clone(), plan.clone()]);
            Fact::Known(true)
        }
        (review, plan) => {
            let mut gaps = Vec::new();
            if review.is_none() {
                gaps.push(Gap::new(
                    model::BOARD,
                    "M45/E196-or-complete-no-open",
                    "review closure is unverified",
                ));
            }
            if plan.is_none() {
                gaps.push(Gap::new(
                    QUOIN,
                    "M70/preapproval-withdrawal-readback",
                    "first-candidate settlement or no-match fence is unverified",
                ));
            }
            Fact::Unknown(gaps)
        }
    }
}

impl ApprovalReadback {
    #[implements("FR-311-AC-3")]
    fn qualify(
        &self,
        state: &RevisionState,
        references: &mut Vec<Reference>,
    ) -> Fact<ApprovalVerdict> {
        if self.scope.subject != state.revision || !self.scope.valid() {
            return Fact::missing(QUOIN, "M70/current-plan-subject-pins");
        }
        for adverse in &self.adverse {
            if adverse.scope == self.scope
                && valid_event(&adverse.original)
                && valid_ref(&adverse.proof)
            {
                references.push(adverse.proof.clone());
                return Fact::Known(ApprovalVerdict::Denied(vec![
                    "current applicable original adverse result".into(),
                ]));
            }
        }
        let Some(methods) = &self.methods else {
            return Fact::missing(QUOIN, "M70/original-agreement-required-methods");
        };
        if !self.fences_complete()
            || !valid_event(&self.decision)
            || self.decision != self.original_outbox
            || !valid_coord(&self.findings)
            || !valid_coord(&self.subject_status)
            || !methods.iter().all(|item| valid_coord(&item.method))
            || methods
                .iter()
                .map(|item| &item.method.subject)
                .collect::<BTreeSet<_>>()
                .len()
                != methods.len()
        {
            return Fact::missing(QUOIN, "M70/complete-current-use-cut");
        }
        if !self.subject_live {
            references.push(self.subject_status.subject.clone());
            return Fact::Known(ApprovalVerdict::Denied(vec![
                "subject has been withdrawn or retired".into(),
            ]));
        }
        if let Err(missing) = self.eligible(methods) {
            return Fact::missing(QUOIN, missing);
        }
        if !self
            .qualification
            .as_ref()
            .is_some_and(|value| self.qualified(value, methods))
        {
            return Fact::missing(QUOIN, "M70/M76-complete-latest-qualified-methods");
        }
        references.extend(self.fences.values().map(|fence| fence.subject.clone()));
        references.extend(self.evidence.iter().map(|item| item.receipt.clone()));
        Fact::Known(ApprovalVerdict::Allowed(
            self.evidence
                .iter()
                .map(|record| record.references.clone())
                .collect(),
        ))
    }

    fn fences_complete(&self) -> bool {
        [
            FenceOwner::Plan,
            FenceOwner::Agreement,
            FenceOwner::Policy,
            FenceOwner::Subject,
            FenceOwner::Findings,
            FenceOwner::Evidence,
            FenceOwner::Qualification,
            FenceOwner::Withdrawal,
        ]
        .into_iter()
        .all(|owner| self.fences.get(&owner).is_some_and(valid_coord))
    }

    fn eligible(&self, methods: &[RequiredMethod]) -> Result<(), &'static str> {
        for record in &self.evidence {
            let acceptable_version = matches!(
                (record.version, &record.result),
                (1, EvidenceResult::OriginalV1Sufficient) | (2, EvidenceResult::OriginalV2Accepted)
            );
            if record.scope != self.scope
                || !valid_event(&record.original)
                || !valid_ref(&record.receipt)
                || !acceptable_version
                || !methods.iter().any(|method| method.method == record.method)
                || record.references.iter().any(Object::is_empty)
            {
                return Err("M70/original-E282-version-method-fit-receipt");
            }
        }
        if !methods.iter().all(|method| {
            self.evidence
                .iter()
                .any(|record| record.method == method.method)
        }) {
            return Err("M70/complete-required-method-evidence");
        }
        Ok(())
    }

    fn qualified(&self, qualification: &Qualification, methods: &[RequiredMethod]) -> bool {
        let required: BTreeSet<_> = methods
            .iter()
            .filter(|method| method.qualification)
            .map(|method| &method.method.subject)
            .collect();
        match qualification {
            Qualification::NotRequired {
                scope,
                applicability,
            } => *scope == self.scope && required.is_empty() && valid_ref(applicability),
            Qualification::Required {
                scope,
                latest_indexes,
                current,
            } => {
                let actual: BTreeSet<_> = current.iter().map(|run| &run.method.subject).collect();
                *scope == self.scope
                    && !required.is_empty()
                    && actual == required
                    && actual.len() == current.len()
                    && !latest_indexes.is_empty()
                    && latest_indexes.iter().all(valid_coord)
                    && current.iter().all(|run| {
                        run.scope == self.scope
                            && run.passed
                            && valid_coord(&run.run)
                            && valid_event(&run.recorded)
                            && valid_event(&run.basis)
                            && run.recorded != run.basis
                            && valid_ref(&run.custody)
                            && methods
                                .iter()
                                .any(|method| method.qualification && method.method == run.method)
                    })
            }
        }
    }
}

impl PlanScope {
    fn valid(&self) -> bool {
        valid_coord(&self.plan)
            && valid_coord(&self.policy)
            && valid_coord(&self.agreement)
            && super::enrollment::token(&self.protected_version)
            && super::enrollment::token(&self.cut)
            && !self.pins.is_empty()
            && self.pins.iter().all(valid_ref)
    }
}

use super::enrollment::{
    coordinate as valid_coord, event_identity as valid_event, reference as valid_ref,
};
