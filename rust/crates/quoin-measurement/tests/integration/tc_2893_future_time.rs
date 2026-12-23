// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! FR-060-AC-32 to AC-34: a record that says it was observed after it was
//! pulled has a wrong time. It makes no claim, it replaces no other record, and
//! it discharges no obligation. Doubt about a record never supports a claim and
//! never removes a warning.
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
use quoin_measurement::operational::discharge::{Discharged, operational_discharge};
use quoin_measurement::operational::record::OperationalObligation;
use quoin_measurement::operational::validate::validate_operational_record;
use serde_json::{Value, json};

use crate::tc_2607_raw_evidence_integrity::{CHANGED, write};
use crate::tc_2893_dated_claims::{
    MORNING, NOON, drill_claim, drilled, entry, observed, place, raw_path, store_of, with,
};
use crate::tc_2893_operational_attention::{attention, item, report, settled};

const FUTURE: &str = "2062-12-20T12:00:00Z";
const EVENING: &str = "2026-12-20T18:00:00Z";
const NO_ITEMS: &str = "No factual attention items.";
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

/// Why the time `at` of a record that was pulled at `pulled` is wrong.
fn wrong_time(at: &str, pulled: &str) -> String {
    format!(
        "its time \"{at}\" is more than 5 minutes after \"{pulled}\", when it was pulled from \
         its source system; what to do: check both times, import the evidence from its source \
         system as a new record with another id, and then remove this record from \
         spec/evidence/operational"
    )
}

/// The gap of a record with the time `at` that was pulled at `pulled`.
fn too_late(id: &str, at: &str, pulled: &str) -> String {
    format!("record {id} makes no claim: {}", wrong_time(at, pulled))
}

/// The drill `record` with a clock that was started and stopped in time.
fn clocked(mut record: Value, started: &str, deadline: &str, completed: &str) -> Value {
    record["exercise"]["clock"] = json!({
        "applicability": "operational_with_clock",
        "started_at": started,
        "deadline_at": deadline,
        "completed_at": completed,
        "status": "met"
    });
    record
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
fn an_available_record_with_a_wrong_future_time_does_not_stop_a_claim() {
    let report = report(&store_of(&[
        settled(observed("watch", "available", NOON)),
        pulled_in_the_morning(observed("future", "available", FUTURE)),
    ]));
    let watch = entry(&report.operational, "watch");
    assert_eq!(watch.claims, [stated("available", NOON)]);
    assert_eq!(watch.gaps, Vec::<String>::new());
    assert_set_aside(&report, "future", &too_late("future", FUTURE, MORNING));
    assert_eq!(attention(&report), [item("future", ONE_GAP)]);
}

/// Quoin cannot know which time is wrong, so the outage can be a real one.
#[trace("FR-060-AC-32", "FR-060-AC-34")]
#[test]
fn a_warning_with_a_wrong_future_time_stops_a_claim_and_replaces_nothing() {
    for (status, counts) in [
        ("unavailable", "1 item of counterevidence and 1 gap"),
        ("not_applicable", "1 item of counterevidence and 1 gap"),
        ("unknown", "0 items of counterevidence and 2 gaps"),
    ] {
        let future = pulled_in_the_morning(observed("future", status, FUTURE));
        let beside_claim = report(&store_of(&[
            settled(observed("watch", "available", NOON)),
            future.clone(),
        ]));
        let watch = entry(&beside_claim.operational, "watch");
        assert_eq!(watch.claims, Vec::<String>::new(), "{status}");
        assert_eq!(
            watch.gaps,
            [format!(
                "record watch makes no claim that {}: record future, observed at {FUTURE}, states \
                 {status}, and one of its times is wrong",
                stated("available", NOON)
            )]
        );
        let items = attention(&beside_claim);
        assert_eq!(items.len(), 2, "{status}: {items:?}");
        assert!(items.contains(&item("future", counts)), "{items:?}");
        assert!(items.contains(&item("watch", ONE_GAP)), "{items:?}");

        let beside_outage = attention(&report(&store_of(&[
            settled(observed("outage", "unavailable", NOON)),
            future,
        ])));
        assert!(
            beside_outage.contains(&item("outage", COUNTER)),
            "{status}: {beside_outage:?}"
        );
    }
}

/// The user follows the gap. No record is newer than 2062, so the new record is
/// not enough.
#[trace("FR-060-AC-32", "FR-060-AC-29")]
#[test]
fn a_new_record_makes_its_claim_after_the_wrong_one_was_removed() {
    let workspace = store_of(&[
        pulled_in_the_morning(observed("future", "unavailable", FUTURE)),
        settled(observed("again", "available", EVENING)),
    ]);
    let both = report(&workspace);
    assert_eq!(
        entry(&both.operational, "future").gaps,
        [too_late("future", FUTURE, MORNING)]
    );
    assert_eq!(
        entry(&both.operational, "again").claims,
        Vec::<String>::new()
    );
    assert_eq!(attention(&both).len(), 2);

    let store = workspace.path().join("spec/evidence/operational");
    std::fs::remove_file(store.join("future.json")).expect("the wrong record is removed");
    let corrected = report(&workspace);
    assert_eq!(
        entry(&corrected.operational, "again").claims,
        [stated("available", EVENING)]
    );
    assert_eq!(attention(&corrected), [NO_ITEMS]);
}

/// The clock of the importing host was 10 minutes slow, so a real outage seems
/// to be observed after its pull.
#[trace("FR-060-AC-32", "FR-060-AC-20", "FR-060-AC-28")]
#[test]
fn an_outage_with_a_wrong_pull_time_still_stops_the_older_claim() {
    let slow = |record: Value| settled(with(record, "/source/pulled_at", "2026-12-20T11:50:00Z"));
    let running = settled(observed("running", "available", MORNING));
    for status in ["unavailable", "unknown", "not_applicable"] {
        let stopped = slow(observed("stopped", status, NOON));
        let named = format!("record stopped, observed at {NOON}, states {status}");
        let same_place = report(&store_of(&[running.clone(), stopped.clone()]));
        let entry_of = entry(&same_place.operational, "running");
        assert_eq!(entry_of.claims, Vec::<String>::new(), "{status}");
        assert!(entry_of.gaps[0].contains(&named), "{:?}", entry_of.gaps);

        let other_spelling = with(stopped, "/scope/environment", "Production");
        let near = report(&store_of(&[running.clone(), other_spelling]));
        let gaps = &entry(&near.operational, "running").gaps;
        assert_eq!(gaps.len(), 1, "{status}: {gaps:?}");
        assert!(gaps[0].contains("is not compared with this record"));
    }

    let drills = report(&store_of(&[
        settled(drilled("drill", "succeeded", MORNING)),
        slow(drilled("failed", "failed", NOON)),
    ]));
    let drill = entry(&drills.operational, "drill");
    assert_eq!(drill.claims, Vec::<String>::new());
    let named = format!("record failed, completed at {NOON}, states outcome failed");
    assert!(drill.gaps[0].contains(&named), "{:?}", drill.gaps);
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
fn a_successful_exercise_with_a_wrong_future_time_has_no_effect_either() {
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

/// Only the clock of the exercise says that it ended after the pull.
#[trace("FR-060-AC-32")]
#[test]
fn a_clock_that_ended_after_the_pull_supports_no_claim() {
    let drill = settled(drilled("drill", "succeeded", MORNING));
    let report = report(&store_of(&[
        clocked(drill, MORNING, FUTURE, FUTURE),
        settled(drilled("failed", "failed", "2026-12-20T07:00:00Z")),
    ]));
    assert_set_aside(&report, "drill", &too_late("drill", FUTURE, MORNING));
    assert_eq!(
        attention(&report),
        [item("failed", COUNTER), item("drill", ONE_GAP)]
    );
}

/// The obligation runs from 24 to 26 December, and the exercise says that it
/// was completed on 25 December.
#[trace("FR-060-AC-33", "FR-060-AC-7")]
#[test]
fn an_exercise_that_was_completed_after_its_pull_discharges_nothing() {
    const START: &str = "2026-12-24T00:00:00Z";
    const END: &str = "2026-12-25T00:00:00Z";
    const DEADLINE: &str = "2026-12-26T00:00:00Z";
    let obligation: OperationalObligation = serde_json::from_value(json!({
        "control_kind": "monitoring",
        "subject": { "id": "sensor-1" },
        "scope": {
            "service": "plant-service",
            "environment": "production",
            "population": "one sensor"
        },
        "accepted_modes": ["drill"],
        "clock": {
            "applicability": "operational_with_clock",
            "started_at": START,
            "deadline_at": DEADLINE
        }
    }))
    .expect("the obligation reads");
    let discharge = |record: Value| {
        let valid = validate_operational_record(&record).expect("the exercise validates");
        operational_discharge(&valid, &obligation)
    };

    let exercise = clocked(drilled("drill", "succeeded", END), START, DEADLINE, END);
    for pulled in [END, "2026-12-24T23:55:00Z", "2026-12-25T00:55:00+01:00"] {
        let record = with(exercise.clone(), "/source/pulled_at", pulled);
        assert_eq!(discharge(record), Ok(Discharged), "pulled at {pulled}");
    }

    // The clock alone, and the time of the observation alone, are enough.
    let clock_only = clocked(drilled("drill", "succeeded", MORNING), START, DEADLINE, END);
    let mut observed_only = exercise.clone();
    observed_only["observed_at"] = json!(FUTURE);
    for (record, at, pulled) in [
        (exercise.clone(), END, MORNING),
        (exercise, END, "2026-12-24T23:54:59Z"),
        (clock_only, END, MORNING),
        (observed_only, FUTURE, END),
    ] {
        let refused = discharge(with(record, "/source/pulled_at", pulled))
            .expect_err("a completion after the pull discharges nothing");
        assert_eq!(
            refused.reason(),
            format!("exercise drill does not count: {}", wrong_time(at, pulled))
        );
    }
}

/// A record at noon that is a warning, the record of the same control when it
/// works again at a given time, and the counts of the warning's item.
type Warning = (Value, fn(&str) -> Value, &'static str);

/// The records that a newer record without confirmed raw evidence once hid.
fn warnings() -> [Warning; 8] {
    const START: &str = "2026-12-20T11:00:00Z";
    let drill = |outcome: &str| drilled("warning", outcome, NOON);
    let clock_that = |status: &str, deadline: &str| {
        let clocked = clocked(drill("succeeded"), START, deadline, NOON);
        with(clocked, "/exercise/clock/status", status)
    };
    let missed = clock_that("missed", "2026-12-20T11:30:00Z");
    let mut open = clock_that("open", "2026-12-20T13:00:00Z");
    let clock = open["exercise"]["clock"].as_object_mut().unwrap();
    clock.remove("completed_at");
    let available: fn(&str) -> Value = |at| settled(observed("later", "available", at));
    let succeeded: fn(&str) -> Value = |at| settled(drilled("later", "succeeded", at));
    [
        (observed("warning", "unavailable", NOON), available, COUNTER),
        (
            observed("warning", "not_applicable", NOON),
            available,
            COUNTER,
        ),
        (observed("warning", "unknown", NOON), available, ONE_GAP),
        (drill("failed"), succeeded, COUNTER),
        (drill("partial"), succeeded, COUNTER),
        (drill("aborted"), succeeded, COUNTER),
        (missed, succeeded, COUNTER),
        (open, succeeded, ONE_GAP),
    ]
    .map(|(warning, later, counts)| (settled(warning), later, counts))
}

/// A record of 2062 without `source` has no pull time to compare.
#[trace("FR-060-AC-34", "FR-060-AC-29")]
#[test]
fn a_warning_stays_current_beside_a_newer_record_without_confirmed_evidence() {
    for (warning, later, counts) in warnings() {
        let mut no_source = later(FUTURE);
        no_source.as_object_mut().unwrap().remove("source");
        let without_source = store_of(&[warning.clone(), no_source]);
        let changed = store_of(&[warning, later(EVENING)]);
        write(changed.path(), &raw_path("later"), CHANGED);
        for workspace in [without_source, changed] {
            let report = report(&workspace);
            assert_eq!(
                attention(&report),
                [
                    item("warning", counts),
                    item("later", "0 items of counterevidence and 2 gaps")
                ]
            );
            assert!(
                report
                    .operational
                    .iter()
                    .all(|entry| entry.claims.is_empty())
            );
        }
    }
}

/// The control of the test above.
#[trace("FR-060-AC-34", "FR-060-AC-29")]
#[test]
fn a_newer_record_with_confirmed_evidence_replaces_a_warning() {
    for (warning, later, _) in warnings() {
        let report = report(&store_of(&[warning, later(EVENING)]));
        assert_eq!(attention(&report), [NO_ITEMS]);
        assert_eq!(entry(&report.operational, "later").claims.len(), 1);
    }
}

/// The newer capability is not confirmed, so the outage has not ended.
#[trace("FR-060-AC-34", "FR-060-AC-23")]
#[test]
fn an_outage_that_has_not_ended_stops_the_claim_of_an_older_exercise() {
    let workspace = store_of(&[
        settled(drilled("drill", "succeeded", MORNING)),
        settled(observed("outage", "unavailable", NOON)),
        settled(observed("later", "available", EVENING)),
    ]);
    let drill_of = |report: &MeasurementReport| entry(&report.operational, "drill").clone();
    assert_eq!(drill_of(&report(&workspace)).claims, [drill_claim(MORNING)]);
    write(workspace.path(), &raw_path("later"), CHANGED);
    let drill = drill_of(&report(&workspace));
    assert_eq!(drill.claims, Vec::<String>::new());
    assert_eq!(
        drill.gaps,
        [format!(
            "record drill makes no claim that {}: record outage, observed at {NOON}, states \
             unavailable",
            drill_claim(MORNING)
        )]
    );
}
