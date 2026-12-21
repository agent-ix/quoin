// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! CLI grammar for attaching run observations (FR-153).

use ix_trace_rs::trace;

#[allow(
    clippy::expect_used,
    clippy::panic,
    reason = "test assertions report failures"
)]
/// FR-153-AC-12: both read views accept repeatable observation files.
#[trace("FR-153-AC-12")]
#[test]
fn matrix_and_derived_assurance_accept_repeatable_observations() {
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
    for (name, command) in [
        ("matrix", crate::matrix::command()),
        ("assurance", crate::assurance::command()),
    ] {
        let matches = command
            .try_get_matches_from(args.map(String::from))
            .unwrap_or_else(|error| panic!("{name} accepts repeated observations: {error}"));
        assert_eq!(
            matches
                .get_many::<String>("run-observation")
                .expect("repeatable option")
                .count(),
            2
        );
    }
}
