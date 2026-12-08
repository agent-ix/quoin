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
