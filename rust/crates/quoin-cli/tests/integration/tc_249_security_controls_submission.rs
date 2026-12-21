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
use serde_json::Value;

fn write(work: &Path, path: &str, text: &str) {
    let path = work.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

#[trace("FR-249-AC-10")]
#[trace("FR-249-AC-11")]
#[trace("FR-249-AC-12")]
#[test]
fn submission_generates_security_rows_and_package_status_from_authored_records() {
    let work = tempfile::tempdir().unwrap();
    write(
        work.path(),
        "module/manifest.yaml",
        "name: security-fixture\nversion: 1.0.0\nobject_types:\n  - name: control\n    data_schema: {type: object}\n    allowed_links: [implements, protects]\n  - name: role\n    data_schema: {type: object}\n    allowed_links: [grants]\n  - name: permission\n    data_schema: {type: object}\n  - name: audit_event\n    data_schema: {type: object}\n  - name: data_classification\n    data_schema: {type: object}\n  - name: connection\n    data_schema: {type: object}\n    allowed_links: [carries]\n",
    );
    write(
        work.path(),
        "module/submissions/regulated.yaml",
        "schemaVersion: submission-profile-v1\nname: regulated\ntitle: Regulated package\nbundleId: REG-1\ndescription: Authored security package\nsections:\n  - id: security\n    title: Security controls\n    clauses:\n      - set: {authority: example, id: baseline, version: '1'}\n        ids: [AC-1]\n    documents: [security-controls]\n",
    );
    write(
        work.path(),
        "evaluation.json",
        r#"{"schemaVersion":"source-profile-evaluation-v1","sets":[{"key":{"authority":"example","id":"baseline","version":"1"},"layer":"profile","status":"evaluated","report":{"schemaVersion":"clause-binding-v1","clauseSet":{"authority":"example","id":"baseline","version":"1"},"context":{},"clauses":[{"clauseId":"AC-1","force":"recommended","outcome":"binding","reasons":[],"expectedOutputs":[]}]}}]}"#,
    );
    write(
        work.path(),
        "spec/control.md",
        "---\nid: CTRL-1\ntitle: Access guard\ntype: control\neffectiveness: effective\nrelationships:\n  - {target: CONN-1, type: protects}\n  - {target: FR-1, type: implements}\n---\n## Mappings\n\n| Set | Clause |\n|---|---|\n| example/baseline@1 | AC-1 |\n",
    );
    write(
        work.path(),
        "spec/role.md",
        "---\nid: ROLE-1\ntitle: Operator\ntype: role\nrelationships:\n  - {target: ix://CUSTOMER/APP/spec/permission/PERM-1, type: grants}\n---\n",
    );
    write(
        work.path(),
        "spec/permission.md",
        "---\nid: PERM-1\ntitle: Read record\ntype: permission\nresource: record\nverb: read\n---\n",
    );
    write(
        work.path(),
        "spec/audit.md",
        "---\nid: AUD-1\ntitle: Access event\ntype: audit_event\nsource: record access\n---\n",
    );
    write(
        work.path(),
        "spec/classification.md",
        "---\nid: CLASS-1\ntitle: Regulated data\ntype: data_classification\nlevel: restricted\nregulated_categories: [health]\n---\n",
    );
    write(
        work.path(),
        "spec/connection.md",
        "---\nid: CONN-1\ntitle: Service transfer\ntype: connection\nrelationships:\n  - {target: ix://customer/app/spec/classification/CLASS-1, type: carries}\n---\n",
    );
    let output = Command::new(env!("CARGO_BIN_EXE_quoin"))
        .args([
            "dossier",
            "generate",
            "--version",
            "1.0",
            "--scope",
            work.path().to_str().unwrap(),
            "--scope-identity",
            "customer/app",
            "--module",
            work.path().join("module").to_str().unwrap(),
            "--submission",
            "regulated",
            "--applicability",
            work.path().join("evaluation.json").to_str().unwrap(),
            "--out",
            work.path().join("dossier").to_str().unwrap(),
            "--json",
        ])
        .current_dir(work.path())
        .output()
        .expect("quoin starts");
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(output.status.code(), Some(0), "{report}");
    let security = fs::read_to_string(work.path().join("dossier/DOS-SEC.md")).unwrap();
    for row in [
        "CTRL-1",
        "ROLE-1",
        "PERM-1",
        "AUD-1",
        "CLASS-1",
        "CONN-1",
        "example/baseline@1 AC-1",
        "effective",
        "record",
        "read",
        "restricted",
    ] {
        assert!(security.contains(row), "DOS-SEC missing {row}: {security}");
    }
    assert_eq!(report["documents"][0]["id"], "DOS-PKG");
    assert_eq!(report["documents"][1]["id"], "DOS-SEC");
    assert_eq!(report["documents"][1]["status"], "complete", "{report}");
    let package = fs::read_to_string(work.path().join("dossier/DOS-PKG.md")).unwrap();
    assert!(
        package.contains("| security | Security controls | applies |"),
        "{package}"
    );

    write(
        work.path(),
        "spec/control.md",
        "---\nid: CTRL-1\ntitle: Access guard\ntype: control\neffectiveness: effective\nrelationships:\n  - {target: CONN-1, type: protects}\n  - {target: FR-1, type: implements}\n---\n## Mappings\n\n| Set | Clause |\n|---|---|\n| example/baseline@1 | AC-2 |\n",
    );
    let incomplete = Command::new(env!("CARGO_BIN_EXE_quoin"))
        .args([
            "dossier",
            "generate",
            "--version",
            "1.0",
            "--scope",
            work.path().to_str().unwrap(),
            "--module",
            work.path().join("module").to_str().unwrap(),
            "--submission",
            "regulated",
            "--applicability",
            work.path().join("evaluation.json").to_str().unwrap(),
            "--out",
            work.path().join("dossier").to_str().unwrap(),
            "--json",
        ])
        .current_dir(work.path())
        .output()
        .expect("quoin starts");
    let incomplete_report: Value = serde_json::from_slice(&incomplete.stdout).unwrap();
    assert_eq!(incomplete.status.code(), Some(1), "{incomplete_report}");
    assert_eq!(incomplete_report["documents"][1]["status"], "incomplete");
    assert!(
        incomplete_report["documents"][1]["gaps"]
            .as_array()
            .unwrap()
            .iter()
            .any(|gap| gap["gap_kind"] == "clause_without_control")
    );
    assert_eq!(incomplete_report["documents"][0]["status"], "incomplete");
    assert!(
        incomplete_report["documents"][0]["gaps"]
            .as_array()
            .unwrap()
            .iter()
            .any(|gap| gap["gap_kind"] == "section_document_incomplete")
    );
}
