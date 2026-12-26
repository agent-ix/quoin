// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Which forms of a run record the store reads (FR-296-AC-11).

#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use ix_trace_rs::trace;
use quoin_evidence::store::{audit_runs, validate_run_record};
use quoin_evidence::types::RunRecord;
use quoin_evidence::{EvidenceSource, MemoryEvidence};
use serde_json::{Value, json};

const RUN: &str = "runs/SUITE-1/2026-12-22T00~3A00~3A01Z.json";

fn run(version: u32, source: Option<Value>) -> Value {
    let mut run = json!({
        "schemaVersion": version, "suite": "SUITE-1", "tool": "runner 1.0.0",
        "timestamp": "2026-12-22T00:00:01Z",
        "entries": [{"symbol": "works", "outcome": "pass"}],
    });
    if let Some(source) = source {
        run["source"] = source;
    }
    run
}

fn one(path: &str, mode: &str, id: &str) -> Value {
    json!({ "state": "read", "objects": { path: { "mode": mode, "id": id } }, "unstated": {} })
}

fn is_read(run: &Value) -> bool {
    serde_json::from_value::<RunRecord>(run.clone())
        .is_ok_and(|run| validate_run_record(&run).is_ok())
}

#[trace("FR-296-AC-11", "FR-030-AC-1")]
#[test]
fn the_version_says_whether_a_run_states_its_source() {
    let id = "0123456789abcdef0123456789abcdef01234567";
    let stated = one("src/core", "040000", id);
    let not_known = json!({ "state": "not-known", "reason": "imported-result" });
    assert!(is_read(&run(1, None)));
    assert!(is_read(&run(3, Some(stated.clone()))));
    assert!(is_read(&run(3, Some(not_known.clone()))));
    assert!(is_read(&run(3, Some(one("a", "120000", &"f".repeat(64))))));

    let mut both = stated.clone();
    both["unstated"] = json!({ "src/core": "no-file" });
    let mut more = stated.clone();
    more["commit"] = json!(id);
    let refused = [
        ("version 1 with a source", run(1, Some(stated.clone()))),
        ("version 2 with a source", run(2, Some(stated.clone()))),
        ("version 3 without a source", run(3, None)),
        ("an unknown version", run(4, Some(stated))),
        ("a path in both lists", run(3, Some(both))),
        ("an unknown member", run(3, Some(more))),
        (
            "an unknown state",
            run(3, Some(json!({ "state": "guessed" }))),
        ),
        (
            "an unknown reason",
            run(3, Some(json!({ "state": "not-known", "reason": "other" }))),
        ),
        ("a submodule", run(3, Some(one("src/core", "160000", id)))),
        (
            "an upper-case id",
            run(3, Some(one("a", "100644", &"A".repeat(40)))),
        ),
        ("a short id", run(3, Some(one("a", "100644", "0123456")))),
        ("an absolute path", run(3, Some(one("/a", "100644", id)))),
        ("a parent path", run(3, Some(one("a/../b", "100644", id)))),
        ("an empty path", run(3, Some(one("", "040000", id)))),
    ];
    for (name, run) in refused {
        assert!(!is_read(&run), "{name}");
    }
}

#[trace("FR-296-AC-11")]
#[test]
fn an_earlier_run_is_read_and_an_unknown_version_is_not_taken_for_one() {
    let newest = |run: &Value| {
        let mut store = MemoryEvidence::default();
        store
            .write(RUN, run.to_string().as_bytes())
            .expect("memory write");
        let mut skipped = Vec::new();
        let runs = audit_runs(&store, &mut skipped).expect("a readable store");
        (runs.newest, skipped)
    };
    let earlier = run(1, None);
    let (read, skipped) = newest(&earlier);
    assert_eq!(skipped, Vec::<String>::new());
    let read: Vec<_> = read.iter().map(serde_json::to_value).collect();
    assert!(matches!(&read[..], [Ok(read)] if *read == earlier));
    let (read, skipped) = newest(&run(4, None));
    assert_eq!(read, Vec::new());
    assert_eq!(skipped, [RUN]);
}
