// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `quoin observe`: the journal and the predicate a CI job signs (FR-116).

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "test fixtures may panic"
)]

use ix_trace_rs::trace;
use serde_json::{Value, json};
use std::path::Path;
use std::process::{Command, Output};

fn observe(directory: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_quoin"))
        .arg("observe")
        .args(arguments)
        .current_dir(directory)
        .env_remove("GITHUB_JOB")
        .output()
        .expect("quoin runs")
}

/// `filament-analyze` answers no `--version`; its report states its identity.
#[cfg(unix)]
#[trace("FR-116-AC-20")]
#[test]
fn a_tool_without_a_version_flag_is_identified_by_the_report_it_wrote() {
    let directory = tempfile::tempdir().expect("directory");
    let root = directory.path();
    let analyzer = root.join("filament-analyze");
    quoin_test_support::write_script(
        &analyzer,
        b"#!/bin/sh\n[ \"$1\" = run-package ] || exit 2\nprintf '%s' '{\"producer\":{\"name\":\"filament-analyze\",\"version\":\"0.1.0\"}}' > \"$3\"\n",
    )
    .expect("stand-in");
    let run = observe(
        root,
        &[
            "exec",
            "--journal",
            "journal.json",
            "--id",
            "run-package",
            "--procedure",
            "run-package",
            "--",
            analyzer.to_str().expect("path"),
            "run-package",
            "--output",
            "report.json",
        ],
    );
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let journal: Value =
        serde_json::from_slice(&std::fs::read(root.join("journal.json")).expect("journal"))
            .expect("JSON");
    assert_eq!(
        journal["invocations"][0]["tool"],
        json!({"name": "filament-analyze", "version": "0.1.0"})
    );
}

/// A program that is not a known tool is never run a second time to be asked its
/// version, and neither it nor one that cannot start is left out of the journal.
#[cfg(unix)]
#[trace("FR-116-AC-20")]
#[test]
fn an_unidentified_or_unspawnable_invocation_is_journalled_as_an_error() {
    let directory = tempfile::tempdir().expect("directory");
    let root = directory.path();
    let program = root.join("deploy");
    quoin_test_support::write_script(&program, b"#!/bin/sh\necho \"$@\" >> calls\n")
        .expect("stand-in");
    // A report left by an earlier run identifies nothing.
    std::fs::write(
        root.join("old.json"),
        json!({"producer": {"name": "deploy", "version": "9.9"}}).to_string(),
    )
    .expect("old report");
    let exec = |id: &str, argv: &[&str]| {
        let mut arguments = vec![
            "exec",
            "--journal",
            "journal.json",
            "--id",
            id,
            "--procedure",
            "gate",
            "--",
        ];
        arguments.extend(argv);
        observe(root, &arguments)
    };
    let path = program.to_str().expect("path");
    assert!(
        !exec("unknown", &[path, "--output", "old.json"])
            .status
            .success()
    );
    assert!(!exec("missing", &["./no-such-program"]).status.success());
    assert_eq!(
        std::fs::read_to_string(root.join("calls")).expect("calls"),
        "--output old.json\n"
    );
    let journal: Value =
        serde_json::from_slice(&std::fs::read(root.join("journal.json")).expect("journal"))
            .expect("JSON");
    for (index, name) in [(0, "deploy"), (1, "no-such-program")] {
        let invocation = &journal["invocations"][index];
        assert_eq!(invocation["result"], "error", "{invocation}");
        assert_eq!(invocation["tool"], json!({"name": name, "version": ""}));
    }
}

#[trace("FR-116-AC-20")]
#[test]
fn each_sub_invocation_is_journalled_and_sealed_with_its_result() {
    let directory = tempfile::tempdir().expect("directory");
    let root = directory.path();
    let exec = |id: &str, argument: &str| {
        observe(
            root,
            &[
                "exec",
                "--journal",
                "journal.json",
                "--id",
                id,
                "--procedure",
                "gate",
                "--",
                "git",
                argument,
            ],
        )
    };
    let passed = exec("first", "--version");
    assert!(
        passed.status.success(),
        "{}",
        String::from_utf8_lossy(&passed.stderr)
    );
    assert!(!exec("second", "no-such-command").status.success());
    assert!(!exec("first", "--version").status.success(), "reused id");

    std::fs::create_dir_all(root.join("store")).expect("store");
    std::fs::write(root.join("store/run.json"), "abc").expect("subject");
    let seal = |subject: &str| {
        let target =
            json!({"source": "s", "document": "d", "id": "FR-1-AC-1", "origin": "criterion"})
                .to_string();
        observe(
            root,
            &[
                "seal",
                "--journal",
                "journal.json",
                "--job",
                "gate",
                "--target",
                &target,
                "--evidence",
                "store",
                "--subject",
                subject,
                "--out",
                "predicate.json",
                "--checksums",
                "checksums.txt",
            ],
        )
    };
    assert!(!seal("../journal.json").status.success());
    assert!(!root.join("predicate.json").exists());
    let sealed = seal("run.json");
    assert!(
        sealed.status.success(),
        "{}",
        String::from_utf8_lossy(&sealed.stderr)
    );

    let predicate: Value =
        serde_json::from_slice(&std::fs::read(root.join("predicate.json")).expect("predicate"))
            .expect("JSON");
    assert_eq!(predicate["job"], "gate");
    let invocations = predicate["invocations"].as_array().expect("invocations");
    assert_eq!(invocations.len(), 2);
    assert_eq!(invocations[0]["result"], "pass");
    assert_eq!(invocations[0]["argv"], json!(["git", "--version"]));
    assert_eq!(invocations[0]["tool"]["name"], "git");
    assert_eq!(invocations[1]["result"], "fail");
    assert_ne!(invocations[1]["exit_code"], 0);
    assert_eq!(
        std::fs::read_to_string(root.join("checksums.txt")).expect("checksums"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad  run.json\n"
    );
}
