// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The evidence-observation workflow is the only trusted CI producer (FR-116):
//! it runs on a `v*` tag push, refuses every other ref, signs with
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

fn steps_of(workflow: &Value) -> Vec<&Value> {
    workflow["jobs"]["observe"]["steps"]
        .as_sequence()
        .expect("observe job has steps")
        .iter()
        .collect()
}

fn runs(workflow: &Value) -> Vec<&str> {
    steps_of(workflow)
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
    assert_eq!(events.len(), 1, "a tag push, nothing else");
    assert_eq!(
        events[&Value::String("push".into())]["tags"][0].as_str(),
        Some("v*")
    );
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
    let first = steps_of(&workflow)[0];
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
    let step_of = |needle: &str| {
        commands
            .iter()
            .position(|command| command.contains(needle))
            .unwrap_or_else(|| panic!("no step runs {needle}"))
    };
    let build_inputs = step_of("make build-inputs");
    let cargo_build = step_of("cargo build --locked -p quoin-cli");
    let defaults = step_of("quoin module ensure-defaults");
    assert!(build_inputs < cargo_build && cargo_build < defaults);

    // Both lanes and the doctest run are journalled in one step, in order.
    let observed = step_of("--id clippy-workspace");
    let steps = commands[observed];
    let at = |needle: &str| steps.find(needle).unwrap_or_else(|| panic!("no {needle}"));
    assert!(at("--id fmt") < at("--id clippy-workspace"));
    assert!(at("--id clippy-workspace") < at("--id clippy-model"));
    assert!(at("--id clippy-model") < at("quoin observe doctest"));
    for lane in ["--id clippy-workspace", "--id clippy-model"] {
        let line = steps.lines().find(|line| line.contains(lane)).unwrap();
        assert!(line.contains("-- -D warnings"));
        assert!(line.contains("--procedure make-lint"));
    }
    // A failed step is recorded, and the job fails only after signing.
    assert!(steps.contains("set +e"));
    let results = step_of("quoin observe results");
    let record = step_of("quoin evidence record --suite SUITE-006");
    let seal = step_of("quoin observe seal");
    assert!(observed < results && results <= record && record < seal);
    assert!(commands[seal].contains("--job"));
    assert!(commands[seal].contains("--results"));
    assert!(!commands[seal].contains("--target"));
    let last = steps_of(&workflow).into_iter().last().expect("a last step");
    assert_eq!(last["if"].as_str(), Some("always()"));

    let signing = steps_of(&workflow)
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

#[trace("FR-184-AC-28")]
#[test]
fn the_observe_job_runs_the_analysis_act_and_seals_its_record_with_the_others() {
    let workflow: Value =
        serde_yaml_ng::from_str(&read(".github/workflows/evidence-observation.yml")).unwrap();
    let commands = runs(&workflow);
    let step_of = |needle: &str| {
        commands
            .iter()
            .position(|command| command.contains(needle))
            .unwrap_or_else(|| panic!("no step runs {needle}"))
    };
    let install = step_of("cargo install --locked");
    let observed = step_of("--id run-package");
    let record = step_of("--suite SUITE-007");
    let seal = step_of("quoin observe seal");
    assert!(install < observed && observed < record && record < seal);

    let install = commands[install];
    for tool in [
        "z3-4.13.3-x64-glibc-2.35.zip",
        "cvc5-Linux-x86_64-static.zip",
        "--bin filament-analyze",
        "--bin engineering-assurance",
    ] {
        assert!(install.contains(tool), "{tool}");
    }
    assert!(install.contains("sha256sum --check"));

    let act = commands[observed]
        .lines()
        .find(|line| line.contains("--id run-package"))
        .unwrap();
    assert!(act.contains("--procedure run-package"));
    for argument in [
        "filament-analyze\" run-package",
        "--package",
        ".github/evidence-observation/contract-package.json",
        "--z3",
        "--cvc5",
        "--producer-execute",
        "--output",
    ] {
        assert!(act.contains(argument), "{argument}");
    }
    assert!(commands[record].contains("--discharges FR-184-AC-27"));
    assert!(commands[record].contains("--adapter differential-report"));
    for subject in [
        "\"$RECORD\"",
        "\"$ANALYSIS_RECORD\"",
        "\"$ANALYSIS_PROJECTION\"",
    ] {
        assert!(commands[seal].contains(subject), "{subject}");
    }
    assert!(commands[seal].contains("\"$ANALYSIS_RESULTS\""));
    assert!(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../../.github/evidence-observation/contract-package.json")
            .is_file()
    );
}
