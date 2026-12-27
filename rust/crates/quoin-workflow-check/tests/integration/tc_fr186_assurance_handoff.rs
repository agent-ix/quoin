// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Exercise the frozen assurance package handoff producer with release fixtures.

#![cfg(target_os = "linux")]
#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "fixture assertions intentionally fail the focused integration test"
)]

use base64::Engine as _;
use ix_trace_rs::trace;
use serde_json::{Value, json};
use serde_yaml_ng::Value as YamlValue;
use sha2::{Digest, Sha256};
use std::{fs, path::PathBuf, process::Command};
use tempfile::tempdir;

fn digest(bytes: &[u8]) -> String {
    let mut hash = Sha256::new();
    hash.update(bytes);
    format!("{:x}", hash.finalize())
}

fn source_path(relative: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .join(relative)
}

fn write(path: &std::path::Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().expect("fixture parent")).expect("create fixture parent");
    fs::write(path, bytes).expect("write fixture file");
}

fn package_files(root: &std::path::Path, relative: &std::path::Path, output: &mut Vec<String>) {
    for entry in fs::read_dir(root.join(relative)).expect("read package directory") {
        let entry = entry.expect("read package entry");
        let path = relative.join(entry.file_name());
        if entry.file_type().expect("package entry type").is_dir() {
            package_files(root, &path, output);
        } else {
            output.push(path.to_string_lossy().replace('\\', "/"));
        }
    }
}

#[trace("FR-186-AC-9", "FR-030-AC-68")]
#[test]
#[allow(
    clippy::too_many_lines,
    reason = "one release fixture goes through the producer twice, and each check reads its output"
)]
fn handoff_freezes_release_members_and_preserves_absent_suite_evidence() {
    let temp = tempdir().expect("temporary fixture root");
    let root = temp.path();
    let checkout = root.join("release-checkout");
    let protected = root.join("protected-base");
    let artifacts = root.join("release-artifacts");
    let evidence = root.join("evidence");
    let normal_suite = root.join("missing-normal-suite");
    let output = root.join("assurance-package-handoff");
    let report_path = root.join("report-request.json");
    let prepare_path = root.join("prepare-request.json");
    let renderer = root.join("renderer/quoin");
    fs::create_dir_all(&checkout).expect("release checkout");
    fs::create_dir_all(&artifacts).expect("release artifacts");
    fs::create_dir_all(&evidence).expect("release evidence");
    fs::create_dir_all(protected.join(".engineering-assurance"))
        .expect("protected assurance inputs");
    fs::copy(
        source_path(".engineering-assurance/assurance-package-verify-request-v2.json"),
        protected.join(".engineering-assurance/assurance-package-verify-request-v2.json"),
    )
    .expect("copy package verify policy");
    fs::copy(
        source_path(".engineering-assurance/trusted-root.json"),
        protected.join(".engineering-assurance/trusted-root.json"),
    )
    .expect("copy trust root");
    write(&renderer, b"test renderer executable bytes");

    let targets = [
        ("x86_64-unknown-linux-gnu", "quoin-linux-x86_64", "tar.gz"),
        ("aarch64-unknown-linux-gnu", "quoin-linux-aarch64", "tar.gz"),
        ("aarch64-apple-darwin", "quoin-macos-aarch64", "tar.gz"),
        ("x86_64-pc-windows-msvc", "quoin-windows-x86_64", "zip"),
    ];
    let version = env!("CARGO_PKG_VERSION");
    let mut manifest_rows = Vec::new();
    let mut expected_subjects = Vec::new();
    let mut archives = Vec::new();
    for (target, subject_id, extension) in targets {
        let name = format!("quoin-v{version}-{target}.{extension}");
        let bytes = format!("fixture archive for {target}").into_bytes();
        write(&artifacts.join(&name), &bytes);
        let platform = evidence.join("platforms").join(target);
        let smoke_log = platform.join("smoke.log");
        write(&smoke_log, b"fixture smoke log");
        let selftest_path = platform.join("selftest.json");
        let (selftest_status, selftest_input) = if target.ends_with("-linux-gnu") {
            write(&selftest_path, br#"{"results":[{"status":"pass"}]}"#);
            ("passed", selftest_path.as_path())
        } else {
            ("not_run", std::path::Path::new("-"))
        };
        let binary = root.join(if extension == "zip" {
            "quoin.exe"
        } else {
            "quoin"
        });
        write(&binary, b"fixture executable");
        let observation = Command::new(env!("CARGO_BIN_EXE_quoin-workflow-check"))
            .args([
                "platform-evidence",
                target,
                &format!("v{version}"),
                "0123456789abcdef0123456789abcdef01234567",
                "123456789",
                "1",
            ])
            .arg(binary)
            .arg(artifacts.join(&name))
            .arg("passed")
            .arg(smoke_log)
            .arg(selftest_status)
            .arg(selftest_input)
            .arg(platform.join("evidence.json"))
            .output()
            .expect("run platform evidence producer");
        assert!(
            observation.status.success(),
            "{}",
            String::from_utf8_lossy(&observation.stderr)
        );
        manifest_rows.push(json!({"target":target,"asset":name,"archive":extension}));
        expected_subjects.push(json!({
            "subjectId":subject_id,
            "name":"Quoin",
            "version":version,
            "sourceRevision":null,
            "artifactName":name,
            "digest":""
        }));
        archives.push((name, bytes));
    }
    for (target, subject_id) in [
        ("x86_64-unknown-linux-gnu", "quoin-selftest-linux-x86_64"),
        ("aarch64-unknown-linux-gnu", "quoin-selftest-linux-aarch64"),
    ] {
        let name = format!("quoin-selftest-runner-v{version}-{target}.tar.gz");
        let bytes = format!("fixture self test archive for {target}").into_bytes();
        write(&artifacts.join(&name), &bytes);
        expected_subjects.push(json!({
            "subjectId":subject_id,
            "name":"Quoin self-test runner",
            "version":version,
            "sourceRevision":null,
            "artifactName":name,
            "digest":""
        }));
        archives.push((name, bytes));
    }
    write(
        &artifacts.join("quoin-update-manifest.json"),
        serde_json::to_vec(
            &json!({"schema_version":2,"version":version,"artifacts":manifest_rows}),
        )
        .expect("serialize release manifest")
        .as_slice(),
    );
    let policy_path =
        protected.join(".engineering-assurance/assurance-package-verify-request-v2.json");
    let mut policy: Value = serde_json::from_slice(&fs::read(&policy_path).expect("read policy"))
        .expect("parse policy");
    policy["verify"]["expected_subjects"] = json!(expected_subjects);
    write(
        &policy_path,
        &serde_json::to_vec_pretty(&policy).expect("serialize fixture policy"),
    );

    let failed_run = br#"{"schemaVersion":1,"suite":"SUITE-001","tool":"cargo-nextest 0.9","evidenceKind":"Unit","timestamp":"2026-12-07T12:00:00Z","entries":[{"symbol":"tests::retained_failure","outcome":"fail","traceIds":["FR-186-AC-9"]}]}"#;
    let mut stated: Value = serde_json::from_slice(failed_run).expect("parse run");
    stated["schemaVersion"] = json!(3);
    stated["source"] = json!({"state":"not-known","reason":"imported-result"});
    stated["entries"][0]["foundInSource"] = json!(["FR-186-AC-9"]);
    let stated = serde_json::to_vec(&stated).expect("serialize run");
    let statement = json!({
        "_type":"https://in-toto.io/Statement/v1",
        "predicateType":"application/vnd.agent-ix.execution-provenance.v2+json",
        "predicate":{
            "version":2,
            "sourceRevision":"0123456789abcdef0123456789abcdef01234567",
            "runs":[{"suite":"SUITE-001","recordPath":"runs/SUITE-001/stated-run.json","sha256":digest(&stated)}]
        }
    });
    let statement_bytes = serde_json::to_vec(&statement).expect("serialize statement");
    let bundle = json!({"dsseEnvelope":{"payload":base64::engine::general_purpose::STANDARD.encode(&statement_bytes)}});
    write(
        &evidence.join("execution-provenance.dsse.json"),
        &serde_json::to_vec(&bundle).expect("serialize bundle"),
    );
    write(&evidence.join("suites.md"), b"# SUITE-001\n");
    write(
        &evidence.join("bindings.json"),
        br#"{"schemaVersion":1,"bindings":[]}"#,
    );
    write(
        &evidence.join("criterion-matrix.json"),
        br#"{"schemaVersion":1,"criteria":[]}"#,
    );
    write(&evidence.join("runs/SUITE-001/failed-run.json"), failed_run);
    write(&evidence.join("runs/SUITE-001/stated-run.json"), &stated);

    let mut request = json!({
        "protocol":"quoin.release-assurance-handoff-request/v1",
        "version":1,
        "tag":format!("v{version}"),
        "sourceRevision":"0123456789abcdef0123456789abcdef01234567",
        "workflowRunId":"123456789",
        "workflowRunAttempt":"1",
        "releaseCheckout":checkout,
        "releaseArtifacts":artifacts,
        "evidenceDir":evidence,
        "normalSuiteEvidenceDir":normal_suite,
        "protectedBase":protected,
        "outputDirectory":output,
        "reportRequestPath":report_path,
        "prepareRequestPath":prepare_path,
        "rendererExecutable":renderer,
        "verifyPolicyPath":".engineering-assurance/assurance-package-verify-request-v2.json",
        "trustedRootPath":".engineering-assurance/trusted-root.json"
    });
    let request_path = root.join("request.json");
    write(
        &request_path,
        &serde_json::to_vec_pretty(&request).expect("serialize handoff request"),
    );
    let result = Command::new(env!("CARGO_BIN_EXE_quoin-workflow-check"))
        .arg("assurance-handoff")
        .arg(&request_path)
        .output()
        .expect("run handoff producer");
    assert!(
        result.status.success(),
        "handoff producer failed: {}",
        String::from_utf8_lossy(&result.stderr)
    );

    let package = output.join("package");
    let software = fs::read_dir(package.join("software"))
        .expect("software members")
        .map(|entry| {
            entry
                .expect("software member")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect::<std::collections::BTreeSet<_>>();
    let expected_archive_names = archives
        .iter()
        .map(|(name, _)| name.clone())
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(software, expected_archive_names);
    for (name, bytes) in &archives {
        assert_eq!(
            fs::read(package.join("software").join(name)).expect("copied archive"),
            *bytes
        );
    }

    let set_bytes = fs::read(package.join("evidence/evidence-set.json")).expect("evidence set");
    let set: Value = serde_json::from_slice(&set_bytes).expect("parse evidence set");
    assert_eq!(set["subjects"].as_array().expect("subjects").len(), 6);
    let scope = set["scope"].as_str().expect("evidence-set scope");
    assert!(scope.contains("initial pilot excludes Jev from its claim and qualification scope"));
    assert!(scope.contains("retained Jev records are evidence only"));
    assert!(scope.contains("no Jev qualification is claimed"));
    for member in set["evidence"].as_array().expect("evidence members") {
        let path = member["location"].as_str().expect("evidence location");
        let bytes = fs::read(package.join(path)).expect("retained evidence bytes");
        assert_eq!(member["digest"], digest(&bytes), "digest for {path}");
    }
    let evidence_items = set["evidence"].as_array().expect("evidence members");
    let required = set["requiredPopulation"]
        .as_array()
        .expect("required population");
    assert_eq!(required.len(), 5);
    for id in required {
        let item = evidence_items
            .iter()
            .find(|item| item["evidenceId"] == *id)
            .expect("required evidence item");
        let subjects = item["subjects"].as_array().expect("bound subject list");
        if id == "SUITE-001" {
            assert_eq!(item["location"], "evidence/runs/SUITE-001/stated-run.json");
            assert_eq!(subjects.len(), 4);
        } else {
            assert_eq!(subjects.len(), 1);
        }
        for subject in subjects {
            assert!(
                set["subjects"]
                    .as_array()
                    .expect("subjects")
                    .iter()
                    .any(|expected| {
                        expected["subjectId"] == subject["subjectId"]
                            && expected["digest"] == subject["digest"]
                    })
            );
        }
    }
    let retained_payload = fs::read(package.join("attestations/execution-provenance.json"))
        .expect("decoded exact DSSE payload");
    assert_eq!(retained_payload, statement_bytes);
    assert_eq!(
        fs::read(package.join("attestations/execution-provenance.sigstore.json"))
            .expect("original bundle bytes"),
        serde_json::to_vec(&bundle).expect("bundle bytes")
    );
    let absent =
        fs::read(package.join("evidence/normal-suite/status.json")).expect("absent suite marker");
    assert_eq!(
        serde_json::from_slice::<Value>(&absent).expect("parse absent suite marker")["status"],
        "absent"
    );

    let report: Value = serde_json::from_slice(&fs::read(report_path).expect("report request"))
        .expect("parse report request");
    assert_eq!(report["protocol"], "quoin.assurance-report-request/v1");
    assert_eq!(report["schemaVersion"], 1);
    assert_eq!(report["operation"], "generate");
    assert!(
        report["inputs"]
            .as_array()
            .expect("frozen inputs")
            .iter()
            .all(|input| {
                let path = input["path"].as_str().unwrap_or_default();
                package.join("evidence").join(path).is_file()
            })
    );
    let failed_input = report["inputs"]
        .as_array()
        .expect("report inputs")
        .iter()
        .find(|input| input["path"] == "normal-suite/report-inputs/failed-run.json")
        .expect("failed suite run remains an explicit report input");
    assert_eq!(failed_input["role"], "test_activity");
    assert_eq!(
        failed_input["sha256"],
        digest(
            &fs::read(package.join("evidence/normal-suite/report-inputs/failed-run.json"))
                .expect("failed suite run bytes")
        )
    );
    let input = "normal-suite/report-inputs/stated-run.json";
    let inputs = report["inputs"].as_array().expect("report inputs");
    assert!(inputs.iter().any(|it| it["path"] == input), "{report}");
    let evidence_member = |path: &str| fs::read(package.join("evidence").join(path));
    let bytes = evidence_member(input).expect("report input of the run");
    let mut expected: Value = serde_json::from_slice(failed_run).expect("parse run");
    expected["evidenceKind"] = json!("test");
    assert_eq!(
        serde_json::from_slice::<Value>(&bytes).expect("parse report input"),
        expected
    );
    let original = evidence_member("runs/SUITE-001/stated-run.json").expect("original run");
    assert_eq!(original, stated);
    let prepare: Value = serde_json::from_slice(&fs::read(prepare_path).expect("prepare request"))
        .expect("parse prepare request");
    assert_eq!(
        prepare["protocol"],
        "engineering-assurance.assurance-package-prepare-request/v1"
    );
    assert_eq!(prepare["version"], 1);
    assert_eq!(
        prepare["prepare"]["rendererExecutable"],
        json!(fs::canonicalize(&renderer).expect("absolute renderer path"))
    );
    assert_eq!(
        prepare["prepare"]["rendererSha256"],
        digest(&fs::read(renderer).expect("renderer bytes"))
    );
    assert_eq!(
        prepare["prepare"]["signedStatements"][0]["signer"]["workflow_path"],
        ".github/workflows/native-release-build.yml"
    );
    let expected_members = prepare["prepare"]["expectedMembers"]
        .as_array()
        .expect("expected members");
    assert_eq!(
        expected_members.len(),
        set["evidence"].as_array().expect("evidence rows").len() + 16
    );
    for (path, kind) in [
        ("evidence/evidence-set.json", "evidence"),
        ("attestations/execution-provenance.json", "attestation"),
        (
            "attestations/execution-provenance.sigstore.json",
            "original_bundle",
        ),
        ("policy/assurance-package-verify-request-v2.json", "policy"),
        ("policy/trusted-root.json", "policy"),
        ("report/index.html", "html_report"),
        ("report/assurance-report.json", "json_report"),
        ("report/assurance-report.md", "markdown_report"),
        ("report/workflow-summary.md", "workflow_summary"),
        ("report/manifest.json", "evidence"),
    ] {
        assert!(
            expected_members
                .iter()
                .any(|member| { member["path"] == path && member["kind"] == kind }),
            "expected member {path} with kind {kind}"
        );
    }
    for evidence_member in set["evidence"].as_array().expect("evidence rows") {
        let path = evidence_member["location"]
            .as_str()
            .expect("evidence location");
        assert!(
            expected_members
                .iter()
                .any(|member| { member["path"] == path && member["kind"] == "evidence" }),
            "evidence item {path} is declared as a package member"
        );
    }
    let mut actual_paths = Vec::new();
    package_files(&package, std::path::Path::new(""), &mut actual_paths);
    let mut actual_paths = actual_paths
        .into_iter()
        .collect::<std::collections::BTreeSet<_>>();
    actual_paths.extend([
        "report/index.html".to_owned(),
        "report/assurance-report.json".to_owned(),
        "report/assurance-report.md".to_owned(),
        "report/workflow-summary.md".to_owned(),
        "report/manifest.json".to_owned(),
    ]);
    let declared_paths = expected_members
        .iter()
        .map(|member| member["path"].as_str().expect("member path").to_owned())
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(declared_paths, actual_paths);

    let no_run_evidence = root.join("no-run-evidence");
    fs::create_dir_all(&no_run_evidence).expect("no-run evidence root");
    for name in [
        "execution-provenance.dsse.json",
        "suites.md",
        "bindings.json",
        "criterion-matrix.json",
    ] {
        fs::copy(evidence.join(name), no_run_evidence.join(name)).expect("copy no-run evidence");
    }
    let windows = "platforms/x86_64-pc-windows-msvc";
    let observation = format!("{windows}/evidence.json");
    write(
        &no_run_evidence.join(&observation),
        &fs::read(evidence.join(observation)).expect("Windows observation"),
    );
    write(
        &no_run_evidence.join(windows).join("smoke.log"),
        b"changed log",
    );
    request["evidenceDir"] = json!(no_run_evidence);
    request["outputDirectory"] = json!(root.join("absent-assurance-package-handoff"));
    request["reportRequestPath"] = json!(root.join("absent-report-request.json"));
    request["prepareRequestPath"] = json!(root.join("absent-prepare-request.json"));
    write(
        &request_path,
        &serde_json::to_vec_pretty(&request).expect("serialize absent-evidence request"),
    );
    let absent_result = Command::new(env!("CARGO_BIN_EXE_quoin-workflow-check"))
        .arg("assurance-handoff")
        .arg(&request_path)
        .output()
        .expect("run producer for absent suite evidence");
    assert!(
        absent_result.status.success(),
        "absent-evidence handoff failed: {}",
        String::from_utf8_lossy(&absent_result.stderr)
    );
    let absent_report: Value = serde_json::from_slice(
        &fs::read(root.join("absent-report-request.json")).expect("absent report request"),
    )
    .expect("parse absent report request");
    assert!(absent_report["expectedPopulation"].is_null());
    let absent_set =
        root.join("absent-assurance-package-handoff/package/evidence/evidence-set.json");
    let absent_set: Value =
        serde_json::from_slice(&fs::read(absent_set).expect("absent evidence set"))
            .expect("parse absent evidence set");
    assert_eq!(absent_set["requiredPopulation"], set["requiredPopulation"]);
    assert!(
        absent_set["evidence"]
            .as_array()
            .expect("absent evidence items")
            .iter()
            .all(|item| item["subjects"] == json!([])),
        "the missing suite and changed smoke log cannot satisfy the required population"
    );
    assert!(
        root.join("absent-assurance-package-handoff/package/evidence/normal-suite/status.json")
            .is_file()
    );
}

/// One of this repository's workflow files.
fn workflow(name: &str) -> YamlValue {
    let source = fs::read_to_string(source_path(&format!(".github/workflows/{name}")))
        .expect("read workflow");
    serde_yaml_ng::from_str(&source).expect("parse workflow")
}

#[trace("FR-186-AC-9")]
#[test]
fn release_build_uploads_the_handoff_only_after_a_passing_suite() {
    let native = workflow("native-release-build.yml");
    let evidence = &native["jobs"]["evidence"];
    let steps = evidence["steps"].as_sequence().expect("evidence job steps");
    assert_eq!(
        native["on"]["workflow_call"]["outputs"]["evidence_suite_passed"]["value"],
        "${{ jobs.evidence.outputs.evidence_suite_passed }}"
    );
    assert_eq!(
        evidence["outputs"]["evidence_suite_passed"],
        "${{ steps.suite.outputs.evidence_suite_passed }}"
    );
    let handoff_condition = "steps.suite.outputs.evidence_suite_passed == 'true'";
    for name in [
        "Install the pinned Engineering Assurance package preparer",
        "Build the assurance handoff producer",
        "Produce the frozen assurance package handoff",
    ] {
        let step = steps
            .iter()
            .find(|step| step["name"].as_str() == Some(name))
            .unwrap_or_else(|| panic!("missing handoff step {name}"));
        assert_eq!(step["if"], handoff_condition);
    }
    let producer = steps
        .iter()
        .position(|step| {
            step["name"].as_str() == Some("Produce the frozen assurance package handoff")
        })
        .expect("handoff producer step");
    let provenance = steps
        .iter()
        .position(|step| step["name"].as_str() == Some("Retain signed provenance bundle"))
        .expect("provenance bundle retention step");
    let upload = steps
        .iter()
        .position(|step| {
            step["uses"].as_str() == Some("actions/upload-artifact@v7")
                && step["with"]["name"].as_str() == Some("assurance-package-handoff")
        })
        .expect("handoff upload step");
    let release_evidence = steps
        .iter()
        .position(|step| step["with"]["name"].as_str() == Some("release-evidence"))
        .expect("release evidence upload step");
    assert!(provenance < release_evidence && release_evidence < producer && producer < upload);
    assert!(
        steps[producer]["run"]
            .as_str()
            .expect("producer command")
            .contains("quoin-workflow-check assurance-handoff")
    );
    let upload_step = &steps[upload];
    assert_eq!(upload_step["with"]["if-no-files-found"], "error");
    assert_eq!(upload_step["if"], handoff_condition);
    assert_eq!(
        steps[producer]["env"]["SOURCE_REVISION"],
        "${{ github.sha }}"
    );
}

#[trace("FR-186-AC-9")]
#[test]
fn tag_workflow_passes_the_handoff_to_the_pinned_assurance_workflow() {
    let tag = workflow("tag-attestation.yml");
    let attest = &tag["jobs"]["attest"];
    assert_eq!(
        attest["uses"],
        "agent-ix/engineering-assurance/.github/workflows/release-attestation.yml@v0.21.0"
    );
    let tooling_tag = attest["with"]["ea_tooling_tag"]
        .as_str()
        .expect("pinned Engineering Assurance tag");
    assert_eq!(tooling_tag, "v0.21.0");
    assert_eq!(attest["with"]["quoin_tooling_tag"], "0.54.1");
    assert_eq!(
        attest["with"]["assurance_package_artifact"],
        "${{ needs.build.outputs.evidence_suite_passed == 'true' && 'assurance-package-handoff' || '' }}"
    );
    assert_eq!(
        attest["with"]["assurance_package_policy_path"],
        "${{ needs.build.outputs.evidence_suite_passed == 'true' && '.engineering-assurance/assurance-package-verify-request-v2.json' || '' }}"
    );
    let reject = &tag["jobs"]["reject-incomplete-evidence"];
    assert_eq!(
        reject["needs"].as_sequence().expect("finish both jobs"),
        &[YamlValue::from("build"), YamlValue::from("attest")]
    );
    assert_eq!(
        reject["if"],
        "needs.attest.result == 'success' && needs.build.outputs.evidence_suite_passed != 'true'"
    );
    assert!(
        reject["steps"][0]["run"]
            .as_str()
            .expect("terminal step command")
            .ends_with("exit 1\n")
    );

    let identities: Value = serde_json::from_slice(
        &fs::read(source_path(
            ".engineering-assurance/workflow-identities.json",
        ))
        .expect("protected workflow identity policy"),
    )
    .expect("parse workflow identity policy");
    let release_attester_refs: Vec<_> = identities["identities"]
        .as_array()
        .expect("workflow identities")
        .iter()
        .filter(|identity| identity["role"] == "release_attester")
        .map(|identity| identity["ref"].as_str().expect("release attester ref"))
        .collect();
    assert_eq!(release_attester_refs, [format!("refs/tags/{tooling_tag}")]);

    let native = workflow("native-release-build.yml");
    let preparer = native["jobs"]["evidence"]["steps"]
        .as_sequence()
        .expect("evidence job steps")
        .iter()
        .find(|step| {
            step["name"].as_str()
                == Some("Install the pinned Engineering Assurance package preparer")
        })
        .expect("package preparer install step");
    let command = preparer["run"].as_str().expect("preparer install command");
    assert!(command.contains("gh release download v0.17.2 "));
    assert!(command.contains("engineering-assurance 0.17.2\""));
}
