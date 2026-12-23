// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use ix_trace_rs::implements;
use quoin_quire::paths::{
    Address, PathGap, PathQueryError, PathWitness, PolicyIdentity, QueryLimits, QueryMember,
    ReportStatus, Truncation, UtcTime,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::effective_access::{AccessError, AccessReport, ConditionInput};

/// Point-in-time lineage query over a prepared snapshot corpus.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LineageRequest {
    /// Exact access tenant and Quire query scope.
    pub scope: String,
    /// Time for structural and access evaluation.
    #[serde(deserialize_with = "read_time")]
    pub as_of: UtcTime,
    /// Qualified field, location, or sink, depending on direction.
    #[serde(deserialize_with = "read_address")]
    pub seed: Address,
    /// The direction in which to follow field mappings.
    pub direction: LineageDirection,
    /// Bounds on branch depth, retained paths, and traversal work.
    pub limits: LineageLimits,
    /// Explicit joins from architectural destinations to access resources.
    #[serde(default)]
    pub destinations: Vec<DestinationBinding>,
    /// Request-scoped evaluations of opaque grant conditions.
    #[serde(default)]
    pub conditions: Vec<ConditionInput>,
}

/// Bounds for one lineage evaluation.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LineageLimits {
    /// Maximum field mappings per branch, in the range 0–64.
    pub max_depth: usize,
    /// Maximum retained branches and per-traversal native paths, in the range 1–10,000.
    pub max_paths: usize,
    /// Maximum branch expansions and per-traversal native work, in the range 1–100,000.
    pub max_work: usize,
}

impl LineageLimits {
    pub(super) fn quire(self) -> QueryLimits {
        QueryLimits {
            max_depth: self.max_depth.saturating_mul(2).clamp(3, 64),
            max_paths: self.max_paths,
            max_work: self.max_work,
        }
    }
}

/// Traversal direction relative to the requested seed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LineageDirection {
    /// Trace toward copies and other downstream destinations.
    Downstream,
    /// Trace back toward origins.
    Upstream,
}

/// Request-supplied binding from a destination to the asset and action that govern access.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DestinationBinding {
    /// Qualified architectural location or sink.
    #[serde(deserialize_with = "read_address")]
    pub destination: Address,
    /// Exact qualified Security asset.
    #[serde(deserialize_with = "read_address")]
    pub asset: Address,
    /// Exact operational permission verb to compare.
    pub action: String,
}

fn read_time<'de, D: serde::Deserializer<'de>>(input: D) -> Result<UtcTime, D::Error> {
    let value = String::deserialize(input)?;
    UtcTime::parse(&value).ok_or_else(|| serde::de::Error::custom("invalid Quire UTC time"))
}

fn read_address<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Address, D::Error> {
    let value = String::deserialize(input)?;
    Address::parse(&value)
        .ok_or_else(|| serde::de::Error::custom("invalid Quire qualified address"))
}

/// Reusable report of declared lineage and its access decisions.
#[derive(Debug, Serialize)]
pub struct LineageReport {
    /// Report schema identity.
    pub schema: &'static str,
    /// Original typed request.
    pub request: LineageRequest,
    /// Structural module policy.
    pub policy: PolicyIdentity,
    /// Quire's effective source coverage.
    pub members: Vec<QueryMember>,
    /// Located witnesses attaching a location or recipient seed to fields.
    pub seed_paths: Vec<PathWitness>,
    /// Branches in source-to-destination order.
    pub paths: Vec<LineagePath>,
    /// Original native one-step context paths, keyed by starting occurrence.
    pub context: BTreeMap<Address, Vec<PathWitness>>,
    /// Located, allowlisted declaration fields.
    pub records: BTreeMap<Address, Declaration>,
    /// Security controls protecting reached records, keyed by protected address.
    pub controls: BTreeMap<Address, Vec<Address>>,
    /// Destination declaration and effective access outcomes.
    pub destinations: BTreeMap<Address, DestinationAccess>,
    /// Native Quire source and path gaps.
    pub path_gaps: BTreeSet<PathGap>,
    /// Domain gaps found while interpreting the declarations.
    pub gaps: BTreeSet<LineageGap>,
    /// Bounds that suppressed structural work or results.
    pub truncation: BTreeSet<Truncation>,
    /// Completeness of the combined result.
    pub status: ReportStatus,
}

/// One branch with its classes evaluated in authored flow order.
#[derive(Debug, Serialize)]
pub struct LineagePath {
    /// Earliest field in the returned branch.
    pub source: FieldState,
    /// Mapping hops ordered toward the destination.
    pub hops: Vec<LineageHop>,
    /// Branch ending, in the requested search direction.
    pub end: BranchEnd,
}

/// Why branch expansion ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BranchEnd {
    /// No further complete mapping was found in this direction.
    Terminal,
    /// The last attempted transition in query order revisited a field.
    Cycle,
    /// A caller-supplied limit suppressed further traversal.
    Bound,
}

/// Class assignments active at a field on one particular branch.
#[derive(Debug, Serialize)]
pub struct FieldState {
    /// Exact field occurrence.
    pub field: Address,
    /// Active field classification identities, with authored records in the report.
    pub classifications: BTreeSet<Address>,
}

/// One complete mapping with the original endpoint occurrences.
#[derive(Debug, Serialize)]
pub struct LineageHop {
    /// Mapping declaration.
    pub mapping: Address,
    /// Exact authored mapping-to-source witness.
    pub maps_from: PathWitness,
    /// Exact authored mapping-to-target witness.
    pub maps_to: PathWitness,
    /// Classification decisions used to substitute source classes at this hop.
    pub substitutions: BTreeMap<Address, Address>,
    /// Target field and its active branch classes.
    pub target: FieldState,
}

/// Source location and selected fields of a declaration used by the report.
#[derive(Debug, Serialize)]
pub struct Declaration {
    /// Repository-relative source file.
    pub path: PathBuf,
    /// Source snapshot revision.
    pub revision: String,
    /// Module artifact or object kind.
    pub kind: String,
    /// Selected declaration premises, retaining supplied values.
    pub fields: BTreeMap<String, Value>,
}

/// Status of the structural destination comparison.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DeclarationStatus {
    /// The trace reaches this destination.
    Declared,
    /// Complete structural evidence contains no route to it.
    Absent,
    /// Incomplete structural evidence cannot establish absence.
    Unknown,
}

/// Compared architectural flow and effective access for a destination.
#[derive(Debug, Serialize)]
pub struct DestinationAccess {
    /// Structural declaration verdict.
    pub declaration: DeclarationStatus,
    /// Access evidence for the explicit resource binding, when available.
    pub access: Option<AccessReport>,
    /// Allowances for the bound action on an absent destination.
    pub allowed_without_declared_path: Vec<Address>,
}

/// A gap within an otherwise renderable lineage report.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct LineageGap {
    /// Typed reason the report lacks evidence.
    pub code: LineageGapCode,
    /// Responsible declaration or affected destination.
    pub address: Address,
}

/// Domain gap classifications.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LineageGapCode {
    /// A seed was unavailable or no usable field was attached to it.
    MissingSeedField,
    /// A mapping lacks exactly one source and exactly one target.
    IncompleteMapping,
    /// A mapping kind or transformation operation is absent or malformed.
    IncompleteTransform,
    /// A field lacks exactly one resolved location.
    MissingLocation,
    /// No classification is known at this point on a branch.
    UnclassifiedBranch,
    /// An in-scope connection has no usable mapping declaration.
    MissingConnectionMapping,
    /// A classification substitution cannot be established for this mapping.
    UnresolvedReclassification,
    /// A destination has no explicit binding to an access resource.
    MissingAccessBinding,
    /// An explicit binding endpoint did not resolve in an incomplete snapshot.
    UnresolvedDestinationBinding,
}

impl LineageGapCode {
    /// Whether a route to a destination can be missing because of the gap.
    #[must_use]
    pub const fn hides_a_destination(self) -> bool {
        match self {
            Self::MissingSeedField
            | Self::IncompleteMapping
            | Self::MissingLocation
            | Self::MissingConnectionMapping => true,
            Self::IncompleteTransform
            | Self::UnclassifiedBranch
            | Self::UnresolvedReclassification
            | Self::MissingAccessBinding
            | Self::UnresolvedDestinationBinding => false,
        }
    }
}

/// Whether a trace that met these gaps found every declared destination, so that
/// one it does not name is not declared. No other place states this rule.
#[implements("FR-269-AC-5", "FR-293-AC-6")]
pub(super) fn found_every_destination(
    path_gaps: &BTreeSet<PathGap>,
    truncation: &BTreeSet<Truncation>,
    gaps: &BTreeSet<LineageGap>,
) -> bool {
    path_gaps.is_empty()
        && truncation.is_empty()
        && !gaps.iter().any(|gap| gap.code.hides_a_destination())
}

impl LineageReport {
    /// Whether the trace found every declared destination.
    #[must_use]
    pub fn reaches_every_destination(&self) -> bool {
        found_every_destination(&self.path_gaps, &self.truncation, &self.gaps)
    }
}

/// Fatal refusal during lineage evaluation.
#[derive(Debug, thiserror::Error)]
pub enum LineageError {
    /// The caller supplied an invalid lineage parameter.
    #[error("invalid_lineage_request: {0}")]
    InvalidRequest(&'static str),
    /// Quire refused the request, source, or module policy.
    #[error(transparent)]
    Paths(#[from] PathQueryError),
    /// The FR-268 evaluator refused a destination query.
    #[error(transparent)]
    Access(#[from] AccessError),
}
