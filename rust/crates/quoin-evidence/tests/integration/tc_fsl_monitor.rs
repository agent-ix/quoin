// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! How each FSL monitor category becomes evidence (FR-277). Refusals are
//! tested where they must leave the store alone, in `quoin-core`; the real
//! monitor runs in the `fsl_monitor` target of `quoin-cli`.

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "in a test, a panic IS the failure report"
)]

use ix_trace_rs::trace;
use quoin_evidence::adapters::{UnrepresentedResult, parse_fsl_monitor, validate_monitor_log};
use quoin_evidence::types::{Outcome, RunEntry};
use serde_json::{Value, json};

fn clause(name: &str, category: &str) -> Value {
    json!({
        "clause": name, "settled": false, "category": category, "basis": "closed-scope",
        "disposition": { "category": category, "stage": "evaluate" },
        "settlement": { "step": "0", "trigger": "finish" }
    })
}

fn output(clauses: &[Value]) -> String {
    json!({
        "format": "filament.monitor-summary/1", "clauses": clauses, "records": 1, "refused": 0
    })
    .to_string()
}

/// Only `success` passes, and `pending` is no run entry at all.
#[trace(
    "FR-277-AC-1",
    "FR-277-AC-2",
    "FR-277-AC-3",
    "FR-277-AC-4",
    "FR-277-AC-8"
)]
#[test]
fn each_clause_category_maps_to_its_own_outcome() {
    let outcomes = [
        ("success", Outcome::Pass),
        ("violation", Outcome::Fail),
        ("undefined", Outcome::Error),
        ("refusal", Outcome::Error),
        ("unsupported", Outcome::Error),
        ("incomplete", Outcome::Error),
        ("inconclusive", Outcome::Error),
        ("indeterminate", Outcome::Error),
        ("internal-failure", Outcome::Error),
        ("a-later-category", Outcome::Error),
    ];
    let mut clauses: Vec<Value> = outcomes
        .iter()
        .map(|(category, _)| clause(&format!("Is-{category}"), category))
        .collect();
    clauses.push(clause("Is-pending", "pending"));
    let mut cancelled = clause("Is-cancelled", "incomplete");
    cancelled["settlement"] = json!({ "step": "0", "trigger": "cancelled", "cause": "deadline" });
    clauses.push(cancelled);

    let result = parse_fsl_monitor(&output(&clauses), "{\"end\":true}\n").unwrap();

    let mut expected: Vec<RunEntry> = outcomes
        .into_iter()
        .map(|(category, outcome)| RunEntry::new(format!("fsl-monitor:Is-{category}"), outcome))
        .collect();
    expected.push(RunEntry::new("fsl-monitor:Is-cancelled", Outcome::Error));
    assert_eq!(result.entries, expected);
    assert_eq!(
        result.unrepresented,
        Some(vec![UnrepresentedResult {
            symbol: "fsl-monitor:Is-pending".to_owned(),
            state: "pending".to_owned(),
            reason: "trace ended with the clause still pending".to_owned(),
        }])
    );
}

/// The FR-055 classifications: each category and none, and nothing else.
#[trace("FR-277-AC-5")]
#[test]
fn an_empty_classification_and_every_category_are_accepted() {
    let check = |category: &str| {
        let string = |text: &str| json!({ "kind": "string", "text": text });
        let line = json!({
            "observation": { "sample": {
                "kind": { "integer": "0" }, "actor": string("u1"), "item": string("r1"),
                "action": string("read"), "classification": string(category),
            }},
            "stamp": "0",
        });
        validate_monitor_log(&format!("{line}\n{{\"end\":true}}\n"))
    };
    for category in ["", "health", "personal", "financial", "physical_operation"] {
        check(category).unwrap();
    }
    let refused = check("physical").unwrap_err().to_string();
    assert!(
        refused.contains("line 1 classification \"physical\""),
        "{refused}"
    );
}
