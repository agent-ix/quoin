// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! FR-060-AC-31: an exercise is recorded while its clock runs, and again when
//! the clock has ended. Both records have the same completion, and the later
//! one replaces the open one only if it says the same with more knowledge.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

use ix_trace_rs::trace;
use serde_json::{Value, json};

use crate::tc_2893_dated_claims::{MORNING, drill_claim, drilled, entry, place, store_of};
use crate::tc_2893_operational_attention::{attention, item, report, settled};

/// When the drill of every record here was completed.
const DRILL: &str = "2026-12-20T11:10:00Z";
const FIRST: &str = "2026-12-20T11:15:00Z";
const SECOND: &str = "2026-12-20T14:05:00Z";

const ONE_GAP: &str = "0 items of counterevidence and 1 gap";
const COUNTER: &str = "1 item of counterevidence and 0 gaps";

const OUTCOMES: [&str; 4] = ["succeeded", "failed", "partial", "aborted"];
const START: &str = "2026-12-20T11:00:00Z";
const DEADLINE: &str = "2026-12-20T13:00:00Z";

/// The drill, recorded at `observed` with this clock.
fn recorded(id: &str, outcome: &str, observed: &str, clock: &Value) -> Value {
    let mut record = settled(drilled(id, outcome, DRILL));
    record["observed_at"] = json!(observed);
    record["source"]["pulled_at"] = json!(observed);
    record["exercise"]["clock"] = clock.clone();
    record
}

/// The clock while it runs.
fn open() -> Value {
    json!({
        "applicability": "operational_with_clock",
        "started_at": START,
        "deadline_at": DEADLINE,
        "status": "open"
    })
}

/// The clock after it was stopped at `completed`.
fn ended(completed: &str, status: &str) -> Value {
    let mut clock = open();
    clock["completed_at"] = json!(completed);
    clock["status"] = json!(status);
    clock
}

fn met() -> Value {
    ended("2026-12-20T12:50:00Z", "met")
}

fn not_applicable() -> Value {
    json!({ "applicability": "not_applicable", "status": "not_applicable" })
}

#[trace("FR-060-AC-31", "FR-060-AC-29")]
#[test]
fn the_record_that_ends_an_open_clock_makes_its_claim() {
    let mut offset = met();
    offset["started_at"] = json!("2026-12-20T12:00:00+01:00");
    offset["deadline_at"] = json!("2026-12-20T14:00:00+01:00");
    for clock in [met(), offset] {
        let report = report(&store_of(&[
            recorded("first", "succeeded", FIRST, &open()),
            recorded("second", "succeeded", SECOND, &clock),
        ]));
        let second = entry(&report.operational, "second");
        assert_eq!(second.claims, [drill_claim(DRILL)]);
        assert_eq!(second.gaps, Vec::<String>::new());
        assert_eq!(attention(&report), ["No factual attention items."]);
        // The open record stays in the report with what it said.
        assert_eq!(entry(&report.operational, "first").gaps.len(), 1);
    }
}

#[trace("FR-060-AC-31", "FR-060-AC-29")]
#[test]
fn a_missed_clock_or_a_repeated_failure_replaces_the_open_record() {
    for (outcome, clock, state) in [
        (
            "succeeded",
            ended("2026-12-20T14:00:00Z", "missed"),
            "outcome succeeded; clock missed",
        ),
        ("failed", met(), "outcome failed; clock met"),
    ] {
        let report = report(&store_of(&[
            recorded("first", outcome, FIRST, &open()),
            recorded("second", outcome, SECOND, &clock),
        ]));
        assert_eq!(
            attention(&report),
            [item("second", "1 item of counterevidence and 0 gaps")]
        );
        let second = entry(&report.operational, "second");
        assert_eq!(second.claims, Vec::<String>::new());
        assert_eq!(
            second.counterevidence,
            [format!(
                "monitoring control sensor-watch was exercised at {DRILL} {}: {state}",
                place("sensor-1", "production")
            )]
        );
    }
}

#[trace("FR-060-AC-31", "FR-060-AC-29")]
#[test]
fn two_open_records_of_one_drill_give_way_to_the_record_that_ends_the_clock() {
    let report = report(&store_of(&[
        recorded("first", "succeeded", FIRST, &open()),
        recorded("again", "succeeded", "2026-12-20T12:00:00Z", &open()),
        recorded("second", "succeeded", SECOND, &met()),
    ]));
    assert_eq!(
        entry(&report.operational, "second").claims,
        [drill_claim(DRILL)]
    );
    assert_eq!(attention(&report), ["No factual attention items."]);
}

/// The control: nothing ended the clock, so the open records are current and
/// stop the claim of an older drill.
#[trace("FR-060-AC-31", "FR-060-AC-29")]
#[test]
fn an_open_record_without_a_successor_stays_current() {
    let first = recorded("first", "succeeded", FIRST, &open());
    let again = recorded("again", "succeeded", "2026-12-20T12:00:00Z", &open());
    let older = settled(drilled("older", "succeeded", MORNING));
    for (open_records, items) in [
        (vec![first.clone()], vec![item("first", ONE_GAP)]),
        (
            vec![first, again],
            vec![item("first", ONE_GAP), item("again", ONE_GAP)],
        ),
    ] {
        let records = [vec![older.clone()], open_records].concat();
        let report = report(&store_of(&records));
        assert_eq!(attention(&report), items);
        assert!(
            report
                .operational
                .iter()
                .all(|entry| entry.claims.is_empty())
        );
    }
}

/// An open clock that is reported after its end contradicts the end.
#[trace("FR-060-AC-31")]
#[test]
fn an_open_record_that_was_not_observed_earlier_still_stops_the_claim() {
    let ended_at = "2026-12-20T12:55:00Z";
    for observed in [ended_at, "2026-12-20T12:58:00Z"] {
        let report = report(&store_of(&[
            recorded("ended", "succeeded", ended_at, &met()),
            recorded("open", "succeeded", observed, &open()),
        ]));
        assert_eq!(
            entry(&report.operational, "ended").claims,
            Vec::<String>::new()
        );
        assert_eq!(
            attention(&report),
            [item("ended", ONE_GAP), item("open", ONE_GAP)]
        );
    }
}

/// The report on the open record `first` and on `second`: whether `second`
/// claims, and the attention items. `first` never claims.
fn outcome_of(first: &Value, second: &Value) -> (bool, Vec<String>) {
    let report = report(&store_of(&[first.clone(), second.clone()]));
    assert_eq!(
        entry(&report.operational, "first").claims,
        Vec::<String>::new()
    );
    let claims = &entry(&report.operational, "second").claims;
    (*claims == [drill_claim(DRILL)], attention(&report))
}

#[trace("FR-060-AC-31")]
#[test]
fn an_exercise_that_did_not_succeed_does_not_give_way_to_a_success() {
    for outcome in ["failed", "partial", "aborted"] {
        assert_eq!(
            outcome_of(
                &recorded("first", outcome, FIRST, &open()),
                &recorded("second", "succeeded", SECOND, &met()),
            ),
            (false, vec![item("first", ONE_GAP), item("second", ONE_GAP)]),
            "{outcome}"
        );
    }
}

/// The later deadline is met, but the open one was missed.
#[trace("FR-060-AC-31")]
#[test]
fn another_clock_does_not_end_the_open_one() {
    let mut later_deadline = ended("2026-12-20T14:00:00Z", "met");
    later_deadline["deadline_at"] = json!("2026-12-20T18:00:00Z");
    let mut other_start = met();
    other_start["started_at"] = json!("2026-12-20T10:55:00Z");
    for clock in [not_applicable(), later_deadline, other_start] {
        assert_eq!(
            outcome_of(
                &recorded("first", "succeeded", FIRST, &open()),
                &recorded("second", "succeeded", SECOND, &clock),
            ),
            (false, vec![item("first", ONE_GAP), item("second", ONE_GAP)]),
            "{clock}"
        );
    }
}

/// The clocks of the later record: the status, whether it has the start and
/// the deadline of the open one, when the record was observed, and the clock.
fn later_clocks() -> Vec<(&'static str, bool, &'static str, Value)> {
    let mut clocks = vec![("not_applicable", false, SECOND, not_applicable())];
    for (start, deadline) in [
        (START, DEADLINE),
        ("2026-12-20T10:55:00Z", DEADLINE),
        (START, "2026-12-20T13:30:00Z"),
    ] {
        let same = (start, deadline) == (START, DEADLINE);
        for (status, observed, clock) in [
            ("open", "2026-12-20T12:30:00Z", open()),
            ("met", SECOND, met()),
            ("missed", SECOND, ended("2026-12-20T14:00:00Z", "missed")),
        ] {
            let mut clock = clock;
            clock["started_at"] = json!(start);
            clock["deadline_at"] = json!(deadline);
            clocks.push((status, same, observed, clock));
        }
    }
    clocks
}

/// The table of FR-060, row by row: whether the later record claims, and the
/// attention items.
fn row(first: &str, second: &str, status: &str, same_clock: bool) -> (bool, Vec<String>) {
    let counter = item("second", COUNTER);
    match (first == second, status, same_clock) {
        (true, "met", true) if first == "succeeded" => {
            (true, vec!["No factual attention items.".to_owned()])
        }
        (true, "met" | "missed", true) => (false, vec![counter]),
        // Both are current. The later one has a gap if only the open record
        // stops its claim, or if its own clock is open.
        _ => match (second, status) {
            (_, "open") | ("succeeded", "met" | "not_applicable") => {
                (false, vec![item("first", ONE_GAP), item("second", ONE_GAP)])
            }
            _ => (false, vec![counter, item("first", ONE_GAP)]),
        },
    }
}

#[trace("FR-060-AC-31")]
#[test]
fn every_row_of_the_table_of_open_clocks_holds() {
    let mut wrong = Vec::new();
    for first in OUTCOMES {
        for second in OUTCOMES {
            for (status, same_clock, observed, clock) in later_clocks() {
                let found = outcome_of(
                    &recorded("first", first, FIRST, &open()),
                    &recorded("second", second, observed, &clock),
                );
                if found != row(first, second, status, same_clock) {
                    wrong.push(format!(
                        "open {first}, then {second} {status}, same clock {same_clock}: {found:?}"
                    ));
                }
            }
        }
    }
    assert_eq!(wrong, Vec::<String>::new());
}
