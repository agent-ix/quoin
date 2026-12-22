// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Validator verdicts and refusals through the shared Quoin runtime (FR-099).

#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "integration-test assertions report failed boundary contracts"
)]

use ix_trace_rs::trace;
use quoin_core::runtime::{RuntimeSettings, dispatch};
use quoin_validators::{ErrorCode, MemoryRepo, inspect_empty_gates_in};
use serde_json::json;

#[trace("FR-099-AC-1")]
#[test]
fn validator_dispatch_preserves_findings_from_the_same_snapshot() {
    let script =
        "#!/bin/sh\n# gate for O-1: never allow unwrap\ngrep -n 'unwrap' src/*.rs | wc -l\n";
    let makefile = "gate:\n\t./scripts/check.sh\n";
    let mut snapshot = MemoryRepo::new()
        .with_file("scripts/check.sh", script)
        .with_file("Makefile", makefile);
    let expected = inspect_empty_gates_in(&mut snapshot).expect("inspect the fixture snapshot");
    assert_eq!(
        expected.len(),
        1,
        "fixture has a declared gate that cannot fail"
    );

    let response = dispatch(
        "validators.run",
        &json!({"files":{
            "scripts/check.sh": script.lines().collect::<Vec<_>>(),
            "Makefile": makefile.lines().collect::<Vec<_>>()
        }}),
        &RuntimeSettings::default(),
    )
    .expect("runtime produces a findings payload");
    assert_eq!(response.outcome.code(), 0);
    assert!(
        response.diagnostics.is_empty(),
        "{:?}",
        response.diagnostics
    );
    assert_eq!(
        response.payload["findings"],
        serde_json::to_value(expected).expect("validator findings serialize")
    );
}

#[trace("FR-099-AC-1")]
#[test]
fn validator_dispatch_preserves_the_unreadable_root_refusal() {
    let mut snapshot = MemoryRepo::new().with_unlistable_directory("");
    let expected = inspect_empty_gates_in(&mut snapshot).expect_err("unreadable repository root");
    assert_eq!(expected.code(), ErrorCode::RepoRootUnreadable);

    let error = dispatch(
        "validators.run",
        &json!({"files": {}, "unlistable":[""]}),
        &RuntimeSettings::default(),
    )
    .expect_err("runtime refuses an unreadable repository root");
    assert_eq!(error.code.as_str(), "CORE_REFUSED");
    assert_eq!(error.outcome().code(), 2);
    assert_eq!(
        error.context.get("validator_code").map(String::as_str),
        Some(expected.code().as_str())
    );
}
