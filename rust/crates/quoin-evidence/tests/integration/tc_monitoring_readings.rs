// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The session rules over streams of readings (FR-292).

#![allow(
    clippy::panic,
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use agent_ix_monitoring_contracts::{EXAMPLES, READING_EXAMPLES, SINK_EXAMPLES};
use ix_trace_rs::trace;
use quoin_evidence::monitoring::{
    Cause, EventSchema, Findings, Judgement, Reason, Record, SessionOutcome, Window, read_result,
};
use serde_json::{Value, json};

use crate::monitoring_support::{
    CONTRACTS, assert_expected, example, moment, period, plan, reading_plan, replay, result, run,
    sink_example, sink_plan,
};

const CAUSES: [&str; 10] = [
    "cancelled",
    "killed",
    "late",
    "limit",
    "monitor_stopped",
    "no_end",
    "out_of_order",
    "refused",
    "repeated",
    "unclear",
];

/// An event of a stream of readings, without its number and time.
#[derive(Clone)]
enum Sent {
    Reading(bool),
    Close,
    Fault(&'static str),
    Lost,
}

/// The stream of these events, numbered from 1. A lost one takes a number.
fn stream(sent: &[Sent]) -> String {
    let time = |minute: usize| format!("2026-03-02T08:{minute:02}:00Z");
    let (mut opened, mut events) = (time(0), 0);
    let mut lines = String::new();
    for (number, sent) in (1..).zip(sent) {
        let sample = |kind: &str, alarm: bool| {
            json!({ "sample": {
                "kind": { "integer": kind },
                "temperature_c": { "integer": if kind == "0" { "0" } else { "9" } },
                "alarm": { "boolean": alarm },
            }})
        };
        let mut event = json!({
            "schema": "numbered-reading-event/v1", "source": "cold-store-2",
            "sequence": number, "time": time(number),
        });
        match sent {
            Sent::Reading(alarm) => {
                event["observation"] = sample("1", *alarm);
                events += 1;
            }
            Sent::Close => {
                event["observation"] = sample("0", false);
                event["window"] = json!({ "opened": opened, "events": events, "readings": events });
                opened = time(number);
                events = 0;
            }
            Sent::Fault(cause) => {
                event["observation"] = json!({ "sample": { "kind": { "integer": "2" } } });
                event["fault"] = json!({ "cause": cause });
            }
            // A lost event is still counted by its window.
            Sent::Lost => {
                events += 1;
                continue;
            }
        }
        lines.push_str(&event.to_string());
        lines.push('\n');
    }
    lines
}

/// A session over these events, in which a window with a reading without its alarm
/// is violated, as the shipped rule says of a reading at 9 degrees.
fn session(sent: &[Sent]) -> Findings {
    let mut plan = reading_plan(&READING_EXAMPLES[0]);
    plan.asked = None;
    let mut judge = |window: &Window<'_>| {
        if window
            .log()
            .contains(r#""alarm":{"boolean":false},"kind":{"integer":"1"}"#)
        {
            Judgement::Violated { position: None }
        } else {
            Judgement::Holds
        }
    };
    run(plan, &stream(sent), &mut judge).findings
}

/// Clean streams of one to three windows with one to three readings each.
fn clean() -> Vec<Vec<Sent>> {
    let mut streams = Vec::new();
    for windows in 1..=3 {
        for readings in 1..=3 {
            let window = vec![Sent::Reading(true); readings]
                .into_iter()
                .chain([Sent::Close]);
            streams.push(vec![window; windows].into_iter().flatten().collect());
        }
    }
    streams
}

fn is_good(found: &Findings) -> bool {
    matches!(
        found.outcome,
        SessionOutcome::Pass | SessionOutcome::NothingObserved
    )
}

fn causes(found: &Findings) -> Vec<&'static str> {
    found.followed.faults.iter().map(|c| c.as_str()).collect()
}

#[trace("FR-292-AC-1", "FR-292-AC-7")]
#[test]
fn tc_2815_001_every_reading_example_gives_the_expected_session_and_document() {
    for example in READING_EXAMPLES {
        let found = replay(reading_plan(example), example).findings;
        assert_expected(example, &found);
        assert_eq!(causes(&found), example.expected.faults, "{}", example.name);
        assert_eq!(found.followed.record, EventSchema::Reading);
        assert_eq!(found.followed.watched.unclassified, 0, "{}", example.name);
        let document = result(found);
        let bytes = document.bytes().unwrap();
        assert_eq!(
            read_result(&CONTRACTS, &bytes),
            Ok(document),
            "{}",
            example.name
        );
    }
}

#[trace("FR-292-AC-2")]
#[test]
fn tc_2815_002_an_event_of_another_record_is_refused() {
    let readings = &READING_EXAMPLES[0];
    let others = [
        (plan(readings), readings.stream),
        (sink_plan(sink_example("covered-write")), readings.stream),
    ];
    let mut cases = Vec::from(others);
    for stream in [EXAMPLES[0].stream, SINK_EXAMPLES[0].example.stream] {
        let mut plan = reading_plan(readings);
        plan.source = if stream == EXAMPLES[0].stream {
            example("complete").source.to_owned()
        } else {
            sink_example("covered-write").example.source.to_owned()
        };
        cases.push((plan, stream));
    }
    assert_eq!(Record::reading(), reading_plan(readings).record);
    for (mut plan, stream) in cases {
        plan.asked = None;
        let ran = run(plan, stream, &mut |_| Judgement::Holds);
        assert_eq!(ran.findings.outcome, SessionOutcome::Incomplete);
        assert!(ran.steps.iter().all(|step| step.refused.is_some()));
        assert!(ran.findings.reasons.contains(&Reason::EventRefused));
        assert_eq!(ran.judged, Vec::<u64>::new());
    }
}

#[trace("FR-292-AC-4")]
#[test]
fn tc_2815_004_a_lost_event_or_a_fault_anywhere_never_gives_a_good_outcome() {
    for clean in clean() {
        assert!(is_good(&session(&clean)));
        for at in 1..clean.len() - 1 {
            let mut lost = clean.clone();
            lost[at] = Sent::Lost;
            assert!(!is_good(&session(&lost)), "lost {at} of {}", clean.len());
        }
        for at in 0..=clean.len() {
            for cause in CAUSES {
                let mut faulty = clean.clone();
                faulty.insert(at, Sent::Fault(cause));
                let found = session(&faulty);
                assert!(!is_good(&found), "{cause} at {at} of {}", clean.len());
                assert_eq!(causes(&found), [cause]);
            }
        }
    }
}

#[trace("FR-292-AC-5")]
#[test]
fn tc_2815_005_a_violation_stays_one_beside_losses_and_faults() {
    let base = [
        Sent::Reading(true),
        Sent::Close,
        Sent::Reading(false),
        Sent::Close,
        Sent::Reading(true),
        Sent::Close,
    ];
    let with = |at: usize, sent: Sent| {
        let mut stream = base.to_vec();
        stream.insert(at, sent);
        stream
    };
    let mut cases = vec![base.to_vec()];
    let mut lost = base.to_vec();
    lost[0] = Sent::Lost;
    cases.push(lost);
    for cause in CAUSES {
        // Directly before the violating reading, directly after its window, at the end.
        for at in [2, 4, base.len()] {
            cases.push(with(at, Sent::Fault(cause)));
        }
    }
    for case in cases {
        let found = session(&case);
        assert_eq!(found.outcome, SessionOutcome::Violation);
        assert!(found.reasons.contains(&Reason::RuleViolated));
    }
}

#[trace("FR-292-AC-6")]
#[test]
fn tc_2815_006_the_cause_decides_nothing() {
    let at_end = |cause| session(&[Sent::Reading(true), Sent::Close, Sent::Fault(cause)]);
    let limit = at_end("limit");
    for cause in CAUSES {
        let found = at_end(cause);
        assert_eq!(found.outcome, limit.outcome);
        assert_eq!(found.reasons, limit.reasons);
        assert_eq!(
            (found.windows, found.events, found.subjects),
            (limit.windows, limit.events, limit.subjects)
        );
        assert_eq!(causes(&found), [cause]);
    }
    assert_eq!(limit.followed.faults, [Cause::Limit].into());
}

#[trace("FR-292-AC-7")]
#[test]
fn tc_2815_007_a_document_that_a_reader_refuses_for_its_causes() {
    let found = session(&[Sent::Reading(true), Sent::Close, Sent::Fault("late")]);
    let written: Value = serde_json::from_slice(&result(found).bytes().unwrap()).unwrap();
    assert_eq!(written["record"], "numbered-reading-event/v1");
    assert_eq!(written["faults"], json!(["late"]));
    let pass = session(&[Sent::Reading(true), Sent::Close]);
    let pass: Value = serde_json::from_slice(&result(pass).bytes().unwrap()).unwrap();
    let changed = |document: &Value, member: &str, value: Value| {
        let mut document = document.clone();
        document[member] = value;
        read_result(&CONTRACTS, document.to_string().as_bytes()).map(|_| ())
    };
    assert!(changed(&written, "faults", json!(["sleepy"])).is_err());
    assert!(changed(&written, "faults", json!(["limit", "late"])).is_err());
    assert!(changed(&written, "record", json!("numbered-sink-event/v1")).is_err());
    assert!(changed(&pass, "faults", json!(["late"])).is_err());
    assert!(changed(&pass, "watched", json!({ "count": 0, "unclassified": 1 })).is_err());
    // One window, one reading and one cause are three lines.
    let lines = |count: u64| json!({ "count": count, "digest": written["lines"]["digest"] });
    assert!(changed(&written, "lines", lines(2)).is_err());
    assert!(changed(&written, "lines", lines(3)).is_ok());
    // The control.
    // The second cause took a line of its own.
    let mut both = written.clone();
    both["lines"] = lines(4);
    assert!(changed(&both, "faults", json!(["late", "limit"])).is_ok());
}

/// A session over these events that is asked to end at the minute `end`.
fn session_until(sent: &[Sent], end: &str) -> Findings {
    let mut plan = reading_plan(&READING_EXAMPLES[0]);
    plan.asked = Some(period(("2026-03-02T08:00:00Z", end)));
    run(plan, &stream(sent), &mut |_| Judgement::Holds).findings
}

#[trace("FR-292-AC-13")]
#[test]
fn tc_2815_013_the_faults_after_the_close_that_ends_a_period_are_of_the_session() {
    let (start, end) = (moment("2026-03-02T08:00:00Z"), "2026-03-02T08:02:00Z");
    let ended = [Sent::Reading(true), Sent::Close];
    let followed_by = |rest: &[Sent]| session_until(&[&ended[..], rest].concat(), end);

    let clean = followed_by(&[Sent::Reading(true), Sent::Close]);
    assert_eq!(clean.outcome, SessionOutcome::Pass);
    assert_eq!(clean.covered_until, moment(end));
    assert_eq!((clean.windows, clean.followed.lines.count), (1, 2));

    let faulty = followed_by(&[Sent::Fault("late"), Sent::Reading(true), Sent::Close]);
    assert_eq!(faulty.outcome, SessionOutcome::Incomplete);
    assert_eq!(faulty.reasons, [Reason::StreamCut].into());
    assert_eq!(causes(&faulty), ["late"]);
    assert_eq!(faulty.covered_until, start);
    assert_eq!((faulty.windows, faulty.followed.lines.count), (1, 3));

    let lost = followed_by(&[Sent::Lost, Sent::Reading(true), Sent::Close]);
    assert_eq!(lost.outcome, SessionOutcome::Incomplete);
    assert_eq!(lost.reasons, [Reason::SequenceGap].into());
    let gaps: Vec<_> = lost.gaps.ranges.iter().map(|g| (g.first, g.last)).collect();
    assert_eq!(gaps, [(3, 3)]);
    assert_eq!(lost.covered_until, start);
}
