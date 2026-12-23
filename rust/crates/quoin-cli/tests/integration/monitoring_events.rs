// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! What the run of a session says about its events, for a result that no command
//! of the test made.

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use serde_json::{Value, json};

/// Events that a session with this result can have had. All its subject events were
/// watched, and all sessions begin with the same event, so that no two of them have a
/// hole between them.
pub(crate) fn events_of(result: &Value) -> Value {
    let (opened, closed) = ("2026-01-01T00:00:00Z", &result["period"]["end"]);
    let number = |pointer: &str| result.pointer(pointer).unwrap().as_u64().unwrap();
    let (windows, watched) = (number("/windows"), number("/subjects/seen"));
    let lines = windows + number("/events/seen");
    let positions = result["violations"]["positions"].as_array().unwrap().iter();
    let listed = positions.flat_map(|at| [&at["window_sequence"], &at["event_sequence"]]);
    let last = listed.map(|at| at.as_u64().unwrap()).fold(lines, u64::max);
    let mut track = json!({ "watched": watched, "unclassified": 0 });
    if windows > 0 {
        track["span"] = json!({ "first": 1, "last": last, "opened": opened, "closed": closed });
    }
    if watched > 0 {
        track["watched_between"] = json!({ "first": opened, "last": closed });
    }
    json!({ "digest": "a".repeat(64), "lines": lines, "track": track })
}
