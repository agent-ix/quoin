// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! In-process owner readbacks for M02. The embedding service opens these
//! projections using the original owner codecs under their protected cut.

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;
use serde::{Deserialize, Serialize};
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
    /// M02 transition family that determines which owner comparison is joined.
    pub purpose: OwnerPurpose,
    /// Current enrolled scope revision.
    pub program_revision: Coordinate,
}

/// Owner path requested by the already admitted M02 original.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OwnerPurpose {
    /// Board M45/M46 readback for a review, finding, or correction event.
    BoardEvent,
    /// Current M70 assessment readback for M02-T12/T13.
    Approval,
    /// M70's exact preapproval E331 withdrawal lookup.
    PreapprovalWithdrawal,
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
    /// Owner-decoded values together with their exact original JSON members.
    pub binding: BoardBinding,
}

/// An owner-decoded member together with its unchanged original representation.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct OriginalMember<T> {
    /// Exact original member from the Board envelope.
    pub raw: Object,
    /// Value decoded by the owning Board codec.
    pub value: T,
}

/// Typed values a Board ingress adapter verified from one original envelope.
/// This in-process contract retains the owner's encoding for exact comparison.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BoardBinding {
    /// E191 review record, exact head, and original provider receipt.
    Review {
        /// Original review identity.
        review: OriginalMember<String>,
        /// Exact reviewed Git commit.
        head: OriginalMember<String>,
        /// Exact original author of the verified review.
        author: OriginalMember<Principal>,
        /// Original provider record.
        receipt: OriginalMember<Reference>,
        /// Identity of the actual review subject.
        subject: OriginalMember<String>,
        /// Exact original Board review revision coordinate.
        subject_revision: Object,
    },
    /// E192 finding for one original review.
    Finding {
        /// Original review identity.
        review: OriginalMember<String>,
        /// Original finding identity and body.
        finding: Finding,
        /// Identity of the actual finding subject.
        subject: OriginalMember<Reference>,
        /// Exact original Board finding revision coordinate.
        subject_revision: Object,
    },
    /// E194 verification for one original proposal and head.
    Verification {
        /// Exact finding identity and body.
        finding: Finding,
        /// Exact correction head.
        head: OriginalMember<String>,
        /// Original E193 verified as the cause.
        proposal: EventId,
        /// Identity of the actual finding subject.
        subject: OriginalMember<Reference>,
        /// Exact original Board finding revision coordinate.
        subject_revision: Object,
    },
}

/// Readbacks from cooperating owners at one protected comparison.
#[derive(Clone, Default)]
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
#[derive(Clone)]
pub struct VerificationProposal {
    /// Exact original E019 that requested this change.
    pub requested: EventId,
    /// Fresh E016 that answers it.
    pub resubmission: EventId,
    /// Exact original finding.
    pub finding: Reference,
    /// Exact immutable Board-reviewed proposal revision.
    pub proposal: Coordinate,
    /// E193 that issued this exact proposal revision.
    pub original: EventId,
    /// Exact head the authorized verifier must examine.
    pub applicable_head: String,
}

/// Original M45 assessment with exact provider and assignment readbacks.
#[derive(Clone)]
pub struct ReviewReadback {
    /// Current subject at the M45 owner.
    pub revision: Revision,
    /// Source returned by the protected M45 review index.
    pub current: Option<Review>,
    /// Provenance of the original Board posting transition for the current E191.
    pub recording: Option<ReviewRecording>,
    /// Exact current assessment disposition, independently read from M45.
    pub acceptance: Option<ReviewAcceptance>,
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

/// Independently verified original cause and authority of Board's E191 occurrence.
#[derive(Clone)]
pub struct ReviewRecording {
    /// The exact original local posting readback that caused E191.
    pub cause: EventId,
    /// The attribution of Board's protected original posting transition.
    pub authority: Coordinate,
}

/// Original scoped M45 assessment disposition, independent of E191 recording.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ReviewAcceptance {
    /// The current review identifier.
    pub review_id: String,
    /// E191 to which the disposition applies.
    pub recorded: EventId,
    /// Exact current provider receipt.
    pub provider: Reference,
    /// Original immutable M45 disposition record and revision.
    pub disposition: Coordinate,
    /// Whether M45 has positively accepted this exact result.
    pub accepted: bool,
}

/// One original M46 finding opening.
#[derive(Clone)]
pub struct OpenFinding {
    /// Original E192.
    pub original: EventId,
    /// The independently verified original cause of this E192.
    pub cause: EventId,
    /// The unchanged finding body.
    pub finding: Finding,
}

/// A verification answer bound to the original E194/E195 and correction head.
#[derive(Clone)]
pub struct FindingAnswer {
    /// Original finding ID in E019.
    pub finding: Reference,
    /// Actual proposal revision from E193.
    pub proposal: Coordinate,
    /// Original E193 whose exact revision was verified.
    pub proposal_original: EventId,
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
#[derive(Clone)]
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
#[derive(Clone, Serialize)]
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
#[derive(Clone, Serialize)]
pub enum ReviewClosure {
    /// The complete original index proves no open review.
    NoOpenReview(Coordinate),
    /// The original review is superseded by independently authorized E196.
    Superseded(Box<ReviewSupersession>),
}

/// An original E196 joined to its independently admitted review round.
#[derive(Clone, Serialize)]
pub struct ReviewSupersession {
    /// Original M45 admission of the superseded review round.
    pub admission: Coordinate,
    /// Exact E016 tied to the admitted review.
    pub submission: EventId,
    /// Original recorded review if it was posted before supersession.
    pub recorded: Option<EventId>,
    /// The original supersession occurrence.
    pub original: EventId,
    /// The provider's attributable supersession receipt.
    pub provider: Reference,
}

/// The mutually exclusive settled M70 withdrawal arms.
#[derive(Clone, Serialize)]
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
        scope: Box<PlanScope<WithdrawalAgreement>>,
        /// The first winning original candidate.
        first_candidate: EventId,
        /// Binding from E331 to the original winner cut.
        source_to_winner: Box<WithdrawalWinnerBinding>,
        /// Original results for each frozen duty and effect in order.
        owner_proofs: Vec<Reference>,
        /// The owner's final original settlement receipt.
        settlement: Box<WithdrawalSettlement>,
        /// Complete original frozen duty/effect index and protected cut.
        frozen_scope: Coordinate,
    },
    /// Capture fenced fresh use and settlement still owes proof.
    CapturedPending,
}

/// An independently read binding from the original E331 to the first winner.
#[derive(Clone, Serialize)]
pub struct WithdrawalWinnerBinding {
    /// Original E331 submitted to M02.
    pub source: EventId,
    /// Original first candidate that acquired the withdrawal cut.
    pub winner: EventId,
    /// Original binding from the M70 readback.
    pub proof: Reference,
}

/// M70's settled result for one exact winner and frozen duty/effect cut.
#[derive(Clone, Serialize)]
pub struct WithdrawalSettlement {
    /// Original candidate whose frozen obligations settled.
    pub winner: EventId,
    /// Exact frozen duty/effect index covered by the settlement.
    pub frozen_scope: Coordinate,
    /// The original final settlement receipt.
    pub receipt: Reference,
}

/// Original complete M04 readback for the exact retired design.
#[derive(Clone)]
pub struct ReadyReadback {
    /// Original governing specification revision.
    pub revision: Revision,
    /// Complete current affected-case index and provider revision.
    pub complete_index: Coordinate,
    /// One entry per current affected Ready case.
    pub cases: Vec<ReadyCase>,
}

/// Scope identities shared by each current M70 and M76 record.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct PlanScope<A = Coordinate> {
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
    pub agreement: A,
    /// Current evidence cut identifier.
    pub cut: String,
}

pub use crate::ops::assurance_depth::model::RequiredMethod;

/// Original E282 evidence and recomputed method fit.
#[derive(Clone, Serialize)]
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
#[derive(Clone, Serialize)]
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
#[derive(Clone, Serialize)]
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
        latest_indexes: Vec<QualificationIndex>,
        /// Current result for each required qualification method.
        current: Vec<QualificationRun>,
    },
}

/// The current original M76 index selection for one required method.
#[derive(Clone, Serialize)]
pub struct QualificationIndex {
    /// Exact plan, subject, policy and evidence cut covered by this index.
    pub scope: PlanScope,
    /// Exact original required method and version.
    pub method: Coordinate,
    /// Immutable owner index fence read under the current cut.
    pub index: Coordinate,
    /// Current original run selected by the owning index.
    pub latest: Coordinate,
}

/// Independently selected latest applicable M76 result.
#[derive(Clone, Serialize)]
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
#[derive(Clone, Serialize)]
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
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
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
#[derive(Clone, Serialize)]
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
    record: &super::store::Record,
    input: &Input,
    evidence: &mut Evidence,
) -> Result<(), CoreError> {
    let event = &record.original;
    let binding = record.provenance.board_binding.as_ref();
    if let Some(review) = &cut.review {
        evidence.review = qualify_review(review, state);
        if input == &Input::Review && !review_matches_event(review, state, event, binding) {
            evidence.review = Fact::missing(
                model::BOARD,
                "M45/original-E191-exact-review-head-method-receipt",
            );
        }
        if let Some(current) = evidence.review.as_ref() {
            evidence.references.push(review.fence.subject.clone());
            evidence.review_accepted = match current {
                None => Fact::Known(false),
                Some(current) => review
                    .acceptance
                    .as_ref()
                    .filter(|acceptance| {
                        acceptance.review_id == current.id
                            && acceptance.recorded == current.original
                            && review.provider_receipt.as_ref() == Some(&acceptance.provider)
                            && valid_coord(&acceptance.disposition)
                    })
                    .map_or_else(
                        || Fact::missing(model::BOARD, "M45/current-assessment-disposition"),
                        |acceptance| {
                            evidence
                                .references
                                .push(acceptance.disposition.subject.clone());
                            Fact::Known(acceptance.accepted)
                        },
                    ),
            };
        }
    }
    if let Some(finding) = &cut.findings {
        finding.apply(state, event, binding, evidence);
    }
    if let Input::Approval(_) = input
        && let Some(approval) = &cut.approval
    {
        evidence.approval = approval.qualify(state, &mut evidence.references);
        if evidence.approval.as_ref().is_some() {
            evidence.owner_proof = Some(serde_json::json!({
                "approval": super::payload(approval)?,
                "review_acceptance": (evidence.review_accepted.as_ref() == Some(&true))
                    .then(|| cut.review.as_ref().and_then(|review| review.acceptance.as_ref())).flatten(),
            }));
        }
    }
    if let Input::Withdrawal(_) = input
        && let Some(withdrawal) = &cut.withdrawal
    {
        evidence.withdrawal = qualify_withdrawal(
            withdrawal,
            state,
            event,
            &record.provenance.digest,
            &mut evidence.references,
        );
        if evidence.withdrawal.as_ref() == Some(&true) {
            evidence.owner_proof = Some(super::payload(withdrawal)?);
        }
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
    Ok(())
}

fn review_matches_event(
    source: &ReviewReadback,
    state: &RevisionState,
    event: &Envelope<Object>,
    binding: Option<&BoardBinding>,
) -> bool {
    let (
        Some(review),
        Some(BoardBinding::Review {
            review: original,
            head,
            receipt,
            ..
        }),
    ) = (source.current.as_ref(), binding)
    else {
        return false;
    };
    review.id == original.value
        && review.original == event.event_id
        && head.value == state.revision.revision
        && source.provider_receipt.as_ref() == Some(&receipt.value)
        && source.recording.as_ref().is_some_and(|recording| {
            event.authority_reference == recording.authority
                && event.causation_event_id.as_ref() == Some(&recording.cause)
        })
        && event
            .payload
            .get("method")
            .and_then(Value::as_object)
            .is_some_and(|method| review.methods.contains(method))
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
    fn apply(
        &self,
        state: &RevisionState,
        event: &Envelope<Object>,
        binding: Option<&BoardBinding>,
        evidence: &mut Evidence,
    ) {
        if self.revision != state.revision
            || !valid_coord(&self.complete_index)
            || state
                .review
                .as_ref()
                .is_none_or(|review| review.id != self.review_id)
            || self.blocking.iter().any(|item| {
                !valid_event(&item.original)
                    || !valid_event(&item.cause)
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
            || self.blocking.iter().any(|item| {
                item.original == event.event_id
                    && matches!(binding, Some(BoardBinding::Finding { review, finding, .. })
                        if review.value == self.review_id && *finding == item.finding)
                    && event.causation_event_id.as_ref() == Some(&item.cause)
            });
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
                .any(|answer| answer.verification == event.event_id
                    && matches!(binding, Some(BoardBinding::Verification { finding, head, proposal, .. })
                        if finding.id == answer.finding && head.value == answer.applicable_head
                        && *proposal == answer.proposal_original && changes.required.contains(finding)))
            || self.answers.iter().any(|answer| {
                !valid_event(&answer.verification)
                    || !valid_event(&answer.disposition)
                    || answer.verification == answer.disposition
                    || !valid_coord(&answer.proposal)
                    || !valid_event(&answer.proposal_original)
                    || !super::enrollment::object_id(&answer.applicable_head)
            })
        {
            return;
        }
        evidence.findings_answered = Fact::Known(self.answers.iter().all(|answer| answer.answered));
    }
}

#[implements("FR-312-AC-5", "FR-311-AC-3")]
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
        ReviewClosure::Superseded(proof)
            if valid_coord(&proof.admission)
                && proof.admission.subject.issuer == model::BOARD
                && state.submission.as_ref() == Some(&proof.submission)
                && state.review.as_ref().map(|expected| &expected.original)
                    == proof.recorded.as_ref()
                && valid_event(&proof.original)
                && proof.original.issuer == model::BOARD
                && valid_ref(&proof.provider) =>
        {
            Some(&proof.provider)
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
            && scope.pins_valid()
            && scope.agreement.valid()
            && valid_event(first_candidate)
            && source_to_winner.source == source.original
            && source_to_winner.winner == *first_candidate
            && valid_ref(&source_to_winner.proof)
            && owner_proofs.iter().all(valid_ref)
            && valid_ref(&settlement.receipt)
            && settlement.winner == *first_candidate
            && valid_coord(frozen_scope)
            && settlement.frozen_scope == *frozen_scope =>
        {
            Some(&settlement.receipt)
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
        if self.scope.subject != state.revision
            || !self.scope.pins_valid()
            || !valid_coord(&self.scope.agreement)
        {
            return Fact::missing(QUOIN, "M70/current-plan-subject-pins");
        }
        for adverse in &self.adverse {
            if adverse.scope == self.scope
                && valid_event(&adverse.original)
                && valid_ref(&adverse.proof)
            {
                references.push(adverse.proof.clone());
                return Fact::Known(ApprovalVerdict::Adverse(vec![
                    "current applicable original adverse result".into(),
                ]));
            }
        }
        let Some(methods) = &self.methods else {
            return Fact::missing(QUOIN, "M70/original-agreement-required-methods");
        };
        if !methods.iter().all(|item| valid_coord(&item.method))
            || methods
                .iter()
                .map(|item| &item.method.subject)
                .collect::<BTreeSet<_>>()
                .len()
                != methods.len()
        {
            return Fact::missing(QUOIN, "M70/original-agreement-required-methods");
        }
        if let Some(adverse) = self.evidence.iter().find(|record| {
            record.scope == self.scope
                && record.version == 2
                && matches!(record.result, EvidenceResult::OriginalV2Adverse)
                && methods.iter().any(|method| method.method == record.method)
                && valid_event(&record.original)
                && valid_ref(&record.receipt)
        }) {
            references.push(adverse.receipt.clone());
            return Fact::Known(ApprovalVerdict::Adverse(vec![
                "current applicable original E282 adverse result".into(),
            ]));
        }
        if !self.fences_complete()
            || !valid_event(&self.decision)
            || self.decision.issuer != QUOIN
            || self.decision != self.original_outbox
            || !valid_coord(&self.findings)
            || !valid_coord(&self.subject_status)
        {
            return Fact::missing(QUOIN, "M70/complete-current-use-cut");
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
        if !self.subject_live {
            references.push(self.subject_status.subject.clone());
            return Fact::Known(ApprovalVerdict::Denied(vec![
                "subject has been withdrawn or retired".into(),
            ]));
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
                    && latest_indexes.len() == current.len()
                    && current.iter().all(|run| {
                        run.scope == self.scope
                            && run.passed
                            && valid_coord(&run.run)
                            && valid_event(&run.recorded)
                            && valid_event(&run.basis)
                            && run.recorded != run.basis
                            && valid_ref(&run.custody)
                            && latest_indexes
                                .iter()
                                .filter(|selection| {
                                    selection.scope == self.scope
                                        && selection.method == run.method
                                        && selection.latest == run.run
                                        && valid_coord(&selection.index)
                                })
                                .count()
                                == 1
                            && methods
                                .iter()
                                .any(|method| method.qualification && method.method == run.method)
                    })
            }
        }
    }
}

impl<A> PlanScope<A> {
    #[implements("FR-312-AC-4", "FR-312-AC-5")]
    fn pins_valid(&self) -> bool {
        valid_coord(&self.plan)
            && valid_coord(&self.policy)
            && super::enrollment::token(&self.protected_version)
            && super::enrollment::token(&self.cut)
            && !self.pins.is_empty()
            && self.pins.iter().all(valid_ref)
    }
}

use super::enrollment::{
    coordinate as valid_coord, event_identity as valid_event, reference as valid_ref,
};

/// The only capture phases that precede a method agreement.
#[derive(Clone, Copy, Debug, Serialize)]
pub enum EarlyPhase {
    /// Plan admitted without a proposal.
    Proposed,
    /// Proposal recorded without agreement.
    Chosen,
}

/// The captured agreement or a protected proof that T06 never ran.
#[derive(Clone, Debug, Serialize)]
pub enum WithdrawalAgreement {
    /// Original agreement and its immutable E281 publication.
    Agreed {
        /// Authoritative agreement revision.
        record: Coordinate,
        /// Exact published agreement.
        original: EventId,
    },
    /// Complete original negative index and fence for the same cut.
    BeforeAgreement {
        /// Phase frozen by the first winner.
        phase: EarlyPhase,
        /// No T06 or handoff for this revision.
        index: Coordinate,
        /// Later agreement and issuance are barred.
        fence: Coordinate,
    },
}

impl WithdrawalAgreement {
    #[implements("FR-312-AC-5")]
    fn valid(&self) -> bool {
        match self {
            Self::Agreed { record, original } => {
                valid_coord(record) && valid_event(original) && original.issuer == QUOIN
            }
            Self::BeforeAgreement { index, fence, .. } => {
                valid_coord(index)
                    && valid_coord(fence)
                    && index.subject.issuer == QUOIN
                    && fence.subject.issuer == QUOIN
                    && index.subject != fence.subject
                    && index.revision == fence.revision
            }
        }
    }
}

impl<A> PlanScope<A> {
    /// Preserve the protected scope while binding its actual agreement arm.
    pub fn with_agreement<B>(self, agreement: B) -> PlanScope<B> {
        PlanScope {
            plan: self.plan,
            protected_version: self.protected_version,
            subject: self.subject,
            pins: self.pins,
            policy: self.policy,
            agreement,
            cut: self.cut,
        }
    }
}
