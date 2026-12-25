// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Exercise the retained evidence workflow step and its uploaded artifact path.

#![cfg(target_os = "linux")]
#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "workflow contract assertions panic to report the violated release obligation"
)]

use ix_trace_rs::trace;
use serde_yaml_ng::Value;
use std::{
    collections::BTreeSet,
    env, fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};
use tempfile::tempdir;

fn workflow() -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../.github/workflows/native-release-build.yml");
    let source = fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("read workflow {}: {error}", path.display()));
    serde_yaml_ng::from_str(&source)
        .unwrap_or_else(|error| panic!("parse workflow {}: {error}", path.display()))
}

/// The workflow's shell. A host `BASH_ENV` file runs before the script and can
/// put host tools ahead of the fixture `PATH`, so it is not inherited.
fn bash() -> Command {
    let mut command = Command::new("bash");
    command.env_remove("BASH_ENV");
    command
}

fn git(repo: &Path, args: &[&str]) -> Output {
    Command::new("git")
        .args(args)
        .current_dir(repo)
        .output()
        .expect("git starts")
}

fn sha256(path: &Path) -> String {
    let output = Command::new("sha256sum")
        .arg(path)
        .output()
        .expect("sha256sum starts");
    assert!(output.status.success(), "sha256sum failed");
    String::from_utf8(output.stdout)
        .expect("sha256sum output is UTF-8")
        .split_whitespace()
        .next()
        .expect("sha256sum digest exists")
        .to_owned()
}

fn write_script(path: &Path, contents: &str) {
    quoin_test_support::write_script(path, contents.as_bytes())
        .expect("publish workflow script fixture");
}

fn copy_tree(source: &Path, destination: &Path) {
    fs::create_dir_all(destination).expect("create artifact directory");
    for entry in fs::read_dir(source).expect("read artifact source") {
        let entry = entry.expect("read artifact entry");
        let path = entry.path();
        let target = destination.join(entry.file_name());
        if path.is_dir() {
            copy_tree(&path, &target);
        } else {
            fs::copy(&path, &target).expect("copy uploaded artifact file");
        }
    }
}

#[trace(
    "FR-186-AC-2",
    "FR-186-AC-4",
    "FR-186-AC-5",
    "FR-186-AC-7",
    "FR-186-AC-8",
    "FR-186-AC-9"
)]
#[test]
fn tc_fr186_uploaded_artifact_contains_maintained_and_fresh_evidence_without_committing_runs() {
    let definition = workflow();
    let evidence_job = &definition["jobs"]["evidence"]["steps"];
    let steps = evidence_job.as_sequence().expect("evidence job steps");
    assert_eq!(definition["jobs"]["evidence"]["needs"], "assemble");
    assert_eq!(
        definition["jobs"]["evidence"]["permissions"]["id-token"],
        "write"
    );
    assert_eq!(
        definition["jobs"]["evidence"]["permissions"]["attestations"],
        "write"
    );
    let run_step = steps
        .iter()
        .find(|step| step["name"].as_str() == Some("Run and validate retained release evidence"))
        .expect("retained-evidence shell step exists");
    let script = run_step["run"].as_str().expect("shell script");
    let upload = steps
        .iter()
        .find(|step| {
            step["uses"].as_str() == Some("actions/upload-artifact@v7")
                && step["with"]["name"].as_str() == Some("release-evidence")
        })
        .expect("release-evidence upload step exists");
    let upload_path = upload["with"]["path"]
        .as_str()
        .expect("release-evidence upload path");
    let signer = steps
        .iter()
        .find(|step| step["name"].as_str() == Some("Sign release execution provenance"))
        .expect("source workflow signs execution provenance");
    assert!(
        signer["uses"]
            .as_str()
            .is_some_and(|uses| uses.starts_with("actions/attest@"))
    );
    assert_eq!(
        signer["with"]["predicate-type"],
        "application/vnd.agent-ix.execution-provenance.v2+json"
    );
    assert_eq!(signer["with"]["subject-path"], "release-artifacts/**");
    // actions/checkout empties a workspace without .git, so the signed
    // artifacts must be downloaded after the workspace checkout.
    let position = |found: &dyn Fn(&Value) -> bool| steps.iter().position(found);
    let workspace_checkout = position(&|step| {
        step["uses"]
            .as_str()
            .is_some_and(|uses| uses.starts_with("actions/checkout@"))
            && step["with"]["path"].is_null()
    })
    .expect("workspace checkout step exists");
    let download = position(&|step| {
        step["uses"]
            .as_str()
            .is_some_and(|uses| uses.starts_with("actions/download-artifact@"))
            && step["with"]["name"].as_str() == Some("release-artifacts")
    })
    .expect("release-artifacts download step exists");
    let signing =
        position(&|step| step["name"].as_str() == Some("Sign release execution provenance"))
            .expect("signing step exists");
    assert!(workspace_checkout < download && download < signing);
    let retain_bundle = steps
        .iter()
        .find(|step| step["name"].as_str() == Some("Retain signed provenance bundle"))
        .expect("signed bundle is retained with evidence");

    let temp = tempdir().expect("temporary test root");
    let repo = temp.path().join("tagged-checkout");
    let evidence = repo.join("spec/evidence");
    fs::create_dir_all(&evidence).expect("create evidence source tree");
    fs::write(
        evidence.join("suites.md"),
        "# SUITE-001\n\nMaintained release-verification suite.\n",
    )
    .expect("write maintained suite declaration");
    let maintained_bindings = br#"{"schemaVersion":1,"bindings":[]}"#;
    fs::write(evidence.join("bindings.json"), maintained_bindings)
        .expect("write maintained binding registry");

    fs::write(
        repo.join("spec/FR-186-fixture.md"),
        "---\nid: FR-186\ntype: FR\ntitle: Fixture\n---\n\n## Acceptance Criteria\n\n| ID | Criteria | Verification |\n|----|----------|--------------|\n| FR-186-AC-4 | It works. | Test |\n",
    )
    .expect("write the tagged requirement");
    // The module that the step's release-provenance reads the requirement with.
    let module = temp.path().join("module");
    fs::create_dir_all(&module).expect("create fixture module");
    fs::write(
        module.join("manifest.yaml"),
        "name: release-fixture\nversion: 0.1.0\nartifact_types:\n  - name: FR\n    grammar_ref: iso-spec-core\n    defaults:\n      id_pattern: FR-{next:03d}\ntraceability:\n  trace_targets:\n    - name: acceptance-criterion\n      archetype: FR\n      section: Acceptance Criteria\n      id_column: ID\n  obligations:\n    - name: acceptance-criterion\n      target: acceptance-criterion\n      statement_column: Criteria\n      method_column: Verification\n",
    )
    .expect("write fixture module");

    assert!(git(&repo, &["init", "-q", "-b", "main"]).status.success());
    assert!(
        git(&repo, &["config", "user.name", "Workflow Test"])
            .status
            .success()
    );
    assert!(
        git(&repo, &["config", "user.email", "workflow@example.test"])
            .status
            .success()
    );
    assert!(
        git(
            &repo,
            &[
                "add",
                "spec/evidence/suites.md",
                "spec/evidence/bindings.json",
                "spec/FR-186-fixture.md"
            ]
        )
        .status
        .success()
    );
    assert!(
        git(&repo, &["commit", "-q", "-m", "tagged source"])
            .status
            .success()
    );
    let initial_revision = String::from_utf8(git(&repo, &["rev-parse", "HEAD"]).stdout)
        .expect("git revision is UTF-8")
        .trim()
        .to_owned();
    let initial_files =
        String::from_utf8(git(&repo, &["ls-tree", "-r", "--name-only", "HEAD"]).stdout)
            .expect("tree listing is UTF-8");

    let bin = temp.path().join("bin");
    fs::create_dir_all(&bin).expect("create fixture commands");
    write_script(
        &bin.join("make"),
        "#!/bin/sh\nset -eu\ntest \"${1-}\" = evidence\nsleep 1\ncat > spec/evidence/bindings.json <<'JSON'\n{\"schemaVersion\":1,\"bindings\":[{\"obligation\":\"FR-186-AC-4\",\"suite\":\"SUITE-001\",\"symbols\":[\"tests::maintained\",\"tests::artifact\"]}]}\nJSON\nmkdir -p spec/evidence/runs/SUITE-001\ncat > spec/evidence/runs/SUITE-001/current.json <<'JSON'\n{\"schemaVersion\":3,\"suite\":\"SUITE-001\",\"evidenceKind\":\"Unit\",\"entries\":[{\"symbol\":\"tests::artifact\",\"outcome\":\"pass\",\"traceIds\":[\"FR-186-AC-4\"]}],\"source\":{\"state\":\"not-known\",\"reason\":\"results-time-not-known\"}}\nJSON\n",
    );
    write_script(
        &bin.join("quoin"),
        "#!/bin/sh\nset -eu\nif [ \"${1-}\" = evidence ]; then exec \"$REAL_QUOIN\" \"$@\" --module \"$FIXTURE_MODULE\"; fi\ntest \"${1-}\" = matrix\nprintf '%s\\n' '{\"requirements\":[{\"id\":\"FR-186\",\"criteria\":[{\"id\":\"FR-186-AC-4\",\"static_status\":\"tagged\",\"method\":\"Test\"}]}]}'\n",
    );
    let runner_temp = temp.path().join("runner-temp");
    fs::create_dir_all(&runner_temp).expect("create runner temp directory");
    let current_path = env::var_os("PATH").expect("PATH exists");
    let path = env::join_paths(std::iter::once(bin.clone()).chain(env::split_paths(&current_path)))
        .expect("fixture PATH is valid");
    let mut run_evidence = bash();
    run_evidence
        .args(["-euo", "pipefail", "-c", script])
        .current_dir(&repo)
        .env("PATH", &path)
        .env("RUNNER_TEMP", &runner_temp)
        .env("EXPECTED_TAG", "v0.0.0-test")
        .env("TAG_NAME", "v0.0.0-test")
        .env("SOURCE_REVISION", &initial_revision)
        .env("WORKFLOW_RUN_ID", "1234")
        .env("WORKFLOW_RUN_ATTEMPT", "1")
        .env("WORKFLOW_NAME", "native-release-build")
        .env("REAL_QUOIN", real_quoin())
        .env("FIXTURE_MODULE", &module);
    let passing_outputs = runner_temp.join("passing-outputs");
    let output = run_evidence
        .env("GITHUB_OUTPUT", &passing_outputs)
        .output()
        .expect("run the workflow's retained-evidence step");
    assert!(
        output.status.success(),
        "workflow evidence step failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        fs::read_to_string(&passing_outputs).expect("passing step outputs"),
        "evidence_suite_passed=true\n"
    );

    let run_record_bytes = fs::read(evidence.join("runs/SUITE-001/current.json"))
        .expect("fresh run record exists before signing");
    let fake_bundle = temp.path().join("signed-bundle.json");
    fs::write(&fake_bundle, b"signed bundle bytes").expect("fixture bundle");
    let retain_output = bash()
        .args([
            "-euo",
            "pipefail",
            "-c",
            retain_bundle["run"].as_str().expect("retain script"),
        ])
        .current_dir(&repo)
        .env("BUNDLE_PATH", &fake_bundle)
        .output()
        .expect("copy the signed bundle into the upload tree");
    assert!(
        retain_output.status.success(),
        "bundle retention failed: {}",
        String::from_utf8_lossy(&retain_output.stderr)
    );

    let artifact_root = temp.path().join("uploaded-release-evidence");
    let source = repo.join(upload_path.trim_end_matches('/'));
    copy_tree(&source, &artifact_root);
    assert_eq!(
        fs::read(artifact_root.join("suites.md")).expect("artifact suite declaration"),
        fs::read(evidence.join("suites.md")).expect("source suite declaration")
    );
    assert_eq!(
        fs::read(artifact_root.join("bindings.json")).expect("artifact binding registry"),
        fs::read(evidence.join("bindings.json")).expect("source binding registry")
    );
    let uploaded_bindings = String::from_utf8_lossy(
        &fs::read(artifact_root.join("bindings.json")).expect("artifact bindings are UTF-8"),
    )
    .into_owned();
    assert!(uploaded_bindings.contains("tests::maintained"));
    assert!(uploaded_bindings.contains("tests::artifact"));
    let matrix =
        fs::read(artifact_root.join("test-matrix.json")).expect("complete matrix retained");
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&matrix).expect("matrix JSON"),
        serde_json::json!([{"id":"FR-186","criteria":[{"id":"FR-186-AC-4","static_status":"tagged","method":"Test"}]}])
    );
    let predicate: serde_json::Value = serde_json::from_slice(
        &fs::read(runner_temp.join("execution-provenance-predicate.json"))
            .expect("signed predicate input"),
    )
    .expect("predicate JSON");
    assert_eq!(
        predicate
            .as_object()
            .expect("closed predicate")
            .keys()
            .map(String::as_str)
            .collect::<BTreeSet<_>>(),
        BTreeSet::from([
            "runs",
            "sourceRevision",
            "suiteDeclarationsSha256",
            "testMatrix",
            "version"
        ])
    );
    assert_eq!(predicate["version"], 2);
    assert_eq!(predicate["sourceRevision"], initial_revision);
    assert_eq!(
        predicate["testMatrix"],
        serde_json::from_slice::<serde_json::Value>(&matrix).expect("matrix JSON")
    );
    assert_eq!(predicate["runs"][0]["suite"], "SUITE-001");
    assert_eq!(
        predicate["runs"][0]["recordPath"],
        "runs/SUITE-001/current.json"
    );
    assert_eq!(
        predicate["runs"][0]["sha256"],
        sha256(&evidence.join("runs/SUITE-001/current.json"))
    );
    let metadata: serde_json::Value = serde_json::from_slice(
        &fs::read(artifact_root.join("release-provenance.json"))
            .expect("release provenance metadata"),
    )
    .expect("metadata JSON");
    assert_eq!(metadata["tag"], "v0.0.0-test");
    assert_eq!(metadata["sourceRevision"], initial_revision);
    assert_eq!(metadata["workflowRunId"], "1234");
    assert_eq!(
        fs::read(artifact_root.join("execution-provenance.dsse.json"))
            .expect("retained signed bundle"),
        b"signed bundle bytes"
    );
    assert!(String::from_utf8_lossy(&run_record_bytes).contains("FR-186-AC-4"));

    let final_revision = String::from_utf8(git(&repo, &["rev-parse", "HEAD"]).stdout)
        .expect("git revision is UTF-8")
        .trim()
        .to_owned();
    assert_eq!(
        final_revision, initial_revision,
        "workflow does not commit generated runs"
    );
    assert!(
        git(&repo, &["diff", "--cached", "--quiet"])
            .status
            .success()
    );
    let final_files =
        String::from_utf8(git(&repo, &["ls-tree", "-r", "--name-only", "HEAD"]).stdout)
            .expect("tree listing is UTF-8");
    assert_eq!(
        final_files, initial_files,
        "generated run files remain uncommitted"
    );
    assert!(!initial_files.contains("runs/SUITE-001/current.json"));

    fs::remove_file(evidence.join("runs/SUITE-001/current.json"))
        .expect("simulate a source workflow with no run record");
    fs::write(evidence.join("bindings.json"), maintained_bindings)
        .expect("start the failed attempt from the committed empty binding registry");
    write_script(
        &bin.join("make"),
        "#!/bin/sh\nset -eu\ntest \"${1-}\" = evidence\nexit 17\n",
    );
    let failed_outputs = runner_temp.join("failed-outputs");
    let missing = run_evidence
        .env("GITHUB_OUTPUT", &failed_outputs)
        .output()
        .expect("run workflow after a missing suite record");
    assert!(
        missing.status.success(),
        "incomplete evidence must still be signed for consumer classification: {}",
        String::from_utf8_lossy(&missing.stderr)
    );
    assert_eq!(
        fs::read_to_string(&failed_outputs).expect("failed step outputs"),
        "evidence_suite_passed=false\n"
    );
    assert!(
        String::from_utf8_lossy(&missing.stderr).contains(
            "::error::release_evidence_suite_failed: make evidence exited with status 17"
        )
    );
    let incomplete: serde_json::Value = serde_json::from_slice(
        &fs::read(runner_temp.join("execution-provenance-predicate.json"))
            .expect("incomplete provenance predicate"),
    )
    .expect("incomplete predicate JSON");
    assert_eq!(incomplete["runs"][0]["suite"], "SUITE-001");
    assert_eq!(incomplete["runs"][0]["sha256"], serde_json::Value::Null);
    assert_eq!(
        incomplete["runs"][0]["recordPath"],
        "runs/SUITE-001/absent.json"
    );

    let failed_metadata: serde_json::Value = serde_json::from_slice(
        &fs::read(evidence.join("release-provenance.json"))
            .expect("failure metadata remains in the evidence tree"),
    )
    .expect("failure metadata JSON");
    assert_eq!(failed_metadata["evidenceExitCode"], 17);
    assert_eq!(failed_metadata["sourceRevision"], initial_revision);

    let failed_bundle = temp.path().join("failed-signed-bundle.json");
    fs::write(&failed_bundle, b"signed failure bundle bytes").expect("fixture failure bundle");
    let failed_retain = bash()
        .args([
            "-euo",
            "pipefail",
            "-c",
            retain_bundle["run"].as_str().expect("retain script"),
        ])
        .current_dir(&repo)
        .env("BUNDLE_PATH", &failed_bundle)
        .output()
        .expect("retain the failure provenance bundle");
    assert!(
        failed_retain.status.success(),
        "failure bundle retention failed"
    );
    let failed_artifact = temp.path().join("uploaded-failed-release-evidence");
    copy_tree(&source, &failed_artifact);
    let uploaded_failure: serde_json::Value = serde_json::from_slice(
        &fs::read(failed_artifact.join("release-provenance.json"))
            .expect("failed evidence metadata is uploaded"),
    )
    .expect("uploaded failure metadata JSON");
    assert_eq!(uploaded_failure["evidenceExitCode"], 17);
    let uploaded_predicate: serde_json::Value = serde_json::from_slice(
        &fs::read(runner_temp.join("execution-provenance-predicate.json"))
            .expect("failed predicate remains available for signing"),
    )
    .expect("failed predicate JSON");
    assert_eq!(
        uploaded_predicate["runs"][0]["sha256"],
        serde_json::Value::Null
    );
    assert_eq!(
        fs::read(failed_artifact.join("execution-provenance.dsse.json"))
            .expect("failure bundle is included in uploaded artifact"),
        b"signed failure bundle bytes"
    );

    write_script(
        &bin.join("make"),
        "#!/bin/sh\nset -eu\ntest \"${1-}\" = evidence\n",
    );
    let absent_outputs = runner_temp.join("absent-outputs");
    let absent = run_evidence
        .env("GITHUB_OUTPUT", &absent_outputs)
        .output()
        .expect("run a successful command that yields no current record");
    assert!(
        absent.status.success(),
        "absent evidence must still be eligible for signing: {}",
        String::from_utf8_lossy(&absent.stderr)
    );
    assert_eq!(
        fs::read_to_string(&absent_outputs).expect("absent step outputs"),
        "evidence_suite_passed=false\n"
    );
    assert!(
        String::from_utf8_lossy(&absent.stderr)
            .contains("::error::release_evidence_suite_missing:")
    );

    write_script(
        &bin.join("make"),
        r#"#!/bin/sh
set -eu
test "${1-}" = evidence
mkdir -p spec/evidence/runs/SUITE-001
cat > spec/evidence/runs/SUITE-001/failed.json <<'JSON'
{"schemaVersion":3,"suite":"SUITE-001","evidenceKind":"Unit","entries":[{"symbol":"tests::artifact","outcome":"fail","traceIds":["FR-186-AC-4"]}],"source":{"state":"not-known","reason":"results-time-not-known"}}
JSON
exit 17
"#,
    );
    let recorded_failure_outputs = runner_temp.join("recorded-failure-outputs");
    let recorded_failure = run_evidence
        .env("GITHUB_OUTPUT", &recorded_failure_outputs)
        .output()
        .expect("run a failing command with a fresh failed record");
    assert!(
        recorded_failure.status.success(),
        "a valid failed record must still be eligible for signing: {}",
        String::from_utf8_lossy(&recorded_failure.stderr)
    );
    assert_eq!(
        fs::read_to_string(&recorded_failure_outputs).expect("recorded failure step outputs"),
        "evidence_suite_passed=false\n"
    );
    let failed_predicate: serde_json::Value = serde_json::from_slice(
        &fs::read(runner_temp.join("execution-provenance-predicate.json"))
            .expect("recorded failure predicate remains available for signing"),
    )
    .expect("recorded failure predicate JSON");
    let failed_record = "runs/SUITE-001/failed.json";
    assert_eq!(failed_predicate["runs"][0]["recordPath"], failed_record);
    assert_eq!(
        failed_predicate["runs"][0]["sha256"],
        sha256(&evidence.join(failed_record))
    );
}

/// The `quoin` binary built in the profile directory above this test
/// executable, which the workflow step runs for `quoin evidence release-provenance`.
fn real_quoin() -> PathBuf {
    let executable = env::current_exe().expect("test executable path");
    executable
        .ancestors()
        .skip(1)
        .map(|directory| directory.join("quoin"))
        .find(|candidate| candidate.is_file())
        .unwrap_or_else(|| {
            panic!(
                "build the quoin binary first: no quoin above {}",
                executable.display()
            )
        })
}
