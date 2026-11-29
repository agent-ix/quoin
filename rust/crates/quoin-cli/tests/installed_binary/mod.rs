// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The `quoin` executable a command test drives (FR-235).
//!
//! A test listed in `selftest-tests.txt` is shipped in the self-test runner and
//! run against the installed binary, which `quoin selftest --run` names in
//! `QUOIN_SELFTEST_BINARY`. In the normal suite the variable is unset and the
//! binary Cargo just built is used.

/// The `quoin` executable under test.
pub(crate) fn quoin_binary() -> std::path::PathBuf {
    std::env::var_os("QUOIN_SELFTEST_BINARY")
        .map_or_else(|| env!("CARGO_BIN_EXE_quoin").into(), Into::into)
}
