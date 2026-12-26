// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Bounded proofs of the ordering, closure and elapsed-time rules of FR-280.

use ix_trace_rs::trace;
use time::{Duration, OffsetDateTime, Time};

use super::{
    Fault, Moment, Period, Series, Standing, fault, newest_by_period, newest_by_timestamp,
};

fn at_second(second: u8) -> Moment {
    let time = Time::from_hms(0, 0, second).expect("the harness bounds seconds to 0–7");
    Moment::for_proof(OffsetDateTime::UNIX_EPOCH.replace_time(time))
}

fn session(start: u8, end: u8, recorded: u8) -> Standing {
    Standing {
        recorded: Some(at_second(recorded)),
        period: Some(Period {
            start: at_second(start),
            end: at_second(end),
        }),
        accepted: true,
        supports: true,
        ..Standing::default()
    }
}

/// Bound: three pairs of valid periods over seconds 0 and 1 from the Unix epoch,
/// each tested in either input order. The pairs isolate each period tie-breaker.
#[trace("FR-280-AC-26")]
#[kani::proof]
#[kani::unwind(6)]
fn both_newest_sessions_are_independent_of_input_order() {
    let case: u8 = kani::any();
    kani::assume(case < 3);
    // Each row holds (start, end, recorded) and the expected timestamp winner.
    // By period the right session wins in all rows, on end, start and record in turn.
    let (left, right, right_newer) = match case {
        0 => ([0, 0, 1], [0, 1, 0], false),
        1 => ([0, 1, 1], [1, 1, 0], false),
        _ => ([0, 1, 0], [0, 1, 1], true),
    };
    let reversed: bool = kani::any();
    let ordered = if reversed {
        [right, left]
    } else {
        [left, right]
    };
    let sessions = ordered.map(|[start, end, recorded]| session(start, end, recorded));
    assert_eq!(newest_by_period(&sessions), Some(usize::from(!reversed)));
    assert_eq!(
        newest_by_timestamp(&sessions),
        Some(usize::from(right_newer ^ reversed))
    );

    kani::cover!(case == 0 && !reversed);
    kani::cover!(case == 0 && reversed);
    kani::cover!(case == 1);
    kani::cover!(case == 2);
}

/// Bound: one violation and one accepted passing session, with ends in seconds
/// 0–7. The violation may have a document or only its recorded time, and a
/// validated closing may be present or absent.
#[trace("FR-280-AC-18", "FR-280-AC-19")]
#[kani::proof]
fn a_violation_needs_a_closing_and_a_strictly_later_pass() {
    let violation_end = kani::any::<u8>() & 7;
    let pass_end = kani::any::<u8>() & 7;
    let closed: bool = kani::any();
    let document_missing: bool = kani::any();

    let mut violation = session(0, violation_end, violation_end);
    violation.violation = true;
    violation.closed = closed;
    violation.supports = false;
    violation.document_missing = document_missing;
    if document_missing {
        violation.period = None;
        violation.accepted = false;
    }
    let sessions = [violation, session(0, pass_end, pass_end)];
    let series = Series {
        by_period: newest_by_period(&sessions),
        by_timestamp: newest_by_timestamp(&sessions),
        ..Series::default()
    };
    let violation = fault(&sessions, &series, 0, &sessions[0]);
    let pass = fault(&sessions, &series, 1, &sessions[1]);
    let expected = match (closed, pass_end > violation_end) {
        (false, _) => Some(Fault::OpenViolation),
        (true, false) => Some(Fault::NoLaterPass),
        (true, true) => None,
    };
    assert_eq!(violation, expected);
    assert_eq!(pass, None);

    kani::cover!(!closed && pass_end > violation_end && violation == Some(Fault::OpenViolation));
    kani::cover!(closed && pass_end == violation_end && violation == Some(Fault::NoLaterPass));
    kani::cover!(closed && document_missing && pass_end > violation_end && violation.is_none());
}

/// Bound: end offsets of ±600 seconds at nanosecond precision around a fixed
/// record time. The documented period end and record may each be absent.
#[trace("FR-280-AC-26")]
#[kani::proof]
fn only_a_period_end_more_than_300_seconds_ahead_is_ahead() {
    let nanos = kani::any::<i64>();
    kani::assume((-600_000_000_000..=600_000_000_000).contains(&nanos));
    let has_period: bool = kani::any();
    let has_record: bool = kani::any();
    let epoch = OffsetDateTime::UNIX_EPOCH;
    let session = Standing {
        recorded: has_record.then(|| Moment::for_proof(epoch)),
        period: has_period.then(|| Period {
            start: Moment::for_proof(epoch - Duration::seconds(600)),
            end: Moment::for_proof(epoch + Duration::nanoseconds(nanos)),
        }),
        ..Standing::default()
    };
    let ahead = session.is_ahead();
    assert_eq!(ahead, has_period && has_record && nanos > 300_000_000_000);

    kani::cover!(has_period && has_record && nanos == 300_000_000_000 && !ahead);
    kani::cover!(has_period && has_record && nanos == 300_000_000_001 && ahead);
    kani::cover!(has_period && !has_record && nanos > 300_000_000_000 && !ahead);
}
