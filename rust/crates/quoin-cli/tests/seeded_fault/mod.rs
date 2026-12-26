// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! A fault check for one shipped test: a script runs the real `quoin` and
//! alters one thing, so that the fault a function names as its wrong result is
//! what the test meets.

use ix_cli_kit::evidence_kit::{SeededFault, require_noticed};

use super::installed_binary::quoin_binary;

/// Require that `test` of this executable passes on `quoin` and fails with
/// `because` in its report against the faulted tool, so that a broken script
/// does not count. `script` is a POSIX shell script in which `$REAL` is the
/// real `quoin`.
///
/// # Panics
///
/// Panics when the fault is not shown to be noticed.
pub(crate) fn require_failure(test: &str, because: &str, script: &str) {
    let noticed = require_noticed(&SeededFault {
        program: &quoin_binary(),
        program_variable: "QUOIN_SELFTEST_BINARY",
        test,
        because,
        script,
    });
    assert_eq!(noticed, Ok(()));
}
