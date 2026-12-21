// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

//! `quoin dossier generate|check|export --submission` (FR-244 to FR-246).
//!
//! The documents are the test-only stub generators of `quoin-dossier`; the
//! profile is a made-up module under the test's temporary directory, and the
//! `quire` the export test runs is a recording script.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use ix_trace_rs::trace;
use serde_json::Value;

const PROFILE: &str = r#"schemaVersion: submission-profile-v1
name: example-submission
title: Example submission
bundleId: EX-SUB
description: A made-up submission for tests.
sections:
  - id: "1"
    title: First
    clauses:
      - set: {authority: example-authority, id: example-set, version: "1"}
        ids: [A]
    documents: [stub-b]
  - id: "2"
    title: Second
    clauses:
      - set: {authority: example-authority, id: example-set, version: "1"}
        ids: [B]
    documents: [stub-a]
"#;

fn quoin(work: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_quoin"))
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
    String::from_utf8(output.stderr.clone()).unwrap()
}

fn json(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
        panic!(
            "stdout is not JSON ({error}): {}",
            String::from_utf8_lossy(&output.stdout)
        )
    })
}

fn git(work: &Path, args: &[&str]) {
    let result = Command::new("git")
        .args(args)
        .current_dir(work)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&result.stderr)
    );
}

/// A module root shipping `submissions/<name>.yaml` with `text`.
fn module(work: &Path, dir: &str, name: &str, text: &str) -> PathBuf {
    let root = work.join(dir);
    fs::create_dir_all(root.join("submissions")).unwrap();
    fs::write(root.join("submissions").join(format!("{name}.yaml")), text).unwrap();
    root
}

fn evaluation(work: &Path, a: &str, b: &str) -> PathBuf {
    let path = work.join("evaluation.json");
    let clause = |id: &str, outcome: &str| serde_json::json!({"clauseId": id, "force": "recommended", "outcome": outcome, "reasons": [], "expectedOutputs": []});
    let value = serde_json::json!({
        "schemaVersion": "source-profile-evaluation-v1",
        "profile": "example",
        "context": {},
        "sets": [{
            "key": {"authority": "example-authority", "id": "example-set", "version": "1"},
            "layer": "profile",
            "status": "evaluated",
            "report": {
                "schemaVersion": "clause-binding-v1",
                "clauseSet": {"authority": "example-authority", "id": "example-set", "version": "1"},
                "context": {},
                "clauses": [clause("A", a), clause("B", b)]
            }
        }],
        "summary": {"setsEvaluated": 1, "setsUnavailable": 0, "clauses": {"binding": 0, "not_binding": 0, "unresolved": 0}}
    });
    fs::write(&path, value.to_string()).unwrap();
    path
}

fn ids(report: &Value) -> Vec<String> {
    report["documents"]
        .as_array()
        .unwrap()
        .iter()
        .map(|document| document["id"].as_str().unwrap().to_owned())
        .collect()
}

#[trace("FR-244-AC-1")]
#[trace("FR-245-AC-1")]
#[trace("FR-245-AC-3")]
#[trace("FR-245-AC-8")]
#[test]
fn generate_writes_the_package_first_and_the_documents_in_profile_order() {
    let work = tempfile::tempdir().unwrap();
    let root = module(work.path(), "module", "example-submission", PROFILE);
    let applicability = evaluation(work.path(), "binding", "not_binding");
    let args = [
        "generate",
        "--version",
        "1.0",
        "--module",
        root.to_str().unwrap(),
        "--submission",
        "example-submission",
        "--applicability",
        applicability.to_str().unwrap(),
        "--json",
    ];
    let first = quoin(work.path(), &args);
    assert_eq!(code(&first), 1, "{}", stderr(&first));
    let report = json(&first);
    assert_eq!(ids(&report), ["DOS-PKG", "DOS-STUB-B", "DOS-STUB-A"]);
    let package = fs::read_to_string(work.path().join("dossier/DOS-PKG.md")).unwrap();
    assert!(package.contains("document_kind: \"submission-package\""));
    assert!(package.contains("# Example submission"));
    assert!(package.contains("| 1 | First | applies |"), "{package}");
    assert!(
        package.contains("| 2 | Second | does not apply |"),
        "{package}"
    );
    let gaps = report["documents"][0]["gaps"].as_array().unwrap();
    assert_eq!(gaps.len(), 1, "{gaps:?}");
    assert_eq!(gaps[0]["gap_kind"], "section_document_incomplete");

    let again = quoin(work.path(), &args);
    assert_eq!(again.stdout, first.stdout);
    let mut check = args.to_vec();
    check[0] = "check";
    let check = quoin(work.path(), &check);
    let report = json(&check);
    assert!(
        report["documents"]
            .as_array()
            .unwrap()
            .iter()
            .all(|document| document["comparison"] == "matches"),
        "{report}"
    );
}

#[trace("FR-245-AC-9")]
#[trace("FR-181-AC-12")]
#[test]
fn plat2487_ot_overlay_is_rendered_and_used_for_section_applicability() {
    let work = tempfile::tempdir().unwrap();
    let ot_profile = PROFILE
        .replace("example-submission", "nist-sp800-82r3-ot-submission")
        .replace("Example submission", "OT submission")
        .replace(
            "set: {authority: example-authority, id: example-set, version: \"1\"}",
            "set: {authority: nist, id: sp800-53, version: \"5.2.0\"}",
        )
        .replace("ids: [A]", "ids: [AC-3(11)]")
        .replace("ids: [B]", "ids: [IA-11]");
    let root = module(
        work.path(),
        "module",
        "nist-sp800-82r3-ot-submission",
        &ot_profile,
    );
    let path = work.path().join("ot-evaluation.json");
    let clause = |id: &str, outcome: &str| serde_json::json!({"clauseId": id, "force": "mandatory", "outcome": outcome, "reasons": [], "expectedOutputs": []});
    fs::write(&path, serde_json::json!({
        "schemaVersion": "source-profile-evaluation-v1",
        "profile": "nist-sp800-82r3-ot",
        "context": {"baseline": "high"},
        "sets": [{
            "key": {"authority": "nist", "id": "sp800-53", "version": "5.2.0"},
            "layer": "profile", "status": "evaluated",
            "report": {"clauses": [clause("AC-3(11)", "not_binding"), clause("IA-11", "binding")]}
        }],
        "summary": {"setsEvaluated": 1, "setsUnavailable": 0, "clauses": {"binding": 1, "not_binding": 1, "unresolved": 0}},
        "otOverlay": {
            "source": "NIST SP 800-82 Rev. 3 Appendix F Table 22", "level": "high",
            "selectedControls": ["AC-3(11)"], "addedControls": ["AC-3(11)"],
            "removedControls": ["IA-11"], "selectedEnhancements": ["AC-3(11)"],
            "unresolvedControls": []
        }
    }).to_string()).unwrap();
    let output = quoin(
        work.path(),
        &[
            "generate",
            "--version",
            "1.0",
            "--module",
            root.to_str().unwrap(),
            "--submission",
            "nist-sp800-82r3-ot-submission",
            "--applicability",
            path.to_str().unwrap(),
        ],
    );
    assert!(code(&output) <= 1, "{}", stderr(&output));
    let package = fs::read_to_string(work.path().join("dossier/DOS-PKG.md")).unwrap();
    assert!(package.contains("| 1 | First | applies |"), "{package}");
    assert!(
        package.contains("| 2 | Second | does not apply |"),
        "{package}"
    );
    assert!(package.contains("## Overlay applicability"), "{package}");
    assert!(package.contains("Impact level: high"), "{package}");
    assert!(package.contains("Added controls: AC-3(11)"), "{package}");
    assert!(package.contains("Removed controls: IA-11"), "{package}");
    assert!(
        package.contains("Selected enhancements: AC-3(11)"),
        "{package}"
    );
}

#[trace("FR-244-AC-2")]
#[trace("FR-244-AC-3")]
#[trace("FR-244-AC-5")]
#[trace("FR-244-AC-6")]
#[test]
fn a_profile_that_cannot_be_selected_exits_2_and_writes_nothing() {
    let work = tempfile::tempdir().unwrap();
    let one = module(work.path(), "one", "example-submission", PROFILE);
    let two = module(work.path(), "two", "example-submission", PROFILE);
    let bad = module(
        work.path(),
        "bad",
        "bad-kind",
        &PROFILE
            .replace("name: example-submission", "name: bad-kind")
            .replace("[stub-a]", "[no-such-kind]"),
    );
    let run = |args: &[&str]| {
        let mut all = vec!["generate", "--version", "1.0"];
        all.extend_from_slice(args);
        quoin(work.path(), &all)
    };
    let missing = run(&["--module", one.to_str().unwrap(), "--submission", "missing"]);
    assert_eq!(code(&missing), 2);
    assert!(stderr(&missing).contains("missing"));
    let twice = run(&[
        "--module",
        one.to_str().unwrap(),
        "--module",
        two.to_str().unwrap(),
        "--submission",
        "example-submission",
    ]);
    assert_eq!(code(&twice), 2);
    assert!(
        stderr(&twice).contains("shipped twice"),
        "{}",
        stderr(&twice)
    );
    let kind = run(&[
        "--module",
        bad.to_str().unwrap(),
        "--submission",
        "bad-kind",
    ]);
    assert_eq!(code(&kind), 2);
    assert!(stderr(&kind).contains("no-such-kind"), "{}", stderr(&kind));
    let with_doc = run(&[
        "--module",
        one.to_str().unwrap(),
        "--submission",
        "example-submission",
        "--doc",
        "stub-a",
    ]);
    assert_eq!(code(&with_doc), 2);
    assert!(!work.path().join("dossier").exists());
}

#[trace("FR-246-AC-1")]
#[trace("FR-246-AC-2")]
#[test]
fn export_bundles_the_package_first_under_the_profile_title_and_id() {
    let work = tempfile::tempdir().unwrap();
    git(work.path(), &["init", "-q"]);
    git(work.path(), &["config", "user.name", "Dossier test"]);
    git(
        work.path(),
        &["config", "user.email", "dossier@example.invalid"],
    );
    let root = module(work.path(), "module", "example-submission", PROFILE);
    let common = [
        "--version",
        "1.0",
        "--module",
        root.to_str().unwrap(),
        "--submission",
        "example-submission",
    ];
    let mut generate = vec!["generate"];
    generate.extend_from_slice(&common);
    let generated = quoin(work.path(), &generate);
    assert!(matches!(code(&generated), 0 | 1), "{}", stderr(&generated));
    git(work.path(), &["add", "dossier"]);
    git(work.path(), &["commit", "-qm", "dossier"]);

    let script = work.path().join("fake-quire");
    let args_file = work.path().join("quire-args");
    quoin_test_support::write_script(
        &script,
        format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"{}\"\nout=\nwhile [ $# -gt 0 ]; do\n  if [ \"$1\" = --output ]; then out=$2; fi\n  shift\ndone\necho bundle > \"$out\"\n",
            args_file.display()
        )
        .as_bytes(),
    )
    .unwrap();
    let mut export = vec!["export"];
    export.extend_from_slice(&common);
    export.extend_from_slice(&[
        "--to",
        "pdf",
        "--output",
        "out.pdf",
        "--quire",
        script.to_str().unwrap(),
    ]);
    let exported = quoin(work.path(), &export);
    assert!(matches!(code(&exported), 0 | 1), "{}", stderr(&exported));
    let args: Vec<String> = fs::read_to_string(&args_file)
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect();
    assert_eq!(
        args[..4],
        [
            "export",
            "dossier/DOS-PKG.md",
            "dossier/DOS-STUB-B.md",
            "dossier/DOS-STUB-A.md"
        ]
    );
    let title = args.iter().position(|arg| arg == "--bundle-title").unwrap();
    assert_eq!(args[title + 1], "Example submission");
    let id = args.iter().position(|arg| arg == "--bundle-id").unwrap();
    assert_eq!(args[id + 1], "EX-SUB");
}
