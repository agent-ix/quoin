// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The evidence-observation workflow is the only trusted CI producer (FR-116):
//! it runs on a `v*` tag push or a dispatch, refuses every other ref, signs with
//! the OIDC token, and observes through `quoin observe`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use ix_trace_rs::trace;
use serde_yaml_ng::Value;
use std::fs;
use std::path::PathBuf;

fn read(relative: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .join(relative);
    fs::read_to_string(&path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
}

fn steps(workflow: &Value) -> Vec<&Value> {
    workflow["jobs"]["observe"]["steps"]
        .as_sequence()
        .expect("observe job has steps")
        .iter()
        .collect()
}

fn runs(workflow: &Value) -> Vec<&str> {
    steps(workflow)
        .into_iter()
        .filter_map(|step| step["run"].as_str())
        .collect()
}

#[trace("FR-116-AC-23")]
#[test]
fn the_observation_workflow_runs_only_on_a_v_tag_and_may_sign() {
    let workflow: Value =
        serde_yaml_ng::from_str(&read(".github/workflows/evidence-observation.yml")).unwrap();
    let events = workflow["on"].as_mapping().expect("events");
    assert_eq!(events.len(), 2, "a tag push and a dispatch, nothing else");
    assert_eq!(
        events[&Value::String("push".into())]["tags"][0].as_str(),
        Some("v*")
    );
    assert!(events.contains_key(Value::String("workflow_dispatch".into())));
    assert!(
        events[&Value::String("push".into())]
            .get("branches")
            .is_none()
    );

    let job = &workflow["jobs"]["observe"];
    let permissions = job["permissions"].as_mapping().expect("job permissions");
    assert_eq!(permissions.len(), 3);
    assert_eq!(job["permissions"]["contents"].as_str(), Some("read"));
    assert_eq!(job["permissions"]["id-token"].as_str(), Some("write"));
    assert_eq!(job["permissions"]["attestations"].as_str(), Some("write"));
    assert_eq!(workflow["permissions"]["contents"].as_str(), Some("read"));
    assert_eq!(job["name"].as_str(), Some("observe"));

    // The guard comes before anything is checked out or run.
    let first = steps(&workflow)[0];
    let guard = first["run"].as_str().expect("the first step is the guard");
    assert!(guard.contains("refs/tags/v*"));
    assert!(guard.contains("exit 1"));
    assert_eq!(first["env"]["REF"].as_str(), Some("${{ github.ref }}"));
}

#[trace("FR-116-AC-3", "FR-116-AC-4", "FR-116-AC-5", "FR-116-AC-9")]
#[test]
fn the_observation_workflow_journals_every_gate_step_and_signs_the_predicate() {
    let workflow: Value =
        serde_yaml_ng::from_str(&read(".github/workflows/evidence-observation.yml")).unwrap();
    let commands = runs(&workflow);
    let observed = |needle: &str| {
        commands
            .iter()
            .position(|command| command.contains(needle))
            .unwrap_or_else(|| panic!("no step runs {needle}"))
    };
    let build_inputs = observed("make build-inputs");
    let cargo_build = observed("cargo build --locked -p quoin-cli");
    let defaults = observed("quoin module ensure-defaults");
    assert!(build_inputs < cargo_build && cargo_build < defaults);

    let workspace = observed("--id clippy-workspace");
    let second = observed("--id clippy-model");
    let doctest = observed("quoin observe doctest");
    let seal = observed("quoin observe seal");
    assert!(defaults < workspace && workspace < second && second < doctest && doctest < seal);
    for lane in [workspace, second] {
        assert!(commands[lane].contains("-- -D warnings"));
        assert!(commands[lane].contains("--procedure make-lint"));
    }
    assert!(commands[seal].contains("--job"));

    let signing = steps(&workflow)
        .into_iter()
        .find(|step| {
            step["uses"]
                .as_str()
                .is_some_and(|action| action.starts_with("actions/attest@"))
        })
        .expect("a signing step");
    assert_eq!(
        signing["with"]["predicate-type"].as_str(),
        Some("application/vnd.agent-ix.execution-observation.v1+json")
    );
    let release = read(".github/workflows/native-release-build.yml");
    let pinned = signing["uses"].as_str().unwrap();
    assert!(
        release.contains(pinned),
        "the signing action is pinned to the SHA the release workflow uses"
    );
}

#[trace("FR-116-AC-23")]
#[test]
fn the_workflow_identity_policy_trusts_the_observation_workflow_on_v_tags_only() {
    let policy: serde_json::Value =
        serde_json::from_str(&read(".engineering-assurance/workflow-identities.json")).unwrap();
    let entry = policy["identities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["role"] == "execution_observer")
        .expect("an execution_observer entry");
    assert_eq!(
        entry["workflow_path"],
        ".github/workflows/evidence-observation.yml"
    );
    assert_eq!(entry["event"], "push");
    assert_eq!(entry["source_ref_prefix"], "refs/tags/v");
    assert!(entry.get("ref").is_none());
}
