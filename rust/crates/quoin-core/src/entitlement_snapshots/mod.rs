// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! FR-270 dated entitlement import, effective access and comparison evidence.

mod account_state;
mod drift;
mod history;
mod projection;
mod wire;

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;
use quoin_quire::paths::{Address, Corpus, Coverage, LoadError, UtcTime};
use quoin_quire::{ModuleSelection, ScopeRoot};
use serde::Serialize;

use crate::effective_access::{AccessError, AccessReport, AccessRequest, ConditionInput, evaluate};
use crate::protocol::Diagnostic;

pub use account_state::AccountRestriction;
pub use drift::{
    AccessChange, AccessDelta, AccessKey, BindingChange, Evaluated, Finding, LeftOut, RowChange,
    RowDelta, RowValue, UnjudgedAccess, UnjudgedReason,
};
pub use history::{History, Ingestion, SourceEvidence};
pub use projection::{MembershipOrigin, RowOrigin};
pub use wire::{
    Account, AccountKind, AccountStatus, AssetBinding, Completeness, EXPORT_SCHEMA, Grant,
    GrantEffect, Membership, SchemaVersion, Snapshot, Source, SourceKind,
};

/// The v1 release evidence report schema.
pub const DRIFT_REPORT_SCHEMA: &str =
    include_str!("../../schemas/entitlement-drift-v1.schema.json");

/// Invalid snapshot evidence or failure to reconstruct the module-backed corpus.
#[derive(Debug, thiserror::Error)]
pub enum SnapshotError {
    /// Invalid export identity, chronology or row kind combination.
    #[error("invalid_entitlement_export: {0}")]
    InvalidExport(String),
    /// Invalid entitlement interval or duplicate row key.
    #[error("invalid_entitlement_rows: {0}")]
    InvalidRows(String),
    /// A producer reused the same stable ID for different evidence.
    #[error("conflicting_entitlement_export: {0}")]
    ConflictingExport(String),
    /// Two exports claim the same observation and capture instants.
    #[error("conflicting_entitlement_observation: {0}")]
    ConflictingObservation(String),
    /// The historical query cannot be evaluated as requested.
    #[error("invalid_entitlement_query: {0}")]
    InvalidQuery(&'static str),
    /// The request omitted a directory whose evidence belongs to this tenant.
    #[error(
        "omitted_entitlement_directory: export {export_id} of {origin} is not of one of the sources: \
         add the source to `sources`"
    )]
    OmittedDirectory {
        /// The supplied export.
        export_id: String,
        /// Its source.
        origin: Source,
    },
    /// An application export belongs to a source that the request does not name.
    #[error(
        "unlisted_entitlement_source: export {export_id} of {origin} is not of one of the sources: \
         add the source to `sources`"
    )]
    UnlistedSource {
        /// The supplied export.
        export_id: String,
        /// Its source.
        origin: Source,
    },
    /// An export belongs to another tenant than the evaluated one.
    #[error(
        "foreign_entitlement_export: export {export_id} of {origin} is of tenant {tenant}: \
         use one request for each tenant"
    )]
    ForeignTenant {
        /// The supplied export.
        export_id: String,
        /// Its source.
        origin: Source,
        /// Its tenant.
        tenant: String,
    },
    /// One of the two asset references does not resolve in the relevant tenant.
    #[error("invalid_entitlement_asset_binding: {0:?}")]
    InvalidBinding(AssetBinding),
    /// Two observations disagree on one asset binding at the same point.
    #[error("conflicting_entitlement_asset_binding: {0:?}")]
    ConflictingBinding(AssetBinding),
    /// The subject cannot be classified as both group and principal.
    #[error("conflicting_entitlement_subject: {0}")]
    SubjectConflict(Address),
    /// A customer address overlaps the generated projection namespace.
    #[error("reserved_entitlement_address: {0}")]
    ReservedAddress(Address),
    /// The generated record did not have a valid Quire identity.
    #[error("invalid_entitlement_projection")]
    InvalidProjection,
    /// A normalized record could not be encoded for evaluation.
    #[error("entitlement_projection_encoding: {0}")]
    Encoding(#[from] serde_json::Error),
    /// The module-backed configured corpus could not load.
    #[error(transparent)]
    Corpus(#[from] LoadError),
    /// The effective access engine could not evaluate the selected scope.
    #[error(transparent)]
    Access(#[from] AccessError),
}

/// Earlier approved and observed evidence to compare with the current point.
#[derive(Clone, Copy)]
pub struct PreviousPoint<'inputs> {
    /// Earlier evaluation instant.
    pub as_of: &'inputs UtcTime,
    /// Latest capture eligible for the earlier point.
    pub known_at: &'inputs UtcTime,
    /// Earlier approved declarations. Without them, the current ones serve this point,
    /// and no path is closed because a group is of another tenant.
    pub approved: Option<&'inputs Corpus>,
    /// Condition decisions for the earlier instant.
    pub conditions: &'inputs [ConditionInput],
}

/// Inputs common to a historical query and its optional earlier point.
#[derive(Clone, Copy)]
pub struct Comparison<'inputs> {
    /// Published module roots or another explicitly selected module set.
    pub modules: &'inputs ModuleSelection,
    /// Scope for loading the configured projection.
    pub scope: &'inputs ScopeRoot,
    /// Expected sources in the tenant.
    pub sources: &'inputs [Source],
    /// Current FR-268 query.
    pub evaluation: &'inputs AccessRequest,
    /// Latest capture eligible for the current point.
    pub known_at: &'inputs UtcTime,
    /// Current approved declarations.
    pub approved: &'inputs Corpus,
    /// Optional earlier point for comparison.
    pub previous: Option<PreviousPoint<'inputs>>,
}

/// Access evidence at one historical point, retaining the source inputs.
#[derive(Debug, Serialize)]
pub struct PointReport<'history> {
    /// Latest capture considered for this evaluation.
    pub known_at: UtcTime,
    /// Authorities, coverage and original selected exports.
    pub sources: Vec<SourceEvidence<'history>>,
    /// Inventory identity to Security asset pairings.
    pub bindings: Vec<AssetBinding>,
    /// FR-268 result on approved policy and grants.
    pub approved: AccessReport,
    /// Configured FR-268 paths and decisions adjusted for observed account restrictions.
    pub configured: AccessReport,
    /// Maps generated grant addresses in configured witnesses to observed rows.
    pub grant_origins: BTreeMap<Address, RowOrigin>,
    /// Maps configured membership edges to their observed rows.
    pub membership_origins: Vec<MembershipOrigin>,
    /// Qualified principals whose directory evidence establishes or suggests disablement.
    pub account_restrictions: BTreeMap<Address, AccountRestriction>,
    /// Findings from the observed configuration, compared with approval.
    pub findings: Vec<Finding>,
    #[serde(skip)]
    adjusted_allowances: BTreeSet<AccessKey>,
}

/// Point-in-time report or comparison for release and access reviews.
#[derive(Debug, Serialize)]
pub struct DriftReport<'history> {
    /// Version of the reusable result.
    pub schema: &'static str,
    /// Requested effective time and cutoff.
    pub current: PointReport<'history>,
    /// Optional earlier effective time and cutoff.
    pub previous: Option<PointReport<'history>>,
    /// Differences in source records.
    pub row_changes: Vec<RowDelta<'history>>,
    /// Differences in configured access decisions.
    pub access_changes: Vec<AccessDelta>,
    /// Changed inventory-to-Security bindings.
    pub binding_changes: Vec<BindingChange>,
    /// The accesses for which the request lacks the approved declarations of the earlier point.
    pub unjudged_accesses: Vec<UnjudgedAccess>,
}

impl DriftReport<'_> {
    /// What a caller has to give so that the report can decide more.
    #[implements(
        "FR-270-AC-13",
        "FR-270-AC-14",
        "FR-270-AC-15",
        "FR-270-AC-18",
        "FR-270-AC-19"
    )]
    #[must_use]
    pub fn advice(&self) -> Vec<Diagnostic> {
        let mut advice = self.stopped_evaluations();
        advice.extend(self.uncovered_sources());
        let unjudged = self
            .unjudged_accesses
            .iter()
            .map(|UnjudgedAccess { access, reason }| {
                let AccessKey {
                    principal,
                    security_asset,
                    action,
                } = access;
                let message = match reason {
                    UnjudgedReason::LossUnproven => format!(
                        "it is not proven that {principal} lost {action} on {security_asset}. A \
                         grant can still give it through a group that is of another tenant in the \
                         current approved members, and nothing says of which tenant the group was \
                         at the previous point: give previous.approved_members"
                    ),
                    UnjudgedReason::PreviousAccessUnjudged => format!(
                        "it cannot be judged whether {principal} had {action} on {security_asset} \
                         at the previous point. The grant goes through a group that is of another \
                         tenant in the current approved members, and nothing says of which tenant \
                         the group was then: give previous.approved_members"
                    ),
                    UnjudgedReason::WithdrawalUnjudged => format!(
                        "it cannot be judged whether the approval for {principal} to {action} on \
                         {security_asset} was withdrawn. The current approved members do not cover \
                         the previous point: give previous.approved_members"
                    ),
                };
                Diagnostic {
                    code: "earlier_approved_members_needed".to_owned(),
                    message,
                    context: BTreeMap::from([
                        ("principal".to_owned(), principal.to_string()),
                        ("security_asset".to_owned(), security_asset.to_string()),
                        ("action".to_owned(), action.clone()),
                    ]),
                }
            });
        advice.extend(unjudged);
        advice
    }

    fn uncovered_sources(&self) -> Vec<Diagnostic> {
        let points = [
            ("current", Some(&self.current)),
            ("previous", self.previous.as_ref()),
        ];
        let findings = points.into_iter().flat_map(|(name, point)| {
            let findings = point.into_iter().flat_map(|point| &point.findings);
            findings.map(move |finding| (name, finding))
        });
        findings
            .filter_map(|(point, finding)| {
                let Finding::SourceNotCovered {
                    source,
                    export_id,
                    coverage,
                } = finding
                else {
                    return None;
                };
                let export = export_id.as_deref().unwrap_or_default();
                let why = match coverage {
                    Coverage::Complete => return None,
                    Coverage::Partial => format!("its export {export} is partial"),
                    Coverage::Stale => format!("its export {export} is too old"),
                    Coverage::Unavailable => "the request has no export of it".to_owned(),
                };
                Some(Diagnostic {
                    code: "source_not_covered".to_owned(),
                    message: format!(
                        "the {point} point does not cover {source}: {why}, so an access that is \
                         missing there is not judged, and one beyond approval that stands there \
                         is widening_unproven"
                    ),
                    context: BTreeMap::from([
                        ("point".to_owned(), point.to_owned()),
                        ("source".to_owned(), source.source_authority.clone()),
                        ("coverage".to_owned(), coverage.as_str().to_owned()),
                    ]),
                })
            })
            .collect()
    }

    fn stopped_evaluations(&self) -> Vec<Diagnostic> {
        let points = [
            ("current", Some(&self.current)),
            ("previous", self.previous.as_ref()),
        ];
        let stops = points.into_iter().flat_map(|(name, point)| {
            let findings = point.into_iter().flat_map(|point| &point.findings);
            findings.filter_map(move |finding| match finding {
                Finding::EvaluationStopped { evaluation, limits } => {
                    Some((name, *evaluation, limits))
                }
                _ => None,
            })
        });
        stops
            .map(|(point, evaluation, limits)| {
                let evaluation = match evaluation {
                    Evaluated::Approved => "approved",
                    Evaluated::Configured => "configured",
                };
                let limits: Vec<_> = limits.iter().map(|limit| limit.as_str()).collect();
                let limits = limits.join(", ");
                Diagnostic {
                    code: "evaluation_stopped".to_owned(),
                    message: format!(
                        "the {evaluation} access of the {point} point is cut short at {limits}, so \
                         the findings do not cover every access: raise evaluation.limits"
                    ),
                    context: BTreeMap::from([
                        ("point".to_owned(), point.to_owned()),
                        ("evaluation".to_owned(), evaluation.to_owned()),
                        ("limits".to_owned(), limits),
                    ]),
                }
            })
            .collect()
    }
}

/// Evaluate and optionally compare local exports and approved declarations.
///
/// # Errors
/// Rejects unsequenced effective times, invalid queries, bindings or corpus
/// premises, and an export of another tenant or of a source not expected.
/// Coverage gaps remain in a successful evidence report, and a finding names
/// each export that the times of the current point leave out.
#[implements(
    "FR-270-AC-3",
    "FR-270-AC-4",
    "FR-270-AC-5",
    "FR-270-AC-6",
    "FR-270-AC-7",
    "FR-270-AC-8"
)]
pub fn compare<'history>(
    history: &'history History,
    request: &Comparison<'_>,
) -> Result<DriftReport<'history>, SnapshotError> {
    let mut kinds = request.sources.iter().map(|source| source.source_kind);
    if !kinds.any(|kind| kind == SourceKind::Directory) {
        return Err(SnapshotError::InvalidQuery(
            "the expected sources must include a directory",
        ));
    }
    history.require_used(&request.evaluation.scope, request.sources)?;
    let mut previous = request
        .previous
        .as_ref()
        .map(|previous| {
            if previous.as_of >= &request.evaluation.as_of {
                return Err(SnapshotError::InvalidQuery(
                    "previous effective time must be earlier",
                ));
            }
            let mut evaluation = request.evaluation.clone();
            evaluation.as_of = previous.as_of.clone();
            evaluation.conditions = previous.conditions.to_vec();
            point(
                history,
                request,
                &evaluation,
                previous.known_at,
                previous.approved.unwrap_or(request.approved),
            )
        })
        .transpose()?;
    let mut current = point(
        history,
        request,
        request.evaluation,
        request.known_at,
        request.approved,
    )?;
    let mut row_changes = Vec::new();
    let mut access_changes = Vec::new();
    let mut binding_changes = Vec::new();
    let mut unjudged_accesses = Vec::new();
    if let (Some(previous), Some(earlier)) = (&mut previous, &request.previous) {
        row_changes = drift::rows(previous, &current);
        binding_changes = drift::bindings(previous, &current);
        let rebound = drift::rebound_assets(&binding_changes);
        let open = drift::open_accesses(&current, earlier.approved, request.approved);
        access_changes = drift::decisions(previous, &current, &rebound, &open);
        drift::withdrawals(previous, &mut current, &rebound, &open);
        if earlier.approved.is_none() {
            unjudged_accesses = drift::unjudged(
                previous,
                &current,
                request.approved,
                earlier.as_of,
                &access_changes,
                &open,
            );
        }
        let late = history.left_out(&request.evaluation.scope, earlier.as_of, earlier.known_at);
        previous
            .findings
            .extend(late.into_iter().filter(drift::captured_late));
    }
    let evaluation = request.evaluation;
    let left_out = history.left_out(&evaluation.scope, &evaluation.as_of, request.known_at);
    current.findings.extend(left_out);
    Ok(DriftReport {
        schema: "quoin.entitlement-drift/v1",
        current,
        previous,
        row_changes,
        access_changes,
        binding_changes,
        unjudged_accesses,
    })
}

fn point<'history>(
    history: &'history History,
    request: &Comparison<'_>,
    evaluation: &AccessRequest,
    known_at: &UtcTime,
    approved: &Corpus,
) -> Result<PointReport<'history>, SnapshotError> {
    let sources = history.select(
        &evaluation.scope,
        request.sources,
        &evaluation.as_of,
        known_at,
    )?;
    let projection = projection::project(approved, &sources, evaluation)?;
    let configured = Corpus::from_documents(request.modules, request.scope, projection.documents)?;
    let mut configured_query = evaluation.clone();
    configured_query.conditions.clear();
    let mut access = evaluate(&configured, &configured_query)?;
    let account_restrictions = account_state::restrictions(&sources);
    let adjusted_allowances = account_state::apply(&mut access, &account_restrictions);
    let mut report = PointReport {
        known_at: known_at.clone(),
        sources,
        bindings: projection.bindings,
        approved: evaluate(approved, evaluation)?,
        configured: access,
        grant_origins: projection.grant_origins,
        membership_origins: projection.membership_origins,
        account_restrictions,
        findings: Vec::new(),
        adjusted_allowances,
    };
    report.findings = drift::findings(&report, &configured);
    Ok(report)
}
