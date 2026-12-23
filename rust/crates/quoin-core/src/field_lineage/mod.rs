// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Trace classified field occurrences and join destination access (FR-269).

mod classify;
mod context;
mod types;
mod walk;

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;
use quoin_quire::paths::{Address, Corpus, Coverage, ReportStatus};

use crate::effective_access::{AccessQuery, AccessRequest, Action, Decision, evaluate};

pub use types::{
    BranchEnd, Declaration, DeclarationStatus, DestinationAccess, DestinationBinding, FieldState,
    LineageDirection, LineageError, LineageGap, LineageGapCode, LineageHop, LineageLimits,
    LineagePath, LineageReport, LineageRequest,
};

use self::walk::{LOCATION, Walk};

/// Trace a declared field model over named snapshots, with access at every bound destination.
///
/// # Errors
/// Returns an invalid request or a fatal Quire path or access policy error.
#[implements(
    "FR-269-AC-1",
    "FR-269-AC-2",
    "FR-269-AC-3",
    "FR-269-AC-4",
    "FR-269-AC-5",
    "FR-269-AC-6"
)]
pub fn trace(corpus: &Corpus, request: &LineageRequest) -> Result<LineageReport, LineageError> {
    let bindings = validate(corpus, request)?;
    let mut walk = Walk::new(corpus, request);
    let (fields, seed_paths) = walk.seeds()?;
    let unresolved_bindings = validate_binding_sources(&mut walk, &bindings)?;
    let branches = walk.branches(fields)?;
    let reached = context::enrich(&mut walk, &branches)?;
    let paths = branches
        .into_iter()
        .map(|branch| classify::classify(&mut walk, branch))
        .collect();
    let (controls, control_gaps) = context::controls(&walk, &reached);
    let records = context::records(&walk, &seed_paths, &reached, &controls);
    let destinations = access(&mut walk, &reached, &bindings, &unresolved_bindings)?;
    // Added after the destinations: a hidden control changes no flow.
    walk.path_gaps.extend(control_gaps);
    let partial = !walk.path_gaps.is_empty()
        || !walk.gaps.is_empty()
        || !walk.truncation.is_empty()
        || destinations.values().any(|destination| {
            destination
                .access
                .as_ref()
                .is_some_and(|report| report.status == ReportStatus::Partial)
        });
    Ok(LineageReport {
        schema: "quoin.field-lineage/v1",
        request: request.clone(),
        policy: walk.policy,
        members: walk.members,
        observations: corpus.observations(),
        seed_paths,
        paths,
        context: walk.context,
        records,
        controls,
        destinations,
        path_gaps: walk.path_gaps,
        gaps: walk.gaps,
        truncation: walk.truncation,
        status: if partial {
            ReportStatus::Partial
        } else {
            ReportStatus::Complete
        },
    })
}

fn validate<'a>(
    corpus: &Corpus,
    request: &'a LineageRequest,
) -> Result<BTreeMap<Address, &'a DestinationBinding>, LineageError> {
    let limits = request.limits;
    if request.scope.trim().is_empty()
        || limits.max_depth > 64
        || !(1..=10_000).contains(&limits.max_paths)
        || !(1..=100_000).contains(&limits.max_work)
        || request.destinations.len() > limits.max_paths
    {
        return Err(LineageError::InvalidRequest(
            "invalid scope or query bounds",
        ));
    }
    if let Some(record) = corpus.record(&request.seed) {
        let kind = record.kind();
        if kind != Some("data_field")
            && (request.direction == LineageDirection::Downstream
                || !kind.is_some_and(|kind| LOCATION.contains(&kind)))
        {
            return Err(LineageError::InvalidRequest(
                "seed record type does not match direction",
            ));
        }
    }
    let mut bindings = BTreeMap::new();
    let members: BTreeSet<_> = corpus
        .members()
        .iter()
        .map(|member| member.repo.as_str())
        .collect();
    for item in &request.destinations {
        if item.action.trim().is_empty()
            || !members.contains(item.destination.repo())
            || !members.contains(item.asset.repo())
            || corpus
                .record(&item.destination)
                .is_some_and(|record| !record.kind().is_some_and(|kind| LOCATION.contains(&kind)))
            || corpus
                .record(&item.asset)
                .is_some_and(|record| record.kind() != Some("asset"))
            || bindings.insert(item.destination.clone(), item).is_some()
        {
            return Err(LineageError::InvalidRequest(
                "invalid or repeated destination binding",
            ));
        }
    }
    let mut conditions = BTreeSet::new();
    if request.conditions.iter().any(|condition| {
        condition.condition.trim().is_empty()
            || !conditions.insert((&condition.grant, condition.condition.as_str()))
    }) {
        return Err(LineageError::InvalidRequest(
            "empty or duplicate condition input",
        ));
    }
    Ok(bindings)
}

#[implements("FR-269-AC-5", "FR-269-AC-6")]
fn validate_binding_sources(
    walk: &mut Walk<'_>,
    bindings: &BTreeMap<Address, &DestinationBinding>,
) -> Result<BTreeSet<Address>, LineageError> {
    let mut unresolved = BTreeSet::new();
    for (destination, binding) in bindings {
        for address in [destination, &binding.asset] {
            if walk.corpus.record(address).is_some() {
                continue;
            }
            if walk.members.iter().any(|member| {
                member.repo == address.repo() && member.coverage == Coverage::Complete
            }) {
                return Err(LineageError::InvalidRequest(
                    "destination binding endpoint does not resolve in its complete snapshot",
                ));
            }
            walk.gap(LineageGapCode::UnresolvedDestinationBinding, address);
            unresolved.insert(destination.clone());
        }
    }
    Ok(unresolved)
}

#[implements("FR-269-AC-5", "FR-269-AC-12")]
fn access(
    walk: &mut Walk<'_>,
    declared: &BTreeSet<Address>,
    bindings: &BTreeMap<Address, &DestinationBinding>,
    unresolved_bindings: &BTreeSet<Address>,
) -> Result<BTreeMap<Address, DestinationAccess>, LineageError> {
    let structurally_partial = !walk.path_gaps.is_empty()
        || !walk.truncation.is_empty()
        || walk.gaps.iter().any(|gap| {
            matches!(
                gap.code,
                LineageGapCode::MissingSeedField
                    | LineageGapCode::IncompleteMapping
                    | LineageGapCode::MissingLocation
                    | LineageGapCode::MissingConnectionMapping
            )
        });
    let is_covered = walk.corpus.covers(&walk.request.as_of);
    let mut destinations = BTreeMap::new();
    for destination in declared
        .iter()
        .chain(bindings.keys().filter(|key| !declared.contains(*key)))
    {
        let declaration = if !is_covered {
            DeclarationStatus::Unknown
        } else if declared.contains(destination) {
            DeclarationStatus::Declared
        } else if structurally_partial {
            DeclarationStatus::Unknown
        } else {
            DeclarationStatus::Absent
        };
        let binding = bindings.get(destination);
        let Some(binding) = binding.filter(|_| !unresolved_bindings.contains(destination)) else {
            if binding.is_none() {
                walk.gap(LineageGapCode::MissingAccessBinding, destination);
            }
            destinations.insert(
                destination.clone(),
                DestinationAccess {
                    declaration,
                    access: None,
                    allowed_without_declared_path: Vec::new(),
                },
            );
            continue;
        };
        let report = evaluate(
            walk.corpus,
            &AccessRequest {
                scope: walk.request.scope.clone(),
                as_of: walk.request.as_of.clone(),
                query: AccessQuery::ToResource {
                    resource: binding.asset.clone(),
                },
                limits: walk.request.limits.quire(),
                conditions: walk.request.conditions.clone(),
            },
        )?;
        let allowance = Action::Operational(binding.action.clone());
        let allowed_without_declared_path = if declaration == DeclarationStatus::Absent {
            report
                .decisions
                .iter()
                .filter(|entry| entry.action == allowance && entry.decision == Decision::Allow)
                .map(|entry| entry.principal.clone())
                .collect()
        } else {
            Vec::new()
        };
        destinations.insert(
            destination.clone(),
            DestinationAccess {
                declaration,
                access: Some(report),
                allowed_without_declared_path,
            },
        );
    }
    Ok(destinations)
}
