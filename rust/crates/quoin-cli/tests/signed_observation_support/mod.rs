// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Stand-ins for the two programs the host asks about a signed execution
//! observation: the Engineering Assurance verifier and `gh`.

#![allow(
    clippy::unwrap_used,
    reason = "a failed fixture setup IS the failure report"
)]

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::json;

pub(crate) struct Hosts {
    pub(crate) engineering_assurance: PathBuf,
    pub(crate) allowed_signers: PathBuf,
    path: String,
}

impl Hosts {
    /// Point a `quoin` read command at these stand-ins.
    pub(crate) fn apply(&self, command: &mut Command) {
        command
            .env("PATH", &self.path)
            .arg("--engineering-assurance")
            .arg(&self.engineering_assurance)
            .arg("--allowed-signers")
            .arg(&self.allowed_signers)
            .args(["--github-repository", "agent-ix/quoin"]);
    }
}

/// A verifier that reports one verified observation of `revision`, and a `gh`
/// that reports the matching run, job, artifact and owner.
pub(crate) fn hosts(directory: &Path, revision: &str) -> Hosts {
    let verified = json!({
        "protocol": "engineering-assurance.execution-observation-verify-result/v1",
        "status": "verified",
        "repository": "agent-ix/quoin",
        "workflow_path": ".github/workflows/evidence-observation.yml",
        "ref": "refs/heads/main",
        "commit": revision,
        "run_id": 100,
        "run_attempt": 1,
        "event": "workflow_dispatch",
        "predicate": {
            "version": 1,
            "job": "analysis",
            "selection": {"targets": []},
            "invocations": [],
        },
    });
    let engineering_assurance = directory.join("engineering-assurance");
    quoin_test_support::write_script(
        &engineering_assurance,
        format!(
            "#!/bin/sh\nif [ \"$1\" = --version ]; then echo 'engineering-assurance 0.10.1'; exit 0; fi\ncat >/dev/null\nprintf '%s\\n' '{verified}'\n"
        )
        .as_bytes(),
    )
    .unwrap();
    let attempt = json!({
        "id": 100, "run_attempt": 1, "head_sha": revision,
        "triggering_actor": {"login": "owner1"},
    });
    let jobs = json!({"jobs": [
        {"name": "analysis", "conclusion": "success", "labels": ["ubuntu-24.04"]}
    ]});
    let artifacts = json!({"artifacts": [
        {"name": "execution-observation-analysis-1", "expired": false, "workflow_run": {"id": 100}}
    ]});
    let membership = json!({"role": "admin", "state": "active"});
    quoin_test_support::write_script(
        &directory.join("gh"),
        format!(
            "#!/bin/sh\ncase \"$2\" in\n*/jobs*) echo '{jobs}';;\n*/artifacts*) echo '{artifacts}';;\n*/memberships/*) echo '{membership}';;\n*) echo '{attempt}';;\nesac\n"
        )
        .as_bytes(),
    )
    .unwrap();
    let allowed_signers = directory.join("allowed_signers");
    std::fs::write(&allowed_signers, "fixture\n").unwrap();
    Hosts {
        engineering_assurance,
        allowed_signers,
        path: format!(
            "{}:{}",
            directory.display(),
            std::env::var("PATH").unwrap_or_default()
        ),
    }
}
