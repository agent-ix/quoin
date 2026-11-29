// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `quoin selftest --run` itself needs no network (NFR-044).

#![cfg(target_os = "linux")]
#![allow(
    clippy::expect_used,
    reason = "in a test, a panic IS the failure report"
)]

use std::process::Command;

use ix_trace_rs::trace;

const CASES: [&str; 2] = [
    "tc_selftest_runner_cli_reports_exact_installed_version",
    "tc_selftest_runner_cli_lists_configured_test_ids",
];

/// The run is made in a network namespace with no interface, from an empty
/// working directory and an empty `HOME`, with a stub runner already installed.
/// This shows that orchestrating a run and writing its record need no network;
/// it says nothing about what the released runner's own cases need.
#[trace("NFR-044-M-1")]
#[test]
#[ignore = "needs unprivileged user namespaces (unshare -rn); run with --ignored"]
fn a_self_test_run_succeeds_with_the_network_disabled_and_an_empty_home() {
    let probe = Command::new("unshare")
        .args(["-rn", "true"])
        .output()
        .expect("unshare is installed");
    assert!(
        probe.status.success(),
        "unshare -rn (a network namespace) is unavailable here: {}",
        String::from_utf8_lossy(&probe.stderr)
    );
    let root = tempfile::tempdir().expect("temporary root");
    let work = root.path().join("work");
    let home = root.path().join("home");
    std::fs::create_dir_all(&work).expect("working directory");
    std::fs::create_dir_all(&home).expect("empty HOME");
    let quoin = env!("CARGO_BIN_EXE_quoin");
    let version = Command::new(quoin)
        .arg("--version")
        .output()
        .expect("quoin starts");
    let version = String::from_utf8(version.stdout).expect("version is UTF-8");
    let directory = root.path().join(format!(
        "cache/quoin/selftest/v{}/{}-unknown-linux-gnu",
        version.trim(),
        std::env::consts::ARCH
    ));
    std::fs::create_dir_all(&directory).expect("runner cache");
    // The runner reports a case as passed only when it, too, sees no network
    // interface but loopback.
    let [first, second] = CASES;
    let script = format!(
        "#!/bin/sh\nif [ \"$1\" = --list ]; then printf '%s: test\\n' {first} {second}; exit 0; fi\nwhile read -r name _; do case \"$name\" in lo:|Inter-*|face) ;; *) exit 1 ;; esac; done < /proc/net/dev\necho \"test $2 ... ok\"\n"
    );
    quoin_test_support::write_script(&directory.join("tc_selftest_runner"), script.as_bytes())
        .expect("publish the runner script");

    let record_path = root.path().join("record.json");
    let output = Command::new("unshare")
        .args(["-rn", "--", quoin, "selftest", "--run"])
        .args(["--case", first, "--case", second, "--out"])
        .arg(&record_path)
        .current_dir(&work)
        .env("HOME", &home)
        .env("QUOIN_SELFTEST_CACHE_DIR", root.path().join("cache"))
        .output()
        .expect("unshare starts quoin");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let record: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&record_path).expect("the run record"))
            .expect("the record is JSON");
    let results = record
        .get("results")
        .and_then(serde_json::Value::as_array)
        .expect("case results");
    assert_eq!(results.len(), CASES.len(), "{record}");
    assert!(
        results
            .iter()
            .all(|result| result.get("status").is_some_and(|status| status == "pass")),
        "{record}"
    );
}
