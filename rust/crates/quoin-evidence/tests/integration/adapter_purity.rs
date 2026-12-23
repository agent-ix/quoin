// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! An adapter transcribes text. It does not execute, read or fetch anything.
//!
//! Restated from `tests/campaign-adapters.test.ts`, which asserted this over
//! `src/evidence/adapters/*.ts` before that tree was deleted (quoin#458). The
//! signature `fn(&str) -> Result<_, EvidenceError>` says an adapter has no
//! other input to reach for, and that is most of the guarantee — but a
//! function can still open a file or spawn a process inside a body the type
//! never sees. Nothing at runtime can observe the difference between an
//! adapter that did not reach for a host capability and one that had no reason
//! to on the input it was given, which is why this is a source census:
//! `tc_source_conventions.rs` in `quoin-core` is the same resort for the same
//! reason.
//!
//! ADR-0011 invariant 1 is what is being defended: quoin transcribes, the
//! consumer's CI executes. An adapter that ran the tool would be quoin
//! producing the evidence it claims to be reporting.

#![allow(
    clippy::panic,
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use ix_trace_rs::trace;
use std::fs;
use std::path::{Path, PathBuf};

/// Every capability an adapter must not name, with the reason it must not.
const FORBIDDEN: &[(&str, &str)] = &[
    (
        "std::process",
        "running the tool is the consumer's CI, not quoin's",
    ),
    ("Command::", "as above, by the other spelling"),
    (
        "std::fs",
        "an adapter receives its text; it does not go and get more",
    ),
    ("std::net", "an adapter does not open a network connection"),
    ("TcpStream::", "as above, by the concrete API"),
    ("UdpSocket::", "as above, by the concrete API"),
    ("File::", "as above, by the other spelling"),
    ("reqwest", "no adapter reaches the network"),
    ("hyper::", "no adapter reaches the network"),
    ("ureq::", "no adapter reaches the network"),
    (
        "std::env",
        "the environment is not part of the producer's output",
    ),
    (
        "println!",
        "an adapter returns a result; it does not narrate",
    ),
    ("eprintln!", "as above — the boundary owns both streams"),
];

/// What the session rules must not name besides: their end is an input.
const CLOCKS: &[(&str, &str)] = &[
    ("SystemTime", "the time of the end is an input"),
    ("Instant::now", "the time of the end is an input"),
    ("now_utc", "the time of the end is an input"),
    ("now_local", "the time of the end is an input"),
];

fn source_dir(module: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join(module)
}

/// Every adapter module is pure over the text it was handed.
///
/// Provenance: quoin#323, quoin#458
#[trace("FR-033-CON-1", "FR-149-AC-9")]
#[test]
fn tc_458_250_no_adapter_module_names_a_host_capability() {
    assert_pure("adapters", &[FORBIDDEN]);
}

/// The session rules take lines, verdicts and the time of the end as inputs.
#[trace("FR-280-CON-1")]
#[test]
fn tc_1555_001_no_monitoring_module_names_a_process_a_file_or_a_clock() {
    assert_pure("monitoring", &[FORBIDDEN, CLOCKS]);
}

fn assert_pure(module: &str, tables: &[&[(&str, &str)]]) {
    let mut examined = 0;
    for entry in fs::read_dir(source_dir(module)).expect("the module is readable") {
        let path = entry.expect("a readable directory entry").path();
        if path.extension().is_none_or(|ext| ext != "rs") {
            continue;
        }
        let name = path
            .file_name()
            .expect("a file has a name")
            .to_string_lossy()
            .into_owned();
        // `mod.rs` is the contract's prose and `registry.rs` the table; both
        // are examined too, because a capability smuggled into either would
        // reach every adapter through it.
        let text = fs::read_to_string(&path).expect("a module is readable");
        // The doc comments state the rule, so the census reads code only.
        let code: String = text
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n");
        for (forbidden, why) in tables.iter().copied().flatten() {
            assert!(
                !code.contains(forbidden),
                "{module}/{name} names `{forbidden}` — {why}"
            );
        }
        examined += 1;
    }
    assert!(examined > 0, "{module} has no source file");
}
