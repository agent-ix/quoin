// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub(crate) const QUOIN: &str = "ix://agent-ix/quoin";
pub(crate) const BOARD: &str = "ix://agent-ix/ix-board";
pub(crate) const MODEL: &str = "faf0023b37873efcadceea966a929a14c99ae77c";
pub(crate) const MODEL_SHA256: &str =
    "ab13efe2e388de630aebcbad19a235f648e9ed20a6fc9a53f986f5c2505f7c43";
pub(crate) const COMMON: &str = "ix://agent-ix/dev-team/FR-020";
pub(crate) const COMMON_REVISION: &str = "aba3ce767b18eb268c1bbbb18876d9297d0da7a9";
pub(crate) const MACHINE: &str = include_str!("../../../../../../spec/machines/design-approval.md");

/// An original logical JSON object with its owner codec still intact.
pub type Object = serde_json::Map<String, serde_json::Value>;

#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(deny_unknown_fields)]
/// Stable original identity, qualified by the issuing authority.
pub struct EventId {
    /// Exact issuing authority.
    pub issuer: String,
    /// UUID issued for the original event.
    pub event_id: String,
}

#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(deny_unknown_fields)]
/// A specification identity within its owning repository.
pub struct SpecRef {
    /// Owning repository identity.
    pub repository: String,
    /// Stable specification ID within the repository.
    pub specification_id: String,
}

#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(deny_unknown_fields)]
/// Immutable revision of a fully qualified specification.
pub struct Revision {
    /// Fully qualified specification identity.
    pub specification: SpecRef,
    /// Exact immutable revision coordinate.
    pub revision: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
/// Original principal identified by its own issuer.
pub struct Principal {
    /// Exact issuing authority.
    pub issuer: String,
    /// Stable identity under the original issuing authority.
    pub id: String,
}

pub use ix_factory_contracts::identity::{
    QualifiedRef as Reference, SubjectRevision as Coordinate,
};

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Occurrence {
    pub(crate) clock: Reference,
    pub(crate) timestamp: String,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Role {
    SpecSteward,
    Planner,
    Designer,
    Reviewer,
    FindingReader,
    Owner,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) enum Kind {
    E015,
    E016,
    E017,
    E018,
    E019,
    E020,
    E191,
    E192,
    E194,
    E322,
    E331,
    #[serde(rename = "M02-OwnerApprovalRequested")]
    ApprovalRequested,
    #[serde(rename = "M02-OwnerRetirementRequested")]
    RetirementRequested,
    #[serde(rename = "M02-RetirementPrepared")]
    RetirementPrepared,
    #[serde(rename = "M04-ReadinessEvaluationRequested")]
    ReadinessEvaluationRequested,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Envelope<T, K = Kind, R = Role, S = SpecRef, V = Revision> {
    pub(crate) event_id: EventId,
    pub(crate) event_kind: K,
    pub(crate) schema_version: String,
    pub(crate) producer: R,
    pub(crate) producer_identity: Principal,
    pub(crate) subject_kind: String,
    pub(crate) subject_id: S,
    pub(crate) subject_revision: V,
    pub(crate) occurred_at: Occurrence,
    pub(crate) observed_at: String,
    pub(crate) authority_reference: Coordinate,
    pub(crate) model_revision: Coordinate,
    pub(crate) correlation_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) causation_event_id: Option<EventId>,
    pub(crate) evidence_references: Vec<Reference>,
    pub(crate) program_revision: Coordinate,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) case_revision: Option<Coordinate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) assignment_epoch: Option<Coordinate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) session_generation: Option<Coordinate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) provider_generation: Option<Coordinate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) effect_intent_id: Option<Reference>,
    pub(crate) payload: T,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RequirementRef {
    pub(crate) specification: SpecRef,
    pub(crate) id: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Reason {
    pub(crate) code: String,
    pub(crate) detail: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Retirement {
    Successor(SpecRef),
    Withdrawn(Reason),
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
/// An original Board finding identity and its unchanged body.
pub struct Finding {
    /// Stable identity under the original issuing authority.
    pub id: Reference,
    /// Unchanged original owner record body.
    pub record: Object,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
/// Current exact-head Board assessment and ordered review members.
pub struct Review {
    /// Stable identity under the original issuing authority.
    pub id: String,
    /// Original E191 identity.
    pub original: EventId,
    /// Exact immutable revision coordinate.
    pub revision: Revision,
    /// Exact assigned reviewer who supplied the assessment.
    pub reviewer: Principal,
    /// Original review methods in owner order.
    pub methods: Vec<Object>,
    /// Original findings in owner order.
    pub findings: Vec<Finding>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Changes {
    pub(crate) review: Review,
    pub(crate) projected: EventId,
    pub(crate) requested: EventId,
    pub(crate) required: Vec<Finding>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Prepared {
    pub(crate) owner_retirement_request_id: String,
    pub(crate) retirement_receipt_id: String,
    pub(crate) retirement_event_identity: EventId,
    pub(crate) revision: Revision,
    pub(crate) disposition: Retirement,
    pub(crate) occurred_at: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
/// Current M04 case with exact governing plan and case revisions.
pub struct ReadyCase {
    /// Original case identity.
    pub case: Reference,
    /// Current immutable case revision.
    pub case_revision: Coordinate,
    /// Exact current governing plan revision.
    pub governing_plan_revision: Coordinate,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Declaration {
    pub(crate) occurred_at: String,
    pub(crate) specification: SpecRef,
    pub(crate) revision: Revision,
    pub(crate) requirements: Vec<RequirementRef>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Submission {
    pub(crate) occurred_at: String,
    pub(crate) design_revision: Revision,
    pub(crate) machines: Vec<String>,
    pub(crate) contracts: Vec<SpecRef>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Started {
    pub(crate) occurred_at: String,
    pub(crate) specification_revision: Revision,
    pub(crate) designer: Principal,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Withdrawal {
    pub(crate) occurred_at: String,
    pub(crate) revision: Revision,
    pub(crate) reason: Reason,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ApprovalRequest {
    pub(crate) occurred_at: String,
    pub(crate) owner_approval_request_id: String,
    pub(crate) specification_revision: Revision,
    pub(crate) requested_by: Principal,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RetirementRequest {
    pub(crate) occurred_at: String,
    pub(crate) owner_retirement_request_id: String,
    pub(crate) revision: Revision,
    pub(crate) disposition: Retirement,
    pub(crate) requested_by: Principal,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Input {
    Declaration(Declaration),
    Submission(Submission),
    Start(Started),
    Withdrawal(Withdrawal),
    Approval(ApprovalRequest),
    Retirement(RetirementRequest),
    Prepared(Prepared),
    Review,
    SelfReview,
    Finding,
    Verification,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) enum Phase {
    Draft,
    Specified,
    UnderDesign,
    UnderReview,
    ChangesRequested,
    Approved,
    Superseded,
    Withdrawn,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RevisionState {
    pub(crate) revision: Revision,
    pub(crate) version: u64,
    pub(crate) phase: Phase,
    pub(crate) authors: Vec<Principal>,
    pub(crate) declaration: Option<EventId>,
    pub(crate) requirements: Vec<RequirementRef>,
    pub(crate) submission: Option<EventId>,
    pub(crate) review: Option<Review>,
    pub(crate) projected_review: Option<EventId>,
    pub(crate) changes: Option<Changes>,
    pub(crate) resubmission: Option<EventId>,
    pub(crate) preparation: Option<Prepared>,
    pub(crate) governing_event: Option<EventId>,
    pub(crate) retirement: Option<EventId>,
}

impl RevisionState {
    pub(crate) const fn draft(revision: Revision, authors: Vec<Principal>) -> Self {
        Self {
            revision,
            version: 0,
            phase: Phase::Draft,
            authors,
            declaration: None,
            requirements: Vec::new(),
            submission: None,
            review: None,
            projected_review: None,
            changes: None,
            resubmission: None,
            preparation: None,
            governing_event: None,
            retirement: None,
        }
    }
}

pub(crate) fn exact_nonempty<T: Ord>(items: impl IntoIterator<Item = T>) -> bool {
    let mut seen = BTreeSet::new();
    items.into_iter().all(|item| seen.insert(item)) && !seen.is_empty()
}
pub(crate) fn token(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 256
        && value.trim() == value
        && !value.chars().any(char::is_control)
}

pub(crate) fn uuid(value: &str) -> bool {
    uuid::Uuid::parse_str(value)
        .is_ok_and(|uuid| !uuid.is_nil() && uuid.hyphenated().to_string() == value)
}

pub(crate) fn event_identity(value: &EventId) -> bool {
    token(&value.issuer) && uuid(&value.event_id)
}

pub(crate) fn reference(value: &Reference) -> bool {
    token(&value.kind) && token(&value.issuer) && token(&value.issued_id)
}

pub(crate) fn coordinate(value: &Coordinate) -> bool {
    reference(&value.subject) && token(&value.revision)
}

pub(crate) fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
