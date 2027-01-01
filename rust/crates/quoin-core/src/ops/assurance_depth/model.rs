// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! FR-312 owner evidence and immutable assessment facts.
use crate::ops::design_approval::model::Envelope;
pub use crate::ops::design_approval::model::{
    Coordinate, EventId, Object, Principal, Reference, Revision,
};
use serde::{Deserialize, Serialize};

pub(crate) const MODEL: &str = "faf0023b37873efcadceea966a929a14c99ae77c";
pub(crate) const HASH: &str = "b9a308d6dfd02b51489610a15178e7d0a1851e2b02d090099d68ba8573a1f9c3";
pub(crate) const MACHINE: &str =
    include_str!("../../../../../../spec/machines/assurance-depth/machine.md");

/// Frozen owner identity. An entire batch is the subject of one assessment.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Subject {
    /// Original M02 specification/design revision.
    Design(Revision),
    /// Repository-qualified pull request and exact head.
    Candidate(Coordinate),
    /// M43 batch, anchor and complete ordered membership.
    Batch(Coordinate, Coordinate, Vec<Coordinate>),
}

/// Complete original subject record.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Scope {
    /// Frozen subject.
    pub subject: Subject,
    /// Model, implementation and ordered pins.
    pub pins: Vec<Reference>,
    /// Complete author set.
    pub authors: Vec<Principal>,
}

/// Declared capability for this actor.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Actor {
    /// Authorized code lead.
    DepthProposer,
    /// Independent respondent.
    IndependentReviewer,
    /// E282 issuer.
    EvidenceProducer,
    /// Decision authority.
    AssessmentDecider,
    /// M02 changes.
    DesignReviewReader,
    /// M46 owner.
    FindingReader,
    /// Subject owner.
    SourceReader,
    /// M45 owner.
    ReviewReader,
    /// M02 approval.
    ApprovalReader,
    /// M76 owner.
    QualificationReader,
}

/// Current scoped, authenticated authority from the owning grant reader.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Grant {
    /// Original principal.
    pub principal: Principal,
    /// Scoped capability.
    pub actor: Actor,
    /// Role definition and revision.
    pub role: Coordinate,
    /// Task-kind declaration.
    pub task: Coordinate,
    /// Grant under the governing policy.
    pub authority: Coordinate,
    /// Exact governed subject.
    pub scope: Subject,
}

/// Current owner policy.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    /// Authoritative original revision.
    pub revision: Coordinate,
    /// Complete mandatory methods.
    pub mandatory: Vec<RequiredMethod>,
    /// Current risk or exact unavailable original sources.
    pub risk: Result<Coordinate, Vec<Coordinate>>,
    /// Optional evidence duration in seconds and its clock.
    pub duration: Option<(u64, Reference)>,
}

/// Independently checked E282 method proof.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Proof {
    /// Original identity.
    pub original: EventId,
    /// Authenticated envelope version.
    pub version: u8,
    /// Exact plan.
    pub plan: Coordinate,
    /// Original scope.
    pub scope: Scope,
    /// Method definition.
    pub method: Coordinate,
    /// Actual issuer.
    pub producer: Principal,
    /// Original producer receipt.
    pub receipt: Reference,
    /// Original references in order.
    pub references: Vec<Object>,
    /// Ordinary method fit.
    pub ordinary_fit: Option<bool>,
    /// M76 evidence for qualification.
    pub qualification: Option<Run>,
}

/// Independently checked outcome from M76.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum Outcome {
    /// Positive result.
    Passed,
    /// Comparison failed.
    Failed,
    /// Inconclusive result.
    Inconclusive,
}

/// Immutable run projection. The latest index is read separately.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Run {
    /// Original run identity.
    pub id: Coordinate,
    /// Accepted plan.
    pub plan: Coordinate,
    /// Subject and pins.
    pub scope: Scope,
    /// Required method.
    pub method: Coordinate,
    /// Authenticated E319.
    pub recorded: EventId,
    /// Recorded outbox identity.
    pub outbox: EventId,
    /// Pinned model.
    pub model: Reference,
    /// Implementation pin.
    pub implementation: Reference,
    /// Scope limits.
    pub limits: Object,
    /// Cleanup or accepted custody.
    pub custody: Reference,
    /// Original outcome.
    pub outcome: Outcome,
    /// Selected owner basis.
    pub basis: Basis,
}

/// M76 comparison or interruption proof joined by the native owner.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Basis {
    /// Original qualifying v1 binding.
    Legacy,
    /// Original immutable sealed E318.
    Sealed {
        /// E318.
        comparison: EventId,
        /// E317 lineage and expected manifest.
        manifest: Coordinate,
        /// Same immutable run.
        run: Coordinate,
        /// Independent method fit.
        fit: Option<bool>,
        /// Complete ordinary mismatch set if known.
        complete: bool,
        /// Row, case and independently determined applicability.
        mismatches: Vec<(Coordinate, Coordinate, Option<bool>)>,
    },
    /// E512, same run, winning journal fence and absence of an eligible seal.
    Interrupted(EventId, Coordinate, Coordinate, Coordinate),
}

/// Current original M76 selection.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Latest {
    /// Method scope.
    pub method: Coordinate,
    /// Owner index fence.
    pub index: Coordinate,
    /// Latest applicable run.
    pub selected: Option<Coordinate>,
    /// Terminal record when available.
    pub run: Option<Run>,
}

/// Frozen M68 handoff key and terms.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Duty {
    /// Plan revision.
    pub plan: Coordinate,
    /// Required method.
    pub method: Coordinate,
    /// E281 and agreement record.
    pub agreement: (EventId, Coordinate),
    /// Governing policy.
    pub policy: Coordinate,
    /// Arming instant, clock and absolute deadline in Unix seconds.
    pub deadline: Option<(String, Reference, i64)>,
}

/// Owner proof for an admitted or definitively unadmitted duty.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum DutyResult {
    /// Closed or authorized waiver, acceptance, clock retirement and custody.
    Closed(Coordinate, Reference, Reference, Reference),
    /// Final nonadmission at both indexes and same admission fence.
    NeverAdmitted(Coordinate, Coordinate, Coordinate),
    /// Untimed intent, fenced against all issuance.
    LocalOnly,
}

/// Independent duty and effect settlement.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Settlement {
    /// Exact frozen request.
    pub duty: Duty,
    /// M68 disposition.
    pub disposition: DutyResult,
    /// M31 settlement, final nonapplication or custody.
    pub effect: Coordinate,
}

/// Original Scheduler watch registration and observed missing proof.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Watch {
    /// Exact underlying proof request.
    pub duty: Duty,
    /// Original E248.
    pub event: EventId,
    /// Scheduler job.
    pub job: Coordinate,
    /// Deadline registration.
    pub registration: Coordinate,
    /// Independent watch.
    pub watch: Coordinate,
    /// Missing proof kind.
    pub missing: Reference,
}

/// Independently read owner originals.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Observation {
    /// Exact attributable observation.
    Source(EventId, Reference),
    /// One-shot expiry, duty revision, clock and deadline.
    Expired(Box<Duty>, Coordinate, Reference, i64),
    /// Scheduler E248, job, registration, watch and missing proof.
    Scheduled(Box<Watch>),
    /// Verified withdrawal or replacement record.
    Retirement(EventId, Coordinate),
    /// First candidate and partial settlement.
    Progress(EventId, Reference),
    /// Complete frozen lookup and all duty and effect results.
    Settled(EventId, Coordinate, Vec<Settlement>),
}

/// Independent reader results. None denotes unavailable owner evidence.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Current {
    /// Original proofs requalified on this cut, in order.
    pub receipts: Option<Vec<Proof>>,
    /// Complete applicable index in policy order.
    pub latest: Option<Vec<Latest>>,
    /// Findings revision and ordered open deciding findings.
    pub findings: Option<(Coordinate, Vec<Reference>)>,
    /// Current subject status and liveness.
    pub status: Option<(Coordinate, bool)>,
    /// Current agreement and complete original methods.
    pub agreement: Option<(Coordinate, Vec<RequiredMethod>)>,
    /// Evidence eligibility and qualification applicability fences.
    pub fences: Option<(Coordinate, Coordinate)>,
}

/// Inputs to the protected comparison, supplied only by the trusted reader.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Cut {
    /// Attributable common cut.
    pub id: Coordinate,
    /// Current program revision.
    pub program: Coordinate,
    /// Exact frozen scope.
    pub scope: Scope,
    /// Authoritative capability at this comparison.
    pub grant: Grant,
    /// Current owner policy.
    pub policy: Option<Policy>,
    /// Issuer-qualified original.
    pub original: EventId,
    /// Unchanged original bytes.
    pub bytes: Vec<u8>,
    /// Owner-decoded kind.
    pub kind: String,
    /// Bound plan coordinate allocated by the assessment authority. An E331
    /// absence lookup uses the lookup coordinate itself, without a plan.
    pub plan: Coordinate,
    /// Exact predecessor revision for T14.
    pub predecessor: Option<Coordinate>,
    /// Original decision or agreement record.
    pub record: Option<Coordinate>,
    /// Current evidence and owner indexes.
    pub current: Current,
    /// Submitted proof independently verified against the producer.
    pub proof: Option<Proof>,
    /// E319-specific owner readback.
    pub run: Option<Run>,
    /// Peer original, retirement or clock readback.
    pub observation: Option<Observation>,
    /// Exact hold independently verified cleared or outstanding.
    pub clearance: Option<(EventId, bool)>,
    /// Original time of this protected comparison.
    pub timestamp: String,
    /// Protected clock owner.
    pub clock: Reference,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) enum Phase {
    Proposed,
    Chosen,
    Agreed,
    Gathering,
    Held,
    Enough,
    RetirePending,
    Accepted,
    Rejected,
    Superseded,
}

impl Phase {
    pub(crate) const fn terminal(self) -> bool {
        matches!(self, Self::Accepted | Self::Rejected | Self::Superseded)
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Plan {
    pub(crate) key: Coordinate,
    pub(crate) scope: Scope,
    pub(crate) policy: Coordinate,
    pub(crate) version: u64,
    pub(crate) phase: Phase,
    pub(crate) proposal: Option<(EventId, Principal)>,
    pub(crate) risk: Option<Coordinate>,
    pub(crate) methods: Vec<RequiredMethod>,
    pub(crate) agreement: Option<(EventId, Coordinate)>,
    pub(crate) duties: Vec<Duty>,
    pub(crate) evidence: Vec<Proof>,
    pub(crate) hold: Option<EventId>,
    pub(crate) retirement: Option<Retirement>,
    pub(crate) accepted: Option<EventId>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Retirement {
    pub(crate) first: EventId,
    pub(crate) phase: Phase,
    pub(crate) frozen: Coordinate,
    pub(crate) requests: Vec<Duty>,
    pub(crate) settlement: Option<(Coordinate, Vec<Settlement>)>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ResultKind {
    Held,
    Accepted,
    Rejected,
    Superseded,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DecisionPayload {
    pub(crate) occurred_at: String,
    pub(crate) result: ResultKind,
}
pub(crate) type Publication = Envelope<DecisionPayload, String, String, Reference, Coordinate>;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Selection {
    pub(crate) row: String,
    pub(crate) operation: String,
    pub(crate) guard: String,
    pub(crate) phase: Phase,
    pub(crate) plan: Coordinate,
    pub(crate) version: u64,
    pub(crate) evidence: Vec<Reference>,
    pub(crate) permitted_effects: Vec<Reference>,
    pub(crate) emitted_events: Vec<Publication>,
    pub(crate) diagnostics: Vec<Coordinate>,
}

/// A required method resolved from original policy and agreement.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RequiredMethod {
    /// Exact method and method revision.
    pub method: Coordinate,
    /// This method requires M76 qualification.
    pub qualification: bool,
}
