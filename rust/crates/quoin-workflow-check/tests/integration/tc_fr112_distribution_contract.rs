// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Release workflows preserve Quoin's npm distribution contract.

#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "workflow contract assertions panic to report the violated release obligation"
)]

use base64::{Engine as _, engine::general_purpose::STANDARD};
use flate2::{Compression, write::GzEncoder};
use ix_trace_rs::trace;
use serde_json::{Value as JsonValue, json};
use serde_yaml_ng::Value;
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};
use tempfile::TempDir;

fn workflow(name: &str) -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../.github/workflows")
        .join(name);
    let source = fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("read workflow {}: {error}", path.display()));
    serde_yaml_ng::from_str(&source)
        .unwrap_or_else(|error| panic!("parse workflow {}: {error}", path.display()))
}

fn steps<'a>(workflow: &'a Value, job: &str) -> &'a [Value] {
    workflow["jobs"][job]["steps"]
        .as_sequence()
        .expect("workflow job has steps")
}

fn step<'a>(workflow: &'a Value, job: &str, name: &str) -> &'a Value {
    steps(workflow, job)
        .iter()
        .find(|step| step["name"].as_str() == Some(name))
        .unwrap_or_else(|| panic!("workflow job {job} has step {name}"))
}

fn run(step: &Value) -> &str {
    step["run"]
        .as_str()
        .expect("workflow step has a shell script")
}

fn value_contains_string(value: &Value, search: &str) -> bool {
    match value {
        Value::String(text) => text.contains(search),
        Value::Sequence(items) => items.iter().any(|item| value_contains_string(item, search)),
        Value::Mapping(entries) => entries.iter().any(|(key, value)| {
            value_contains_string(key, search) || value_contains_string(value, search)
        }),
        _ => false,
    }
}

#[trace("FR-112-AC-1")]
#[test]
fn tc_fr112_npm_release_smokes_the_version_on_every_supported_platform() {
    let release = workflow("release.yml");
    let job = &release["jobs"]["smoke-npm"];
    assert_eq!(job["needs"].as_str(), Some("publish-npm"));
    assert_eq!(job["if"].as_str(), Some("inputs.publish"));

    let platforms = job["strategy"]["matrix"]["include"]
        .as_sequence()
        .expect("npm smoke matrix lists each supported platform");
    let observed: Vec<_> = platforms
        .iter()
        .map(|platform| {
            (
                platform["target"].as_str().expect("platform target"),
                platform["native-package"]
                    .as_str()
                    .expect("platform package"),
            )
        })
        .collect();
    assert_eq!(
        observed,
        [
            ("linux-x64", "quoin-linux-x64"),
            ("linux-arm64", "quoin-linux-arm64"),
            ("darwin-arm64", "quoin-darwin-arm64"),
            ("win32-x64", "quoin-win32-x64"),
        ]
    );

    let unix = run(step(
        &release,
        "smoke-npm",
        "Install and verify the published package on Unix",
    ));
    assert!(unix.contains("npm install --global --prefix"), "{unix}");
    assert!(unix.contains("@agent-ix/quoin@${VERSION}"), "{unix}");
    assert!(unix.contains("\"$PREFIX/bin/quoin\" --version"), "{unix}");
    assert!(
        unix.contains("[ \"$actual_version\" != \"$VERSION\" ]"),
        "{unix}"
    );
    assert!(
        unix.contains("quoin-workflow-check smoke")
            && unix.contains("@agent-ix/ix-flow/bin/ix-flow.js"),
        "linux-x64 install keeps the packaged workflow integration smoke: {unix}"
    );

    let windows = run(step(
        &release,
        "smoke-npm",
        "Install and verify the published package on Windows",
    ));
    assert!(
        windows.contains("npm install --global --prefix"),
        "{windows}"
    );
    assert!(
        windows.contains("\"@agent-ix/quoin@$version\""),
        "{windows}"
    );
    assert!(
        windows.contains("Join-Path $prefix 'quoin.cmd'"),
        "{windows}"
    );
    assert!(windows.contains("$actualVersion -ne $version"), "{windows}");
}

#[trace("FR-112-AC-2")]
#[test]
fn tc_fr112_npm_repack_requires_the_selected_release_manifest_assets() {
    let release = workflow("release.yml");
    assert_eq!(
        step(&release, "publish-npm", "Download the release")["env"]["TAG"].as_str(),
        Some("${{ inputs.tag }}")
    );
    assert!(
        run(step(&release, "publish-npm", "Download the release"))
            .contains("gh release download \"$TAG\" --repo \"$GITHUB_REPOSITORY\" -D release")
    );

    let version = run(step(&release, "publish-npm", "Compute the npm version"));
    assert!(version.contains("VERSION=${TAG#v}"), "{version}");

    let manifest = run(step(&release, "publish-npm", "Verify the release manifest"));
    for required in [
        ".schema_version == 2",
        ".version == $v",
        "(.artifacts | length == 4)",
    ] {
        assert!(
            manifest.contains(required),
            "manifest check omits {required}: {manifest}"
        );
    }

    let extract = run(step(&release, "publish-npm", "Extract release assets"));
    assert!(extract.contains("jq -c '.artifacts[]' release/quoin-update-manifest.json"));
    assert!(extract.contains("file=\"release/$asset\""));
    assert!(extract.contains("test -f \"$file\""));
    assert!(extract.contains("case \"$archive\" in"));

    let packaging = step(
        &release,
        "publish-npm",
        "Package and publish the npm distribution",
    );
    assert_eq!(
        packaging["uses"].as_str(),
        Some("agent-ix/nodejs-actions/publish-native-npm@main")
    );
    assert_eq!(
        packaging["with"]["artifacts-dir"].as_str(),
        Some("artifacts")
    );

    for build in steps(&release, "publish-npm") {
        let Some(script) = build["run"].as_str() else {
            continue;
        };
        assert!(
            !script.contains("cargo build --release -p quoin-cli"),
            "{script}"
        );
        assert!(
            !script.contains("cargo build --release --bin quoin"),
            "{script}"
        );
    }
}

#[trace("FR-112-AC-8")]
#[test]
fn tc_fr112_tag_attestation_retains_the_computed_criterion_matrix() {
    let build = workflow("native-release-build.yml");
    let evidence = run(step(
        &build,
        "evidence",
        "Run and validate retained release evidence",
    ));
    assert!(evidence.contains("quoin matrix --repo . --json"));
    assert!(evidence.contains(
        "cp -- \"$RUNNER_TEMP/quoin-test-matrix.json\" spec/evidence/criterion-matrix.json"
    ));

    let upload = steps(&build, "evidence")
        .iter()
        .find(|step| {
            step["uses"]
                .as_str()
                .is_some_and(|reference| reference.starts_with("actions/upload-artifact@"))
                && step["with"]["name"].as_str() == Some("release-evidence")
        })
        .expect("tag evidence artifact is uploaded");
    assert_eq!(upload["with"]["path"].as_str(), Some("spec/evidence/"));
}

#[trace("FR-186-AC-9")]
#[test]
fn tc_fr186_assurance_handoff_uses_the_checksum_pinned_renderer() {
    let build = workflow("native-release-build.yml");
    let install = step(
        &build,
        "evidence",
        "Install the frozen assurance report renderer",
    );
    let handoff = step(
        &build,
        "evidence",
        "Produce the frozen assurance package handoff",
    );
    let position = |target| {
        steps(&build, "evidence")
            .iter()
            .position(|step| step == target)
            .expect("step is in the evidence job")
    };
    assert!(position(install) < position(handoff));
    for step in [install, handoff] {
        assert_eq!(
            step["if"].as_str(),
            Some("steps.suite.outputs.evidence_suite_passed == 'true'")
        );
    }
    assert_eq!(
        install["env"]["RENDERER_ARCHIVE"].as_str(),
        Some("quoin-v0.46.0-x86_64-unknown-linux-gnu.tar.gz")
    );
    assert_eq!(
        install["env"]["RENDERER_SHA256"].as_str(),
        Some("94ad8cf3fd5fc89b59688d3b6cc85b3ee0fdba5c718df552b8a643edb44706e2")
    );
    let installer = run(install);
    assert!(installer.starts_with("set -euo pipefail\n"));
    assert!(installer.contains("gh release download v0.46.0"));
    assert!(installer.contains("--repo agent-ix/quoin"));
    assert!(installer.contains("--pattern \"$RENDERER_ARCHIVE\""));
    assert!(installer.contains("--dir \"$RUNNER_TEMP/quoin-renderer\""));
    assert!(
        installer.contains("renderer_archive=\"$RUNNER_TEMP/quoin-renderer/$RENDERER_ARCHIVE\"")
    );
    let check = installer
        .find("printf '%s  %s\\n' \"$RENDERER_SHA256\" \"$renderer_archive\" | sha256sum --check --strict")
        .expect("the downloaded renderer archive must match its pinned digest");
    let extract = installer
        .find("tar -xzf \"$renderer_archive\" -C \"$RUNNER_TEMP/quoin-renderer\"")
        .expect("extract the verified renderer archive");
    assert!(check < extract);
    assert!(installer.contains("--no-same-owner --no-same-permissions quoin"));
    assert!(
        installer
            .contains("test \"$(\"$RUNNER_TEMP/quoin-renderer/quoin\" --version)\" = \"0.46.0\"")
    );

    let script = run(handoff);
    assert!(script.contains("--arg artifacts \"$GITHUB_WORKSPACE/release-artifacts\""));
    assert!(script.contains("--arg renderer \"$RUNNER_TEMP/quoin-renderer/quoin\""));
    assert!(script.contains("rendererExecutable:$renderer"));
    assert!(script.contains("quoin.release-assurance-handoff-request/v1"));
    assert!(!script.contains("renderer_archive"));
}

fn assert_first_party_crates_are_unpublished() {
    let repository = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let workspace_path = repository.join("rust/Cargo.toml");
    let manifest = fs::read_to_string(&workspace_path).expect("workspace manifest is readable");
    let workspace = manifest
        .split_once("[workspace.package]")
        .expect("workspace package policy exists")
        .1;
    assert!(
        workspace
            .lines()
            .any(|line| line.trim() == "publish = false"),
        "first-party Rust crates inherit the unpublished workspace policy"
    );
    let crates = repository.join("rust/crates");
    for entry in fs::read_dir(&crates).expect("first-party crate directory") {
        let entry = entry.expect("crate directory entry");
        if !entry.path().is_dir() {
            continue;
        }
        let path = entry.path().join("Cargo.toml");
        if !path.is_file() {
            continue;
        }
        let crate_manifest = fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("read crate manifest {}: {error}", path.display()));
        assert!(
            crate_manifest
                .lines()
                .any(|line| line.trim() == "publish.workspace = true"),
            "{} must inherit the unpublished workspace package policy",
            path.display()
        );
        assert!(
            !crate_manifest
                .lines()
                .any(|line| line.trim_start().starts_with("publish = ")),
            "{} must not declare a crates.io publication target",
            path.display()
        );
    }
}

#[trace("FR-102-AC-7")]
#[test]
fn tc_fr102_first_party_crates_and_both_release_channels_share_native_assets() {
    assert_first_party_crates_are_unpublished();
    let build = workflow("native-release-build.yml");
    let uploaded = steps(&build, "assemble")
        .iter()
        .find(|step| {
            step["uses"].as_str() == Some("actions/upload-artifact@v7")
                && step["with"]["name"].as_str() == Some("release-artifacts")
        })
        .expect("native release build publishes the archive artifact");
    assert_eq!(uploaded["with"]["path"].as_str(), Some("dist/"));
    let checkout = steps(&build, "package")
        .iter()
        .find(|step| step["uses"].as_str() == Some("actions/checkout@v7"))
        .expect("native build checks out the release source");
    assert_eq!(
        checkout["with"]["ref"].as_str(),
        Some("${{ inputs.revision || github.sha }}")
    );
    let native_build = run(step(&build, "package", "Build the native quoin artifact"));
    assert!(
        native_build.contains("cargo build --locked --release -p quoin-cli --bin quoin"),
        "native assets are built from the selected tag"
    );

    let npm = workflow("release.yml");
    let download = run(step(&npm, "publish-npm", "Download the release"));
    assert!(download.contains("gh release download \"$TAG\""));
    for step in steps(&npm, "publish-npm") {
        let Some(script) = step["run"].as_str() else {
            continue;
        };
        assert!(
            !script.contains("cargo build --release -p quoin-cli"),
            "{script}"
        );
        assert!(
            !script.contains("cargo build --release --bin quoin"),
            "{script}"
        );
    }
}

#[trace("FR-112-AC-7")]
#[test]
#[allow(
    clippy::too_many_lines,
    reason = "one workflow contract test follows validation through isolated publication gates"
)]
fn tc_fr112_manual_release_builds_the_named_tag_without_evidence() {
    let native = workflow("native-release.yml");
    assert_eq!(
        native["on"]["workflow_dispatch"]["inputs"]["tag"]["required"],
        Value::Bool(true)
    );
    assert_eq!(
        native["jobs"]["verify-tag"]["if"].as_str(),
        Some("github.ref == 'refs/heads/main'")
    );
    let tag_check = run(step(&native, "verify-tag", "Confirm the named tag exists"));
    assert!(tag_check.contains("git ls-remote --exit-code --tags origin"));
    assert_eq!(
        native["jobs"]["build"]["needs"],
        serde_yaml_ng::from_str::<Value>("[verify-tag, release-checks]").expect("jobs")
    );
    assert_eq!(
        native["jobs"]["build"]["uses"].as_str(),
        Some("./.github/workflows/native-release-build.yml")
    );
    assert_eq!(native["jobs"]["build"]["permissions"]["contents"], "read");
    assert_eq!(native["jobs"]["build"]["permissions"]["id-token"], "write");
    assert_eq!(
        native["jobs"]["build"]["permissions"]["attestations"],
        "write"
    );
    assert_eq!(native["jobs"]["build"]["with"]["tag"], "${{ inputs.tag }}");
    assert_eq!(
        native["jobs"]["build"]["with"]["revision"],
        "${{ needs.verify-tag.outputs.revision }}"
    );
    assert_eq!(native["jobs"]["build"]["with"]["include_evidence"], false);
    assert!(native["jobs"]["verify-run"].is_null());
    assert!(native["jobs"]["verify-release"].is_null());
    let prepare = &native["jobs"]["prepare-release"];
    assert_eq!(
        prepare["needs"],
        serde_yaml_ng::from_str::<Value>("[verify-tag, build, ix-module]").expect("jobs")
    );
    assert_eq!(prepare["permissions"]["contents"].as_str(), Some("write"));
    assert!(prepare["permissions"]["administration"].is_null());
    let validation = run(step(
        &native,
        "prepare-release",
        "Validate release archives and update manifest",
    ));
    assert!(validation.contains("length == 4"));
    assert!(validation.contains("quoin-update-manifest.json"));
    assert!(validation.contains("release-build-artifacts"));
    assert!(validation.contains("release-assets"));
    assert!(validation.contains("install -m 0644 -- \"$SOURCE/$asset\" \"$DIST/$asset\""));
    assert!(validation.contains("selftest_runners"));
    assert!(
        validation.contains("quoin-selftest-runner-v${VERSION}-x86_64-unknown-linux-gnu.tar.gz")
    );
    assert!(
        validation.contains("quoin-selftest-runner-v${VERSION}-aarch64-unknown-linux-gnu.tar.gz")
    );
    let release = run(step(
        &native,
        "prepare-release",
        "Create the manual GitHub Release draft",
    ));
    assert!(release.contains("gh release create \"$TAG\""));
    assert!(release.contains("commits/refs/tags/$TAG"));
    assert!(
        run(step(
            &native,
            "publish",
            "Publish the compared release draft"
        ))
        .contains("commits/refs/tags/$TAG")
    );
    assert!(release.contains("release-assets"));
    assert!(release.contains("no signed evidence package"));
    assert!(!release.contains("sealed-assurance-package"));
    let restore = run(step(
        &native,
        "prepare-release",
        "Restore and byte-compare the draft assets",
    ));
    assert!(restore.contains("gh release download \"$TAG\""));
    assert!(restore.contains("diff -r --no-dereference"));
    assert!(!release.contains("cargo build"));

    let publish = &native["jobs"]["publish"];
    assert_eq!(publish["needs"].as_str(), Some("prepare-release"));
    assert_eq!(publish["permissions"]["contents"].as_str(), Some("write"));
    assert!(publish["permissions"]["administration"].is_null());
    assert!(!value_contains_string(&native, "attestation_run_id"));
}

#[trace("FR-112-AC-9")]
#[test]
fn tc_fr112_native_release_compares_draft_assets_before_publication() {
    let native = workflow("native-release.yml");
    let release = run(step(
        &native,
        "prepare-release",
        "Create the manual GitHub Release draft",
    ));
    assert!(release.contains("--draft"));
    let restore = run(step(
        &native,
        "prepare-release",
        "Restore and byte-compare the draft assets",
    ));
    assert!(restore.contains("gh release download \"$TAG\""));
    assert!(restore.contains("diff -r --no-dereference"));

    let publish = run(step(
        &native,
        "publish",
        "Publish the compared release draft",
    ));
    assert!(
        publish.contains("gh release edit \"$TAG\" --repo \"$GITHUB_REPOSITORY\" --draft=false")
    );
    assert_eq!(
        native["jobs"]["publish"]["needs"].as_str(),
        Some("prepare-release")
    );
    assert!(publish.contains("--draft=false"));
}

#[allow(
    clippy::too_many_lines,
    reason = "fixture assembles the complete attestation and package contract"
)]
fn release_run_fixture() -> (TempDir, PathBuf, PathBuf, PathBuf) {
    let temporary = tempfile::tempdir().expect("temporary release run fixture");
    let metadata_path = temporary.path().join("run.json");
    let tag_sha_path = temporary.path().join("tag-commit.sha");
    let artifacts = temporary.path().join("artifacts");
    let release_artifacts = artifacts.join("release-artifacts");
    let package_artifacts = artifacts.join("sealed-assurance-package");
    fs::create_dir_all(&release_artifacts).expect("release artifacts directory");
    fs::create_dir_all(&package_artifacts).expect("package artifacts directory");
    fs::write(&tag_sha_path, format!("{}\n", "a".repeat(40))).expect("tag commit sha");
    let run = json!({
        "databaseId": 1234,
        "event": "push",
        "conclusion": "success",
        "status": "completed",
        "headBranch": "v0.40.2",
        "headSha": "a".repeat(40),
        "workflowName": "Tag attestation",
        "workflowDatabaseId": 9001,
        "attempt": 2,
        "path": ".github/workflows/tag-attestation.yml",
        "api_head_sha": "a".repeat(40),
        "api_attempt": 2,
        "referenced_workflows": [
            {
                "path": format!("agent-ix/quoin/.github/workflows/native-release-build.yml@{}", "a".repeat(40)),
                "ref": "refs/tags/v0.40.2",
                "sha": "a".repeat(40)
            },
            {
                "path": "agent-ix/engineering-assurance/.github/workflows/release-attestation.yml@v0.17.2",
                "ref": "refs/tags/v0.17.2",
                "sha": "192296317b5913c9dcfd88f3ae90687318dedb38"
            }
        ]
    });
    fs::write(
        &metadata_path,
        serde_json::to_vec(&run).expect("encode workflow run"),
    )
    .expect("workflow run metadata");
    fs::write(artifacts.join("workflow-id"), b"9001\n").expect("workflow id");

    let names = [
        "quoin-v0.40.2-x86_64-unknown-linux-gnu.tar.gz",
        "quoin-v0.40.2-aarch64-unknown-linux-gnu.tar.gz",
        "quoin-v0.40.2-aarch64-apple-darwin.tar.gz",
        "quoin-v0.40.2-x86_64-pc-windows-msvc.zip",
        "quoin-selftest-runner-v0.40.2-x86_64-unknown-linux-gnu.tar.gz",
        "quoin-selftest-runner-v0.40.2-aarch64-unknown-linux-gnu.tar.gz",
        "quoin-update-manifest.json",
    ];
    let mut members = Vec::new();
    for (index, name) in names.iter().enumerate() {
        let bytes = format!("artifact-{index}").into_bytes();
        fs::write(release_artifacts.join(name), &bytes).expect("release artifact bytes");
        members.push(json!({
            "path": format!("software/{name}"),
            "kind": "software_archive",
            "byteLength": bytes.len(),
            "digest": sha256_hex(&bytes)
        }));
    }
    let report_html = b"<html><body>verified report</body></html>";
    members.push(json!({
        "path": "report/index.html",
        "kind": "html_report",
        "byteLength": report_html.len(),
        "digest": sha256_hex(report_html)
    }));
    let manifest = json!({
        "protocol": "engineering-assurance.package-manifest/v1",
        "version": 1,
        "packageId": "quoin-v0.40.2-run-1234-attempt-2",
        "evidenceSetDigest": "b".repeat(64),
        "members": members,
        "manifestPath": "manifest.json",
        "detachedSignaturePath": "attestations/package-manifest.sigstore.json",
        "attempt": {"protocol":"engineering-assurance.verification-attempt/v1"}
    });
    let manifest_bytes = serde_json::to_vec(&manifest).expect("encode package manifest");
    let mut archive = tar::Builder::new(GzEncoder::new(Vec::new(), Compression::default()));
    let mut report_header = tar::Header::new_gnu();
    report_header.set_size(report_html.len() as u64);
    report_header.set_mode(0o644);
    report_header.set_cksum();
    archive
        .append_data(&mut report_header, "report/index.html", &report_html[..])
        .expect("add report to assurance archive");
    let archive_bytes = archive
        .into_inner()
        .expect("finish tar archive")
        .finish()
        .expect("finish gzip archive");
    fs::write(package_artifacts.join("manifest.json"), &manifest_bytes).expect("package manifest");
    let manifest_sha256 = sha256_hex(&manifest_bytes);
    let statement = json!({
        "_type": "https://in-toto.io/Statement/v1",
        "subject": [{"name": "manifest.json", "digest": {"sha256": manifest_sha256}}],
        "predicate": {
            "protocol": "engineering-assurance.package-predicate/v1",
            "packageId": "quoin-v0.40.2-run-1234-attempt-2",
            "manifestSha256": manifest_sha256
        }
    });
    let bundle = json!({
        "mediaType": "application/vnd.dev.sigstore.bundle.v0.3+json",
        "verificationMaterial": {"certificate": {"rawBytes": "dGVzdA=="}},
        "dsseEnvelope": {
            "payloadType": "application/vnd.in-toto+json",
            "payload": STANDARD.encode(serde_json::to_vec(&statement).expect("encode statement")),
            "signatures": [{"sig": "dGVzdA=="}]
        }
    });
    fs::write(
        package_artifacts.join("package-manifest.sigstore.json"),
        serde_json::to_vec(&bundle).expect("encode signature bundle"),
    )
    .expect("detached package signature");
    fs::write(
        package_artifacts.join("release-assurance-package.tar.gz"),
        &archive_bytes,
    )
    .expect("sealed package archive");
    let required_check_ids = [
        "package_inventory",
        "frozen_evidence_set",
        "report_consistency",
        "factual_outcomes",
        "subject_identity",
        "producer_attestations",
        "trust_policy",
        "package_signature",
    ];
    let receipt = json!({
        "protocol": "engineering-assurance.verification-receipt/v1",
        "version": 1,
        "packageId": "quoin-v0.40.2-run-1234-attempt-2",
        "manifestDigest": manifest_sha256,
        "historical": null,
        "current": "satisfied",
        "checks": required_check_ids.iter().map(|check_id| json!({
            "checkId": check_id,
            "code": match *check_id {
                "package_inventory" => "package_integrity_verified",
                "frozen_evidence_set" | "report_consistency" => "evidence_complete",
                "subject_identity" => "subject_verified",
                "factual_outcomes" => "facts_passed",
                "producer_attestations" | "package_signature" => "trust_established",
                "trust_policy" => "trust_policy_loaded",
                _ => unreachable!("all required check ids are listed above"),
            },
            "state": "satisfied",
            "message": "fixture check",
            "paths": if *check_id == "package_signature" { vec!["attestations/package-manifest.sigstore.json"] } else { Vec::<&str>::new() }
        })).collect::<Vec<_>>(),
        "requiredCheckIds": required_check_ids,
        "verifiedAt": "2026-12-07T00:00:00Z"
    });
    fs::write(
        package_artifacts.join("verification-receipt.json"),
        serde_json::to_vec(&receipt).expect("encode verification receipt"),
    )
    .expect("verification receipt");
    let context = json!({
        "protocol": "engineering-assurance.release-package-binding/v2",
        "repository": "agent-ix/quoin",
        "tag": "v0.40.2",
        "commit": "a".repeat(40),
        "run_id": "1234",
        "run_attempt": "2",
        "tooling_tag": "v0.17.2",
        "package_id": "quoin-v0.40.2-run-1234-attempt-2",
        "manifest_sha256": manifest_sha256,
        "manifest_signature_sha256": sha256_hex(
            &fs::read(package_artifacts.join("package-manifest.sigstore.json"))
                .expect("read manifest signature bytes"),
        ),
        "receipt_sha256": sha256_hex(
            &fs::read(package_artifacts.join("verification-receipt.json"))
                .expect("read verification receipt bytes"),
        ),
        "archive_sha256": sha256_hex(&archive_bytes),
        "policy_sha256": "c".repeat(64)
    });
    let context_bytes = serde_json::to_vec(&context).expect("encode release context");
    fs::write(
        package_artifacts.join("release-context.json"),
        &context_bytes,
    )
    .expect("release context");
    let context_statement = json!({
        "_type": "https://in-toto.io/Statement/v1",
        "subject": [{
            "name": "release-context.json",
            "digest": {"sha256": sha256_hex(&context_bytes)}
        }],
        "predicateType": "https://schemas.agent-ix.ai/attestation/release-assurance-context/v1",
        "predicate": {"protocol": "engineering-assurance.release-context-predicate/v1"}
    });
    let context_bundle = json!({
        "mediaType": "application/vnd.dev.sigstore.bundle.v0.3+json",
        "verificationMaterial": {"certificate": {"rawBytes": "dGVzdA=="}},
        "dsseEnvelope": {
            "payloadType": "application/vnd.in-toto+json",
            "payload": STANDARD.encode(
                serde_json::to_vec(&context_statement).expect("encode context statement")
            ),
            "signatures": [{"sig": "dGVzdA=="}]
        }
    });
    fs::write(
        package_artifacts.join("release-context.sigstore.json"),
        serde_json::to_vec(&context_bundle).expect("encode context signature bundle"),
    )
    .expect("release context signature");
    (temporary, metadata_path, tag_sha_path, artifacts)
}

fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn release_run_command(
    metadata: &Path,
    tag_sha: &Path,
    tag: &str,
    run_id: &str,
    attempt: &str,
    artifacts: &Path,
) -> Output {
    Command::new(env!("CARGO_BIN_EXE_quoin-workflow-check"))
        .args([
            "release-run",
            metadata.to_str().expect("metadata path is UTF-8"),
            tag_sha.to_str().expect("tag SHA path is UTF-8"),
            tag,
            run_id,
            attempt,
            "agent-ix/quoin",
            artifacts.to_str().expect("artifact path is UTF-8"),
            artifacts
                .join("report/index.html")
                .to_str()
                .expect("report path is UTF-8"),
            artifacts
                .join("workflow-id")
                .to_str()
                .expect("workflow id path is UTF-8"),
        ])
        .output()
        .expect("release-run checker starts")
}

#[trace("FR-112-AC-7")]
#[test]
fn tc_fr112_release_run_checker_accepts_the_exact_successful_attestation_attempt() {
    let (_temporary, metadata, tag_sha, artifacts) = release_run_fixture();
    let output = release_run_command(&metadata, &tag_sha, "v0.40.2", "1234", "2", &artifacts);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        fs::read(artifacts.join("report/index.html")).expect("extracted report"),
        b"<html><body>verified report</body></html>"
    );
}

#[trace("FR-112-AC-7")]
#[test]
fn tc_fr112_release_run_checker_refuses_mismatched_attempt_or_swapped_assets() {
    let (_temporary, metadata, tag_sha, artifacts) = release_run_fixture();
    let valid_run = fs::read(&metadata).expect("read valid run metadata");
    for (field, value) in [
        ("event", json!("workflow_dispatch")),
        ("conclusion", json!("failure")),
        ("workflowName", json!("Native release")),
        ("workflowDatabaseId", json!(9002)),
        ("headBranch", json!("v0.40.3")),
        ("path", json!(".github/workflows/other.yml")),
        ("api_head_sha", json!("b".repeat(40))),
        ("api_attempt", json!(3)),
    ] {
        let mut run: JsonValue = serde_json::from_slice(&valid_run).expect("decode run metadata");
        run[field] = value;
        fs::write(
            &metadata,
            serde_json::to_vec(&run).expect("encode mismatched run metadata"),
        )
        .expect("write mismatched run metadata");
        let output = release_run_command(&metadata, &tag_sha, "v0.40.2", "1234", "2", &artifacts);
        assert!(!output.status.success(), "accepted mismatched {field}");
    }
    fs::write(&metadata, &valid_run).expect("restore valid run metadata");
    let mut changed_workflow: JsonValue = serde_json::from_slice(&valid_run).expect("decode run");
    changed_workflow["referenced_workflows"][1]["sha"] = json!("d".repeat(40));
    fs::write(
        &metadata,
        serde_json::to_vec(&changed_workflow).expect("encode changed source"),
    )
    .expect("write changed source");
    let output = release_run_command(&metadata, &tag_sha, "v0.40.2", "1234", "2", &artifacts);
    assert!(
        !output.status.success(),
        "accepted an unpinned reusable workflow"
    );
    fs::write(&metadata, &valid_run).expect("restore valid run metadata");
    let output = release_run_command(&metadata, &tag_sha, "v0.40.2", "9999", "2", &artifacts);
    assert!(!output.status.success(), "accepted a different run id");
    fs::write(&tag_sha, format!("{}\n", "b".repeat(40))).expect("replace tag commit");
    let output = release_run_command(&metadata, &tag_sha, "v0.40.2", "1234", "2", &artifacts);
    assert!(!output.status.success(), "accepted a different tag commit");
    fs::write(&tag_sha, format!("{}\n", "a".repeat(40))).expect("restore tag commit");

    let context_path = artifacts
        .join("sealed-assurance-package")
        .join("release-context.json");
    let mut context: JsonValue =
        serde_json::from_slice(&fs::read(&context_path).expect("read release context"))
            .expect("decode release context");
    context["run_attempt"] = json!("1");
    fs::write(
        &context_path,
        serde_json::to_vec(&context).expect("encode wrong-attempt context"),
    )
    .expect("write wrong-attempt context");
    let output = release_run_command(&metadata, &tag_sha, "v0.40.2", "1234", "2", &artifacts);
    assert!(
        !output.status.success(),
        "accepted a different package attempt"
    );

    let (_temporary, metadata, tag_sha, artifacts) = release_run_fixture();
    fs::write(
        artifacts
            .join("sealed-assurance-package")
            .join("release-assurance-package.tar.gz"),
        b"swapped package bytes",
    )
    .expect("replace package archive fixture");
    let output = release_run_command(&metadata, &tag_sha, "v0.40.2", "1234", "2", &artifacts);
    assert!(!output.status.success());
}

#[trace("FR-112-AC-7")]
#[test]
fn tc_fr112_release_run_checker_binds_receipt_signature_and_bounded_inputs() {
    let (_temporary, metadata, tag_sha, artifacts) = release_run_fixture();
    let signature_path = artifacts
        .join("sealed-assurance-package")
        .join("package-manifest.sigstore.json");
    let valid_signature = fs::read(&signature_path).expect("read signature fixture");
    let mut signature: JsonValue =
        serde_json::from_slice(&valid_signature).expect("decode signature");
    signature["dsseEnvelope"]["payload"] = json!(STANDARD.encode(b"{}"));
    fs::write(
        &signature_path,
        serde_json::to_vec(&signature).expect("encode bad signature"),
    )
    .expect("write bad signature");
    let output = release_run_command(&metadata, &tag_sha, "v0.40.2", "1234", "2", &artifacts);
    assert!(
        !output.status.success(),
        "accepted a signature for another subject"
    );

    let (_temporary, metadata, tag_sha, artifacts) = release_run_fixture();
    let receipt_path = artifacts
        .join("sealed-assurance-package")
        .join("verification-receipt.json");
    let mut receipt: JsonValue =
        serde_json::from_slice(&fs::read(&receipt_path).expect("read receipt"))
            .expect("decode receipt");
    receipt["current"] = json!("invalid_or_unavailable");
    fs::write(
        &receipt_path,
        serde_json::to_vec(&receipt).expect("encode bad receipt"),
    )
    .expect("write bad receipt");
    let output = release_run_command(&metadata, &tag_sha, "v0.40.2", "1234", "2", &artifacts);
    assert!(
        !output.status.success(),
        "accepted a non-satisfied verification receipt"
    );

    let (_temporary, metadata, tag_sha, artifacts) = release_run_fixture();
    let receipt_path = artifacts
        .join("sealed-assurance-package")
        .join("verification-receipt.json");
    let mut receipt: JsonValue =
        serde_json::from_slice(&fs::read(&receipt_path).expect("read receipt"))
            .expect("decode receipt");
    let signature_check = receipt["checks"]
        .as_array_mut()
        .and_then(|checks| {
            checks
                .iter_mut()
                .find(|check| check["checkId"] == "package_signature")
        })
        .expect("package-signature check");
    signature_check["code"] = json!("unrecognized_code");
    fs::write(
        &receipt_path,
        serde_json::to_vec(&receipt).expect("encode bad receipt"),
    )
    .expect("write bad receipt");
    let output = release_run_command(&metadata, &tag_sha, "v0.40.2", "1234", "2", &artifacts);
    assert!(
        !output.status.success(),
        "accepted an unknown receipt check code"
    );

    let (_temporary, metadata, tag_sha, artifacts) = release_run_fixture();
    let receipt_path = artifacts
        .join("sealed-assurance-package")
        .join("verification-receipt.json");
    let mut receipt: JsonValue =
        serde_json::from_slice(&fs::read(&receipt_path).expect("read receipt"))
            .expect("decode receipt");
    let signature_check = receipt["checks"]
        .as_array_mut()
        .and_then(|checks| {
            checks
                .iter_mut()
                .find(|check| check["checkId"] == "package_signature")
        })
        .expect("package-signature check");
    signature_check["code"] = json!("trust_untrusted");
    fs::write(
        &receipt_path,
        serde_json::to_vec(&receipt).expect("encode bad receipt"),
    )
    .expect("write bad receipt");
    let output = release_run_command(&metadata, &tag_sha, "v0.40.2", "1234", "2", &artifacts);
    assert!(
        !output.status.success(),
        "accepted untrusted package signature with satisfied state"
    );
}

#[trace("FR-112-AC-7")]
#[test]
fn tc_fr112_release_run_checker_rejects_a_wellformed_receipt_changed_after_context_signing() {
    let (_temporary, metadata, tag_sha, artifacts) = release_run_fixture();
    let receipt_path = artifacts
        .join("sealed-assurance-package")
        .join("verification-receipt.json");
    let mut receipt: JsonValue =
        serde_json::from_slice(&fs::read(&receipt_path).expect("read receipt"))
            .expect("decode receipt");
    receipt["verifiedAt"] = json!("2026-12-07T00:01:00Z");
    fs::write(
        &receipt_path,
        serde_json::to_vec(&receipt).expect("encode changed receipt"),
    )
    .expect("write changed receipt");

    let output = release_run_command(&metadata, &tag_sha, "v0.40.2", "1234", "2", &artifacts);
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("release_run_invalid:release_context_digest")
    );
}

#[trace("FR-112-AC-7")]
#[test]
fn tc_fr112_release_run_checker_rejects_a_context_signature_for_different_bytes() {
    let (_temporary, metadata, tag_sha, artifacts) = release_run_fixture();
    let signature_path = artifacts
        .join("sealed-assurance-package")
        .join("release-context.sigstore.json");
    let context_bytes = fs::read(
        artifacts
            .join("sealed-assurance-package")
            .join("release-context.json"),
    )
    .expect("read release context");
    let actual_digest = format!("{:x}", Sha256::digest(&context_bytes));
    let mut wrong_digest = "f".repeat(64);
    if actual_digest == wrong_digest {
        wrong_digest.replace_range(..1, "e");
    }
    let statement = json!({
        "_type": "https://in-toto.io/Statement/v1",
        "subject": [{
            "name": "release-context.json",
            "digest": {"sha256": wrong_digest}
        }],
        "predicateType": "https://schemas.agent-ix.ai/attestation/release-assurance-context/v1",
        "predicate": {"protocol": "engineering-assurance.release-context-predicate/v1"}
    });
    let mut signature: JsonValue =
        serde_json::from_slice(&fs::read(&signature_path).expect("read context signature"))
            .expect("decode context signature");
    signature["dsseEnvelope"]["payload"] = json!(STANDARD.encode(
        serde_json::to_vec(&statement).expect("encode context statement with wrong digest")
    ));
    fs::write(
        &signature_path,
        serde_json::to_vec(&signature).expect("encode changed context signature"),
    )
    .expect("write changed context signature");

    let output = release_run_command(&metadata, &tag_sha, "v0.40.2", "1234", "2", &artifacts);
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("release_run_invalid:context_signature")
    );
}

#[trace("FR-112-AC-7")]
#[test]
fn tc_fr112_release_run_checker_rejects_trust_policy_code_mismatch() {
    let (_temporary, metadata, tag_sha, artifacts) = release_run_fixture();
    let receipt_path = artifacts
        .join("sealed-assurance-package")
        .join("verification-receipt.json");
    let mut receipt: JsonValue =
        serde_json::from_slice(&fs::read(&receipt_path).expect("read receipt"))
            .expect("decode receipt");
    let trust_policy_check = receipt["checks"]
        .as_array_mut()
        .and_then(|checks| {
            checks
                .iter_mut()
                .find(|check| check["checkId"] == "trust_policy")
        })
        .expect("trust-policy check");
    trust_policy_check["code"] = json!("trust_established");
    fs::write(
        &receipt_path,
        serde_json::to_vec(&receipt).expect("encode bad receipt"),
    )
    .expect("write bad receipt");
    let output = release_run_command(&metadata, &tag_sha, "v0.40.2", "1234", "2", &artifacts);
    assert!(
        !output.status.success(),
        "accepted trust establishment as the trust-policy-loaded check"
    );
}

#[trace("FR-112-AC-7")]
#[test]
fn tc_fr112_release_run_checker_rejects_check_code_state_mismatch() {
    for code in [
        "evidence_incomplete",
        "facts_failed",
        "policy_rejected",
        "decision_invalid",
        "subject_mismatch",
        "package_integrity_failure",
        "trust_untrusted",
        "verification_unavailable",
    ] {
        let (_temporary, metadata, tag_sha, artifacts) = release_run_fixture();
        let receipt_path = artifacts
            .join("sealed-assurance-package")
            .join("verification-receipt.json");
        let mut receipt: JsonValue =
            serde_json::from_slice(&fs::read(&receipt_path).expect("read receipt"))
                .expect("decode receipt");
        let factual_check = receipt["checks"]
            .as_array_mut()
            .and_then(|checks| {
                checks
                    .iter_mut()
                    .find(|check| check["checkId"] == "factual_outcomes")
            })
            .expect("factual-outcomes check");
        factual_check["code"] = json!(code);
        fs::write(
            &receipt_path,
            serde_json::to_vec(&receipt).expect("encode contradictory receipt"),
        )
        .expect("write contradictory receipt");
        let output = release_run_command(&metadata, &tag_sha, "v0.40.2", "1234", "2", &artifacts);
        assert!(
            !output.status.success(),
            "accepted {code} with a satisfied state"
        );
    }
}

#[trace("FR-112-AC-7")]
#[test]
fn tc_fr112_release_run_checker_rejects_success_code_without_satisfied_state() {
    let (_temporary, metadata, tag_sha, artifacts) = release_run_fixture();
    let receipt_path = artifacts
        .join("sealed-assurance-package")
        .join("verification-receipt.json");
    let mut receipt: JsonValue =
        serde_json::from_slice(&fs::read(&receipt_path).expect("read receipt"))
            .expect("decode receipt");
    receipt["checks"]
        .as_array_mut()
        .expect("checks array")
        .push(json!({
            "checkId": "optional_factual_outcomes",
            "code": "facts_passed",
            "state": "incomplete",
            "message": "contradictory optional check",
            "paths": []
        }));
    fs::write(
        &receipt_path,
        serde_json::to_vec(&receipt).expect("encode contradictory receipt"),
    )
    .expect("write contradictory receipt");
    let output = release_run_command(&metadata, &tag_sha, "v0.40.2", "1234", "2", &artifacts);
    assert!(
        !output.status.success(),
        "accepted a success code without a satisfied state"
    );
}

#[trace("FR-112-AC-7")]
#[test]
fn tc_fr112_release_run_checker_bounds_context_and_manifest_reads() {
    let (_temporary, metadata, tag_sha, artifacts) = release_run_fixture();
    fs::write(
        artifacts
            .join("sealed-assurance-package")
            .join("release-context.json"),
        vec![b'x'; 64 * 1024 + 1],
    )
    .expect("write oversized context");
    let output = release_run_command(&metadata, &tag_sha, "v0.40.2", "1234", "2", &artifacts);
    assert!(
        !output.status.success(),
        "accepted an oversized release context"
    );

    let (_temporary, metadata, tag_sha, artifacts) = release_run_fixture();
    fs::write(
        artifacts
            .join("sealed-assurance-package")
            .join("manifest.json"),
        vec![b'x'; 1024 * 1024 + 1],
    )
    .expect("write oversized manifest");
    let output = release_run_command(&metadata, &tag_sha, "v0.40.2", "1234", "2", &artifacts);
    assert!(
        !output.status.success(),
        "accepted an oversized package manifest"
    );
}

#[trace("FR-112-AC-4")]
#[test]
fn tc_fr112_smoke_checks_glibc_metadata_for_both_linux_platform_packages() {
    let release = workflow("release.yml");
    let platforms = release["jobs"]["smoke-npm"]["strategy"]["matrix"]["include"]
        .as_sequence()
        .expect("npm smoke matrix lists platform packages");
    let linux_packages: Vec<_> = platforms
        .iter()
        .filter(|platform| platform["linux"].as_bool() == Some(true))
        .filter_map(|platform| platform["native-package"].as_str())
        .collect();
    assert_eq!(linux_packages, ["quoin-linux-x64", "quoin-linux-arm64"]);

    let script = run(step(
        &release,
        "smoke-npm",
        "Install and verify the published package on Unix",
    ));
    assert!(
        script.contains("if [ \"$LINUX_PACKAGE\" = true ]; then"),
        "{script}"
    );
    assert!(
        script.contains("require.resolve(`${packageName}/package.json`"),
        "{script}"
    );
    assert!(
        script.contains("JSON.stringify(pkg.libc) !== JSON.stringify([\"glibc\"])"),
        "{script}"
    );
}

#[trace("FR-112-AC-6")]
#[test]
fn tc_fr112_selftest_gates_linux_assets_and_marks_other_targets_not_run() {
    let native = workflow("native-release-build.yml");
    let package_steps = steps(&native, "package");
    let selftest_index = package_steps
        .iter()
        .position(|step| step["name"].as_str() == Some("Run the Linux self-test or record not run"))
        .expect("native package job runs or records the self-test");
    let upload_index = package_steps
        .iter()
        .position(|step| step["uses"].as_str() == Some("actions/upload-artifact@v7"))
        .expect("native package job uploads the artifact");
    assert!(
        selftest_index < upload_index,
        "self-test runs before artifact upload"
    );
    assert!(package_steps.iter().any(|step| {
        step["name"].as_str() == Some("Record target evidence tied to the packaged bytes")
            && step["if"].as_str() == Some("always()")
    }));
    assert!(package_steps.iter().any(|step| {
        step["uses"].as_str() == Some("actions/upload-artifact@v7")
            && step["with"]["name"].as_str() == Some("platform-evidence-${{ matrix.target }}")
            && step["if"].as_str() == Some("always()")
    }));
    assert!(package_steps.iter().any(|step| {
        step["name"].as_str() == Some("Fail the target if smoke or self-test failed")
    }));

    let script = run(&package_steps[selftest_index]);
    assert!(script.contains("set -euo pipefail"), "{script}");
    assert!(
        script.contains("x86_64-unknown-linux-gnu|aarch64-unknown-linux-gnu"),
        "{script}"
    );
    let invocation = script
        .lines()
        .find(|line| line.contains("selftest --run --out"))
        .expect("Linux self-test invocation exists");
    assert!(invocation.contains("unshare -rn -- \"$BINARY\" selftest --run --out"));
    assert!(
        !invocation.contains("||"),
        "Linux self-test failure must propagate through the shell: {invocation}"
    );
    assert!(script.contains("not run on %s"), "{script}");
    assert!(
        script.contains("tee -a \"$GITHUB_STEP_SUMMARY\""),
        "{script}"
    );
}

#[trace("FR-297-AC-11")]
#[test]
fn tc_fr297_release_attaches_the_kit_of_each_linux_self_test() {
    let native = workflow("native-release-build.yml");
    let script = run(step(
        &native,
        "package",
        "Run the Linux self-test or record not run",
    ));
    let run_at = script
        .find("--kit \"$RUNNER_TEMP/quoin-evidence-kit-$TARGET.md\"")
        .expect("the release self-test writes the kit");
    // The kit names the `--out` file, which must be the attached record.
    assert!(
        script.contains("RECORD=\"$RUNNER_TEMP/quoin-selftest-record-v${VERSION}-${TARGET}.json\"")
    );
    assert!(script.contains("selftest --run --out \"$RECORD\""));
    assert!(script.contains("test \"$RUN_STATUS\" -eq 0"));
    let passed_at = script
        .find("all(.[]; .status == \"pass\")")
        .expect("the run is required to pass");
    for name in [
        "$GITHUB_WORKSPACE/kit/quoin-evidence-kit-v${VERSION}-${TARGET}.md",
        "$GITHUB_WORKSPACE/kit/quoin-selftest-record-v${VERSION}-${TARGET}.json",
    ] {
        let copied_at = script.find(name).expect("release name");
        assert!(run_at < passed_at && passed_at < copied_at, "{name}");
    }
    let upload = step(&native, "package", "Hand over the tool evidence kit");
    assert_eq!(
        upload["with"]["name"].as_str(),
        Some("evidence-kit-${{ matrix.target }}")
    );
    assert_eq!(upload["with"]["path"].as_str(), Some("kit/"));
    assert_eq!(upload["with"]["if-no-files-found"].as_str(), Some("error"));

    let release = workflow("native-release.yml");
    let download = step(
        &release,
        "prepare-release",
        "Download the tool evidence kits built from the tag",
    );
    assert_eq!(download["with"]["pattern"].as_str(), Some("evidence-kit-*"));
    let staged = run(step(
        &release,
        "prepare-release",
        "Validate release archives and update manifest",
    ));
    for target in ["x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu"] {
        for name in [
            format!("quoin-evidence-kit-v${{VERSION}}-{target}.md"),
            format!("quoin-selftest-record-v${{VERSION}}-{target}.json"),
        ] {
            assert!(staged.contains(&name), "{name}");
        }
    }
    assert!(staged.contains(
        "install -m 0644 -- \"$RUNNER_TEMP/release-evidence-kits/$asset\" \"$DIST/$asset\""
    ));
}

#[trace("FR-112-AC-11")]
#[test]
#[allow(
    clippy::too_many_lines,
    reason = "one fixture exercises passed, failed, and explicitly not-run platform evidence"
)]
fn tc_fr112_platform_evidence_binds_results_to_exact_target_bytes_and_retains_failures() {
    let temporary = tempfile::tempdir().expect("platform evidence fixture");
    let binary = temporary.path().join("quoin");
    let archive = temporary
        .path()
        .join("quoin-v0.40.2-x86_64-unknown-linux-gnu.tar.gz");
    let apple_archive = temporary
        .path()
        .join("quoin-v0.40.2-aarch64-apple-darwin.tar.gz");
    let smoke = temporary.path().join("smoke.log");
    let selftest = temporary.path().join("selftest.json");
    let output = temporary.path().join("evidence.json");
    fs::write(&binary, b"packaged quoin executable").expect("binary bytes");
    fs::write(&archive, b"release archive bytes").expect("archive bytes");
    fs::write(&apple_archive, b"Apple release archive bytes").expect("Apple archive bytes");
    fs::write(&smoke, b"workflow smoke passed").expect("smoke log");
    fs::write(
        &selftest,
        br#"{"results":[{"status":"pass"},{"status":"pass"}]}"#,
    )
    .expect("self-test report");
    let run = |target: &str,
               executable: &Path,
               package: &Path,
               smoke_status: &str,
               smoke_log: &str,
               selftest_status: &str,
               selftest_result: &str| {
        Command::new(env!("CARGO_BIN_EXE_quoin-workflow-check"))
            .args([
                "platform-evidence",
                target,
                "v0.40.2",
                &"a".repeat(40),
                "1234",
                "2",
                executable.to_str().expect("binary path"),
                package.to_str().expect("archive path"),
                smoke_status,
                smoke_log,
                selftest_status,
                selftest_result,
                output.to_str().expect("output path"),
            ])
            .output()
            .expect("platform evidence command starts")
    };

    let passed = run(
        "x86_64-unknown-linux-gnu",
        &binary,
        &archive,
        "passed",
        smoke.to_str().expect("smoke path"),
        "passed",
        selftest.to_str().expect("self-test path"),
    );
    assert!(
        passed.status.success(),
        "{}",
        String::from_utf8_lossy(&passed.stderr)
    );
    let value: JsonValue = serde_json::from_slice(&fs::read(&output).expect("evidence JSON"))
        .expect("decode evidence JSON");
    assert_eq!(value["protocol"], "quoin.platform-release-evidence/v1");
    assert_eq!(value["runId"], 1234);
    assert_eq!(value["runAttempt"], 2);
    assert_eq!(
        value["software"]["archiveSha256"],
        sha256_hex(b"release archive bytes")
    );
    assert_eq!(
        value["software"]["executableSha256"],
        sha256_hex(b"packaged quoin executable")
    );
    assert_eq!(value["smoke"]["status"], "passed");
    assert_eq!(value["selfTest"]["totalCases"], 2);

    let not_run = run(
        "aarch64-apple-darwin",
        &binary,
        &apple_archive,
        "not_run",
        "-",
        "not_run",
        "-",
    );
    assert!(
        not_run.status.success(),
        "{}",
        String::from_utf8_lossy(&not_run.stderr)
    );
    let value: JsonValue = serde_json::from_slice(&fs::read(&output).expect("evidence JSON"))
        .expect("decode evidence JSON");
    assert_eq!(value["smoke"]["status"], "not_run");
    assert_eq!(value["selfTest"]["status"], "not_run");

    let failed = run(
        "x86_64-unknown-linux-gnu",
        &binary,
        &archive,
        "failed",
        smoke.to_str().expect("smoke path"),
        "failed",
        "-",
    );
    assert!(
        failed.status.success(),
        "{}",
        String::from_utf8_lossy(&failed.stderr)
    );
    let value: JsonValue = serde_json::from_slice(&fs::read(&output).expect("evidence JSON"))
        .expect("decode evidence JSON");
    assert_eq!(value["smoke"]["status"], "failed");
    assert_eq!(value["selfTest"]["status"], "failed");
    assert!(value["selfTest"]["resultSha256"].is_null());
}
