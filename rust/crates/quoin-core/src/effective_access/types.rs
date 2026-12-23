// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

use std::collections::BTreeMap;
use std::path::PathBuf;

use quoin_quire::paths::{
    Address, NotApplied, Observation, PathGap, PathQueryError, PathWitness, PolicyIdentity, QueryLimits,
    QueryMember, ReportStatus, Truncation, UtcTime, read_time,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// One point-in-time access question over a prepared snapshot corpus.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AccessRequest {
    /// Exact tenant identifier.
    pub scope: String,
    /// Time at which declarations are evaluated.
    #[serde(deserialize_with = "read_time")]
    pub as_of: UtcTime,
    /// Query direction and seed.
    pub query: AccessQuery,
    /// Bounds on each constituent Quire traversal. The report combines the
    /// witnesses and truncation from those traversals.
    #[serde(deserialize_with = "read_limits")]
    pub limits: QueryLimits,
    /// Optional request-scoped evaluations of opaque grant conditions.
    #[serde(default)]
    pub conditions: Vec<ConditionInput>,
}

/// Read a qualified address of a request.
///
/// # Errors
/// Refuses text that is no Quire address.
pub fn read_address<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Address, D::Error> {
    let text = String::deserialize(input)?;
    Address::parse(&text).ok_or_else(|| serde::de::Error::custom("invalid Quire qualified address"))
}

/// Read the three traversal limits of a request.
///
/// # Errors
/// Refuses an unknown or missing limit.
pub fn read_limits<'de, D: serde::Deserializer<'de>>(input: D) -> Result<QueryLimits, D::Error> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Limits {
        #[serde(rename = "max_depth")]
        depth: usize,
        #[serde(rename = "max_paths")]
        paths: usize,
        #[serde(rename = "max_work")]
        work: usize,
    }
    let limits = Limits::deserialize(input)?;
    Ok(QueryLimits {
        max_depth: limits.depth,
        max_paths: limits.paths,
        max_work: limits.work,
    })
}

/// The access population or administrative question to evaluate.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum AccessQuery {
    /// Which resources can this subject access?
    FromPrincipal {
        /// Qualified principal or group.
        #[serde(deserialize_with = "read_address")]
        principal: Address,
    },
    /// Which subjects can access this resource?
    ToResource {
        /// Qualified Security asset.
        #[serde(deserialize_with = "read_address")]
        resource: Address,
    },
    /// Who can perform this action on this target?
    Administrators {
        /// Qualified grant, access group or governance policy.
        #[serde(deserialize_with = "read_address")]
        target: Address,
        /// Specific delegated action being evaluated.
        action: AdministrativeAction,
    },
}

/// The administrative actions declared by Governance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdministrativeAction {
    /// Create a grant.
    IssueGrant,
    /// Revoke a grant.
    RevokeGrant,
    /// Approve a grant.
    ApproveGrant,
    /// Review a grant.
    ReviewGrant,
    /// Alter membership of a group.
    MaintainMembership,
    /// Edit a governance policy.
    EditPolicy,
}

impl AdministrativeAction {
    /// The Governance record token for the action.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::IssueGrant => "issue_grant",
            Self::RevokeGrant => "revoke_grant",
            Self::ApproveGrant => "approve_grant",
            Self::ReviewGrant => "review_grant",
            Self::MaintainMembership => "maintain_membership",
            Self::EditPolicy => "edit_policy",
        }
    }
}

/// An external condition decision scoped to an exact grant and condition text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConditionInput {
    /// The exact grant whose condition was evaluated.
    #[serde(deserialize_with = "read_address")]
    pub grant: Address,
    /// Unmodified condition text.
    pub condition: String,
    /// Whether the condition holds for the current request.
    pub satisfied: bool,
}

/// Computed decision for one principal, target and action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    /// An applicable allowance with complete decision inputs.
    Allow,
    /// An applicable denial or a complete absence of applicable grants.
    Deny,
    /// Evidence does not determine an answer.
    Unknown,
}

/// Disposition of an individual declaration path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CandidateOutcome {
    /// The path contributes an allowance.
    Allow,
    /// The path contributes an explicit denial.
    Deny,
    /// The path has missing or unsupported decision inputs.
    Unknown,
    /// Known inputs rule this path out.
    Inapplicable,
}

/// A decision input or condition that affected a candidate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    /// A tenant-scoped node belongs to another tenant.
    TenantMismatch,
    /// A required tenant could not be established.
    UnverifiedTenant,
    /// The path starts after the queried instant.
    NotYetActive,
    /// The path's exclusive end was reached.
    Expired,
    /// The path's revocation was reached.
    Revoked,
    /// Required validity or revocation information was unreadable.
    InvalidTime,
    /// A different asset is in scope.
    ScopeMismatch,
    /// The scope could not be proven from supporting paths.
    UnverifiedScope,
    /// The authored decision could not be read.
    InvalidDecision,
    /// A grant has the wrong number of recipients or conferred permissions.
    InvalidGrant,
    /// A typed permission has a malformed verb or resource declaration.
    InvalidPermission,
    /// No matching opaque-condition evaluation was supplied.
    UnsupportedCondition,
    /// The supplied evaluation made the path inapplicable.
    ConditionFalse,
    /// The record's approval pair could not be verified.
    UnverifiedApproval,
    /// The administrative action was missing or malformed.
    InvalidAdministrativeAction,
    /// The delegation's source assignment could not be established.
    UnverifiedDelegationSource,
}

/// The exact located witness and its own applicability.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Candidate {
    /// Quire's original path, including evidence retained by Quire.
    pub path: PathWitness,
    /// Disposition of this witness before aggregation.
    pub outcome: CandidateOutcome,
    /// Inputs that ruled the path out or prevented a decision.
    pub reasons: Vec<Reason>,
    /// Supplied evaluation of this grant's authored condition, if present.
    pub condition: Option<bool>,
}

/// One operational or administrative action.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum Action {
    /// Security permission verb.
    Operational(String),
    /// A reached permission has no usable action verb.
    Unspecified,
    /// Governance delegation action.
    Administrative(AdministrativeAction),
}

/// A scoped effective decision and all of its candidate paths.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AccessDecision {
    /// Qualified subject address.
    pub principal: Address,
    /// Qualified resource or administration target.
    pub target: Address,
    /// Exact action evaluated.
    pub action: Action,
    /// Aggregate decision.
    pub decision: Decision,
    /// Independent declaration paths returned by Quire.
    pub candidates: Vec<Candidate>,
}

/// Decision fields read from one source artifact.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DecisionInput {
    /// Source member's revision.
    pub revision: String,
    /// Repository-relative location.
    pub path: PathBuf,
    /// Module record kind.
    pub kind: String,
    /// Original policy fields, retaining invalid values when relevant.
    pub fields: BTreeMap<String, Value>,
}

/// Reusable point-in-time access evaluation.
#[derive(Debug, Clone, Serialize)]
pub struct AccessReport {
    /// Report schema identity.
    pub schema: &'static str,
    /// Original typed evaluation request.
    pub request: AccessRequest,
    /// Module path policy used to resolve declarations.
    pub policy: PolicyIdentity,
    /// Snapshot premises with effective coverage.
    pub members: Vec<QueryMember>,
    /// The stated observation of each snapshot, by repository.
    pub observations: BTreeMap<String, Observation>,
    /// Explicit scoped decisions for located candidates.
    pub decisions: Vec<AccessDecision>,
    /// Decision for unlisted combinations within this query.
    pub absence: Decision,
    /// Exact paths for scope, approvals and delegation source, keyed by origin.
    pub supporting_paths: BTreeMap<Address, Vec<PathWitness>>,
    /// Decision fields and their locations, keyed by qualified identity.
    pub inputs: BTreeMap<Address, DecisionInput>,
    /// Quire source and traversal gaps.
    pub gaps: Vec<PathGap>,
    /// What the sources say and the answer does not use. It changes no decision.
    pub not_applied: Vec<NotApplied>,
    /// Quire traversal limits that suppressed work.
    pub truncation: Vec<Truncation>,
    /// Whether the path search was exhaustive and free of source gaps.
    pub status: ReportStatus,
}

/// An invalid access request or a fatal failure of the structural query.
#[derive(Debug, thiserror::Error)]
pub enum AccessError {
    /// The request has an invalid parameter.
    #[error("invalid_access_request: {0}")]
    InvalidRequest(&'static str),
    /// Quire declined the request or loaded module policy.
    #[error(transparent)]
    Paths(#[from] PathQueryError),
}
