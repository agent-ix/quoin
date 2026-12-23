// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

#![no_main]
#![allow(clippy::panic, reason = "a fuzz target fails by a panic")]

#[path = "../../crates/quoin-auditor/tests/readers/choices.rs"]
mod choices;
#[path = "../../crates/quoin-auditor/tests/readers/fuzz_log.rs"]
mod fuzz_log;

libfuzzer_sys::fuzz_target!(|bytes: &[u8]| {
    let checked = fuzz_log::check(bytes);
    if let Some(broken) = checked.broken {
        panic!("{broken}");
    }
});
