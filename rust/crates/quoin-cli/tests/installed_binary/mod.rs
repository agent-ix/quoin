// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The `quoin` executable a command test drives (FR-235).
//!
//! A test listed in `selftest-tests.txt` is shipped in the self-test runner and
//! run against the installed binary, which `quoin selftest --run` names in
//! `QUOIN_SELFTEST_BINARY`. In the normal suite Cargo names the binary it
//! built in `CARGO_BIN_EXE_quoin` when it runs the test. Both are read at run
//! time, so no build-tree path is compiled into a shipped runner.

/// The `quoin` executable under test.
///
/// # Panics
///
/// Panics when neither variable is set, as when a runner is started by hand
/// without naming the binary to test.
pub(crate) fn quoin_binary() -> std::path::PathBuf {
    let named = std::env::var_os("QUOIN_SELFTEST_BINARY")
        .or_else(|| std::env::var_os("CARGO_BIN_EXE_quoin"));
    assert!(
        named.is_some(),
        "set QUOIN_SELFTEST_BINARY to the quoin binary under test"
    );
    named.unwrap_or_default().into()
}

#[cfg(unix)]
use ix_trace_rs::trace;

/// Each listed test of this target fails against a tool that does not answer,
/// whether it exits non-zero or zero. The test runs itself once
/// per listed test, with the faulted tool named as the binary under test.
#[cfg(unix)]
#[allow(
    clippy::expect_used,
    reason = "in a test, a panic is the failure report"
)]
#[trace("FR-297-AC-6")]
#[test]
fn every_listed_test_of_this_target_fails_against_a_faulted_tool() {
    let runner = std::env::current_exe().expect("this test executable");
    let listed = include_str!("../../selftest-tests.txt")
        .lines()
        .filter_map(|line| line.split_once(' '))
        .filter(|(target, _)| *target == env!("CARGO_CRATE_NAME"));
    for (_, name) in listed {
        for faulted in ["/usr/bin/false", "/usr/bin/true"] {
            let home = tempfile::tempdir().expect("an empty HOME");
            let output = std::process::Command::new(&runner)
                .args(["--exact", name])
                .env("HOME", home.path())
                .env("QUOIN_SELFTEST_BINARY", faulted)
                .env_remove("QUOIN_SELFTEST_EXPECT_VERSION")
                .output()
                .expect("the test executable starts");
            let stdout = String::from_utf8_lossy(&output.stdout);
            assert!(
                !output.status.success() && stdout.contains(&format!("test {name} ... FAILED")),
                "{name} did not fail against {faulted}: {stdout}"
            );
        }
    }
}
