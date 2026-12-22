// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The state of the monitoring sessions of a repository, with the signed
//! records that close them (FR-280).
//!
//! The judgement is `quoin_evidence::monitoring::judge_sessions`. This reads
//! what only git can say: who signed an attestation, when, and which document
//! was already missing then. A store without a session costs no git call.

use std::collections::BTreeSet;

use ix_trace_rs::implements;
use quoin_evidence::monitoring::{
    Closing, Introduced, MonitoringReport, StoredSessions, judge_sessions, listed_sessions,
};
use quoin_evidence::qualify::manual::{AdmittedInspection, InspectedTarget};

use crate::analysis_evidence::{HostInputs, git, measured_head};

/// Where the store is in a repository.
const STORE: &str = "spec/evidence";

/// The sessions that `evidence.audit_inputs` found.
pub(crate) fn stored(audit_inputs: &serde_json::Value) -> Result<StoredSessions, String> {
    audit_inputs
        .get("monitoring_sessions")
        .filter(|sessions| !sessions.is_null())
        .map_or_else(
            || Ok(StoredSessions::default()),
            |sessions| {
                serde_json::from_value(sessions.clone()).map_err(|error| {
                    format!("evidence.audit_inputs monitoring_sessions are malformed: {error}")
                })
            },
        )
}

/// Judge the sessions of `repo` for the audit. `known` holds the criteria that
/// a requirement states. `None` for a store without a session.
///
/// # Errors
///
/// When a session stops the audit, or the attestations cannot be read.
#[implements("FR-280-AC-17", "FR-280-AC-19", "FR-280-AC-30")]
pub(crate) fn report(
    repo: &str,
    stored: &StoredSessions,
    host: &HostInputs,
    known: &BTreeSet<&str>,
) -> Result<Option<MonitoringReport>, String> {
    if is_empty(stored) {
        return Ok(None);
    }
    let canonical = std::path::Path::new(repo)
        .canonicalize()
        .map_err(|error| format!("repository is unavailable: {error}"))?;
    let repo = canonical
        .to_str()
        .ok_or_else(|| "repository path is not UTF-8".to_owned())?;
    let inspections = if host.without_git {
        crate::manual_acts::records_on_disk(repo)?.0
    } else {
        let verifier = host.signature_verifier.as_ref();
        crate::manual_acts::inspections(repo, verifier, measured_head(repo).as_deref())?
    };
    judge(repo, stored, &inspections, Some(known))
}

/// Judge the sessions with attestations that were read before.
pub(crate) fn judge(
    repo: &str,
    stored: &StoredSessions,
    inspections: &[AdmittedInspection],
    known: Option<&BTreeSet<&str>>,
) -> Result<Option<MonitoringReport>, String> {
    if is_empty(stored) {
        return Ok(None);
    }
    judge_sessions(stored, &closings(repo, stored, inspections), known)
        .map(Some)
        .map_err(|stop| stop.to_string())
}

fn is_empty(stored: &StoredSessions) -> bool {
    stored.sessions.is_empty() && stored.without_run.is_empty()
}

fn closings(
    repo: &str,
    stored: &StoredSessions,
    inspections: &[AdmittedInspection],
) -> Vec<Closing> {
    let mut closings = Vec::new();
    for admitted in inspections {
        for (index, target) in admitted.signed.record.targets.iter().enumerate() {
            let Some(listed) = listed_sessions(target, stored) else {
                continue;
            };
            let introduced = introduced(repo, stored, admitted.signed.commit.as_deref(), target);
            closings.extend(Closing::new(admitted, index, listed, &introduced));
        }
    }
    closings
}

/// What the introducing commit says: its time, and which documents of listed
/// runs it did not hold.
#[implements("FR-280-AC-20")]
fn introduced(
    repo: &str,
    stored: &StoredSessions,
    commit: Option<&str>,
    target: &InspectedTarget,
) -> Introduced {
    let Some(commit) = commit else {
        return Introduced::default();
    };
    let at = git(repo, &["show", "-s", "--format=%cI", commit, "--"])
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .map(|time| time.trim().to_owned())
        .filter(|time| !time.is_empty());
    let missing = stored
        .sessions
        .iter()
        .filter(|session| session.document_missing)
        .filter(|session| {
            let run = format!("{STORE}/{}", session.run);
            target.material.contains(&run)
        })
        .map(|session| format!("{STORE}/{}", session.document))
        .filter(|document| {
            git(repo, &["cat-file", "-e", &format!("{commit}:{document}")])
                .is_ok_and(|output| !output.status.success())
        })
        .collect();
    Introduced { at, missing }
}

/// Take the closing targets out of what qualifies an act: closing a violation
/// is no evidence that the criterion holds.
#[implements("FR-116-AC-27")]
pub(crate) fn without_closings(inspections: &mut Vec<AdmittedInspection>, stored: &StoredSessions) {
    if is_empty(stored) {
        return;
    }
    for admitted in inspections.iter_mut() {
        let targets = std::mem::take(&mut admitted.signed.record.targets);
        let current = std::mem::take(&mut admitted.material_current);
        // The two lists are parallel and stay so.
        for (target, current) in targets.into_iter().zip(current) {
            let closes =
                listed_sessions(&target, stored).is_some_and(|listed| listed.other.is_none());
            if !closes {
                admitted.signed.record.targets.push(target);
                admitted.material_current.push(current);
            }
        }
    }
    inspections.retain(|admitted| !admitted.signed.record.targets.is_empty());
}
