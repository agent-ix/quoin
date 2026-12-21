// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The `parse_argument` cases of `rust/goldens/quoin-assurance/cases.json`,
//! each admitted or refused by the parser (FR-047). Error prose is not asserted.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use ix_trace_rs::trace;
use quoin_compliance::parse_assurance_argument;
use serde_json::{Value, json};

/// The cases the parser admits. Every other `parse_argument` case is refused.
const ADMITTED: [&str; 9] = [
    "parse-argument/ok-minimal",
    "parse-argument/ok-full",
    "parse-argument/review-by-real-leap-day",
    "parse-argument/review-by-offset-and-fraction",
    "parse-argument/owner-next-line",
    "parse-argument/owner-zero-width-space",
    "parse-argument/shared-intermediate-step",
    "parse-argument/a-confirmed-assumption-with-a-past-review",
    "parse-argument/a-resolved-challenge-carrying-a-resolution-ref",
];

/// The argument a case describes: `input` outright, or the shared base with the
/// case's `overrides`, `remove` and `review_by` applied.
fn document(base: &Value, case: &Value) -> Value {
    if let Some(input) = case.get("input") {
        return input.clone();
    }
    let mut document = base.as_object().expect("the base is an object").clone();
    if let Some(overrides) = case.get("overrides") {
        document.extend(overrides.as_object().expect("overrides").clone());
    }
    for key in case
        .get("remove")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        document.remove(key.as_str().expect("a removed key"));
    }
    if let Some(review_by) = case.get("review_by") {
        document.insert(
            "assumptions".to_owned(),
            json!([{
                "id": "ASM-900",
                "statement": "The reviewed clause set is stable.",
                "owner": "release-owner",
                "status": "confirmed",
                "review_by": review_by
            }]),
        );
    }
    Value::Object(document)
}

#[trace("FR-047-AC-5", "FR-047-AC-7", "FR-047-AC-13")]
#[test]
fn every_argument_case_is_admitted_or_refused_as_listed() {
    let corpus: Value = serde_json::from_str(include_str!(
        "../../../../goldens/quoin-assurance/cases.json"
    ))
    .expect("the case file parses");
    let mut admitted = Vec::new();
    let mut run = 0;
    for case in corpus["cases"].as_array().expect("cases") {
        if case["op"] != "parse_argument" {
            continue;
        }
        run += 1;
        let name = case["name"].as_str().expect("a case name");
        let outcome = parse_assurance_argument(&document(&corpus["argument_base"], case));
        assert_eq!(
            outcome.is_ok(),
            ADMITTED.contains(&name),
            "{name}: {:?}",
            outcome.err()
        );
        if ADMITTED.contains(&name) {
            admitted.push(name);
        }
    }
    assert_eq!(admitted.len(), ADMITTED.len(), "{admitted:?} of {run}");
}
