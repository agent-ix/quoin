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

/// The analyzer's version is what the binary itself reports; the version its
/// report states is never taken for it.
#[cfg(unix)]
#[trace("FR-116-AC-20", "FR-184-AC-20")]
#[test]
fn the_analyzer_version_is_measured_from_the_binary_and_never_from_its_report() {
    for (answer, version) in [("echo 'filament-analyze 0.2.0'", "0.2.0"), ("exit 2", "")] {
        let directory = tempfile::tempdir().expect("directory");
        let root = directory.path();
        let analyzer = root.join("filament-analyze");
        quoin_test_support::write_script(
            &analyzer,
            format!("#!/bin/sh\nif [ \"$1\" = --version ]; then {answer}; exit 0; fi\nprintf '%s' '{{\"producer\":{{\"name\":\"filament-analyze\",\"version\":\"9.9\"}}}}' > \"$3\"\n").as_bytes(),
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
            json!({"name": "filament-analyze", "version": version})
        );
        assert_eq!(journal["invocations"][0]["result"], "pass");
    }
}

/// The examples run as an ordinary toolchain would run them; a second pass under
/// `RUSTC_BOOTSTRAP=1` only decides the `compile_fail` ones.
#[cfg(unix)]
#[trace("FR-116-AC-5")]
#[test]
fn compile_fail_error_codes_are_checked_in_a_separate_doctest_pass() {
    let directory = tempfile::tempdir().expect("directory");
    let root = directory.path();
    let cargo = root.join("cargo");
    quoin_test_support::write_script(
        &cargo,
        b"#!/bin/sh\nif [ \"$1\" = --version ]; then echo 'cargo 1.0'; exit 0; fi\nif [ \"$RUSTC_BOOTSTRAP\" = 1 ]; then\n  echo 'test src/lib.rs - run (line 1) ... FAILED'\n  echo 'test src/lib.rs - wrong (line 2) - compile fail ... FAILED'\n  exit 101\nfi\necho 'test src/lib.rs - run (line 1) ... ok'\necho 'test src/lib.rs - wrong (line 2) - compile fail ... ok'\n",
    )
    .expect("stand-in");
    let run = Command::new(env!("CARGO_BIN_EXE_quoin"))
        .args(["observe", "doctest", "--journal", "journal.json", "--"])
        .arg(&cargo)
        .args(["test", "--doc"])
        .current_dir(root)
        .env("RUSTC_BOOTSTRAP", "1")
        .output()
        .expect("quoin runs");
    assert!(
        !run.status.success(),
        "a wrong error code must fail the step"
    );
    let journal: Value =
        serde_json::from_slice(&std::fs::read(root.join("journal.json")).expect("journal"))
            .expect("JSON");
    let invocations = journal["invocations"].as_array().expect("invocations");
    assert_eq!(invocations.len(), 2);
    assert_eq!(invocations[0]["procedure"], "doctest");
    assert_eq!(invocations[0]["result"], "pass");
    assert!(invocations[0]["env"].get("RUSTC_BOOTSTRAP").is_none());
    assert_eq!(invocations[1]["procedure"], "doctest-error-codes");
    assert_eq!(invocations[1]["env"]["RUSTC_BOOTSTRAP"], "1");
    assert_eq!(journal["doctests"][0]["outcome"], "ok");
    assert_eq!(journal["doctests"][1]["outcome"], "failed");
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
