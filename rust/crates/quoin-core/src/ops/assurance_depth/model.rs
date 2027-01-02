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
    /// Independently authorized M68 one-shot issuer.
    DutyIssuer,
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
    /// Independently optional Chosen-to-agreement interval and clock.
    pub agreement_duration: Option<(u64, Reference)>,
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
    /// Stable exact owner key for the plan, revision and method.
    pub request: Coordinate,
    /// Program at the agreement comparison.
    pub program: Coordinate,
    /// Immutable candidate and complete subject pins.
    pub scope: Scope,
    /// Ordered methods agreed by E281.
    pub methods: Vec<RequiredMethod>,
    /// Plan revision.
    pub plan: Coordinate,
    /// Required method.
    pub method: Coordinate,
    /// E281 and agreement record.
    pub agreement: (EventId, Coordinate),
    /// Governing policy.
    pub policy: Coordinate,
    /// Protected Agreed clock and exact due instant.
    pub deadline: Option<Deadline>,
}

/// Protected original clock sample. Fractional seconds are retained.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Deadline {
    /// Original Chosen or Agreed event.
    pub cause: EventId,
    /// Clock domain selected by policy.
    pub clock: Reference,
    /// Commit instant in that domain.
    pub armed: String,
    /// Exact RFC3339 deadline.
    pub due: String,
}

/// Current issuance authority, independently read under the Board reservation.
pub struct Issuance {
    /// Exact original terms approved by this grant.
    pub duty: Duty,
    /// Scoped role, principal and task-kind authority.
    pub grant: Grant,
    /// Assignment and case binding or authorized autonomous scope.
    pub binding: Coordinate,
    /// Scoped M68 receiver profile.
    pub receiver: Coordinate,
}

/// Protected lookup shared by the independent M68 and M31 settlement reads.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FrozenRequest {
    /// Exact terms, owner request, scope and original agreement.
    pub duty: Duty,
    /// First protected candidate.
    pub winner: EventId,
    /// Original frozen owner comparison.
    pub frozen: Coordinate,
}

/// A terminal owner readback. The owner resolves the original keys and
/// validates the actual receipts under the comparison before returning.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Bound<T> {
    /// Identity from the original owner record.
    pub key: FrozenRequest,
    /// Original qualified outcome.
    pub outcome: T,
}

/// Independent M31 effect result or accepted reconciliation transfer.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub enum EffectResult {
    /// Owner proved no application and fenced later dispatch.
    FinalNonapplication(Coordinate, Coordinate),
    /// Original effect intent, attempt and settlement.
    Settled(Coordinate, Coordinate, Coordinate),
    /// Original effect intent, attempt and accepted transfer.
    Custody(Coordinate, Coordinate, Coordinate),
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
    /// Native finality at both duty indexes, fetched by the writer.
    pub duty_proof: Option<Bound<DutyResult>>,
    /// Independent proof at the original protected-effect key.
    pub effect_proof: Option<Bound<EffectResult>>,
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
    /// Watched duty instance and revision.
    pub instance: Coordinate,
    /// Separately configured Scheduler deadline.
    pub deadline: String,
}

/// Original retirement source, distinct from an assessment request.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RetirementSource {
    /// M02 E331/E020 or M45 E196.
    pub kind: String,
    /// Original issuer and event id.
    pub event: EventId,
    /// Exact original authenticated bytes.
    pub bytes: Vec<u8>,
    /// Original occurrence.
    pub occurred_at: String,
    /// Original subject and pins.
    pub scope: Scope,
    /// Authorized reason.
    pub reason: Coordinate,
    /// Verified replacement, or withdrawal for M02.
    pub successor: Option<Coordinate>,
}

/// Independently resolved original readbacks, supplied by the owning services.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub enum Peer {
    /// Actual retirement source.
    Retirement(Box<RetirementSource>),
    /// M68 original admission, current duty, deadline and winning expiry fence.
    Expiry(Box<Duty>, Coordinate, Coordinate, Box<Deadline>, Coordinate),
    /// Scheduler E248 and M68 registration at the same current duty revision.
    Scheduled(Box<Watch>, Box<Watch>),
    /// Legacy M71 workflow and gate record. Retained for v1 history decoding.
    Workflow(
        Coordinate,
        Box<Scope>,
        Coordinate,
        Coordinate,
        EventId,
        Reference,
    ),
    /// M71 workflow and gate joined to an independently enrolled invocation.
    WorkflowBound(
        Coordinate,
        Box<Scope>,
        Coordinate,
        Coordinate,
        EventId,
        Reference,
        String,
        String,
    ),
    /// Fenced M71 assurance with the exact immutable E284 admission receipt.
    WorkflowAssured(
        Coordinate,
        Box<Scope>,
        Coordinate,
        Coordinate,
        EventId,
        Reference,
        String,
        String,
        String,
        Box<WorkflowAdmission>,
    ),
}

/// Complete token-free original M71 E284 receipt retained with M70 evidence.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct WorkflowAdmission {
    /// Exact E284 event id.
    pub id: String,
    /// Persisted Flow event kind.
    pub kind: String,
    /// Event issuer.
    pub issuer: String,
    /// Declared M71 event kind.
    pub event_kind: String,
    /// Original schema version.
    pub schema_version: String,
    /// Persisted hash.
    pub hash: String,
    /// Workflow run subject id.
    pub subject_id: String,
    /// Workflow run subject revision.
    pub subject_revision: u64,
    /// Optional Board case revision.
    pub case_revision: Option<String>,
    /// Optional Board assignment epoch.
    pub assignment_epoch: Option<u64>,
    /// M71 invocation correlation identity.
    pub correlation_id: String,
    /// Effect intent event kind.
    pub effect_intent_kind: String,
    /// Effect intent issuer.
    pub effect_intent_issuer: String,
    /// Effect intent event id.
    pub effect_intent_id: String,
    /// Workflow definition identity.
    pub definition_id: String,
    /// Pinned workflow definition hash.
    pub definition_hash: String,
    /// Exact canonical E284 bytes from the owner.
    pub canonical_bytes: Vec<u8>,
}

/// Independently enrolled M70-to-M71 binding for one plan, subject and method.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct WorkflowEnrollment {
    /// Exact owning plan.
    pub plan: Coordinate,
    /// Exact protected assessment scope.
    pub scope: Box<Scope>,
    /// Method whose evidence the assessment accepts.
    pub method: Coordinate,
    /// Exact M71 invocation authorized for this assessment.
    pub invocation: String,
    /// Exact workflow definition identity selected by enrollment.
    pub definition_id: String,
    /// Pinned M71 workflow definition hash.
    pub definition_hash: String,
}

/// Independently read owner originals.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Observation {
    /// Exact attributable observation.
    Source(EventId, Reference),
    /// One-shot expiry, duty revision, clock and deadline.
    Expired(Box<Duty>, Coordinate, Coordinate, Box<Deadline>),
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
    /// Independent owner projection for the observed event.
    pub peer: Option<Peer>,
    /// Sample taken under the writer's protected commit comparison.
    pub committed_at: Option<(Reference, String)>,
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
    pub(crate) agreement_deadline: Option<Deadline>,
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
    pub(crate) agreement_deadline: Option<Deadline>,
    pub(crate) handoffs: Vec<Duty>,
    pub(crate) settlement_requests: Vec<FrozenRequest>,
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
