// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! FR-060-AC-32: a record that says it was observed after it was pulled has a
//! wrong time. It makes no claim, and it does not speak against other records.
//!
//! Such a record was once the newest one for good: its claim stood, a real
//! outage was not current, and the report gave an all-clear.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

use ix_trace_rs::trace;
use quoin_measurement::MeasurementReport;
use serde_json::{Value, json};

use crate::tc_2893_dated_claims::{
    MORNING, NOON, drill_claim, drilled, entry, observed, place, store_of, with,
};
use crate::tc_2893_operational_attention::{attention, item, report, settled};

const FUTURE: &str = "2062-12-20T12:00:00Z";
const ONE_GAP: &str = "0 items of counterevidence and 1 gap";
const COUNTER: &str = "1 item of counterevidence and 0 gaps";

/// `record`, pulled in the morning, whatever time it states.
fn pulled_in_the_morning(record: Value) -> Value {
    settled(with(record, "/source/pulled_at", MORNING))
}

fn stated(state: &str, at: &str) -> String {
    let place = place("sensor-1", "production");
    format!("monitoring control sensor-watch was observed {state} at {at} {place}")
}

/// The gap of a record with the time `at` that was pulled at `pulled`.
fn too_late(id: &str, at: &str, pulled: &str) -> String {
    format!(
        "record {id} makes no claim: its time \"{at}\" is more than 5 minutes after \
         \"{pulled}\", when it was pulled from its source system; what to do: check both times, \
         and import the evidence again from its source system"
    )
}

/// The record `id` makes no claim, supports none, and gives exactly this gap.
fn assert_set_aside(report: &MeasurementReport, id: &str, gap: &str) {
    let entry = entry(&report.operational, id);
    assert_eq!(entry.claims, Vec::<String>::new());
    assert_eq!(entry.gaps, [gap]);
    assert!(
        entry
            .evidence
            .iter()
            .all(|line| line.starts_with("pulled from ")),
        "{:?}",
        entry.evidence
    );
}

#[trace("FR-060-AC-32", "FR-060-AC-29")]
#[test]
fn an_available_record_of_2062_does_not_hide_an_outage_of_2026() {
    let report = report(&store_of(&[
        pulled_in_the_morning(observed("future", "available", FUTURE)),
        settled(observed("outage", "unavailable", NOON)),
    ]));
    assert_set_aside(&report, "future", &too_late("future", FUTURE, MORNING));
    let outage = entry(&report.operational, "outage");
    assert_eq!(outage.claims, Vec::<String>::new());
    assert_eq!(outage.counterevidence, [stated("unavailable", NOON)]);
    assert_eq!(
        attention(&report),
        [item("outage", COUNTER), item("future", ONE_GAP)]
    );
}

#[trace("FR-060-AC-32")]
#[test]
fn a_wrong_future_time_does_not_stop_a_claim() {
    for status in ["available", "unavailable", "unknown"] {
        let report = report(&store_of(&[
            settled(observed("watch", "available", NOON)),
            pulled_in_the_morning(observed("future", status, FUTURE)),
        ]));
        let watch = entry(&report.operational, "watch");
        assert_eq!(watch.claims, [stated("available", NOON)], "{status}");
        assert_eq!(watch.gaps, Vec::<String>::new(), "{status}");
        let future = entry(&report.operational, "future");
        assert_eq!(future.claims, Vec::<String>::new(), "{status}");
        assert!(
            future.gaps.contains(&too_late("future", FUTURE, MORNING)),
            "{status}: {:?}",
            future.gaps
        );
        assert_eq!(attention(&report).len(), 1, "{status}");
    }
}

/// The clocks of two systems can differ by 5 minutes.
#[trace("FR-060-AC-32")]
#[test]
fn a_time_up_to_5_minutes_after_the_pull_is_accepted() {
    for at in ["2026-12-20T08:05:00Z", "2026-12-20T09:05:00+01:00"] {
        let accepted = report(&store_of(&[pulled_in_the_morning(observed(
            "watch",
            "available",
            at,
        ))]));
        let watch = entry(&accepted.operational, "watch");
        assert_eq!(watch.claims, [stated("available", at)]);
        assert_eq!(watch.gaps, Vec::<String>::new());
    }
    for at in ["2026-12-20T08:05:01Z", "2026-12-20T09:05:01+01:00"] {
        let refused = report(&store_of(&[pulled_in_the_morning(observed(
            "watch",
            "available",
            at,
        ))]));
        assert_set_aside(&refused, "watch", &too_late("watch", at, MORNING));
    }
}

/// The second drill was completed in time, but recorded with a wrong time.
#[trace("FR-060-AC-32")]
#[test]
fn an_exercise_with_a_wrong_future_time_has_no_effect_either() {
    let mut recorded_wrong = drilled("future", "succeeded", MORNING);
    recorded_wrong["observed_at"] = json!(FUTURE);
    for future in [drilled("future", "succeeded", FUTURE), recorded_wrong] {
        let failed = report(&store_of(&[
            pulled_in_the_morning(future.clone()),
            settled(drilled("failed", "failed", NOON)),
        ]));
        assert_set_aside(&failed, "future", &too_late("future", FUTURE, MORNING));
        assert_eq!(
            attention(&failed),
            [item("failed", COUNTER), item("future", ONE_GAP)]
        );

        let succeeded = report(&store_of(&[
            pulled_in_the_morning(future),
            settled(drilled("drill", "succeeded", NOON)),
        ]));
        assert_eq!(
            entry(&succeeded.operational, "drill").claims,
            [drill_claim(NOON)]
        );
    }
}
