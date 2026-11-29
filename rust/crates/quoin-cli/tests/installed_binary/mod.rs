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
