// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Session results that no command of the test made.

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use serde_json::{Value, json};

/// The result as that of a session for `criterion`. All its subject events were watched,
/// and all sessions begin with the same event, so that no two of them have a hole between
/// them.
pub(crate) fn placed(mut result: Value, criterion: &str) -> Value {
    let (opened, closed) = ("2026-01-01T00:00:00Z", result["period"]["end"].clone());
    let number = |pointer: &str| result.pointer(pointer).unwrap().as_u64().unwrap();
    let (windows, watched) = (number("/windows"), number("/subjects/seen"));
    let lines = windows + number("/events/seen");
    let positions = result["violations"]["positions"].as_array().unwrap().iter();
    let listed = positions.flat_map(|at| [&at["window_sequence"], &at["event_sequence"]]);
    let last = listed.map(|at| at.as_u64().unwrap()).fold(lines, u64::max);
    result["criterion"] = json!(criterion);
    result["lines"]["count"] = json!(lines);
    if windows > 0 {
        result["span"] = json!({
            "first_sequence": 1, "last_sequence": last, "opened": opened, "closed": closed,
        });
    }
    result["watched"] = json!({ "count": watched, "unclassified": 0 });
    if watched > 0 {
        result["watched"]["first"] = json!(opened);
        result["watched"]["last"] = closed;
    }
    result
}

/// The result as version 1 of the document says it.
pub(crate) fn first_version(mut result: Value) -> Value {
    let members = result.as_object_mut().unwrap();
    for added in [
        "criterion",
        "record",
        "span",
        "watched",
        "faults",
        "lines",
        "replaces_rule",
        "ended",
    ] {
        members.remove(added);
    }
    result["schema"] = json!("monitoring-session-result/v1");
    result
}
