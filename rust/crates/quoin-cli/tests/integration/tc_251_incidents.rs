// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

//! DOS-INC record-source behavior at the real CLI boundary (FR-251).

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use ix_trace_rs::trace;
use serde_json::Value;

fn quoin(work: &Path, scope: &Path, module: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_quoin"))
        .args([
            "dossier",
            "generate",
            "--version",
            "1.0",
            "--json",
            "--doc",
            "incidents",
        ])
        .arg("--scope")
        .arg(scope)
        .arg("--out")
        .arg(scope.join("dossier"))
        .arg("--module")
        .arg(module)
        .current_dir(work)
        .output()
        .expect("quoin starts")
}

fn incident_module(work: &Path) -> std::path::PathBuf {
    let module = work.join("incident-module");
    fs::create_dir_all(&module).unwrap();
    fs::write(
        module.join("manifest.yaml"),
        r"manifest_version: 1.0.0
name: incident-cli-fixture
version: 0.1.0
archetypes: []
object_types:
  - name: incident
    data_schema: {type: object}
    body_extraction:
      yield_pattern:
        match:
          id: {from: frontmatter_field, path: [id], required: true}
          title: {from: frontmatter_field, path: [title], required: true}
          type: {from: frontmatter_field, path: [type], required: true}
          timeline: {from: section_body, after_heading: Timeline, required: true}
          notices:
            from: table_row
            under_section: Notices
            required: false
            assert:
              columns: [Recipient, Kind, Due, Sent, Reference]
              min_rows: 1
          recovery:
            from: table_row
            under_section: Recovery
            required: false
            assert:
              columns: [Step, Done At, Check, Result]
              min_rows: 1
",
    )
    .unwrap();
    module
}

fn incident_record(notice_header: &str) -> String {
    format!(
        "---\nid: INC-001\ntitle: Store outage\ntype: incident\n---\n\n\
         ## Timeline\n\n09:12 UTC alert fires.\n\n\
         ## Notices\n\n| {notice_header} |\n| --- | --- | --- | --- | --- |\n\
         | Customers | customer | 2026-01-14T15:12Z | 2026-01-14T10:05Z | Status page |\n\n\
         ## Recovery\n\n| Step | Done At | Check | Result |\n| --- | --- | --- | --- |\n\
         | Revert change | 2026-01-14T09:33Z | Error rate below target | passed |\n"
    )
}

fn prepare_scope(scope: &Path, notice_header: &str) {
    let spec = scope.join("spec");
    fs::create_dir_all(&spec).unwrap();
    fs::write(spec.join("INC-001.md"), incident_record(notice_header)).unwrap();
}

fn json(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
        panic!(
            "stdout is not JSON ({error}): {}",
            String::from_utf8_lossy(&output.stdout)
        );
    })
}

#[trace("FR-251-AC-5")]
#[test]
fn reordered_notice_header_is_a_source_failure_before_dos_inc_is_written() {
    let work = tempfile::tempdir().unwrap();
    let module = incident_module(work.path());
    let scope = work.path().join("scope");
    prepare_scope(&scope, "Kind | Recipient | Due | Sent | Reference");

    let output = quoin(work.path(), &scope, &module);

    assert_eq!(output.status.code(), Some(3));
    assert_eq!(
        json(&output)["source_failure"]["source"],
        "incident records"
    );
    assert!(!scope.join("dossier/DOS-INC.md").exists());
}

#[trace("FR-251-AC-6")]
#[test]
fn real_cli_generation_is_deterministic_and_malformed_records_preserve_output() {
    let work = tempfile::tempdir().unwrap();
    let module = incident_module(work.path());
    let scope = work.path().join("valid-scope");
    prepare_scope(&scope, "Recipient | Kind | Due | Sent | Reference");

    let first = quoin(work.path(), &scope, &module);
    assert!(
        first.status.success(),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    let first_document = fs::read(scope.join("dossier/DOS-INC.md")).unwrap();
    let second = quoin(work.path(), &scope, &module);
    assert!(
        second.status.success(),
        "{}",
        String::from_utf8_lossy(&second.stderr)
    );
    assert_eq!(
        first_document,
        fs::read(scope.join("dossier/DOS-INC.md")).unwrap()
    );

    let malformed_scope = work.path().join("malformed-scope");
    let malformed_spec = malformed_scope.join("spec");
    fs::create_dir_all(malformed_spec).unwrap();
    fs::create_dir_all(malformed_scope.join("dossier")).unwrap();
    fs::write(
        malformed_scope.join("dossier/DOS-INC.md"),
        "existing dossier output",
    )
    .unwrap();
    fs::write(
        malformed_scope.join("spec/INC-002.md"),
        "---\nid: [malformed\ntype: incident\n---\n\n## Timeline\n\nbroken\n",
    )
    .unwrap();

    let rejected = quoin(work.path(), &malformed_scope, &module);
    assert_eq!(rejected.status.code(), Some(3));
    assert_eq!(
        json(&rejected)["source_failure"]["source"],
        "incident records"
    );
    assert_eq!(
        fs::read_to_string(malformed_scope.join("dossier/DOS-INC.md")).unwrap(),
        "existing dossier output"
    );
}

#[trace("FR-251-AC-3")]
#[test]
fn cli_gap_rows_follow_fr191_renderer_order() {
    let work = tempfile::tempdir().unwrap();
    let module = incident_module(work.path());
    let scope = work.path().join("scope");
    prepare_scope(&scope, "Recipient | Kind | Due | Sent | Reference");
    let record_path = scope.join("spec/INC-001.md");
    let record = fs::read_to_string(&record_path).unwrap()
        .replace("| Customers | customer | 2026-01-14T15:12Z | 2026-01-14T10:05Z | Status page |", "| Regulator | regulator | 2026-01-14T15:12Z |  | Filing |")
        .replace("| Revert change | 2026-01-14T09:33Z | Error rate below target | passed |", "| Restart workers | 2026-01-14T09:33Z |  | passed |\n| Replay uploads | 2026-01-14T11:00Z | Error count zero | pending |\n| Rebuild index | 2026-01-14T12:00Z |  | pending |");
    fs::write(record_path, record).unwrap();

    let output = quoin(work.path(), &scope, &module);

    assert_eq!(
        output.status.code(),
        Some(1),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let document = fs::read_to_string(scope.join("dossier/DOS-INC.md")).unwrap();
    let gaps = document.split("## Gaps\n\n").nth(1).unwrap();
    assert!(
        gaps.lines().filter(|line| line.starts_with("- `")).eq([
            "- `incident_notice_not_sent` INC-001: Regulator: the notice records no time it was sent",
            "- `incident_recovery_unchecked` INC-001: Restart workers: the recovery step records no check or no result",
            "- `incident_recovery_unchecked` INC-001: Rebuild index: the recovery step records no check or no result",
            "- `incident_recovery_not_passed` INC-001: Replay uploads: the recovery step's check result is pending",
        ]),
        "{gaps}"
    );
    assert_eq!(
        json(&output)["documents"][0]["gaps"],
        serde_json::json!([
            {
                "detail": "the notice records no time it was sent",
                "gap_kind": "incident_notice_not_sent",
                "subject": "INC-001: Regulator"
            },
            {
                "detail": "the recovery step records no check or no result",
                "gap_kind": "incident_recovery_unchecked",
                "subject": "INC-001: Restart workers"
            },
            {
                "detail": "the recovery step records no check or no result",
                "gap_kind": "incident_recovery_unchecked",
                "subject": "INC-001: Rebuild index"
            },
            {
                "detail": "the recovery step's check result is pending",
                "gap_kind": "incident_recovery_not_passed",
                "subject": "INC-001: Replay uploads"
            }
        ])
    );
}
