// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! No text makes a reader of a coverage, mutation, dependency or penetration-test
//! report panic, overflow its stack or run without end. It only has to return.

#![no_main]

use quoin_evidence::adapters::{
    parse_cargo_audit, parse_cargo_deny, parse_cargo_mutants, parse_cobertura, parse_gremlins,
    parse_lcov, parse_mutmut, parse_osv_scanner, parse_pen_test, parse_stryker,
};

libfuzzer_sys::fuzz_target!(|input: (u8, &str)| {
    let (selector, text) = input;
    for tool in ["lcov", "llvm-cov 23.1.1"] {
        drop(parse_lcov(text, tool));
    }
    drop(parse_cobertura(text));
    drop(parse_stryker(text));
    drop(parse_cargo_mutants(text));
    drop(parse_mutmut(text));
    drop(parse_gremlins(text));
    drop(parse_cargo_deny(text));
    drop(parse_cargo_audit(text));
    drop(parse_pen_test(text));
    // The text as the producer result, and as the report of a sound one.
    let (result, report) = text.split_once('\0').unwrap_or((text, ""));
    drop(parse_osv_scanner(result, Some(report)));
    let envelope = serde_json::json!({
        "protocol": "engineering-assurance.producer-execution-result/v1",
        "producer": {"name": "osv-scanner"},
        "state": {"kind": "completed", "observation": {"exitCode": selector % 2}},
        "artifacts": [{"role": "advisory-report", "path": "report.json", "byteLength": text.len()}],
    });
    drop(parse_osv_scanner(&envelope.to_string(), Some(text)));
});
