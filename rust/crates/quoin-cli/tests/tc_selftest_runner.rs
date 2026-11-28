// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Command-level test IDs shipped in the Quoin self-test runner (FR-235).

use std::path::PathBuf;
use std::process::Command;

use ix_trace_rs::trace;

fn quoin_binary() -> PathBuf {
    std::env::var_os("QUOIN_SELFTEST_BINARY")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_quoin")))
}

#[trace("FR-235-AC-1", "FR-235-AC-10")]
#[test]
fn tc_selftest_runner_cli_reports_exact_installed_version() {
    let output = Command::new(quoin_binary())
        .arg("--version")
        .output()
        .expect("the selected Quoin binary starts");
    assert!(
        output.status.success(),
        "quoin --version exited with {}: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stderr.is_empty(),
        "quoin --version wrote unexpected stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let actual = String::from_utf8(output.stdout).expect("version output is UTF-8");
    if let Some(expected) = std::env::var_os("QUOIN_SELFTEST_EXPECT_VERSION") {
        let expected = expected.to_string_lossy();
        assert_eq!(actual, expected, "installed command version differs");
    } else {
        assert!(
            actual.starts_with("0."),
            "unexpected Quoin version output: {actual:?}"
        );
    }
}

#[trace("FR-235-AC-6")]
#[test]
fn tc_selftest_runner_cli_lists_configured_test_ids() {
    let output = Command::new(quoin_binary())
        .args(["selftest", "--list"])
        .output()
        .expect("the selected Quoin binary starts");
    assert!(
        output.status.success(),
        "quoin selftest --list exited with {}: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    let actual = String::from_utf8(output.stdout).expect("self-test list is UTF-8");
    assert!(
        actual.contains("tc_selftest_runner_cli_reports_exact_installed_version"),
        "the configured version check is absent from selftest --list: {actual:?}"
    );
    assert!(
        actual.contains("tc_selftest_runner_cli_lists_configured_test_ids"),
        "the configured list check is absent from selftest --list: {actual:?}"
    );
}
