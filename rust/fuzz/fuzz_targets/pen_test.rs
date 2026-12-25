// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

#![no_main]
#![allow(clippy::panic, reason = "a fuzz target fails by a panic")]
#![allow(dead_code, reason = "a target uses a part of the shared rules")]

#[path = "../../crates/quoin-auditor/tests/integration/readers/choices.rs"]
mod choices;
#[path = "../../crates/quoin-auditor/tests/integration/readers/pen_test.rs"]
mod pen_test;

libfuzzer_sys::fuzz_target!(|bytes: &[u8]| {
    let checked = pen_test::check(bytes);
    if let Some(broken) = checked.broken {
        panic!("{broken}");
    }
});
