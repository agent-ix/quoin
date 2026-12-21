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

#[path = "../pack_support/mod.rs"]
mod pack_support;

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

fn actual_profile_evaluation(work: &Path, root: &Path, profile_name: &str, level: &str) -> PathBuf {
    let ids = include_str!("../../src/profile/nist_sp800_82r3_table22_ids.txt")
        .lines()
        .flat_map(|line| line.split('|').skip(1))
        .flat_map(|column| column.split(','))
        .filter(|id| !id.is_empty())
        .collect::<std::collections::BTreeSet<_>>();
    let mut clauses = String::new();
    for id in ids {
        if id == "PE-17" {
            clauses.push_str("  - id: PE-17\n    force: mandatory\n    applicability: {op: eq, dimension: clientEvidence, value: provided}\n");
        } else if id == "AC-3(11)" {
            clauses.push_str("  - id: AC-3(11)\n    force: mandatory\n    applicability: {op: eq, dimension: baseline, value: low}\n");
        } else if id == "AU-4(1)" {
            clauses.push_str("  - id: AU-4(1)\n    force: mandatory\n    applicability: {op: eq, dimension: baseline, value: none}\n");
        } else {
            clauses.push_str(&format!("  - id: {id}\n    force: mandatory\n"));
        }
    }
    clauses.push_str("  - id: SC-10\n    force: mandatory\n  - id: SI-8(2)\n    force: mandatory\n  - id: CA-8(1)\n    force: mandatory\n");
    fs::write(
        root.join("manifest.yaml"),
        "name: ot-test-module\nversion: 0.1.0\nclause_sets:\n  - sp800-53.yaml\n",
    )
    .unwrap();
    fs::create_dir_all(root.join("profiles")).unwrap();
    fs::write(root.join("sp800-53.yaml"), format!(
            "schemaVersion: clause-set-v1\nauthority: nist\nid: sp800-53\ntitle: Synthetic SP 800-53\nversion: \"5.2.0\"\nrights:\n  structure: original\n  text: none\nclassificationDimensions:\n  baseline:\n    values: [low, moderate, high, none]\n  clientEvidence:\n    values: [provided]\nclauses:\n{clauses}"
    )).unwrap();
    fs::write(
        root.join(format!("profiles/{profile_name}.yaml")),
        format!(
            "schemaVersion: source-profile-v1\nname: {profile_name}\ntitle: Synthetic source profile\ndescription: Synthetic evaluator fixture\nclauseSets:\n  - {{authority: nist, id: sp800-53, version: \"5.2.0\"}}\ncontext:\n  baseline: {level}\n"
        ),
    )
    .unwrap();
    let home = work.join(format!("ix-home-{profile_name}"));
    let cwd = work.join(format!("profile-cwd-{profile_name}"));
    pack_support::semantic_root(&home);
    fs::create_dir_all(cwd.join(".ix")).unwrap();
    fs::write(
        cwd.join(".ix/source-profile.yaml"),
        format!("profile: {profile_name}\n"),
    )
    .unwrap();
    let install = Command::new(env!("CARGO_BIN_EXE_quoin"))
        .args(["module", "install", &format!("path:{}", root.display())])
        .env("IX_HOME", &home)
        .current_dir(&cwd)
        .output()
        .unwrap();
    assert!(
        install.status.success(),
        "{}",
        String::from_utf8_lossy(&install.stderr)
    );
    let evaluated = Command::new(env!("CARGO_BIN_EXE_quoin"))
        .args(["profile", "evaluate"])
        .env("IX_HOME", &home)
        .current_dir(&cwd)
        .output()
        .unwrap();
    assert!(
        evaluated.status.success(),
        "{}",
        String::from_utf8_lossy(&evaluated.stderr)
    );
    let path = work.join(format!("{profile_name}-evaluation.json"));
    fs::write(&path, evaluated.stdout).unwrap();
    path
}

fn process_artifacts_module() -> PathBuf {
    let explicit = std::env::var_os("SPEC_ARTIFACTS_PROCESS_DIR").map(PathBuf::from);
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let candidates = explicit.into_iter().chain([
        manifest_dir.join("../../../../spec-artifacts-process/spec_artifacts_process"),
        manifest_dir.join("../../../../../../spec-artifacts-process/spec_artifacts_process"),
    ]);
    candidates
        .filter_map(|candidate| fs::canonicalize(candidate).ok())
        .find(|candidate| candidate.join("manifest.yaml").is_file())
        .unwrap_or_else(|| {
            panic!(
                "the spec-artifacts-process module is not available through SPEC_ARTIFACTS_PROCESS_DIR or next to the checkout at {}",
                manifest_dir.display()
            )
        })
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

#[trace("FR-245-AC-11")]
#[test]
fn plat2487_ot_overlay_is_rendered_and_used_for_section_applicability() {
    let work = tempfile::tempdir().unwrap();
    git(work.path(), &["init", "-q"]);
    git(work.path(), &["config", "user.name", "Dossier test"]);
    git(
        work.path(),
        &["config", "user.email", "dossier@example.invalid"],
    );
    let ot_profile = PROFILE
        .replace("example-submission", "nist-sp800-82r3-ot-submission")
        .replace("Example submission", "OT submission")
        .replace(
            "set: {authority: example-authority, id: example-set, version: \"1\"}",
            "set: {authority: nist, id: sp800-53, version: \"5.2.0\"}",
        )
        .replace("ids: [A]", "ids: [AC-3(11)]")
        .replace("ids: [B]", "ids: [PE-17]")
        .replace(
            "documents: [stub-a]",
            "documents: [stub-a]\n    clientProvided:\n      - id: ot-evidence\n        description: Provide OT system evidence.\n  - id: \"3\"\n    title: Excluded client evidence\n    clauses:\n      - set: {authority: nist, id: sp800-53, version: \"5.2.0\"}\n        ids: [SI-8(2)]\n    documents: [stub-b]\n    clientProvided:\n      - id: excluded-evidence\n        description: Do not request this for the excluded section.",
        );
    let root = module(
        work.path(),
        "module",
        "nist-sp800-82r3-ot-submission",
        &ot_profile,
    );
    let path = actual_profile_evaluation(work.path(), &root, "nist-sp800-82r3-ot", "high");
    let ordinary = actual_profile_evaluation(work.path(), &root, "ordinary-sp800-53", "moderate");
    let rejected = quoin(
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
            ordinary.to_str().unwrap(),
        ],
    );
    assert!(code(&rejected) > 1, "{}", stderr(&rejected));
    assert!(
        stderr(&rejected).contains("requires a matching OT overlay"),
        "{}",
        stderr(&rejected)
    );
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
            "--json",
        ],
    );
    assert!(code(&output) <= 1, "{}", stderr(&output));
    let report = json(&output);
    let package = fs::read_to_string(work.path().join("dossier/DOS-PKG.md")).unwrap();
    assert!(package.contains("| 1 | First | applies |"), "{package}");
    assert!(package.contains("| 2 | Second | undecided |"), "{package}");
    assert!(package.contains("## Overlay applicability"), "{package}");
    assert!(package.contains("Impact level: high"), "{package}");
    assert!(package.contains("Added controls: AC-3(11)"), "{package}");
    assert!(package.contains("Removed controls:"), "{package}");
    assert!(package.contains("SC-10"), "{package}");
    assert!(package.contains("SI-8(2)"), "{package}");
    assert!(package.contains("CA-8"), "{package}");
    let enhancement_line = package
        .lines()
        .find(|line| line.starts_with("Selected enhancements:"))
        .unwrap();
    assert!(enhancement_line.contains("AC-3(11)"), "{enhancement_line}");
    assert!(enhancement_line.contains("AU-4(1)"), "{enhancement_line}");
    assert!(!enhancement_line.contains("CA-8(1)"), "{enhancement_line}");
    assert!(!enhancement_line.contains("SI-8(2)"), "{enhancement_line}");
    assert!(
        package.contains("Unresolved selected controls: PE-17"),
        "{package}"
    );
    let gaps = report["documents"][0]["gaps"].as_array().unwrap();
    assert!(
        gaps.iter()
            .any(|gap| { gap["gap_kind"] == "client_item_unconfirmed" && gap["subject"] == "2" }),
        "{gaps:?}"
    );
    assert!(
        gaps.iter().any(|gap| {
            gap["gap_kind"] == "section_applicability_undecided" && gap["subject"] == "2"
        }),
        "{gaps:?}"
    );
    assert!(
        !gaps
            .iter()
            .any(|gap| { gap["gap_kind"] == "client_item_unconfirmed" && gap["subject"] == "3" }),
        "{gaps:?}"
    );
    git(work.path(), &["add", "dossier"]);
    git(work.path(), &["commit", "-qm", "generated OT dossier"]);
    let script = work.path().join("fake-quire");
    let args_file = work.path().join("quire-args");
    let package_copy = work.path().join("exported-package.md");
    quoin_test_support::write_script(
        &script,
        format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"{}\"\n[ \"$1\" = export ] || exit 8\n[ \"$2\" = dossier/DOS-PKG.md ] || exit 9\ncp \"$2\" \"{}\"\nout=\nwhile [ $# -gt 0 ]; do if [ \"$1\" = --output ]; then out=$2; fi; shift; done\necho bundle > \"$out\"\n",
            args_file.display(), package_copy.display()
        ).as_bytes(),
    ).unwrap();
    let exported = quoin(
        work.path(),
        &[
            "export",
            "--version",
            "1.0",
            "--module",
            root.to_str().unwrap(),
            "--submission",
            "nist-sp800-82r3-ot-submission",
            "--applicability",
            path.to_str().unwrap(),
            "--to",
            "docx",
            "--output",
            "out.docx",
            "--quire",
            script.to_str().unwrap(),
        ],
    );
    assert!(matches!(code(&exported), 0 | 1), "{}", stderr(&exported));
    let args: Vec<String> = fs::read_to_string(args_file)
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect();
    assert_eq!(args.get(0).map(String::as_str), Some("export"));
    assert_eq!(args.get(1).map(String::as_str), Some("dossier/DOS-PKG.md"));
    assert_eq!(
        args.get(2).map(String::as_str),
        Some("dossier/DOS-STUB-B.md")
    );
    assert_eq!(
        args.get(3).map(String::as_str),
        Some("dossier/DOS-STUB-A.md")
    );
    let archive_input = fs::read_to_string(package_copy).unwrap();
    assert!(
        archive_input.contains("## Overlay applicability"),
        "{archive_input}"
    );
    assert!(
        archive_input.contains("Unresolved selected controls: PE-17"),
        "{archive_input}"
    );
    assert!(archive_input.contains("ot-evidence: Provide OT system evidence."));
    assert!(archive_input.contains("CA-8"));
    assert!(archive_input.contains("SI-8"));
    assert!(work.path().join("out.docx").is_file());

    let real_docx = quoin(
        work.path(),
        &[
            "export",
            "--version",
            "1.0",
            "--module",
            root.to_str().unwrap(),
            "--module",
            process_artifacts_module().to_str().unwrap(),
            "--submission",
            "nist-sp800-82r3-ot-submission",
            "--applicability",
            path.to_str().unwrap(),
            "--to",
            "docx",
            "--output",
            "real-out.docx",
            "--quire",
            "quire",
        ],
    );
    assert!(matches!(code(&real_docx), 0 | 1), "{}", stderr(&real_docx));
    let index = Command::new("pandoc")
        .args(["real-out.docx", "-t", "plain"])
        .current_dir(work.path())
        .output()
        .unwrap();
    assert!(
        index.status.success(),
        "{}",
        String::from_utf8_lossy(&index.stderr)
    );
    let index = String::from_utf8(index.stdout).unwrap();
    for witness in [
        "NIST SP 800-82 Rev. 3 Appendix F Table 22",
        "Impact level: high",
        "AC-3(11)",
        "Selected controls:",
        "Selected enhancements:",
        "Removed controls:",
        "CA-8",
        "SI-8",
        "Unresolved selected controls: PE-17",
        "ot-evidence: Provide OT system evidence.",
        "Excluded client evidence",
    ] {
        assert!(
            index.contains(witness),
            "DOCX index missing {witness}: {index}"
        );
    }
}

#[trace("FR-181-AC-12")]
#[test]
fn plat2487_evaluator_emits_each_level_with_distinct_witnesses_and_deltas() {
    let witnesses: [(&str, &[&str], &[&str], &[&str], &[&str]); 3] = [
        (
            "low",
            &["AU-4(1)"],
            &["PE-17", "SC-10", "SI-8(2)", "CA-8"],
            &["AU-4(1)"],
            &["AC-3(11)"],
        ),
        (
            "moderate",
            &["AU-4(1)", "PE-17", "SI-8"],
            &["AC-3(11)", "SC-10", "SI-8(2)", "CA-8"],
            &["AU-4(1)"],
            &[],
        ),
        (
            "high",
            &["AU-4(1)", "AC-3(11)", "PE-17", "CA-8", "SI-8"],
            &["SC-10", "SI-8(2)", "CA-8(1)"],
            &["AU-4(1)", "AC-3(11)"],
            &[],
        ),
    ];
    for (level, selected, excluded, added, removed) in witnesses {
        let work = tempfile::tempdir().unwrap();
        let root = module(
            work.path(),
            "module",
            "ot-evaluator-fixture",
            &PROFILE.replace("example-submission", "ot-evaluator-fixture"),
        );
        let path = actual_profile_evaluation(work.path(), &root, "nist-sp800-82r3-ot", level);
        let report: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        let overlay = &report["otOverlay"];
        assert_eq!(overlay["level"], level, "{level}: {report}");
        let contains = |field: &str, id: &str| {
            overlay[field]
                .as_array()
                .unwrap()
                .iter()
                .any(|value| value == id)
        };
        for id in selected {
            assert!(contains("selectedControls", id), "{level}: {id}: {report}");
        }
        for id in excluded {
            assert!(!contains("selectedControls", id), "{level}: {id}: {report}");
        }
        for id in added {
            assert!(contains("addedControls", id), "{level}: {id}: {report}");
            assert!(
                contains("selectedEnhancements", id),
                "{level}: {id}: {report}"
            );
        }
        for id in removed {
            assert!(contains("removedControls", id), "{level}: {id}: {report}");
        }
        assert_eq!(
            contains("unresolvedControls", "PE-17"),
            level != "low",
            "{level}: {report}"
        );
    }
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
