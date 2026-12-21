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

fn write(path: &Path, contents: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, contents).unwrap();
}

fn run(work: &Path, authored_level: Option<&str>, context_level: Option<&str>) -> Value {
    write(
        &work.join("module/submissions/regulated.yaml"),
        "schemaVersion: submission-profile-v1\nname: regulated\ntitle: Regulated package\nbundleId: REG-1\ndescription: Documentation level package\ncontextDecisions:\n  - dimension: documentation_level\n    document: documentation-level-decision\n    recordType: documentation_level_decision\n    field: level\nsections:\n  - id: decision\n    title: Documentation level\n    documents: [documentation-level-decision]\n",
    );
    let mut record = json!({
        "schema_version":1, "id":"DL-1", "record_type":"documentation_level_decision",
        "software_id":"SW-1", "decided_by":"Reviewer", "decided_on":"2026-12-01",
        "rationale":"Recorded decision",
        "source_records":[{"id":"SW-REC","record_type":"software_description"}]
    });
    if let Some(level) = authored_level {
        record["level"] = json!(level);
    }
    write(
        &work.join("dossier/sources/documentation_level_decision/DL-1.json"),
        &record.to_string(),
    );
    write(
        &work.join("dossier/sources/software_description/SW-REC.json"),
        &json!({
            "schema_version":1, "id":"SW-REC", "record_type":"software_description",
            "software_id":"SW-1", "name":"Example software"
        })
        .to_string(),
    );
    let mut context = serde_json::Map::new();
    if let Some(level) = context_level {
        context.insert("documentation_level".to_owned(), json!(level));
    }
    write(
        &work.join("evaluation.json"),
        &json!({
            "schemaVersion":"source-profile-evaluation-v1", "profile":"regulated",
            "context":context, "sets":[],
            "summary":{"setsEvaluated":0,"setsUnavailable":0,
                "clauses":{"binding":0,"not_binding":0,"unresolved":0}}
        })
        .to_string(),
    );
    let output = Command::new(env!("CARGO_BIN_EXE_quoin"))
        .args(["dossier", "generate", "--version", "1.0", "--scope"])
        .arg(work)
        .args(["--module"])
        .arg(work.join("module"))
        .args(["--submission", "regulated", "--applicability"])
        .arg(work.join("evaluation.json"))
        .arg("--json")
        .current_dir(work)
        .output()
        .unwrap();
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(
        output.status.code().is_some_and(|code| code <= 1),
        "{report}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    report
}

fn git(work: &Path, args: &[&str]) {
    let output = Command::new("git")
        .args(args)
        .current_dir(work)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[trace("FR-245-AC-11")]
#[test]
fn submission_compares_context_decisions_exactly_and_reports_both_sources() {
    let matched = tempfile::tempdir().unwrap();
    let report = run(matched.path(), Some("Level A"), Some("Level A"));
    assert_eq!(report["documents"][0]["id"], "DOS-PKG");
    assert_eq!(report["documents"][0]["status"], "complete", "{report}");
    assert!(
        report["documents"][0]["gaps"]
            .as_array()
            .unwrap()
            .is_empty()
    );

    for (authored, context, expected) in [
        (None, Some("Level A"), "context_decision_missing"),
        (Some("Level A"), None, "context_decision_missing"),
        (
            Some("Level A"),
            Some("Level B"),
            "context_decision_mismatch",
        ),
        (
            Some("Level B"),
            Some("Level A"),
            "context_decision_mismatch",
        ),
        (
            Some("Level A"),
            Some("level a"),
            "context_decision_mismatch",
        ),
    ] {
        let work = tempfile::tempdir().unwrap();
        let report = run(work.path(), authored, context);
        assert_eq!(report["documents"][0]["id"], "DOS-PKG");
        assert_eq!(report["documents"][0]["status"], "incomplete", "{report}");
        let gaps = report["documents"][0]["gaps"].as_array().unwrap();
        let gap = gaps.iter().find(|gap| gap["gap_kind"] == expected).unwrap();
        let detail = gap["detail"].as_str().unwrap();
        assert!(
            detail.contains("documentation_level_decision/DL-1.level"),
            "{gap}"
        );
        assert!(
            detail.contains("source-profile-evaluation.context.documentation_level"),
            "{gap}"
        );
        for value in [authored, context] {
            assert!(
                detail.contains(
                    &value.map_or_else(|| "missing".to_owned(), |text| format!("{text:?}"))
                ),
                "{gap}"
            );
        }
    }
}

#[trace("FR-245-AC-11")]
#[trace("FR-246-AC-4")]
#[test]
fn signed_export_keeps_context_decision_mismatch_incomplete() {
    let work = tempfile::tempdir().unwrap();
    let generated = run(work.path(), Some("Level A"), Some("Level B"));
    assert_eq!(
        generated["documents"][0]["status"], "incomplete",
        "{generated}"
    );
    git(work.path(), &["init", "-q"]);
    git(work.path(), &["config", "user.name", "Dossier test"]);
    git(
        work.path(),
        &["config", "user.email", "dossier@example.invalid"],
    );
    git(work.path(), &["add", "dossier"]);
    git(work.path(), &["commit", "-qm", "generated dossier"]);
    let approval = work.path().join("signed-approval.json");
    write(
        &approval,
        "{\"fixture\":\"opaque approval input for Quire\"}",
    );
    let script = work.path().join("fake-quire");
    let args_file = work.path().join("quire-args");
    quoin_test_support::write_script(
        &script,
        format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\nout=\nwhile [ $# -gt 0 ]; do\n  if [ \"$1\" = --output ]; then out=$2; fi\n  shift\ndone\nprintf 'signed bundle' > \"$out\"\n",
            args_file.display()
        )
        .as_bytes(),
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_quoin"))
        .args(["dossier", "export", "--version", "1.0", "--scope"])
        .arg(work.path())
        .args(["--module"])
        .arg(work.path().join("module"))
        .args(["--submission", "regulated", "--applicability"])
        .arg(work.path().join("evaluation.json"))
        .arg("--approval")
        .arg(&approval)
        .args(["--to", "pdf", "--output", "signed.pdf", "--quire"])
        .arg(&script)
        .arg("--json")
        .current_dir(work.path())
        .output()
        .unwrap();
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(output.status.code(), Some(1), "{report}");
    assert_eq!(report["documents"][0]["id"], "DOS-PKG");
    assert_eq!(report["documents"][0]["status"], "incomplete", "{report}");
    let forwarded: Vec<String> = fs::read_to_string(args_file)
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect();
    assert!(
        forwarded
            .windows(2)
            .any(|pair| pair[0] == "--approval" && pair[1] == approval.to_str().unwrap()),
        "{forwarded:?}"
    );
    assert_eq!(
        fs::read(work.path().join("signed.pdf")).unwrap(),
        b"signed bundle"
    );
}
