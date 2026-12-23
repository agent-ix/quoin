// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! No input makes a reader panic, overflow its stack or run without end.

#![no_main]

use quoin_evidence::MemoryEvidence;
use quoin_evidence::adapters::{
    parse_cargo_fuzz, parse_entries, parse_fsl_monitor, parse_junit, parse_libfuzzer, parse_sarif,
    read_components,
};
use quoin_evidence::paths::bindings_path;
use quoin_evidence::store::read_bindings;

libfuzzer_sys::fuzz_target!(|input: (u8, &str)| {
    let (reader, text) = input;
    match reader % 7 {
        0 => drop(parse_junit(text)),
        1 => drop(parse_sarif(text)),
        2 => drop(read_components(text)),
        3 => {
            drop(parse_cargo_fuzz(text));
            // The log inside a sound envelope.
            let envelope = serde_json::json!({
                "schemaVersion": "fuzzing-evidence-v1",
                "target": "t",
                "harness": "h",
                "durationSeconds": 1,
                "corpus": "ix://agent-ix/quoin/spec/evidence/corpus/CORPUS-1",
                "output": text,
            });
            drop(parse_libfuzzer(&envelope.to_string()));
        }
        4 => {
            let (output, log) = text.split_once('\0').unwrap_or((text, ""));
            drop(parse_fsl_monitor(output, log));
        }
        5 => drop(parse_entries(text)),
        _ => {
            let store = MemoryEvidence::new().with_file(bindings_path(), text);
            drop(read_bindings(&store));
        }
    }
});
