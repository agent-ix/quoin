// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

#![no_main]
#![allow(clippy::panic, reason = "a fuzz target fails by a panic")]

#[path = "../../crates/quoin-auditor/tests/readers/choices.rs"]
mod choices;
#[path = "../../crates/quoin-auditor/tests/readers/session_files.rs"]
mod session_files;

libfuzzer_sys::fuzz_target!(|bytes: &[u8]| {
    let checked = session_files::check(bytes);
    // An open ticket is about this document: its ignored test covers it.
    if let (true, Some(broken)) = (checked.tickets.is_empty(), checked.broken) {
        panic!("{broken}");
    }
});
