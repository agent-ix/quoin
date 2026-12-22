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
    Closing, Inspected, Introduced, Listed, MonitoringReport, StoredSessions, asks_to_retire,
    judge_sessions, listed_sessions,
};
use quoin_evidence::paths::{ANALYSIS_REPORTS_DIR, RUNS_DIR};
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
    judge(repo, stored, &inspections, known)
}

/// Judge the sessions with attestations that were read before.
pub(crate) fn judge(
    repo: &str,
    stored: &StoredSessions,
    inspections: &[AdmittedInspection],
    known: &BTreeSet<&str>,
) -> Result<Option<MonitoringReport>, String> {
    if is_empty(stored) {
        return Ok(None);
    }
    let closings = closings(repo, stored, inspections);
    judge_sessions(stored, Inspected::Judged(&closings), known)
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
            let introduced = introduced(
                repo,
                stored,
                admitted.signed.commit.as_deref(),
                target,
                &listed,
            );
            closings.extend(Closing::new(admitted, index, listed, &introduced));
        }
    }
    closings
}

/// What the introducing commit says: its time, which documents of listed runs
/// it did not hold, and for a target that asks to retire a suite, the session
/// files that it held of the suites the target lists.
#[implements("FR-280-AC-20", "FR-280-AC-29")]
fn introduced(
    repo: &str,
    stored: &StoredSessions,
    commit: Option<&str>,
    target: &InspectedTarget,
    listed: &Listed,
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
    let held = asks_to_retire(target)
        .then(|| held(repo, stored, commit, listed))
        .flatten();
    Introduced { at, missing, held }
}

/// The session files that `commit` holds of the suites of the listed files.
/// `None` when git cannot say it.
fn held(
    repo: &str,
    stored: &StoredSessions,
    commit: &str,
    listed: &Listed,
) -> Option<BTreeSet<String>> {
    let directories: BTreeSet<String> = listed
        .files
        .iter()
        .filter_map(|file| file.split('/').nth(1))
        .flat_map(|suite| {
            [RUNS_DIR, ANALYSIS_REPORTS_DIR].map(|family| format!("{STORE}/{family}/{suite}/"))
        })
        .collect();
    let mut arguments = vec!["ls-tree", "-z", "--name-only", commit, "--"];
    arguments.extend(directories.iter().map(String::as_str));
    let output = git(repo, &arguments).ok()?;
    if !output.status.success() {
        return None;
    }
    let names = String::from_utf8(output.stdout).ok()?;
    // What lies in the suite now and is no session was none then.
    let is_other = |file: &str| {
        let file = file
            .strip_prefix(STORE)
            .and_then(|file| file.strip_prefix('/'));
        file.is_some_and(|file| stored.other_files.iter().any(|other| other == file))
    };
    Some(
        names
            .split('\0')
            .filter(|file| std::path::Path::new(file).extension() == Some("json".as_ref()))
            .filter(|file| !is_other(file))
            .map(str::to_owned)
            .collect(),
    )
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

#[cfg(test)]
#[allow(
    clippy::expect_used,
    clippy::panic,
    reason = "test assertions may panic"
)]
mod tests {
    use ix_trace_rs::trace;
    use quoin_evidence::ids::SuiteId;
    use quoin_evidence::monitoring::{
        Contracts, Limits, Moment, Plan, Rule, Session, SessionIdentity, SessionKey, SessionResult,
    };
    use quoin_evidence::paths::{ANALYSIS_REPORTS_DIR, RUNS_DIR, record_path};
    use quoin_evidence::qualify::manual::{AdmittedInspection, Signed, Signer};
    use quoin_evidence::source::MemoryEvidence;
    use quoin_evidence::store::{read_sessions, write_session};
    use serde_json::json;

    use super::without_closings;

    const TIMESTAMP: &str = "2026-03-02T12:00:00.000Z";

    /// The run and the document of the session, as the store names them.
    fn pair() -> [String; 2] {
        [RUNS_DIR, ANALYSIS_REPORTS_DIR].map(|family| {
            let file = record_path(family, &SuiteId::new("WARD"), TIMESTAMP);
            format!("spec/evidence/{file}")
        })
    }

    /// A store with one session, which received nothing.
    fn store() -> MemoryEvidence {
        let contracts = Contracts::load().expect("the schemas compile");
        let plan = Plan {
            source: "ward-records".to_owned(),
            asked: None,
            join: false,
            limits: Limits::default(),
        };
        let ended = Moment::parse("2026-03-02T12:00:00Z").expect("a time");
        let findings = Session::new(&contracts, plan).finish(&ended);
        let digest = format!("sha256:{}", "1".repeat(64));
        let identity = SessionIdentity {
            source: "ward-records".to_owned(),
            rule: Rule {
                authority: "agent-ix".to_owned(),
                identity: "access-logging".to_owned(),
                clause: "AccessIsAudited".to_owned(),
                digest: digest.clone(),
                request_digest: digest,
            },
            fsl_version: "0.3.1".to_owned(),
        };
        let key = SessionKey {
            suite: SuiteId::new("WARD"),
            timestamp: TIMESTAMP.to_owned(),
            criterion: "FR-1-AC-1".to_owned(),
        };
        let mut store = MemoryEvidence::new();
        let result = SessionResult::new(identity, findings);
        write_session(&mut store, &key, &result, None).expect("a session");
        store
    }

    /// One attestation with a target for each list of files.
    fn admitted(materials: &[&[&str]]) -> AdmittedInspection {
        let targets: Vec<_> = materials
            .iter()
            .map(|material| {
                json!({
                    "target": { "source": "s", "document": "d", "id": "FR-1-AC-1", "origin": "criterion" },
                    "material": material,
                    "questions": [{ "id": "Q1", "text": "?", "finding": "pass", "note": "late" }],
                })
            })
            .collect();
        AdmittedInspection {
            signed: Signed {
                file: "spec/evidence/inspections/a.json".to_owned(),
                commit: None,
                signer: Signer::Unavailable("unsigned".to_owned()),
                record: serde_json::from_value(json!({
                    "protocol": "quoin.inspection-attestation/v1",
                    "targets": targets,
                    "procedure": "read",
                    "recording_tool": { "name": "recorder", "version": "1.0" },
                    "ci_not_applicable_reason": "requires-human-judgement",
                }))
                .expect("an attestation"),
            },
            // Each its own value, so that a wrong pairing shows.
            material_current: (0..materials.len())
                .map(|index| {
                    [Some(true), Some(false), None]
                        .get(index)
                        .copied()
                        .flatten()
                })
                .collect(),
        }
    }

    #[trace("FR-116-AC-27")]
    #[test]
    fn tc_1555_113_a_target_that_lists_only_session_files_qualifies_nothing() {
        let stored = read_sessions(&store()).expect("the sessions");
        let pair = pair();
        let [run, document] = pair.each_ref().map(String::as_str);
        let mixed: &[&str] = &[run, "ci.yml"];
        let other: &[&str] = &["ci.yml"];
        let mut read = vec![
            admitted(&[&[run, document]]),
            admitted(&[&[run], mixed, other]),
        ];
        without_closings(&mut read, &stored);
        let [kept] = read.as_slice() else {
            panic!("the attestation that only closes is left out");
        };
        let materials: Vec<&[String]> = kept
            .signed
            .record
            .targets
            .iter()
            .map(|target| target.material.as_slice())
            .collect();
        assert_eq!(materials, [mixed, other]);
        assert_eq!(kept.material_current, [Some(false), None]);

        // A store without a session leaves every attestation as it is.
        let before = vec![admitted(&[&[run, document]])];
        let mut read = before.clone();
        let none = read_sessions(&MemoryEvidence::new()).expect("no session");
        without_closings(&mut read, &none);
        assert_eq!(read, before);
    }
}
