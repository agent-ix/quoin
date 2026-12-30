// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The `evidence` operations that READ or MAINTAIN the store.
//!
//! Collecting superseded records and the two bulk reads the command layer
//! makes one call each for — the trust assessments and the pure auditor's
//! whole input.

use std::path::Path;

use ix_trace_rs::implements;
use quoin_evidence::SuiteId;
use quoin_evidence::evidence_age::maximum_ages;
use quoin_evidence::footprints::declared_suites;
use quoin_evidence::independence::assess_independence;
use quoin_evidence::mock_inspection::mock_inspection_input;
use quoin_evidence::paths::suites_path;
use quoin_evidence::store::{
    audit_runs, dated_ahead, latest_scans, read_bindings, read_sessions, read_trust_decisions,
    scan_is_vacuous,
};
use quoin_evidence::trust::assess_trust;
use quoin_evidence::types::{Binding, RunSource};

use crate::capabilities::{Capabilities, EvidenceHost};
use crate::error::CoreError;
use crate::protocol::Response;

use super::taxonomy::map_error;
use super::wire::{
    AuditInputsPayload, AuditInputsRequest, GcPayload, GcRequest, MAX_AUDIT_INPUTS_BYTES,
    MAX_GC_BYTES, MAX_TRUST_ASSESSMENTS_BYTES, RepoRequest, TrustAssessmentsPayload,
};
use super::{absolute, bound, check_scalar, host, parse, value};

// ─────────────────────────── store, host-granted ───────────────────────────

/// Answer an `evidence.gc`.
///
/// # Errors
///
/// - [`CoreErrorCode::Refused`] when the request exceeds [`MAX_GC_BYTES`], or
///   when the store cannot be listed or a file cannot be removed.
/// - [`CoreErrorCode::Io`] when no evidence host was granted.
pub fn gc(
    request: &serde_json::Value,
    capabilities: &Capabilities<'_>,
) -> Result<Response, CoreError> {
    let op = "evidence.gc";
    bound(request, op, MAX_GC_BYTES)?;
    let request: GcRequest = parse(request, op)?;
    check_scalar(op, "repo", &request.repo)?;

    let host = host(capabilities, op)?;
    let root = host.store_root(Path::new(&request.repo));
    let dry_run = request.dry_run;
    let payload = host.with_store(Path::new(&request.repo), &mut |source| {
        let mut unreadable = Vec::new();
        let relative = quoin_evidence::store::gc(source, dry_run, &mut unreadable)
            .map_err(|e| map_error(&e, op))?;
        // `gc` returns store-relative paths because it names no host
        // capability; the caller prints them for a person to act on, and a
        // relative path there is a wrong path.
        let deleted = relative
            .into_iter()
            .map(|path| absolute(&root, path))
            .collect();
        // Named, not hidden: `gc` kept these because it could not read them.
        let skipped = unreadable
            .into_iter()
            .map(|path| absolute(&root, path))
            .collect();
        value(&GcPayload { deleted, skipped })
    })?;
    Ok(Response::ok(payload))
}

/// Answer an `evidence.trust_assessments`.
///
/// # Errors
///
/// - [`CoreErrorCode::Refused`] when the request exceeds
///   [`MAX_TRUST_ASSESSMENTS_BYTES`], or when `trust/` cannot be listed.
/// - [`CoreErrorCode::Io`] when no evidence host was granted.
pub fn trust_assessments(
    request: &serde_json::Value,
    capabilities: &Capabilities<'_>,
) -> Result<Response, CoreError> {
    let op = "evidence.trust_assessments";
    bound(request, op, MAX_TRUST_ASSESSMENTS_BYTES)?;
    let request: RepoRequest = parse(request, op)?;
    check_scalar(op, "repo", &request.repo)?;

    let host = host(capabilities, op)?;
    let payload = host.with_store(Path::new(&request.repo), &mut |source| {
        let mut unreadable = Vec::new();
        let decisions =
            read_trust_decisions(source, &mut unreadable).map_err(|e| map_error(&e, op))?;
        let mut assessments = Vec::with_capacity(decisions.len());
        for decision in &decisions {
            assessments.push(assess_trust(decision).map_err(|e| map_error(&e, op))?);
        }
        value(&TrustAssessmentsPayload {
            assessments,
            unreadable,
        })
    })?;
    Ok(Response::ok(payload))
}

/// Answer an `evidence.audit_inputs`.
///
/// Everything the pure auditor reads from the store, in one call — including
/// the two questions it would otherwise ask inside per-obligation loops: which
/// suites' newest scan evaluated no rules, and how each policy requirement
/// assesses over its obligation's bindings. One subprocess per obligation would
/// have made the cost of the boundary proportional to the corpus.
///
/// # Errors
///
/// - [`CoreErrorCode::Refused`] when the request exceeds
///   [`MAX_AUDIT_INPUTS_BYTES`], or when the store cannot be read.
/// - [`CoreErrorCode::Io`] when no evidence host was granted.
#[implements("FR-065-CON-4")]
pub fn audit_inputs(
    request: &serde_json::Value,
    capabilities: &Capabilities<'_>,
) -> Result<Response, CoreError> {
    let op = "evidence.audit_inputs";
    bound(request, op, MAX_AUDIT_INPUTS_BYTES)?;
    let request: AuditInputsRequest = parse(request, op)?;
    check_scalar(op, "repo", &request.repo)?;

    let host = host(capabilities, op)?;
    let payload = host.with_store(Path::new(&request.repo), &mut |source| {
        let mut skipped = Vec::new();
        // A run of a suite the registry does not declare discharges nothing.
        let declared = declared_suites(source).map_err(|e| map_error(&e, op))?;
        let mut bindings = read_bindings(source)
            .map_err(|e| map_error(&e, op))?
            .bindings;
        bindings.retain(|binding| declared.contains(&binding.suite));
        let mut runs = audit_runs(source, &mut skipped).map_err(|e| map_error(&e, op))?;
        runs.newest.retain(|run| declared.contains(&run.suite));
        let scans = latest_scans(source, &mut skipped).map_err(|e| map_error(&e, op))?;
        let inspections = mock_inspection_input(source, &runs.newest, &bindings)
            .map_err(|e| map_error(&e, op))?;

        // `None` — the tool reported no rule count — stays out of this list.
        // The check is silent for it rather than guessing, which is the same
        // posture method conformance takes when no evidence kind is declared.
        let vacuous_scan_suites: Vec<SuiteId> = scans
            .iter()
            .filter(|scan| scan_is_vacuous(scan) == Some(true))
            .map(|scan| scan.suite.clone())
            .collect();

        let outdated_scans = scans
            .iter()
            .filter_map(|scan| {
                let why = outdated(host, Path::new(&request.repo), scan.source.as_ref()?)?;
                Some((scan.suite.clone(), why))
            })
            .collect();

        let independence = request
            .independence_policy
            .as_ref()
            .map_or_else(Vec::new, |policy| {
                policy
                    .requirements
                    .iter()
                    .map(|requirement| {
                        let for_obligation: Vec<Binding> = bindings
                            .iter()
                            .filter(|binding| binding.obligation == requirement.obligation)
                            .cloned()
                            .collect();
                        assess_independence(&policy.profile, requirement, &for_obligation)
                    })
                    .collect()
            });

        let sessions = read_sessions(source).map_err(|e| map_error(&e, op))?;
        let has_session = !(sessions.sessions.is_empty() && sessions.without_run.is_empty());

        let maximum_ages = source
            .read(&suites_path())
            .and_then(|registry| registry.as_deref().map(maximum_ages).transpose())
            .map_err(|e| map_error(&e, op))?
            .unwrap_or_default();

        let dated_ahead = dated_ahead(source).map_err(|e| map_error(&e, op))?;
        skipped.sort();
        skipped.dedup();
        value(&AuditInputsPayload {
            bindings: bindings.clone(),
            runs: runs.newest,
            run_history: runs.failure_history,
            scans,
            injections: inspections.injections,
            mock_inspection_suites: inspections.suites,
            uninspected_tests: inspections.uninspected,
            vacuous_scan_suites,
            outdated_scans,
            independence,
            skipped,
            dated_ahead,
            monitoring_sessions: has_session.then_some(sessions),
            maximum_ages,
        })
    })?;
    Ok(Response::ok(payload))
}

/// Why a scan that states its files does not speak for them as they are now, or
/// `None` when it does.
#[implements("FR-310-AC-7")]
fn outdated(host: &dyn EvidenceHost, repo: &Path, read: &RunSource) -> Option<String> {
    let RunSource::Read {
        objects, unstated, ..
    } = read
    else {
        return Some("the files that it read are not known".to_owned());
    };
    if let Some((path, reason)) = unstated.iter().next() {
        return Some(format!(
            "the version of {path} that it read is not known ({})",
            reason.as_str()
        ));
    }
    let paths = objects.keys().cloned().collect();
    // Every change counts here, however late.
    let now = match host.read_source(repo, &paths, u64::MAX) {
        RunSource::Read { objects, .. } => objects,
        RunSource::NotKnown { reason } => {
            return Some(format!(
                "the files as they are now are not known ({reason})"
            ));
        }
    };
    let changed: Vec<&str> = objects
        .iter()
        .filter(|(path, object)| now.get(*path) != Some(*object))
        .map(|(path, _)| path.as_str())
        .collect();
    (!changed.is_empty()).then(|| format!("changed since: {}", changed.join(", ")))
}
