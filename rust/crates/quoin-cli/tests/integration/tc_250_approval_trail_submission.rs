// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "a failing fixture reports the failed assertion"
)]

use std::fs;
use std::path::Path;
use std::process::Command;

use ix_trace_rs::trace;
use serde_json::{Value, json};

fn write(path: &Path, value: &Value) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, serde_json::to_vec(value).unwrap()).unwrap();
}

fn result(record: &str, entries: Value) -> Value {
    json!({
        "protocol":"engineering-assurance.approval-trail-result/v1",
        "ea_version":"0.14.0",
        "generated_at":"2026-12-21T00:00:00Z",
        "record_id":record,
        "record_digest":"sha256:abc",
        "trust":{"allowed_signers_sha256":"sha256:def"},
        "ordering":"claimed_at_ascending",
        "entries":entries,
        "unreadable":[],
        "complete":true
    })
}

fn approved(tag: &str) -> Value {
    json!({
        "ea_version":"0.14.0", "generated_at":"2026-12-21T00:00:00Z",
        "tag":tag, "object":"abc123", "claimed_at":"2026-12-01T00:00:00Z",
        "status":"approved", "approver":"alice@example.test", "meaning":["reviewed"],
        "signature_kind":"ssh", "signature":{"status":"signed_valid", "signer":{
            "source":"allowed_signers", "mapping":"mapped", "principal":"alice@example.test"
        }}, "tag_receipt":"verified"
    })
}

fn run(work: &Path, out: &Path, trails: &[&Path]) -> Value {
    run_with_applicability(work, out, trails, None)
}

fn run_with_applicability(
    work: &Path,
    out: &Path,
    trails: &[&Path],
    applicability: Option<&Path>,
) -> Value {
    let mut command = Command::new(env!("CARGO_BIN_EXE_quoin"));
    command
        .args(["dossier", "generate", "--version", "1.0", "--module"])
        .arg(work.join("module"))
        .args(["--submission", "regulated", "--out"])
        .arg(out)
        .arg("--json");
    for trail in trails {
        command.arg("--approval-trail").arg(trail);
    }
    if let Some(path) = applicability {
        command.arg("--applicability").arg(path);
    }
    let output = command.current_dir(work).output().unwrap();
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(
        output.status.code().is_some_and(|code| code <= 1),
        "{report}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    report
}

#[trace("FR-245-AC-10")]
#[test]
fn approval_document_ignores_missing_records_from_non_applicable_sections() {
    let work = tempfile::tempdir().unwrap();
    let module = work.path().join("module/submissions/regulated.yaml");
    fs::create_dir_all(module.parent().unwrap()).unwrap();
    fs::write(
        module,
        "schemaVersion: submission-profile-v1\nname: regulated\ntitle: Regulated package\nbundleId: REG-1\ndescription: Approval package\nsections:\n  - id: in-scope\n    title: Applicable approvals\n    clauses:\n      - set: {authority: example, id: package, version: '1'}\n        ids: [A]\n    documents: [approval-trail]\n    approvalRecords: [CAR-1]\n  - id: out-of-scope\n    title: Non-applicable approvals\n    clauses:\n      - set: {authority: example, id: package, version: '1'}\n        ids: [B]\n    documents: [approval-trail]\n    approvalRecords: [CAR-2]\n",
    )
    .unwrap();
    let evaluation = work.path().join("evaluation.json");
    write(
        &evaluation,
        &json!({
            "schemaVersion":"source-profile-evaluation-v1",
            "sets":[{"key":{"authority":"example","id":"package","version":"1"},
                "layer":"profile", "status":"evaluated",
                "report":{"schemaVersion":"clause-binding-v1", "clauseSet":{"authority":"example","id":"package","version":"1"},
                    "context":{}, "clauses":[
                        {"clauseId":"A","force":"recommended","outcome":"binding","reasons":[],"expectedOutputs":[]},
                        {"clauseId":"B","force":"recommended","outcome":"not_binding","reasons":[],"expectedOutputs":[]}
                    ]}}]
        }),
    );
    let trail = work.path().join("car-1.json");
    write(&trail, &result("CAR-1", json!([approved("approve/CAR-1")])));

    let report = run_with_applicability(
        work.path(),
        &work.path().join("applicable"),
        &[&trail],
        Some(&evaluation),
    );
    assert_eq!(report["documents"][0]["id"], "DOS-PKG");
    assert_eq!(report["documents"][0]["status"], "complete", "{report}");
    assert_eq!(report["documents"][1]["id"], "DOS-APPR");
    assert_eq!(report["documents"][1]["status"], "complete", "{report}");
    let package = fs::read_to_string(work.path().join("applicable/DOS-PKG.md")).unwrap();
    assert!(
        package.contains("| out-of-scope | Non-applicable approvals | does not apply |"),
        "{package}"
    );
    assert!(
        !package.contains("section_document_incomplete"),
        "{package}"
    );
    let approval = fs::read_to_string(work.path().join("applicable/DOS-APPR.md")).unwrap();
    assert!(!approval.contains("CAR-2"), "{approval}");
}

#[trace("FR-245-AC-9")]
#[test]
fn approval_document_completeness_is_scoped_to_each_applicable_section() {
    let work = tempfile::tempdir().unwrap();
    let module = work.path().join("module/submissions/regulated.yaml");
    fs::create_dir_all(module.parent().unwrap()).unwrap();
    fs::write(
        module,
        "schemaVersion: submission-profile-v1\nname: regulated\ntitle: Regulated package\nbundleId: REG-1\ndescription: Approval package\nsections:\n  - id: car-1\n    title: First approval\n    documents: [approval-trail]\n    approvalRecords: [CAR-1]\n  - id: car-2\n    title: Second approval\n    documents: [approval-trail]\n    approvalRecords: [CAR-2]\n",
    )
    .unwrap();
    let first = work.path().join("car-1.json");
    write(&first, &result("CAR-1", json!([approved("approve/CAR-1")])));

    let report = run(work.path(), &work.path().join("scoped"), &[&first]);
    assert_eq!(report["documents"][0]["id"], "DOS-PKG");
    assert_eq!(report["documents"][1]["id"], "DOS-APPR");
    assert_eq!(report["documents"][0]["status"], "incomplete", "{report}");
    assert_eq!(report["documents"][1]["status"], "incomplete", "{report}");
    let package = fs::read_to_string(work.path().join("scoped/DOS-PKG.md")).unwrap();
    assert!(
        package.contains("| car-1 | First approval | applies | none | DOS-APPR complete |"),
        "{package}"
    );
    assert!(
        package.contains(
            "| car-2 | Second approval | applies | none | DOS-APPR incomplete (1 gaps) |"
        ),
        "{package}"
    );
}

#[trace("FR-250-AC-10")]
#[trace("FR-250-AC-11")]
#[test]
fn submission_profile_records_drive_approval_document_and_package_completeness() {
    let work = tempfile::tempdir().unwrap();
    let module = work.path().join("module/submissions/regulated.yaml");
    fs::create_dir_all(module.parent().unwrap()).unwrap();
    fs::write(
        module,
        "schemaVersion: submission-profile-v1\nname: regulated\ntitle: Regulated package\nbundleId: REG-1\ndescription: Approval package\nsections:\n  - id: approvals\n    title: Approvals\n    documents: [approval-trail]\n    approvalRecords: [CAR-1, CAR-2]\n",
    )
    .unwrap();
    let first = work.path().join("first.json");
    let second = work.path().join("second.json");
    write(&first, &result("CAR-1", json!([approved("approve/CAR-1")])));
    write(
        &second,
        &result("CAR-2", json!([approved("approve/CAR-2")])),
    );

    let complete = run(
        work.path(),
        &work.path().join("complete"),
        &[&first, &second],
    );
    assert_eq!(complete["documents"][0]["id"], "DOS-PKG");
    assert_eq!(complete["documents"][1]["id"], "DOS-APPR");
    assert_eq!(complete["documents"][0]["status"], "complete", "{complete}");
    assert_eq!(complete["documents"][1]["status"], "complete", "{complete}");
    let body = fs::read_to_string(work.path().join("complete/DOS-APPR.md")).unwrap();
    assert!(
        body.contains("allowed_signers | mapped | alice@example.test"),
        "{body}"
    );
    assert!(body.contains("signed_valid"), "{body}");

    let graded = json!({
        "ea_version":"0.14.0", "generated_at":"2026-12-21T00:00:00Z",
        "tag":"grade/CAR-1", "object":"def456", "status":"below_policy",
        "signature":{"status":"below_policy", "signer":{"source":"allowed_signers", "mapping":"mapped", "principal":"alice@example.test"}}
    });
    write(
        &first,
        &result("CAR-1", json!([approved("approve/CAR-1"), graded])),
    );
    let incomplete = run(work.path(), &work.path().join("incomplete"), &[&first]);
    assert_eq!(
        incomplete["documents"][0]["status"], "incomplete",
        "{incomplete}"
    );
    assert_eq!(
        incomplete["documents"][1]["status"], "incomplete",
        "{incomplete}"
    );
    let gaps = incomplete["documents"][1]["gaps"].as_array().unwrap();
    assert!(
        gaps.iter()
            .any(|gap| gap["gap_kind"] == "approval_trail_missing" && gap["subject"] == "CAR-2"),
        "{gaps:?}"
    );
    assert!(
        gaps.iter()
            .any(|gap| gap["gap_kind"] == "approval_entry_not_verified"),
        "{gaps:?}"
    );
}
