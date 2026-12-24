// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! A faulted tool for one shipped test: a script that runs the real `quoin`
//! and alters one thing, so that the fault a function names as its wrong
//! result is what the test meets.

#![allow(
    clippy::expect_used,
    reason = "in a test, a panic is the failure report"
)]

use std::io::Write as _;
use std::process::{Command, Stdio};

use super::installed_binary::quoin_binary;

/// Run `test` of this executable against the faulted tool and require that it
/// fails with `because` in its report, so that a broken script does not count.
/// `body` is a POSIX shell script in which `$REAL` is the real `quoin`.
///
/// # Panics
///
/// Panics when the test does not fail.
pub(crate) fn require_failure(test: &str, because: &str, body: &str) {
    let root = tempfile::tempdir().expect("a temporary root");
    let tool = root.path().join("faulted");
    // A child shell writes the script, so this process never holds it open for
    // writing while another test forks.
    let mut writer = Command::new("/bin/sh")
        .args(["-c", "cat > \"$1\" && chmod 755 \"$1\"", "sh"])
        .arg(&tool)
        .stdin(Stdio::piped())
        .spawn()
        .expect("a shell starts");
    writer
        .stdin
        .take()
        .expect("the shell reads a pipe")
        .write_all(format!("#!/bin/sh\nREAL='{}'\n{body}\n", quoin_binary().display()).as_bytes())
        .expect("write the faulted tool");
    assert!(writer.wait().expect("the shell ends").success());

    let output = Command::new(std::env::current_exe().expect("this test executable"))
        .args(["--exact", test])
        .env("QUOIN_SELFTEST_BINARY", &tool)
        .env_remove("QUOIN_SELFTEST_EXPECT_VERSION")
        .output()
        .expect("the test executable starts");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        !output.status.success()
            && stdout.contains(&format!("test {test} ... FAILED"))
            && stdout.contains(because),
        "{test} did not fail with {because:?} against the faulted tool: {stdout}"
    );
}
