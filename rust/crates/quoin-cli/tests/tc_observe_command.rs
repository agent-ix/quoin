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
        let repo =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../quoin-quire/tests/fixtures/analysis");
        std::fs::write(
            root.join("results.json"),
            json!({"entries": [{"symbol": "a", "outcome": "pass", "traceIds": ["FR-001-AC-1", "FR-001-AC-1"]}]}).to_string(),
        )
        .expect("results");
        observe(
            root,
            &[
                "seal",
                "--journal",
                "journal.json",
                "--job",
                "gate",
                "--results",
                "results.json",
                "--repo",
                repo.to_str().expect("path"),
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
    assert_eq!(
        predicate["selection"]["targets"]
            .as_array()
            .expect("targets")
            .len(),
        1,
        "a repeated trace id selects its one target"
    );
    assert_eq!(predicate["selection"]["targets"][0]["id"], "FR-001-AC-1");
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

/// The results come from the journal: each example keeps its own outcome, and
/// the criteria it names come from its hidden `# // trace:` line.
#[trace("FR-116-AC-20", "FR-116-AC-5")]
#[test]
fn results_record_each_example_with_its_outcome_and_named_criteria() {
    let directory = tempfile::tempdir().expect("directory");
    let root = directory.path();
    std::fs::create_dir_all(root.join("src")).expect("src");
    std::fs::write(
        root.join("src/lib.rs"),
        "/// Parses.\n///\n/// ```\n/// # // trace: FR-001-AC-1, FR-001-AC-2\n/// assert!(true);\n/// ```\npub fn parse() {}\n\n/// Fails.\n///\n/// ```\n/// assert!(false);\n/// ```\npub fn fail() {}\n",
    )
    .expect("source");
    std::fs::write(
        root.join("journal.json"),
        json!({"invocations": [], "doctests": [
            {"example": "src/lib.rs - parse (line 3)", "mode": "run", "outcome": "ok"},
            {"example": "src/lib.rs - fail (line 11)", "mode": "run", "outcome": "failed"},
            {"example": "../escape.rs - nothing (line 1)", "mode": "run", "outcome": "ignored"},
        ]})
        .to_string(),
    )
    .expect("journal");
    let written = observe(
        root,
        &[
            "results",
            "--journal",
            "journal.json",
            "--out",
            "results.json",
        ],
    );
    assert!(
        written.status.success(),
        "{}",
        String::from_utf8_lossy(&written.stderr)
    );
    let results: Value =
        serde_json::from_slice(&std::fs::read(root.join("results.json")).expect("results"))
            .expect("JSON");
    let entries = results["entries"].as_array().expect("entries");
    assert_eq!(entries.len(), 3);
    assert_eq!(entries[0]["outcome"], "pass");
    assert_eq!(
        entries[0]["traceIds"],
        json!(["FR-001-AC-1", "FR-001-AC-2"])
    );
    assert_eq!(entries[1]["outcome"], "fail");
    assert_eq!(entries[1]["traceIds"], json!([]));
    assert_eq!(entries[2]["outcome"], "skip");
    assert_eq!(
        entries[2]["traceIds"],
        json!([]),
        "a path outside the root names nothing"
    );
}

/// With no criterion in the results, or one the selection does not state, there
/// is no observation to seal.
#[trace("FR-116-AC-13", "FR-116-AC-14")]
#[test]
fn seal_refuses_results_that_select_no_target_or_an_unselected_one() {
    let directory = tempfile::tempdir().expect("directory");
    let root = directory.path();
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../quoin-quire/tests/fixtures/analysis");
    std::fs::write(
        root.join("journal.json"),
        json!({"invocations": [{
            "id": "a", "procedure": "p", "argv": ["git"], "tool": {"name": "git", "version": "1"},
            "features": [], "env": {}, "config_sources": [], "exit_code": 0, "result": "pass"
        }], "doctests": []})
        .to_string(),
    )
    .expect("journal");
    std::fs::create_dir_all(root.join("store")).expect("store");
    std::fs::write(root.join("store/run.json"), "abc").expect("subject");
    let seal = |trace_ids: Value| {
        std::fs::write(
            root.join("results.json"),
            json!({"entries": [{"symbol": "a", "outcome": "pass", "traceIds": trace_ids}]})
                .to_string(),
        )
        .expect("results");
        observe(
            root,
            &[
                "seal",
                "--journal",
                "journal.json",
                "--job",
                "gate",
                "--results",
                "results.json",
                "--repo",
                repo.to_str().expect("path"),
                "--evidence",
                "store",
                "--subject",
                "run.json",
                "--out",
                "predicate.json",
                "--checksums",
                "checksums.txt",
            ],
        )
    };
    let none = seal(json!([]));
    assert!(!none.status.success());
    assert!(String::from_utf8_lossy(&none.stderr).contains("name no criterion"));
    let unknown = seal(json!(["FR-999-AC-1"]));
    assert!(!unknown.status.success());
    assert!(String::from_utf8_lossy(&unknown.stderr).contains("invalid-target"));
    assert!(!root.join("predicate.json").exists());
}

/// Every `--results` file selects its criteria, so a job that observes more
/// than one act seals all of their targets.
#[trace("FR-184-AC-28", "FR-116-AC-13")]
#[test]
fn every_results_file_selects_its_targets_for_the_seal() {
    let directory = tempfile::tempdir().expect("directory");
    let root = directory.path();
    let exec = observe(
        root,
        &[
            "exec",
            "--journal",
            "journal.json",
            "--id",
            "first",
            "--procedure",
            "gate",
            "--",
            "git",
            "--version",
        ],
    );
    assert!(exec.status.success());
    std::fs::create_dir_all(root.join("store")).expect("store");
    std::fs::write(root.join("store/run.json"), "abc").expect("subject");
    for (file, id) in [
        ("gates.json", "FR-001-AC-1"),
        ("analysis.json", "FR-001-AC-2"),
    ] {
        std::fs::write(
            root.join(file),
            json!({"entries": [{"symbol": "a", "outcome": "pass", "traceIds": [id]}]}).to_string(),
        )
        .expect("results");
    }
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../quoin-quire/tests/fixtures/analysis");
    let sealed = observe(
        root,
        &[
            "seal",
            "--journal",
            "journal.json",
            "--job",
            "gate",
            "--results",
            "gates.json",
            "--results",
            "analysis.json",
            "--repo",
            repo.to_str().expect("path"),
            "--evidence",
            "store",
            "--subject",
            "run.json",
            "--out",
            "predicate.json",
            "--checksums",
            "checksums.txt",
        ],
    );
    assert!(
        sealed.status.success(),
        "{}",
        String::from_utf8_lossy(&sealed.stderr)
    );
    let predicate: Value =
        serde_json::from_slice(&std::fs::read(root.join("predicate.json")).expect("predicate"))
            .expect("JSON");
    let mut ids = predicate["selection"]["targets"]
        .as_array()
        .expect("targets")
        .iter()
        .map(|target| target["id"].as_str().expect("id").to_owned())
        .collect::<Vec<_>>();
    ids.sort();
    assert_eq!(ids, ["FR-001-AC-1", "FR-001-AC-2"]);
}
