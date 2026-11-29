// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The host's GitHub evidence collector (FR-116, FR-184). A CI execution is
//! admitted only from a signed execution observation that Engineering Assurance
//! `execution-observation-verify` authenticates, checked against live
//! `gh api` reads of the run, its attempt, job, artifact and dispatching
//! principal. Nothing a workflow or a caller writes is trusted by itself.

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::Command;

use ix_trace_rs::implements;
use quoin_evidence::observation::{ExecutionObservation, PREDICATE_VERSION};
use quoin_evidence::qualify::{Cause, CiAssociation, CiExecution};
use serde::Deserialize;
use serde_json::{Value, json};

const REQUEST_PROTOCOL: &str = "engineering-assurance.execution-observation-verify-request/v1";
const RESULT_PROTOCOL: &str = "engineering-assurance.execution-observation-verify-result/v1";
/// The name prefix of the artifact an observing job uploads; the job id and
/// run attempt follow.
pub(crate) const ARTIFACT_PREFIX: &str = "execution-observation";

/// One file the observation must bind: its signed subject name and digest.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Subject {
    pub(crate) name: String,
    pub(crate) sha256: String,
}

/// Where the collector reads from.
#[derive(Debug, Clone)]
pub(crate) struct Collector {
    pub(crate) engineering_assurance: PathBuf,
    /// The `gh` program.
    pub(crate) gh: OsString,
    /// The local checkout, absolute.
    pub(crate) repository: PathBuf,
    /// `owner/name`.
    pub(crate) github_repository: String,
    pub(crate) base_branch: String,
}

/// An admitted execution and the commit its certificate states.
#[derive(Debug, Clone)]
pub(crate) struct Collected {
    pub(crate) commit: String,
    pub(crate) execution: CiExecution,
}

/// Why a bundle was not admitted, as the cause the execution-association
/// premise reports: `unevaluated` when it could not be established,
/// `record-conflict` when verified claims contradict the live run.
pub(crate) type NotAdmitted = (Cause, String);

#[derive(Debug, Deserialize)]
struct Verified {
    protocol: String,
    status: String,
    #[serde(default)]
    reason: Option<String>,
    #[serde(default)]
    repository: String,
    #[serde(default)]
    workflow_path: String,
    #[serde(default, rename = "ref")]
    reference: String,
    #[serde(default)]
    commit: String,
    #[serde(default)]
    run_id: u64,
    #[serde(default)]
    run_attempt: u64,
    #[serde(default)]
    event: String,
    #[serde(default)]
    predicate: Value,
}

fn unavailable(reason: impl Into<String>) -> NotAdmitted {
    (Cause::Unevaluated, reason.into())
}

fn conflict(reason: impl Into<String>) -> NotAdmitted {
    (Cause::RecordConflict, reason.into())
}

fn text<'a>(value: &'a Value, pointer: &str) -> Option<&'a str> {
    value
        .pointer(pointer)
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
}

/// A login is placed in a URL path; GitHub logins are alphanumeric, hyphen and
/// the `[bot]` suffix.
fn safe_segment(value: &str) -> bool {
    !value.is_empty()
        && value != "."
        && value != ".."
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}

impl Collector {
    /// Admit the execution a bundle attests for exactly these files.
    #[implements("FR-184-AC-21", "FR-184-AC-22", "FR-116-AC-9")]
    pub(crate) fn collect(
        &self,
        bundle: &str,
        subjects: &[Subject],
    ) -> Result<Collected, NotAdmitted> {
        let verified = self.verify(bundle, subjects)?;
        let predicate: ExecutionObservation = serde_json::from_value(verified.predicate.clone())
            .map_err(|error| {
                unavailable(format!("the observation predicate is malformed: {error}"))
            })?;
        if predicate.version != PREDICATE_VERSION || predicate.job.is_empty() {
            return Err(unavailable("the observation predicate version is unknown"));
        }
        let Some((owner, name)) = self
            .github_repository
            .split_once('/')
            .filter(|(owner, name)| safe_segment(owner) && safe_segment(name))
        else {
            return Err(unavailable("the GitHub repository is not owner/name"));
        };
        let run = format!("repos/{owner}/{name}/actions/runs/{}", verified.run_id);
        let attempt = self.api(&format!("{run}/attempts/{}", verified.run_attempt))?;
        if attempt.get("id").and_then(Value::as_u64) != Some(verified.run_id)
            || attempt.get("run_attempt").and_then(Value::as_u64) != Some(verified.run_attempt)
            || text(&attempt, "/head_sha") != Some(verified.commit.as_str())
        {
            return Err(conflict(
                "the live run attempt differs from the certificate's run, attempt or commit",
            ));
        }
        let dispatcher = text(&attempt, "/triggering_actor/login")
            .ok_or_else(|| unavailable("the run names no triggering actor"))?
            .to_owned();
        let runner_labels = self.job_labels(
            &format!("{run}/attempts/{}/jobs?per_page=100", verified.run_attempt),
            &predicate.job,
        )?;
        self.require_artifact(&run, &predicate.job, verified.run_id, verified.run_attempt)?;
        let dispatcher_is_owner = self.is_owner(owner, &dispatcher)?;
        let invocation = ["run-package", "doctest"]
            .iter()
            .find_map(|procedure| {
                predicate
                    .invocations
                    .iter()
                    .find(|invocation| invocation.procedure == *procedure)
            })
            .or_else(|| predicate.invocations.first())
            .map_or_else(String::new, |invocation| invocation.id.clone());
        Ok(Collected {
            commit: verified.commit,
            execution: CiExecution {
                association: CiAssociation {
                    system: "github".to_owned(),
                    project: verified.repository,
                    run: verified.run_id.to_string(),
                    attempt: verified.run_attempt.to_string(),
                    job: predicate.job.clone(),
                    invocation,
                },
                workflow_path: verified.workflow_path,
                reference: verified.reference,
                event: verified.event,
                dispatcher,
                dispatcher_is_owner,
                runner_labels,
                observation: predicate,
            },
        })
    }

    fn verify(&self, bundle: &str, subjects: &[Subject]) -> Result<Verified, NotAdmitted> {
        let directory = tempfile::tempdir().map_err(|error| unavailable(error.to_string()))?;
        let subject_path = directory.path().join("subjects.json");
        let document = subjects
            .iter()
            .map(|subject| json!({"name": subject.name, "digest": {"sha256": subject.sha256}}))
            .collect::<Vec<_>>();
        std::fs::write(&subject_path, Value::from(document).to_string())
            .map_err(|error| unavailable(error.to_string()))?;
        let output = quoin_core::runtime::engineering_assurance_call(
            &self.engineering_assurance,
            "execution-observation-verify",
            &json!({
                "protocol": REQUEST_PROTOCOL,
                "repository": self.repository,
                "github_repository": self.github_repository,
                "base_branch": self.base_branch,
                "bundle_path": bundle,
                "subject_path": subject_path,
            }),
        )
        .map_err(unavailable)?;
        if !output.status.success() {
            return Err(unavailable(format!(
                "execution-observation-verify failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            )));
        }
        let verified: Verified = serde_json::from_slice(&output.stdout).map_err(|error| {
            unavailable(format!(
                "invalid execution-observation-verify result: {error}"
            ))
        })?;
        if verified.protocol != RESULT_PROTOCOL {
            return Err(unavailable(
                "unsupported execution-observation-verify result",
            ));
        }
        if verified.status != "verified" {
            return Err(unavailable(format!(
                "the execution observation was refused: {}",
                verified.reason.as_deref().unwrap_or("no reason")
            )));
        }
        if verified.repository != self.github_repository
            || verified.run_id == 0
            || verified.run_attempt == 0
            || verified.commit.is_empty()
        {
            return Err(conflict(
                "the verified observation names another repository or no run",
            ));
        }
        Ok(verified)
    }

    fn api(&self, path: &str) -> Result<Value, NotAdmitted> {
        let output = Command::new(&self.gh)
            .args(["api", path])
            .output()
            .map_err(|error| unavailable(format!("gh is unavailable: {error}")))?;
        if !output.status.success() {
            return Err(unavailable(format!(
                "gh api {path} failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            )));
        }
        serde_json::from_slice(&output.stdout)
            .map_err(|error| unavailable(format!("gh api {path} returned invalid JSON: {error}")))
    }

    /// The runner labels of the one job of the attempt that made the
    /// observation.
    fn job_labels(&self, path: &str, job: &str) -> Result<Vec<String>, NotAdmitted> {
        let response = self.api(path)?;
        let jobs = response
            .get("jobs")
            .and_then(Value::as_array)
            .ok_or_else(|| unavailable("the run lists no jobs"))?;
        let mut matching = jobs
            .iter()
            .filter(|entry| text(entry, "/name") == Some(job));
        let (Some(entry), None) = (matching.next(), matching.next()) else {
            return Err(conflict(format!(
                "the run attempt does not have exactly one job named {job}"
            )));
        };
        match text(entry, "/conclusion") {
            Some("success") => {}
            Some(conclusion) => {
                return Err((
                    Cause::QualificationRejected,
                    format!("the producing job concluded {conclusion}"),
                ));
            }
            None => return Err(unavailable("the producing job has not concluded")),
        }
        Ok(entry
            .get("labels")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(ToOwned::to_owned)
            .collect())
    }

    /// The run holds exactly one unexpired artifact of this job and attempt.
    fn require_artifact(
        &self,
        run: &str,
        job: &str,
        run_id: u64,
        run_attempt: u64,
    ) -> Result<(), NotAdmitted> {
        let expected = format!("{ARTIFACT_PREFIX}-{job}-{run_attempt}");
        let response = self.api(&format!("{run}/artifacts?per_page=100"))?;
        let owned = response
            .get("artifacts")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|artifact| {
                text(artifact, "/name") == Some(expected.as_str())
                    && artifact.get("expired").and_then(Value::as_bool) == Some(false)
                    && artifact.pointer("/workflow_run/id").and_then(Value::as_u64) == Some(run_id)
            })
            .count();
        if owned == 1 {
            Ok(())
        } else {
            Err(unavailable(format!(
                "the run does not hold exactly one artifact named {expected}"
            )))
        }
    }

    /// Whether the principal is an owner of the organization. A principal
    /// GitHub reports no membership for is not one.
    fn is_owner(&self, organization: &str, login: &str) -> Result<bool, NotAdmitted> {
        if !safe_segment(login) {
            return Ok(false);
        }
        let path = format!("orgs/{organization}/memberships/{login}");
        let output = Command::new(&self.gh)
            .args(["api", &path])
            .output()
            .map_err(|error| unavailable(format!("gh is unavailable: {error}")))?;
        if !output.status.success() {
            let message = String::from_utf8_lossy(&output.stderr);
            if message.contains("HTTP 404") {
                return Ok(false);
            }
            return Err(unavailable(format!(
                "gh api {path} failed: {}",
                message.trim()
            )));
        }
        let membership: Value = serde_json::from_slice(&output.stdout).map_err(|error| {
            unavailable(format!("gh api {path} returned invalid JSON: {error}"))
        })?;
        Ok(text(&membership, "/role") == Some("admin")
            && text(&membership, "/state") == Some("active"))
    }
}

#[cfg(all(test, unix))]
#[allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "test fixtures may panic"
)]
mod tests {
    use super::{Collector, Subject};
    use ix_trace_rs::trace;
    use quoin_evidence::qualify::Cause;
    use serde_json::{Value, json};
    use std::path::Path;

    const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

    /// What the verifier and `gh` answer; each test changes one fact.
    struct Answers {
        verified: Value,
        attempt: Value,
        jobs: Value,
        artifacts: Value,
        /// The membership document, or `None` for HTTP 404.
        membership: Option<Value>,
    }

    fn answers() -> Answers {
        Answers {
            verified: json!({
                "protocol": "engineering-assurance.execution-observation-verify-result/v1",
                "status": "verified",
                "repository": "agent-ix/quoin",
                "workflow_path": ".github/workflows/evidence-observation.yml",
                "ref": "refs/heads/main",
                "commit": COMMIT,
                "run_id": 100,
                "run_attempt": 2,
                "event": "workflow_dispatch",
                "predicate": {
                    "version": 1, "job": "analysis",
                    "selection": {"targets": []}, "invocations": [],
                },
            }),
            attempt: json!({"id": 100, "run_attempt": 2, "head_sha": COMMIT,
                "triggering_actor": {"login": "owner1"}}),
            jobs: json!({"jobs": [{"name": "analysis", "conclusion": "success",
                "labels": ["ubuntu-24.04"]}]}),
            artifacts: json!({"artifacts": [{"name": "execution-observation-analysis-2",
                "expired": false, "workflow_run": {"id": 100}}]}),
            membership: Some(json!({"role": "admin", "state": "active"})),
        }
    }

    fn script(path: &Path, body: &str) {
        quoin_test_support::write_script(
            path,
            format!("#!/bin/sh\nif [ \"$1\" = --version ]; then echo 'engineering-assurance 0.10.1'; exit 0; fi\n{body}\n").as_bytes(),
        )
        .expect("stand-in");
    }

    fn collect(answers: &Answers) -> Result<super::Collected, super::NotAdmitted> {
        let directory = tempfile::tempdir().expect("tools");
        let verifier = directory.path().join("engineering-assurance");
        script(
            &verifier,
            &format!("cat >/dev/null\nprintf '%s\\n' '{}'", answers.verified),
        );
        let membership = answers.membership.as_ref().map_or_else(
            || "echo 'gh: Not Found (HTTP 404)' >&2; exit 1".to_owned(),
            |membership| format!("echo '{membership}'"),
        );
        let gh = directory.path().join("gh");
        script(
            &gh,
            &format!(
                "case \"$2\" in\n*/jobs*) echo '{}';;\n*/artifacts*) echo '{}';;\n*/memberships/*) {membership};;\n*) echo '{}';;\nesac",
                answers.jobs, answers.artifacts, answers.attempt
            ),
        );
        Collector {
            engineering_assurance: verifier,
            gh: gh.into_os_string(),
            repository: directory.path().to_path_buf(),
            github_repository: "agent-ix/quoin".to_owned(),
            base_branch: "main".to_owned(),
        }
        .collect(
            "/bundle.json",
            &[Subject {
                name: "runs/unit/a.json".to_owned(),
                sha256: "a".repeat(64),
            }],
        )
    }

    fn refused(change: impl FnOnce(&mut Answers)) -> Cause {
        let mut changed = answers();
        change(&mut changed);
        collect(&changed).expect_err("refused").0
    }

    #[trace("FR-184-AC-21", "FR-116-AC-9")]
    #[test]
    fn only_a_verified_observation_matching_the_live_run_is_admitted() {
        let collected = collect(&answers()).expect("admitted");
        assert_eq!(collected.commit, COMMIT);
        assert_eq!(collected.execution.association.run, "100");
        assert_eq!(collected.execution.dispatcher, "owner1");
        assert!(collected.execution.dispatcher_is_owner);

        assert_eq!(
            refused(|a| a.verified = json!({
                "protocol": "engineering-assurance.execution-observation-verify-result/v1",
                "status": "refused", "reason": "signature_invalid",
            })),
            Cause::Unevaluated
        );
        assert_eq!(
            refused(|a| a.attempt["head_sha"] = json!("f".repeat(40))),
            Cause::RecordConflict
        );
        assert_eq!(
            refused(|a| a.attempt["run_attempt"] = json!(1)),
            Cause::RecordConflict
        );
        assert_eq!(
            refused(|a| a.jobs["jobs"][0]["name"] = json!("other")),
            Cause::RecordConflict
        );
        assert_eq!(
            refused(|a| a.jobs["jobs"][0]["conclusion"] = json!("failure")),
            Cause::QualificationRejected
        );

        let mut member = answers();
        member.membership = None;
        assert!(
            !collect(&member)
                .expect("admitted")
                .execution
                .dispatcher_is_owner
        );
    }

    #[trace("FR-184-AC-22")]
    #[test]
    fn an_artifact_of_another_run_or_attempt_admits_nothing() {
        assert_eq!(
            refused(|a| a.artifacts["artifacts"][0]["workflow_run"]["id"] = json!(99)),
            Cause::Unevaluated
        );
        assert_eq!(
            refused(
                |a| a.artifacts["artifacts"][0]["name"] = json!("execution-observation-analysis-1")
            ),
            Cause::Unevaluated
        );
        assert_eq!(
            refused(|a| a.artifacts["artifacts"][0]["expired"] = json!(true)),
            Cause::Unevaluated
        );
    }
}
