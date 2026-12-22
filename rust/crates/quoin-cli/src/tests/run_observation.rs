// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! CLI grammar for attaching run observations (FR-153).

use ix_trace_rs::trace;

#[allow(clippy::expect_used, reason = "test assertions report failures")]
/// FR-153-AC-12: matrix accepts repeatable observation files.
#[trace("FR-153-AC-12")]
#[test]
fn matrix_accepts_repeatable_observations() {
    let args = [
        "view",
        "--run-observation",
        "one.json",
        "--run-observation",
        "two.json",
        "--engineering-assurance",
        "/bin/engineering-assurance",
        "--allowed-signers",
        "/etc/ssh/allowed_signers",
    ];
    let matches = crate::matrix::command()
        .try_get_matches_from(args)
        .expect("matrix accepts repeated observations");
    assert_eq!(
        matches
            .get_many::<String>("run-observation")
            .expect("repeatable option")
            .count(),
        2
    );
}
