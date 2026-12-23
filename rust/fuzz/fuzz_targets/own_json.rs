// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

#![no_main]
#![allow(clippy::panic, reason = "a fuzz target fails by a panic")]
#![allow(dead_code, reason = "a target uses a part of the shared rules")]

#[path = "../../crates/quoin-auditor/tests/integration/readers/choices.rs"]
mod choices;
#[path = "../../crates/quoin-auditor/tests/integration/readers/own_json.rs"]
mod own_json;

libfuzzer_sys::fuzz_target!(|bytes: &[u8]| {
    let checked = match bytes {
        [first, rest @ ..] if first % 2 == 1 => own_json::check_entries(rest),
        _ => own_json::check_bindings(bytes),
    };
    if let Some(broken) = checked.broken {
        panic!("{broken}");
    }
});
