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
#[trace("FR-249-AC-17")]
#[trace("FR-244-AC-10")]
#[allow(
    clippy::too_many_lines,
    reason = "the test drives profile parsing and DOS-SEC through one real CLI workspace"
)]
#[test]
fn submission_generates_security_rows_and_package_status_from_authored_records() {
    let work = tempfile::tempdir().unwrap();
    write(
        work.path(),
        "module/manifest.yaml",
        "name: security-fixture\nversion: 1.0.0\nobject_types:\n  - name: control\n    data_schema: {type: object}\n    allowed_links: [implements, protects]\n  - name: role\n    data_schema: {type: object}\n    allowed_links: [grants]\n  - name: permission\n    data_schema: {type: object}\n  - name: audit_event\n    data_schema: {type: object}\n  - name: data_classification\n    data_schema: {type: object}\n  - name: connection\n    data_schema: {type: object}\n    allowed_links: [carries]\n  - name: asset\n    data_schema: {type: object}\n  - name: organizational_unit\n    data_schema: {type: object}\n  - name: governed_asset\n    data_schema: {type: object}\n    allowed_links: {owned_by_unit: [organizational_unit]}\n",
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
    write(
        work.path(),
        "spec/governed-asset.md",
        "---\nid: GOV-OPTIONAL\ntitle: Optional fields\ntype: governed_asset\nasset_kind: endpoint\nlocation: device-inventory\n---\n",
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
    assert!(security.contains("| GOV-OPTIONAL | Optional fields | endpoint | device-inventory | not stated | not stated | not stated |"));
    assert!(
        !report["documents"][1]["gaps"]
            .as_array()
            .unwrap()
            .iter()
            .any(|gap| gap["gap_kind"] == "asset_field_not_stated")
    );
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
    write(
        work.path(),
        "module/submissions/regulated.yaml",
        "schemaVersion: submission-profile-v1\nname: regulated\ntitle: Regulated package\nbundleId: REG-1\ndescription: Authored security package\nsections:\n  - id: security\n    title: Security controls\n    clauses:\n      - set: {authority: example, id: baseline, version: '1'}\n        ids: [AC-1]\n    documents: [security-controls]\n    requiredAssetFields: [criticality]\n",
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
    assert!(
        incomplete_report["documents"][1]["gaps"]
            .as_array()
            .unwrap()
            .iter()
            .any(|gap| gap["gap_kind"] == "asset_field_not_stated")
    );

    write(
        work.path(),
        "module/submissions/regulated.yaml",
        "schemaVersion: submission-profile-v1\nname: regulated\ntitle: Regulated package\nbundleId: REG-1\ndescription: Authored security package\nsections:\n  - id: security\n    title: Security controls\n    documents: [security-controls]\n    requiredAssetFields: [owner]\n",
    );
    let refused = Command::new(env!("CARGO_BIN_EXE_quoin"))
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
            "--out",
            work.path().join("refused-dossier").to_str().unwrap(),
        ])
        .current_dir(work.path())
        .output()
        .expect("quoin starts");
    assert_eq!(refused.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&refused.stderr)
            .contains("unknown requiredAssetFields value `owner`")
    );
    assert!(!work.path().join("refused-dossier").exists());
}

#[trace("FR-249-AC-14", "FR-249-AC-15", "FR-249-AC-16")]
#[allow(
    clippy::too_many_lines,
    reason = "the fixture combines identity, ownership, duplicate and protection cases in one CLI run"
)]
#[test]
fn assets_join_by_qualified_inventory_link_and_report_identity_owner_and_reference_conflicts() {
    let work = tempfile::tempdir().unwrap();
    write(
        work.path(),
        "module/manifest.yaml",
        "name: asset-fixture\nversion: 1.0.0\nobject_types:\n  - name: control\n    data_schema: {type: object}\n    allowed_links: [implements, protects]\n  - name: role\n    data_schema: {type: object}\n    allowed_links: [grants]\n  - name: permission\n    data_schema: {type: object}\n  - name: audit_event\n    data_schema: {type: object}\n  - name: data_classification\n    data_schema: {type: object}\n  - name: connection\n    data_schema: {type: object}\n    allowed_links: [carries]\n  - name: data_sink\n    data_schema: {type: object}\n    allowed_links: [carries]\n  - name: asset\n    data_schema: {type: object}\n  - name: organizational_unit\n    data_schema: {type: object}\n  - name: governed_asset\n    data_schema: {type: object}\n    allowed_links: {owned_by_unit: [organizational_unit]}\n",
    );
    for unit in ["UNIT-1", "UNIT-2", "UNIT-3"] {
        write(
            work.path(),
            &format!("spec/units/{unit}.md"),
            &format!("---\nid: {unit}\ntitle: {unit}\ntype: organizational_unit\n---\n"),
        );
    }
    write(
        work.path(),
        "spec/assets/GOV-1.md",
        "---\nid: GOV-1\ntitle: Main server\ntype: governed_asset\nasset_kind: system\nlocation: datacenter\ncriticality: high\nlifecycle: in-use\nrelationships:\n  - {target: ix://customer/app/UNIT-1, type: owned_by_unit}\n---\n",
    );
    write(
        work.path(),
        "spec/assets/GOV-DUP-a.md",
        "---\nid: GOV-DUP\ntitle: First duplicate\ntype: governed_asset\nasset_kind: endpoint\n---\n",
    );
    write(
        work.path(),
        "spec/assets/GOV-DUP-b.md",
        "---\nid: GOV-DUP\ntitle: Second duplicate\ntype: governed_asset\nasset_kind: endpoint\n---\n",
    );
    write(
        work.path(),
        "spec/assets/GOV-OWNER.md",
        "---\nid: GOV-OWNER\ntitle: Conflicting owner\ntype: governed_asset\nasset_kind: service\nrelationships:\n  - {target: ix://outside/other/UNIT-1, type: owned_by_unit}\n---\n## Relationships\n\n| Name | Verb | Target | Multiplicity |\n|---|---|---|---|\n| owner | owned_by_unit | ix://customer/app/UNIT-2 | 1 |\n",
    );
    write(
        work.path(),
        "spec/assets/GOV-ORPHAN.md",
        "---\nid: GOV-ORPHAN\ntitle: Orphan owner\ntype: governed_asset\nasset_kind: hardware\nrelationships:\n  - {target: ix://outside/other/UNIT-1, type: owned_by_unit}\n---\n",
    );
    write(
        work.path(),
        "spec/security/SEC-1.md",
        "---\nid: SEC-1\ntitle: Database asset\ntype: asset\nclassification: restricted\nowner: ix://customer/app/UNIT-1\ninventory_record: ix://CUSTOMER/APP/spec/assets/GOV-1\n---\n",
    );
    write(
        work.path(),
        "spec/security/SEC-FOREIGN.md",
        "---\nid: SEC-FOREIGN\ntitle: Foreign asset\ntype: asset\nclassification: secret\ninventory_record: ix://outside/other/spec/assets/GOV-1\n---\n",
    );
    write(
        work.path(),
        "spec/security/SEC-WRONG-PATH.md",
        "---\nid: SEC-WRONG-PATH\ntitle: Wrong path asset\ntype: asset\ninventory_record: ix://customer/app/wrong/path/GOV-1\n---\n",
    );
    write(
        work.path(),
        "spec/security/SEC-DUP.md",
        "---\nid: SEC-DUP\ntitle: Duplicate link\ntype: asset\nclassification: internal\ninventory_record: ix://customer/app/spec/assets/GOV-DUP\n---\n",
    );
    write(
        work.path(),
        "spec/security/SEC-OWNER.md",
        "---\nid: SEC-OWNER\ntitle: Owner mismatch asset\ntype: asset\nowner: ix://customer/app/UNIT-3\ninventory_record: ix://customer/app/spec/assets/GOV-OWNER\n---\n",
    );
    write(
        work.path(),
        "spec/security/SEC-UNRESOLVED.md",
        "---\nid: SEC-UNRESOLVED\ntitle: Unresolved link\ntype: asset\ninventory_record: ix://outside/other/spec/assets/GOV-ORPHAN\n---\n",
    );
    write(
        work.path(),
        "spec/control.md",
        "---\nid: CTRL-1\ntitle: Protection control\ntype: control\neffectiveness: effective\nrelationships:\n  - {target: ix://customer/app/spec/security/SEC-1, type: protects}\n---\n## Mappings\n\n| Set | Clause |\n|---|---|\n| example/baseline@1 | AC-1 |\n",
    );
    write(
        work.path(),
        "spec/control-bare.md",
        "---\nid: CTRL-BARE\ntitle: Bare target protection control\ntype: control\neffectiveness: effective\nrelationships:\n  - {target: SEC-1, type: protects}\n---\n## Mappings\n\n| Set | Clause |\n|---|---|\n| example/baseline@1 | AC-1 |\n",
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
            "--doc",
            "security-controls",
            "--out",
            work.path().join("dossier").to_str().unwrap(),
            "--json",
        ])
        .current_dir(work.path())
        .output()
        .expect("quoin starts");
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(output.status.code(), Some(1), "{report}");
    let security = fs::read_to_string(work.path().join("dossier/DOS-SEC.md")).unwrap();
    assert!(security.contains(
        "| GOV-1 | Main server | system | datacenter | high | in-use | ix://customer/app/UNIT-1 | SEC-1 — Database asset | restricted | CTRL-1, CTRL-BARE |"
    ));
    assert!(!security.contains("SEC-FOREIGN — Foreign asset"));
    assert!(!security.contains("SEC-WRONG-PATH — Wrong path asset"));
    assert!(!security.contains("SEC-DUP — Duplicate link"));
    assert!(!security.contains("| GOV-1 | Main server | system | datacenter | high | in-use | ix://customer/app/UNIT-1 | SEC-1 — Database asset, SEC-FOREIGN"));
    assert_eq!(security.matches("| GOV-DUP |").count(), 1, "{security}");
    assert!(security.contains("| GOV-OWNER | Conflicting owner | service | not stated | not stated | not stated | ix://customer/app/UNIT-2 | SEC-OWNER — Owner mismatch asset | not stated | not stated |"));
    assert!(security.contains("ix://outside/other/UNIT-1"));
    assert!(security.contains("## Unresolved asset references"));
    assert!(security.contains("ix://outside/other/spec/assets/GOV-1"));
    let json_gaps = report["documents"][0]["gaps"].as_array().unwrap();
    for kind in [
        "asset_identity_conflict",
        "asset_owner_conflict",
        "asset_reference_unresolved",
    ] {
        assert!(
            json_gaps.iter().any(|gap| gap["gap_kind"] == kind),
            "{kind}: {report}"
        );
        assert!(security.contains(kind), "{kind}: {security}");
    }
    assert!(json_gaps.iter().any(|gap| {
        gap.to_string()
            .contains("ix://outside/other/spec/assets/GOV-1")
    }));
    assert!(
        json_gaps
            .iter()
            .any(|gap| gap.to_string().contains("wrong/path/GOV-1"))
    );
    let duplicate = json_gaps
        .iter()
        .find(|gap| gap["gap_kind"] == "asset_identity_conflict")
        .unwrap();
    assert!(
        duplicate["detail"]
            .as_str()
            .unwrap()
            .contains("spec/assets/GOV-DUP-a.md")
    );
    assert!(
        duplicate["detail"]
            .as_str()
            .unwrap()
            .contains("spec/assets/GOV-DUP-b.md")
    );
}

#[trace("FR-249-AC-16")]
#[test]
fn unresolved_security_references_are_reported_when_inventory_is_empty() {
    let work = tempfile::tempdir().unwrap();
    write(
        work.path(),
        "module/manifest.yaml",
        "name: empty-inventory-fixture\nversion: 1.0.0\nobject_types:\n  - name: asset\n    data_schema: {type: object}\n  - name: organizational_unit\n    data_schema: {type: object}\n",
    );
    write(
        work.path(),
        "spec/security/SEC-1.md",
        "---\nid: SEC-1\ntitle: Unresolved asset\ntype: asset\nowner: ix://outside/other/UNIT-1\ninventory_record: ix://outside/other/spec/assets/GOV-1\n---\n",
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
            "--doc",
            "security-controls",
            "--out",
            work.path().join("dossier").to_str().unwrap(),
            "--json",
        ])
        .current_dir(work.path())
        .output()
        .expect("quoin starts");
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(output.status.code(), Some(1), "{report}");
    let security = fs::read_to_string(work.path().join("dossier/DOS-SEC.md")).unwrap();
    assert!(security.contains("None in the selected scope."));
    assert!(security.contains("ix://outside/other/UNIT-1"));
    assert!(security.contains("ix://outside/other/spec/assets/GOV-1"));
    let gaps = report["documents"][0]["gaps"].as_array().unwrap();
    assert_eq!(
        gaps.iter()
            .filter(|gap| gap["gap_kind"] == "asset_reference_unresolved")
            .count(),
        2,
        "{report}"
    );
}
