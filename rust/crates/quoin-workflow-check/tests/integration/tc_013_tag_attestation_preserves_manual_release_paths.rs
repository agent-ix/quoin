// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Quoin's release workflows preserve manual publish gates beside tag attestation.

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

fn workflow(name: &str) -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../.github/workflows")
        .join(name);
    let source = fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("read workflow {}: {error}", path.display()));
    serde_yaml_ng::from_str(&source)
        .unwrap_or_else(|error| panic!("parse workflow {}: {error}", path.display()))
}

fn only_event<'a>(workflow: &'a Value, name: &str) -> &'a Value {
    let events = workflow["on"]
        .as_mapping()
        .expect("workflow has event mapping");
    assert_eq!(events.len(), 1, "workflow must keep one trigger");
    &events[&Value::String(name.to_owned())]
}

#[trace("FR-112-AC-5")]
#[test]
fn tc_013_tag_attestation_preserves_manual_release_paths() {
    let release = workflow("release.yml");
    let manual = only_event(&release, "workflow_dispatch");
    let publish = &manual["inputs"]["publish"];
    assert_eq!(publish["default"].as_bool(), Some(false));
    assert_eq!(
        release["jobs"]["publish-npm"]["if"].as_str(),
        Some("github.ref == 'refs/heads/main'")
    );

    let publish_step = release["jobs"]["publish-npm"]["steps"]
        .as_sequence()
        .expect("npm workflow has steps")
        .iter()
        .find(|step| step["name"].as_str() == Some("Package and publish the npm distribution"))
        .expect("npm publish step exists");
    assert_eq!(
        publish_step["with"]["publish"].as_str(),
        Some("${{ inputs.publish }}")
    );

    let smoke_job = &release["jobs"]["smoke-npm"];
    assert_eq!(smoke_job["needs"].as_str(), Some("publish-npm"));
    assert_eq!(smoke_job["if"].as_str(), Some("inputs.publish"));
    let smoke_steps = smoke_job["steps"]
        .as_sequence()
        .expect("npm smoke job has steps");
    for name in [
        "Install and verify the published package on Unix",
        "Install and verify the published package on Windows",
    ] {
        assert!(
            smoke_steps
                .iter()
                .any(|step| step["name"].as_str() == Some(name)),
            "post-publish smoke job includes {name}"
        );
    }

    let native_release = workflow("native-release.yml");
    only_event(&native_release, "workflow_dispatch");

    let tag_attestation = workflow("tag-attestation.yml");
    let push = only_event(&tag_attestation, "push");
    assert_eq!(push["tags"][0].as_str(), Some("v*"));
    let jobs = tag_attestation["jobs"]
        .as_mapping()
        .expect("workflow has jobs");
    for job in jobs.values() {
        if let Some(needs) = job.get("needs") {
            let dependencies = needs.as_sequence().expect("job dependencies are a list");
            for dependency in dependencies {
                let dependency = dependency.as_str().expect("dependency is a job name");
                assert!(
                    jobs.contains_key(Value::String(dependency.to_owned())),
                    "tag workflow dependency {dependency} must name a local job"
                );
                assert!(!matches!(dependency, "publish" | "publish-npm"));
            }
        }
    }
    let attest = &tag_attestation["jobs"]["attest"];
    assert_eq!(
        attest["with"]["quoin_tooling_tag"].as_str(),
        Some("0.40.1"),
        "the candidate attestation uses the latest Quoin version published before this release"
    );
    assert!(
        attest["uses"]
            .as_str()
            .expect("tag attestation calls a reusable workflow")
            .starts_with(
                "agent-ix/engineering-assurance/.github/workflows/release-attestation.yml@"
            )
    );
}

#[trace("FR-186-AC-2")]
#[test]
fn tc_fr186_shared_consumer_receives_uploaded_release_evidence() {
    let tag_attestation = workflow("tag-attestation.yml");
    let build = &tag_attestation["jobs"]["build"];
    assert_eq!(build["with"]["include_evidence"].as_bool(), Some(true));

    let attest = &tag_attestation["jobs"]["attest"];
    let dependencies = attest["needs"]
        .as_sequence()
        .expect("attestation job dependencies");
    assert!(
        dependencies
            .iter()
            .any(|dependency| dependency.as_str() == Some("build")),
        "the shared consumer waits for the release-evidence producer"
    );
    assert_eq!(
        attest["with"]["evidence_artifact"].as_str(),
        Some("release-evidence"),
        "the shared consumer receives the uploaded retained evidence"
    );
    assert!(
        attest.get("if").is_none(),
        "failed evidence production must skip the consumer"
    );

    let native_build = workflow("native-release-build.yml");
    let steps = native_build["jobs"]["evidence"]["steps"]
        .as_sequence()
        .expect("native package steps");
    let run_evidence = steps
        .iter()
        .position(|step| {
            step["name"].as_str() == Some("Run and validate retained release evidence")
        })
        .expect("retained evidence producer step exists");
    let upload = steps
        .iter()
        .position(|step| {
            step["uses"].as_str() == Some("actions/upload-artifact@v7")
                && step["with"]["name"].as_str() == Some("release-evidence")
        })
        .expect("release evidence upload exists");
    assert!(
        run_evidence < upload,
        "the evidence artifact uploads only after the suite attempt and provenance are prepared"
    );
    let upload_step = &steps[upload];
    assert!(upload_step.get("if").is_none());
    assert_ne!(
        upload_step["continue-on-error"].as_bool(),
        Some(true),
        "artifact upload failure must stop downstream attestation"
    );
}

#[trace("FR-186-AC-10")]
#[test]
fn tc_fr186_linux_release_preflight_is_opt_in_and_unsigned() {
    let trial = workflow("linux-resource-trial.yml");
    let dispatch = only_event(&trial, "workflow_dispatch");
    let preflight = &dispatch["inputs"]["release_preflight"];
    assert_eq!(preflight["type"], "boolean");
    assert_eq!(preflight["default"].as_bool(), Some(false));

    let steps = trial["jobs"]["linux"]["steps"]
        .as_sequence()
        .expect("resource trial steps");
    assert_eq!(steps[0]["with"]["ref"], "${{ github.sha }}");
    let native = workflow("native-release-build.yml");
    let source_steps = native["jobs"]["evidence"]["steps"]
        .as_sequence()
        .expect("release evidence steps");
    let process_fixture = |step: &&Value| {
        step["with"]["repository"].as_str() == Some("agent-ix/spec-artifacts-process")
    };
    let pin = source_steps
        .iter()
        .find(process_fixture)
        .expect("native fixture")["with"]["ref"]
        .as_str()
        .expect("native fixture ref");
    assert_eq!(
        steps.iter().find(process_fixture).expect("trial fixture")["with"]["ref"],
        format!("${{{{ inputs.release_preflight && '{pin}' || 'main' }}}}")
    );

    let workspace = steps
        .iter()
        .position(|step| step["id"].as_str() == Some("tests"))
        .expect("workspace test step");
    let workspace_command = steps[workspace]["run"].as_str().expect("workspace command");
    assert!(workspace_command.contains("--workspace --exclude quoin-jev --profile evidence"));
    assert!(
        workspace_command.contains("inputs.release_preflight && '--fail-fast' || '--no-fail-fast'")
    );
    let jev = steps
        .iter()
        .position(|step| step["name"].as_str() == Some("Run Jev release evidence tests"))
        .expect("Jev test step");
    assert!(workspace < jev);
    assert_eq!(steps[jev]["if"], "inputs.release_preflight");
    assert_eq!(
        steps[jev]["run"],
        "cargo nextest run --locked -p quoin-jev --profile evidence --fail-fast"
    );

    for name in [
        "Render resource trial report",
        "Package resource trial evidence",
        "Sign resource trial package",
        "Upload viewable report and signed evidence",
    ] {
        let step = steps
            .iter()
            .find(|step| step["name"].as_str() == Some(name))
            .unwrap_or_else(|| panic!("missing resource report step {name}"));
        assert_eq!(
            step["if"],
            "${{ always() && !cancelled() && !inputs.release_preflight }}"
        );
    }
}

#[trace("FR-186-AC-1")]
#[test]
fn release_checks_run_on_the_tag_and_block_manual_publication() {
    let tag = workflow("tag-attestation.yml");
    let checks = &tag["jobs"]["release-checks"];
    assert_eq!(checks["needs"][0], "build");
    assert_eq!(checks["permissions"]["contents"], "read");
    let steps = checks["steps"].as_sequence().expect("release checks");
    assert_eq!(steps[0]["with"]["ref"], "${{ github.sha }}");
    assert_eq!(steps[1]["with"]["name"], "release-evidence");
    let binding = steps
        .iter()
        .find(|step| step["id"] == "bindings")
        .expect("binding check");
    assert_eq!(binding["run"], "make release-binding-test");
    assert_eq!(
        binding["env"]["QUOIN_RELEASE_REVISION"],
        "${{ github.sha }}"
    );
    assert_eq!(
        binding["env"]["QUOIN_RELEASE_EVIDENCE_DIR"],
        steps[1]["with"]["path"]
    );
    let reject = steps.last().expect("terminal check");
    assert_eq!(
        reject["if"],
        "always() && steps.bindings.outcome != 'success'"
    );
    assert_eq!(reject["run"], "exit 1");
    let manual = workflow("native-release.yml");
    assert_eq!(manual["jobs"]["build"]["needs"], "verify-tag");
    let verify = manual["jobs"]["verify-tag"]["steps"].as_sequence().unwrap();
    let run = verify.last().unwrap()["run"].as_str().unwrap();
    assert!(run.contains("--workflow tag-attestation.yml --event push"));
    assert!(run.contains("--branch \"$TAG\" --commit \"$REVISION\" --limit 1"));
    assert!(run.contains("grep -Fx success"));
}
