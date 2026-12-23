// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Any text as a `JUnit` report, against a scan that counts its cases without
//! the reader. Start it from the real reports of the adapter tests:
//!
//! `cargo +nightly fuzz run --fuzz-dir . junit_text corpus/junit_text
//! ../crates/quoin-evidence/tests/fixtures/junit -- -dict=junit.dict`

#![no_main]
#![allow(clippy::panic, reason = "a fuzz target fails by a panic")]

#[path = "../../crates/quoin-auditor/tests/readers/choices.rs"]
mod choices;
#[path = "../../crates/quoin-auditor/tests/readers/junit_scan.rs"]
mod junit_scan;

libfuzzer_sys::fuzz_target!(|text: &str| {
    // Any place will do, as long as the same text is always cut there.
    let mixed = text.bytes().fold(0_usize, |sum, byte| {
        sum.wrapping_mul(31).wrapping_add(usize::from(byte))
    });
    let cut = mixed % text.len().max(1);
    for tool in ["cargo-nextest 0.9", "pytest 9.2.0"] {
        let checked = junit_scan::check(text, tool, cut);
        // An open ticket is about this document: its ignored test covers it.
        if let (true, Some(broken)) = (checked.tickets.is_empty(), checked.broken) {
            panic!("{broken}");
        }
    }
});
