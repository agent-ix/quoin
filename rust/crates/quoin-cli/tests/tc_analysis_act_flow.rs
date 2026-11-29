// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The whole FR-184 flow in a git checkout: the run is made on one commit, the
//! recorded pair is committed in a later owner-signed commit, and `quoin matrix`
//! reads it there. Only Engineering Assurance and `gh` are stand-ins.

#![cfg(unix)]
#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use ix_trace_rs::trace;
use serde_json::{Value, json};

const SATISFIED: &str = include_str!(
    "../../../../tests/fixtures/evidence/differential-report-v2/agreement-satisfied.json"
);

const MODULE: &str = r"name: quoin-cli-analysis-flow-fixture
version: 0.1.0
description: Fixture module for the analysis act flow
artifact_types:
  - name: FR
    grammar_ref: iso-spec-core
    defaults:
      id_pattern: FR-{next:03d}
traceability:
  trace_targets:
    - name: acceptance-criterion
      archetype: FR
      section: Acceptance Criteria
      id_column: ID
  obligations:
    - name: acceptance-criterion
      target: acceptance-criterion
      statement_column: Criteria
      method_column: Verification
";

const SPEC: &str = "---
id: FR-001
type: FR
title: One criterion
---

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-001-AC-1 | The reader shall refuse a payload over its ceiling. | Analysis |
";

const RUN: &str = "runs/SUITE-SMT/2026-01-01T00~3A00~3A00Z.json";
const PACKAGE: &str = "package.json";
const OWNER: &str = "owner@example.invalid";

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).trim().to_owned()
}

fn git(repo: &Path, arguments: &[&str]) -> String {
    let output = Command::new("git")
        .current_dir(repo)
        .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
        .args(["-c", "commit.gpgsign=false"])
        .args(arguments)
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", text(&output.stderr));
    text(&output.stdout)
}

/// Commit everything; the stand-in verifier finds an owner signature on exactly
/// the commits whose subject starts with `owner`.
fn commit(repo: &Path, subject: &str) -> String {
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "--allow-empty", "-m", subject]);
    git(repo, &["rev-parse", "HEAD"])
}

struct Flow {
    repo: tempfile::TempDir,
    outside: tempfile::TempDir,
    /// The commit the CI run was made on.
    performed: String,
    /// The `ci_observation` value; a relative path is outside the checkout.
    bundle: String,
}

impl Flow {
    /// The checkout the run is made on, and the run recorded into it, not yet
    /// committed: the state of the CI job.
    fn recorded() -> Self {
        let repo = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(repo.path().join("manifest.yaml"), MODULE).unwrap();
        std::fs::write(repo.path().join(PACKAGE), "{\"analysed\":1}\n").unwrap();
        std::fs::create_dir_all(repo.path().join("spec")).unwrap();
        std::fs::write(repo.path().join("spec/FR-001-example.md"), SPEC).unwrap();
        git(repo.path(), &["init", "-q", "-b", "main"]);
        let performed = commit(repo.path(), "selected");
        let flow = Self {
            repo,
            outside,
            performed,
            bundle: "bundle.json".to_owned(),
        };
        let results = flow.outside.path().join("report.json");
        std::fs::write(&results, SATISFIED).unwrap();
        let output = flow
            .quoin(flow.repo.path())
            .args(["evidence", "record", "--repo", ".", "--module", "."])
            .args(["--suite", "SUITE-SMT", "--tool", "filament-analyze 0.1.0"])
            .args(["--run-kind", "analysis", "--discharges", "FR-001-AC-1"])
            .args(["--timestamp", "2026-01-01T00:00:00Z", "--results"])
            .arg(&results)
            .output()
            .unwrap();
        assert!(output.status.success(), "{}", text(&output.stderr));
        // The FR-032 audit needs a mock inspection of the suite.
        let output = flow
            .quoin(flow.repo.path())
            .args(["evidence", "inspect-mocks", "--repo", "."])
            .args(["--suite", "SUITE-SMT"])
            .output()
            .unwrap();
        assert!(output.status.success(), "{}", text(&output.stderr));
        flow.reliance();
        flow
    }

    /// The recorded flow with the pair committed by an owner after the run.
    fn committed() -> Self {
        let flow = Self::recorded();
        commit(flow.repo.path(), "owner: record the analysis");
        flow
    }

    fn reliance(&self) {
        let context = json!({
            "name": "filament-analyze", "version": "0.1.0", "configuration": "run-package",
            "validationCorpus": "stand-in", "inputContract": "filament.differential-report/v2",
            "environment": "ubuntu-24.04",
        });
        let decision = json!({
            "schemaVersion": 1,
            "id": "ETD-1",
            "use": {
                "id": "qualify-analysis-act",
                "intendedFunction": "qualify an analysis act",
                "permittedDecisions": ["qualify-analysis-act"],
            },
            "decision": "relied-upon",
            "acceptedContext": context,
            "observedContext": context,
            "revalidateOn": [
                "producer-version", "configuration", "validation-corpus",
                "input-contract", "environment",
            ],
            "validationEvidence": [{"id": "V-1", "reference": "evidence/v-1"}],
            "limitations": [],
            "owner": "owner",
            "decidedAt": "2026-01-01T00:00:00Z",
        });
        let directory = self.repo.path().join("spec/evidence/trust");
        std::fs::create_dir_all(&directory).unwrap();
        std::fs::write(directory.join("ETD-1.json"), decision.to_string()).unwrap();
    }

    fn quoin(&self, repo: &Path) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_quoin"));
        command
            .current_dir(repo)
            .env("IX_HOME", self.outside.path())
            .env("GIT_CEILING_DIRECTORIES", repo.parent().unwrap());
        command
    }

    /// The stand-ins reading `repo`, for a run made on `performed`.
    fn stand_ins(&self, repo: &Path, performed: &str) -> PathBuf {
        let target = json!({"source": "acceptance-criterion",
            "document": "spec/FR-001-example.md", "id": "FR-001-AC-1", "origin": "authored-row"});
        let verified = json!({
            "protocol": "engineering-assurance.execution-observation-verify-result/v1",
            "status": "verified",
            "repository": "agent-ix/quoin",
            "workflow_path": ".github/workflows/evidence-observation.yml",
            "ref": "refs/heads/main",
            "commit": performed,
            "run_id": 100,
            "run_attempt": 1,
            "event": "workflow_dispatch",
            "predicate": {
                "version": 1,
                "job": "analysis",
                "selection": {"targets": [target]},
                "invocations": [{
                    "id": "run-package",
                    "procedure": "run-package",
                    "argv": ["filament-analyze", "run-package", "--package", PACKAGE,
                        "--z3", "/z3", "--cvc5", "/cvc5", "--producer-execute", "/ea",
                        "--output", "report.json"],
                    "tool": {"name": "filament-analyze", "version": "0.1.0"},
                    "features": [],
                    "env": {},
                    "config_sources": [],
                    "exit_code": 0,
                    "result": "pass",
                }],
            },
        });
        let directory = self.outside.path().to_path_buf();
        let signature = |status: &str| {
            format!(
                "printf '{{\"protocol\":\"engineering-assurance.signature-verify-result/v1\",\"kind\":\"commit\",\"status\":\"{status}\",\"verified_commit_id\":\"%s\",\"signer\":{{\"mapping\":\"mapped\",\"principal\":\"{OWNER}\"}}}}\\n' \"$rev\""
            )
        };
        quoin_test_support::write_script(
            &directory.join("engineering-assurance"),
            format!(
                "#!/bin/sh\nif [ \"$1\" = --version ]; then echo 'engineering-assurance 0.10.1'; exit 0; fi\nif [ \"$1\" = execution-observation-verify ]; then cat >/dev/null; printf '%s\\n' '{verified}'; exit 0; fi\nrev=$(sed -n 's/.*\"revision\":\"\\([0-9a-f]*\\)\".*/\\1/p')\ncase \"$(git -C '{}' log -1 --format=%s \"$rev\")\" in\nowner*) {};;\n*) {};;\nesac\n",
                repo.display(),
                signature("signed_valid"),
                signature("unsigned"),
            )
            .as_bytes(),
        )
        .unwrap();
        let attempt = json!({"id": 100, "run_attempt": 1, "head_sha": performed,
            "triggering_actor": {"login": "owner1"}});
        let jobs = json!({"jobs": [
            {"name": "analysis", "conclusion": "success", "labels": ["ubuntu-24.04"]}
        ]});
        let membership = json!({"role": "admin", "state": "active"});
        quoin_test_support::write_script(
            &directory.join("gh"),
            format!(
                "#!/bin/sh\ncase \"$2\" in\n*/jobs*) echo '{jobs}';;\n*/memberships/*) echo '{membership}';;\n*) echo '{attempt}';;\nesac\n"
            )
            .as_bytes(),
        )
        .unwrap();
        std::fs::write(directory.join("allowed_signers"), "stand-in\n").unwrap();
        directory
    }

    /// The criterion's analysis rows as `quoin matrix` reports them in `repo`,
    /// naming `introduced` as the signed commit of the pair.
    fn rows_in(&self, repo: &Path, introduced: &str, performed: &str) -> Vec<Value> {
        let tools = self.stand_ins(repo, performed);
        let observation = self.outside.path().join("observation.json");
        std::fs::write(
            &observation,
            json!({
                "protocol": "quoin.analysis-run-observation/v2",
                "record": RUN,
                "ci_observation": self.bundle,
                "signature_result": {
                    "protocol": "engineering-assurance.signature-verify-result/v1",
                    "kind": "commit",
                    "status": "signed_valid",
                    "verified_commit_id": introduced,
                    "signer": {"mapping": "mapped", "principal": OWNER},
                },
                "actor_authority": {"actor": OWNER, "admission_ref": "policy-1"},
            })
            .to_string(),
        )
        .unwrap();
        let output: Output = self
            .quoin(repo)
            .env(
                "PATH",
                format!(
                    "{}:{}",
                    tools.display(),
                    std::env::var("PATH").unwrap_or_default()
                ),
            )
            .args(["matrix", "--repo", ".", "--module", ".", "--json"])
            .args(["--github-repository", "agent-ix/quoin"])
            .arg("--engineering-assurance")
            .arg(tools.join("engineering-assurance"))
            .arg("--allowed-signers")
            .arg(tools.join("allowed_signers"))
            .arg("--run-observation")
            .arg(&observation)
            .output()
            .unwrap();
        assert!(output.status.success(), "{}", text(&output.stderr));
        let matrix: Value = serde_json::from_slice(&output.stdout).unwrap();
        matrix["requirements"][0]["criteria"][0]["analysis_evidence"]
            .as_array()
            .unwrap()
            .clone()
    }

    /// The rows in the flow's own checkout, for the commit that added the pair.
    fn rows(&self) -> Vec<Value> {
        let introduced = git(
            self.repo.path(),
            &[
                "log",
                "--first-parent",
                "--diff-filter=A",
                "--format=%H",
                "--",
                &format!("spec/evidence/{RUN}"),
            ],
        );
        self.rows_in(self.repo.path(), &introduced, &self.performed)
    }
}

fn qualified(rows: &[Value]) -> bool {
    rows.iter().any(|row| row["status"] == "qualified-record")
}

/// Whether the rows refuse with `status` naming `premise`, and count nothing.
fn refused(rows: &[Value], status: &str, premise: &str) -> bool {
    !qualified(rows)
        && rows.iter().any(|row| {
            row["status"] == status
                && row["result"]["detail"]
                    .as_str()
                    .is_some_and(|detail| detail.starts_with(&format!("{premise} premise:")))
        })
}

/// The run is made on one commit and its record can only be committed in a
/// later one, which is where it is read.
#[trace("FR-184-AC-2", "FR-184-AC-27", "FR-153-AC-1")]
#[test]
fn a_record_committed_after_its_run_qualifies_while_the_analysed_material_is_unchanged() {
    let mut flow = Flow::committed();
    let rows = flow.rows();
    assert!(qualified(&rows), "{rows:#?}");

    // The admitted bundle may be committed beside the records.
    let bundle = flow
        .repo
        .path()
        .join("spec/evidence/execution-observation.dsse.json");
    std::fs::write(&bundle, "{}").unwrap();
    commit(flow.repo.path(), "keep the signed bundle");
    flow.bundle = bundle.to_str().unwrap().to_owned();
    let rows = flow.rows();
    assert!(qualified(&rows), "{rows:#?}");

    // Later evidence records are not analysed material.
    std::fs::create_dir_all(flow.repo.path().join("spec/evidence/runs/OTHER")).unwrap();
    std::fs::write(flow.repo.path().join("spec/evidence/runs/OTHER/note"), "x").unwrap();
    commit(flow.repo.path(), "another record");
    let rows = flow.rows();
    assert!(qualified(&rows), "{rows:#?}");
}

#[trace("FR-184-AC-27", "FR-116-AC-7")]
#[test]
fn changed_or_uncommitted_material_is_wrong_revision() {
    let flow = Flow::committed();
    let package = flow.repo.path().join(PACKAGE);
    let original = std::fs::read(&package).unwrap();
    let wrong = |flow: &Flow| {
        let rows = flow.rows();
        assert!(
            refused(&rows, "wrong-revision", "performed revision"),
            "{rows:#?}"
        );
    };

    std::fs::write(&package, "{\"analysed\":2}\n").unwrap();
    wrong(&flow);
    std::fs::write(&package, &original).unwrap();

    let untracked = flow.repo.path().join("untracked.txt");
    std::fs::write(&untracked, "x").unwrap();
    wrong(&flow);
    std::fs::remove_file(&untracked).unwrap();

    // A file of the store that is not a record directory is material too.
    let suites = flow.repo.path().join("spec/evidence/suites.md");
    std::fs::write(&suites, "# Suites\n").unwrap();
    wrong(&flow);
    std::fs::remove_file(&suites).unwrap();

    std::fs::write(&package, "{\"analysed\":2}\n").unwrap();
    commit(flow.repo.path(), "owner: change the package");
    wrong(&flow);
}

#[trace("FR-184-AC-27", "FR-116-AC-7")]
#[test]
fn a_run_on_a_commit_that_is_not_an_ancestor_is_wrong_revision() {
    let flow = Flow::committed();
    // The same tree as the performed commit, on a line HEAD does not hold.
    let tree = format!("{}^{{tree}}", flow.performed);
    let side = git(
        flow.repo.path(),
        &["commit-tree", &tree, "-p", &flow.performed, "-m", "side"],
    );
    let introduced = git(flow.repo.path(), &["rev-parse", "HEAD"]);
    for performed in [side.as_str(), "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"] {
        let rows = flow.rows_in(flow.repo.path(), &introduced, performed);
        assert!(
            refused(&rows, "wrong-revision", "performed revision"),
            "{rows:#?}"
        );
    }
}

#[trace("FR-153-AC-16")]
#[test]
fn an_unsigned_introducing_commit_admits_no_actor() {
    let flow = Flow::recorded();
    commit(flow.repo.path(), "record without a signature");
    // A later signed commit does not introduce the pair.
    commit(flow.repo.path(), "owner: later");
    let rows = flow.rows();
    assert!(
        refused(&rows, "qualification-rejected", "actor authority"),
        "{rows:#?}"
    );
}

/// In a shallow clone the boundary commit appears to add every file, so a
/// signed tip would stand in for whoever introduced the pair.
#[trace("FR-153-AC-18", "FR-184-AC-27")]
#[test]
fn a_shallow_clone_admits_neither_the_actor_nor_the_revision() {
    let flow = Flow::recorded();
    commit(flow.repo.path(), "record without a signature");
    let tip = commit(flow.repo.path(), "owner: later");
    let clone = tempfile::tempdir().unwrap();
    let target = clone.path().join("shallow");
    let source = format!("file://{}", flow.repo.path().display());
    git(
        flow.repo.path(),
        &[
            "clone",
            "-q",
            "--depth",
            "1",
            &source,
            target.to_str().unwrap(),
        ],
    );
    // The run is claimed for the tip itself, so only the shallow history stands
    // between it and a positive decision.
    let rows = flow.rows_in(&target, &tip, &tip);
    assert!(
        refused(&rows, "unevaluated", "actor authority"),
        "{rows:#?}"
    );
    assert!(
        refused(&rows, "unevaluated", "performed revision"),
        "{rows:#?}"
    );
}
