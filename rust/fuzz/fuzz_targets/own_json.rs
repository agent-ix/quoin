// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

#![no_main]
#![allow(clippy::panic, reason = "a fuzz target fails by a panic")]

#[path = "../../crates/quoin-auditor/tests/readers/choices.rs"]
mod choices;
#[path = "../../crates/quoin-auditor/tests/readers/own_json.rs"]
mod own_json;

libfuzzer_sys::fuzz_target!(|bytes: &[u8]| {
    let checked = match bytes {
        [first, rest @ ..] if first % 2 == 1 => own_json::check_entries(rest),
        _ => own_json::check_bindings(bytes),
    };
    // An open ticket is about this document: its ignored test covers it.
    if let (true, Some(broken)) = (checked.tickets.is_empty(), checked.broken) {
        panic!("{broken}");
    }
});
