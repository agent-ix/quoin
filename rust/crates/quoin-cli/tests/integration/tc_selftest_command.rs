// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! How `quoin selftest --run` records what its runner does (FR-235, FR-236).
//!
//! The runner here is a script the test writes into the runner cache, so each
//! test states exactly how the case process behaves. These tests are not part
//! of the shipped runner.

#![cfg(target_os = "linux")]
#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{Duration, Instant};

use ix_trace_rs::trace;
use serde_json::Value;

/// The two configured tests of the `tc_selftest_runner` target, in the order
/// `selftest-tests.txt` lists them.
const FIRST: &str = "tc_selftest_runner_cli_reports_exact_installed_version";
const SECOND: &str = "tc_selftest_runner_cli_lists_configured_test_ids";

/// The list the binary is built from: one `<test target> <test name>` per line.
const CONFIGURED: &str = include_str!("../../selftest-tests.txt");

struct Installation {
    root: tempfile::TempDir,
}

impl Installation {
    /// A runner cache whose runner lists both tests (after running
    /// `on_list`) and, asked for one of them, runs `body` with the test id in
    /// `$2`.
    fn new(on_list: &str, body: &str) -> Self {
        let list = format!("printf '%s: test\\n' {FIRST} {SECOND}\n  {on_list}");
        Self::with_runners(&[("tc_selftest_runner", list)], body)
    }

    /// A runner cache with a runner for every configured test target, each of
    /// which lists its configured tests and reports the requested one passed.
    fn complete() -> Self {
        let mut targets = BTreeMap::<&str, String>::new();
        for line in CONFIGURED.lines() {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (target, test) = line.split_once(' ').expect("`<target> <test>`");
            let list = targets
                .entry(target)
                .or_insert_with(|| "printf '%s: test\\n'".to_owned());
            list.push(' ');
            list.push_str(test);
        }
        Self::with_runners(&targets.into_iter().collect::<Vec<_>>(), PASS)
    }

    /// A runner cache holding, for each target, a script that runs `list` when
    /// asked for its tests and `body` when asked for one of them.
    fn with_runners(runners: &[(&str, String)], body: &str) -> Self {
        let root = tempfile::tempdir().expect("a temporary root");
        std::fs::create_dir(root.path().join("work")).expect("working directory");
        std::fs::create_dir(root.path().join("home")).expect("empty HOME");
        let version = Command::new(env!("CARGO_BIN_EXE_quoin"))
            .arg("--version")
            .output()
            .expect("quoin starts");
        let version = String::from_utf8(version.stdout).expect("version is UTF-8");
        let target = format!("{}-unknown-linux-gnu", std::env::consts::ARCH);
        let directory = root
            .path()
            .join(format!("cache/quoin/selftest/v{}/{target}", version.trim()));
        std::fs::create_dir_all(&directory).expect("runner cache");
        for (target, list) in runners {
            let script = format!(
                "#!/bin/sh\nif [ \"$1\" = --list ]; then\n  {list}\n  exit 0\nfi\n{body}\n"
            );
            quoin_test_support::write_script(&directory.join(target), script.as_bytes())
                .expect("publish the runner script");
        }
        Self { root }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.root.path().join(name)
    }

    fn command(&self, arguments: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_quoin"));
        command
            .args(["selftest", "--run"])
            .args(arguments)
            .current_dir(self.path("work"))
            .env("QUOIN_SELFTEST_CACHE_DIR", self.path("cache"))
            .env("HOME", self.path("home"));
        command
    }

    /// Run the given cases with `--out`, returning the output and the record.
    fn record(&self, cases: &[&str]) -> (Output, Value) {
        let out = self.path("record.json");
        let mut arguments = vec!["--out", out.to_str().expect("UTF-8 path")];
        for case in cases {
            arguments.extend(["--case", case]);
        }
        let output = self.command(&arguments).output().expect("quoin starts");
        let record = serde_json::from_slice(&std::fs::read(&out).unwrap_or_else(|error| {
            panic!(
                "no record ({error}): {}",
                String::from_utf8_lossy(&output.stderr)
            )
        }))
        .expect("the record is JSON");
        (output, record)
    }
}

/// A case body that reports the requested test as passed.
const PASS: &str = "echo \"test $2 ... ok\"";

#[trace("FR-235-AC-3")]
#[test]
fn a_case_that_exits_non_zero_fails_and_one_that_crashes_or_cannot_execute_errors() {
    let scenarios = [
        ("", "echo \"test $2 ... FAILED\"; exit 101", "fail"),
        ("", "kill -9 $$", "error"),
        // The runner lists its tests, then is gone (`$0` is the script
        // sidecar beside it), so the case cannot be executed.
        ("rm \"${0%.body}\"", PASS, "error"),
    ];
    for (on_list, body, status) in scenarios {
        let installation = Installation::new(on_list, body);
        let (output, record) = installation.record(&[FIRST]);
        assert_ne!(output.status.code(), Some(0), "{body}");
        assert_eq!(record["results"][0]["id"], FIRST);
        assert_eq!(record["results"][0]["status"], status, "{record}");
    }
}

#[trace("FR-235-AC-7")]
#[test]
fn a_case_over_sixty_seconds_is_killed_and_recorded_and_the_next_case_still_runs() {
    let pid_directory = tempfile::tempdir().expect("pid directory");
    let pid_path = pid_directory.path().join("descendant.pid");
    let body = format!(
        "if [ \"$2\" = {FIRST} ]; then\n  sleep 300 &\n  echo $! > '{}'\n  sleep 300\nfi\n{PASS}",
        pid_path.display()
    );
    let installation = Installation::new("", &body);

    let started = Instant::now();
    let (output, record) = installation.record(&[FIRST, SECOND]);
    let elapsed = started.elapsed();

    assert!(elapsed >= Duration::from_secs(60), "{elapsed:?}");
    assert!(elapsed < Duration::from_secs(200), "{elapsed:?}");
    assert_ne!(output.status.code(), Some(0));
    assert_eq!(record["results"][0]["status"], "error", "{record}");
    assert!(
        record["results"][0]["detail"]
            .as_str()
            .expect("detail")
            .contains("timeout"),
        "{record}"
    );
    assert_eq!(record["results"][1]["id"], SECOND);
    assert_eq!(record["results"][1]["status"], "pass", "{record}");
    let descendant = std::fs::read_to_string(&pid_path).expect("the case started a child");
    assert!(
        !Path::new(&format!("/proc/{}", descendant.trim())).exists(),
        "descendant {descendant} survived the timeout"
    );
}

#[trace("FR-235-AC-8")]
#[test]
fn the_run_record_bytes_go_to_out_or_stdout_and_nothing_runs_without_a_destination() {
    let installation = Installation::new("", PASS);

    // No evidence store and no --out: refused before any case starts.
    let marker = installation.path("started");
    let refusing = Installation::new(&format!("touch '{}'", marker.display()), PASS);
    let output = refusing
        .command(&["--case", FIRST])
        .output()
        .expect("quoin starts");
    assert_ne!(output.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&output.stderr).contains("--out"));
    assert_eq!(output.stdout, [] as [u8; 0]);
    assert!(!marker.exists(), "the runner was started");

    // A repository evidence store and no --out: stdout holds the stored bytes.
    let store = installation.path("work").join("spec/evidence");
    std::fs::create_dir_all(&store).expect("evidence store");
    let stored = || {
        let runs = store.join("runs/SELFTEST");
        let mut files = std::fs::read_dir(runs)
            .expect("run directory")
            .map(|entry| entry.expect("run entry").path())
            .collect::<Vec<_>>();
        files.sort();
        files
    };
    let output = installation
        .command(&["--case", FIRST])
        .output()
        .expect("quoin starts");
    assert_eq!(output.status.code(), Some(0));
    let first = stored();
    assert_eq!(first.len(), 1);
    assert_eq!(output.stdout, std::fs::read(&first[0]).expect("stored run"));

    // --out: the same bytes as the store, and no record on stdout.
    let out = installation.path("out.json");
    let output = installation
        .command(&["--case", FIRST, "--out"])
        .arg(&out)
        .output()
        .expect("quoin starts");
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "");
    let bytes = std::fs::read(&out).expect("the --out record");
    let newest = stored()
        .into_iter()
        .find(|path| path != &first[0])
        .expect("the second stored run");
    assert_eq!(bytes, std::fs::read(newest).expect("stored run"));
}

#[trace("FR-235-AC-13")]
#[test]
fn a_run_with_no_sibling_checkouts_invokes_the_installed_command_and_probes_no_repository() {
    let installation = Installation::new(
        "",
        "\"$QUOIN_SELFTEST_BINARY\" --version >&2 || exit 1\necho \"test $2 ... ok\"",
    );
    // A `git` that records being called stands first on PATH, so any attempt
    // to inspect a repository is visible.
    let tools = installation.path("tools");
    std::fs::create_dir(&tools).expect("tool directory");
    let called = installation.path("git-called");
    quoin_test_support::write_script(
        &tools.join("git"),
        format!("#!/bin/sh\ntouch '{}'\nexit 1\n", called.display()).as_bytes(),
    )
    .expect("publish the recording git");
    let out = installation.path("record.json");

    let output = installation
        .command(&["--case", FIRST, "--out"])
        .arg(&out)
        .env_clear()
        .env("PATH", &tools)
        .env("HOME", installation.path("home"))
        .env("QUOIN_SELFTEST_CACHE_DIR", installation.path("cache"))
        // A named sibling checkout is not looked into either.
        .env("SPEC_OBJECTS_SAFETY_DIR", installation.path("home"))
        .env("SPEC_OBJECTS_SECURITY_DIR", installation.path("home"))
        .output()
        .expect("quoin starts");

    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(!called.exists(), "selftest looked into a repository");
    let record: Value =
        serde_json::from_slice(&std::fs::read(&out).expect("record")).expect("record JSON");
    assert_eq!(record["results"][0]["status"], "pass", "{record}");
    // The case's stderr is kept as written; `toolVersion` drops the trailing
    // newline of the `--version` line.
    let stderr = record["results"][0]["stderr"]
        .as_str()
        .expect("case stderr");
    let version = record["toolVersion"].as_str().expect("tool version");
    assert!(!version.is_empty(), "{record}");
    assert_eq!(stderr.trim_end(), version);
    assert!(record.get("runEnvironment").is_none(), "{record}");
    // The record can be published, so it names its file, not this machine's
    // directory.
    assert_eq!(record["retainedLocation"], "record.json", "{record}");
    let text = std::fs::read_to_string(&out).expect("record text");
    let local = installation.path("");
    assert!(!text.contains(local.to_string_lossy().as_ref()), "{text}");
}

#[trace("FR-236-AC-7")]
#[test]
fn stderr_never_changes_a_status_and_is_recorded_as_utf8_with_replacements() {
    let run = |stderr: &str| {
        let installation = Installation::new("", &format!("printf '{stderr}' >&2\n{PASS}"));
        installation.record(&[FIRST]).1["results"][0].clone()
    };
    let plain = run("first\\n");
    let invalid = run("\\377 second\\n");

    assert_eq!(plain["status"], "pass");
    assert_eq!(invalid["status"], plain["status"]);
    assert_eq!(plain["stderr"], "first\n");
    assert_eq!(invalid["stderr"], "\u{FFFD} second\n");
}

/// The `id` of every result, in record order.
fn result_ids(record: &Value) -> Vec<&str> {
    record["results"]
        .as_array()
        .expect("results")
        .iter()
        .map(|result| result["id"].as_str().expect("result id"))
        .collect()
}

#[trace("FR-236-AC-9", "FR-236-AC-10", "FR-236-AC-11")]
#[test]
fn the_record_states_every_shipped_test_however_many_ran() {
    let listed = Command::new(env!("CARGO_BIN_EXE_quoin"))
        .args(["selftest", "--list"])
        .output()
        .expect("quoin starts");
    let listed = String::from_utf8(listed.stdout).expect("the list is UTF-8");
    let listed = listed.lines().collect::<Vec<_>>();
    assert_eq!(listed.iter().collect::<BTreeSet<_>>().len(), listed.len());

    let installation = Installation::complete();
    let (output, full) = installation.record(&[]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(full["schemaVersion"], 1);
    assert_eq!(full["expectedTests"], Value::from(listed.clone()), "{full}");
    assert_eq!(result_ids(&full), listed);

    // A run of one test states the same list, so the others read as not run.
    let (output, partial) = installation.record(&[SECOND]);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(partial["schemaVersion"], 1);
    assert_eq!(partial["expectedTests"], full["expectedTests"], "{partial}");
    assert_eq!(result_ids(&partial), [SECOND]);
    assert!(listed.contains(&FIRST));
}

/// An existing kit holds an assessor's entries: it is refused before any case
/// starts, and a new path is written even when the case fails.
#[trace("FR-297-AC-7")]
#[test]
fn an_existing_kit_is_refused_before_any_case_starts() {
    let marker_directory = tempfile::tempdir().expect("marker directory");
    let marker = marker_directory.path().join("started");
    let installation = Installation::new(
        &format!("touch '{}'", marker.display()),
        "echo \"test $2 ... FAILED\"; exit 101",
    );
    let kit = installation.path("kit.md");
    std::fs::write(&kit, "assessor: T2\n").expect("an existing kit");
    let out = installation.path("record.json");
    let arguments = [
        "--case",
        FIRST,
        "--out",
        out.to_str().expect("UTF-8 path"),
        "--kit",
    ];

    let output = installation
        .command(&arguments)
        .arg(&kit)
        .output()
        .expect("quoin starts");
    assert_ne!(output.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&output.stderr).contains("already exists"));
    assert_eq!(
        std::fs::read_to_string(&kit).expect("the kit"),
        "assessor: T2\n"
    );
    assert!(!marker.exists(), "the runner was started");
    assert!(!out.exists(), "a record was written");

    let new_kit = installation.path("new/kit.md");
    let output = installation
        .command(&arguments)
        .arg(&new_kit)
        .output()
        .expect("quoin starts");
    assert_ne!(output.status.code(), Some(0));
    let written = std::fs::read_to_string(&new_kit).expect("the kit of a failed run");
    assert!(written.contains("| Self-test | fail |"), "{written}");
}
