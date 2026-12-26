// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

#![no_main]
#![allow(clippy::panic, reason = "a fuzz target fails by a panic")]

libfuzzer_sys::fuzz_target!(|bytes: &[u8]| {
    let broken = match bytes {
        [first, rest @ ..] if first % 2 == 1 => {
            if let Ok(text) = std::str::from_utf8(rest) {
                quoin_cli::json_schema_raw(text);
            }
            None
        }
        _ => quoin_cli::json_schema(bytes),
    };
    if let Some(broken) = broken {
        panic!("{broken}");
    }
});
