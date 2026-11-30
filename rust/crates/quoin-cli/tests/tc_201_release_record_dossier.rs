// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The release-record dossier over inputs the test writes (FR-201). These tests
//! are also part of the self-test runner (FR-235), so they use no library
//! crate, git or source-tree fixture.

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

mod installed_binary;

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use ix_trace_rs::trace;
use serde_json::Value;

/// A release snapshot with something in every section.
const SNAPSHOT: &str = r#"{"protocol":"quoin.release-snapshot/v1","tool_identity":{"name":"quoin","version":"0.0.0"},"clean_tree_precondition":"not_verified","as_of":"2026-11-01T00:00:00Z","baseline_commit":"baseline-commit","previous_release":{"tag":"v0.9","commit":"previous-commit"},"coverage":[{"id":"FR-001","criteria":[{"id":"FR-001-AC-1","static_status":"tagged","evidence_status":"bound"}]}],"evidence_freshness":{"bound":1,"stale":0,"suspect":0,"undischarged":0,"no run evidence":0},"open_findings":[{"obligation":"FR-002-AC-1","kind":"stale-evidence","summary":"the run predates the change","path":null,"line":null,"symbol":null}],"soup":{"rows":[{"purl":"pkg:cargo/serde@1.0.0","version":"1.0.0","group":"other","support_status":{"value":"supported","origin":"record"},"end_of_support":{"value":"not stated","origin":"none"}}],"not_assessed":[{"kind":"scan_not_run","tool":"osv-scanner","detail":"no scan"}]},"vulnerabilities":[{"id":"VUL-1","cve_id":"CVE-2026-0001","severity":"high","affects":["SOUP-1"],"references":[],"status":"open","disposition":null,"disposition_by":null,"discovered_at":null,"disclosed_at":null,"fixed_at":null}],"anomalies":[{"id":"ANOM-1","title":"Carried defect","status":"open","resolution":null,"severity":"minor","safety_impact":"none","unassessed":false,"release_rationale":[{"author":"Pat","rationale":"workaround documented"}]},{"id":"ANOM-2","title":"Repaired defect","status":"closed","resolution":"fixed","severity":"minor","safety_impact":"none","unassessed":false,"release_rationale":[]}],"change_records":[{"record_id":"REC-1","revision":2,"path":"records/1.md","commit":"change-commit"},{"record_id":"REC-0","revision":1,"path":"records/0.md","commit":"earlier-commit"}]}"#;

/// What the release record says about [`SNAPSHOT`].
const EVIDENCE: &str = r#"## Evidence at release

Coverage: [{"criteria":[{"evidence_status":"bound","id":"FR-001-AC-1","static_status":"tagged"}],"id":"FR-001"}]
Evidence freshness: {"bound":1,"no run evidence":0,"stale":0,"suspect":0,"undischarged":0}
Open findings: [{"kind":"stale-evidence","line":null,"obligation":"FR-002-AC-1","path":null,"summary":"the run predates the change","symbol":null}]
SOUP: {"not_assessed":[{"detail":"no scan","kind":"scan_not_run","tool":"osv-scanner"}],"rows":[{"end_of_support":{"origin":"none","value":"not stated"},"group":"other","purl":"pkg:cargo/serde@1.0.0","support_status":{"origin":"record","value":"supported"},"version":"1.0.0"}]}
### Known anomalies

Records: [{"id":"ANOM-1","release_rationale":[{"author":"Pat","rationale":"workaround documented"}],"resolution":null,"safety_impact":"none","severity":"minor","status":"open","title":"Carried defect","unassessed":false}]

### Fixed anomalies

Records: [{"id":"ANOM-2","release_rationale":[],"resolution":"fixed","safety_impact":"none","severity":"minor","status":"closed","title":"Repaired defect","unassessed":false}]

## Version history

| Record | Revision | Commit |
| --- | ---: | --- |
| REC-1 | 2 | change-commit |
| REC-0 | 1 | earlier-commit |

"#;

fn quoin(work: &Path, args: &[&str]) -> Output {
    Command::new(installed_binary::quoin_binary())
        .arg("dossier")
        .args(args)
        .current_dir(work)
        .output()
        .expect("quoin starts")
}

fn code(output: &Output) -> i32 {
    output.status.code().expect("quoin exits with a status")
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn json(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).expect("stdout is JSON")
}

/// A document line as its label and the JSON it states, so object key order is
/// not compared. A line stating no JSON is compared as text.
fn stated(line: &str) -> (&str, Option<Value>) {
    line.split_once(": ")
        .and_then(|(label, rest)| Some((label, Some(serde_json::from_str(rest).ok()?))))
        .unwrap_or((line, None))
}

/// The section of `document` that starts where [`EVIDENCE`] does, line for line.
fn evidence_of(document: &str) -> Vec<(&str, Option<Value>)> {
    document
        .lines()
        .skip_while(|line| Some(*line) != EVIDENCE.lines().next())
        .take(EVIDENCE.lines().count())
        .map(stated)
        .collect()
}

#[trace("FR-201-AC-3")]
#[test]
fn missing_release_record_inputs_leave_gaps_and_exit_partial() {
    let work = tempfile::tempdir().unwrap();
    let output = quoin(
        work.path(),
        &[
            "generate",
            "--version",
            "1.0",
            "--doc",
            "release-record",
            "--json",
        ],
    );
    assert_eq!(code(&output), 1, "{}", stderr(&output));
    let report = json(&output);
    assert_eq!(report["documents"][0]["status"], "incomplete");
    let kinds: Vec<_> = report["documents"][0]["gaps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|gap| gap["gap_kind"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, ["no_snapshot", "no_release_verify_input"]);
    assert!(work.path().join("dossier/DOS-REL.md").exists());
}

#[trace("FR-201-AC-2", "FR-201-AC-4", "FR-201-AC-8")]
#[test]
fn release_record_generation_needs_no_git_and_is_repeatable() {
    let work = tempfile::tempdir().unwrap();
    let empty_path = work.path().join("empty-path");
    fs::create_dir(&empty_path).unwrap();
    let snapshot = work.path().join("snapshot.json");
    fs::write(&snapshot, SNAPSHOT).unwrap();
    let verify = work.path().join("release-verify.json");
    fs::write(
        &verify,
        r#"{"protocol":"engineering-assurance.release-verify-result/v1","status":"not_released","tag":"v1","reasons":["approval_not_found"]}"#,
    )
    .unwrap();
    let generate = || {
        Command::new(installed_binary::quoin_binary())
            .args([
                "dossier",
                "generate",
                "--version",
                "1.0",
                "--doc",
                "release-record",
                "--snapshot",
                snapshot.to_str().unwrap(),
                "--release-verify",
                verify.to_str().unwrap(),
            ])
            .env("PATH", &empty_path)
            .current_dir(work.path())
            .output()
            .expect("quoin starts without git on PATH")
    };
    let first = generate();
    assert_eq!(
        first.status.code(),
        Some(1),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    let document = work.path().join("dossier/DOS-REL.md");
    let first_bytes = fs::read(&document).unwrap();
    let first_text = String::from_utf8_lossy(&first_bytes);
    for shown in [
        "Status: not_released",
        "- approval_not_found",
        "`release_not_verified`",
    ] {
        assert!(first_text.contains(shown), "{shown}\n{first_text}");
    }
    assert_eq!(
        evidence_of(&first_text),
        EVIDENCE.lines().map(stated).collect::<Vec<_>>(),
        "{first_text}"
    );
    assert!(!first_text.contains("Status: released"), "{first_text}");
    let second = generate();
    assert_eq!(
        second.status.code(),
        Some(1),
        "{}",
        String::from_utf8_lossy(&second.stderr)
    );
    assert_eq!(fs::read(document).unwrap(), first_bytes);
}
