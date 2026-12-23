// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The session rules of FR-280 and FR-061 over streams of numbered events.

#![allow(
    clippy::panic,
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use std::collections::BTreeSet;

use agent_ix_monitoring_contracts::{EXAMPLES, Example};
use ix_trace_rs::trace;
use quoin_evidence::monitoring::{
    Counts, End, EventSchema, GapRange, Judgement, LARGEST, LISTED, Limit, LimitNote, Limits, Line,
    Plan, Reason, Refusal, Session, SessionOutcome, Violation, Window,
};
use serde_json::{Value, json};

use crate::monitoring_support::{
    CONTRACTS, Ran, Stream, assert_expected, example, moment, period, plan, replay, result, run,
};

fn holds(_: &Window<'_>) -> Judgement {
    Judgement::Holds
}

fn violated(_: &Window<'_>) -> Judgement {
    Judgement::Violated { position: Some(0) }
}

fn reasons(ran: &Ran) -> Vec<&'static str> {
    ran.findings
        .reasons
        .iter()
        .map(|reason| reason.as_str())
        .collect()
}

#[trace("FR-280-AC-2")]
#[test]
fn tc_1555_010_every_example_stream_gives_what_it_has_to_report() {
    for example in EXAMPLES {
        assert_expected(example, &replay(plan(example), example).findings);
    }
}

#[trace("FR-280-AC-2")]
#[test]
fn tc_1555_011_a_window_goes_to_the_monitor_as_its_events_its_close_and_the_end_line() {
    let complete = example("complete");
    let observations: Vec<Value> = complete
        .stream
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap()["observation"].clone())
        .collect();
    let mut logs = Vec::new();
    run(plan(complete), complete.stream, &mut |window| {
        assert_eq!(window.log().lines().count(), window.log_lines());
        logs.push(window.log());
        Judgement::Holds
    });
    assert_eq!(logs.len(), 2);
    for (log, observations) in logs.iter().zip(observations.chunks(3)) {
        let lines: Vec<Value> = log
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        let expected: Vec<Value> = observations
            .iter()
            .enumerate()
            .map(|(stamp, observation)| {
                json!({ "observation": observation, "stamp": stamp.to_string() })
            })
            .chain([json!({ "end": true })])
            .collect();
        assert_eq!(lines, expected);
    }
}

/// With a period asked for, no single event can go missing without a trace.
#[trace("FR-280-AC-4")]
#[test]
fn tc_1555_012_no_stream_that_lost_one_event_claims_anything() {
    for name in ["complete", "empty-window", "confirmed-empty"] {
        let whole = example(name);
        let asked = Example {
            asked: Some(whole.expected.period),
            ..*whole
        };
        let lines: Vec<&str> = whole.stream.lines().collect();
        assert_eq!(
            reasons(&run(plan(&asked), whole.stream, &mut holds)),
            whole.expected.reasons
        );
        for lost in 0..lines.len() {
            let mut rest = lines.clone();
            rest.remove(lost);
            let ran = run(plan(&asked), &rest.join("\n"), &mut holds);
            assert_eq!(
                ran.findings.outcome,
                SessionOutcome::Incomplete,
                "{name} without line {lost}"
            );
        }
    }
}

#[trace("FR-280-AC-4")]
#[test]
fn tc_1555_013_a_window_that_is_not_decided_is_not_covered() {
    let complete = example("complete");
    let outside = |position| Judgement::Violated {
        position: Some(position),
    };
    for (judgement, reason, limit) in [
        (Judgement::Undecided(None), "verdict_undecided", None),
        (
            Judgement::Undecided(Some(Limit::RunTime)),
            "verdict_undecided",
            Some(Limit::RunTime),
        ),
        (Judgement::Failed, "monitor_failed", None),
        // The log of the window has the stamps 0 to 2.
        (outside(3), "monitor_failed", None),
        (outside(u64::MAX), "monitor_failed", None),
    ] {
        let ran = run(plan(complete), complete.stream, &mut |window| {
            if window.sequence() == 46 {
                judgement
            } else {
                Judgement::Holds
            }
        });
        assert_eq!(ran.findings.outcome, SessionOutcome::Incomplete);
        assert_eq!(reasons(&ran), [reason], "{judgement:?}");
        assert_eq!(
            ran.findings.covered_until,
            moment("2026-03-02T08:05:00+01:00")
        );
        let noted: Vec<LimitNote> = limit
            .into_iter()
            .map(|limit| LimitNote {
                limit,
                times: 1,
                first: 46,
            })
            .collect();
        assert_eq!(ran.findings.limits, noted);
    }
}

#[trace("FR-280-AC-5")]
#[test]
fn tc_1555_014_a_violation_in_the_first_of_three_windows_decides_the_session() {
    let mut stream = Stream::new();
    stream.access().close().access().close().access().close();
    let first_violated = &mut |window: &Window<'_>| {
        if window.sequence() == 3 {
            Judgement::Violated { position: Some(0) }
        } else {
            Judgement::Holds
        }
    };
    let ran = run(Stream::plan(), &stream.text(), first_violated);
    let violation = Violation {
        window_sequence: 3,
        event_sequence: 1,
    };
    assert_eq!(ran.judged, [3, 6, 9]);
    assert_eq!(ran.findings.outcome, SessionOutcome::Violation);
    assert_eq!(reasons(&ran), ["rule_violated"]);
    assert_eq!(ran.findings.violations.positions, [violation]);
    // It is known with the close of its window, before the next event.
    let known: Vec<usize> = (0..ran.steps.len())
        .filter(|line| ran.steps[*line].violation.is_some())
        .collect();
    assert_eq!(known, [2]);
    assert_eq!(ran.steps[2].violation, Some(violation));

    let mut stream = Stream::new();
    stream
        .access()
        .close()
        .access()
        .lose()
        .close()
        .access()
        .close();
    let ran = run(Stream::plan(), &stream.text(), first_violated);
    assert_eq!(ran.findings.outcome, SessionOutcome::Violation);
    assert_eq!(reasons(&ran), ["rule_violated", "sequence_gap"]);
}

#[trace("FR-280-AC-5")]
#[test]
fn tc_1555_015_a_violation_without_a_position_is_at_the_window_close() {
    let complete = example("complete");
    let ran = run(plan(complete), complete.stream, &mut |_| {
        Judgement::Violated { position: None }
    });
    let at: Vec<_> = ran
        .findings
        .violations
        .positions
        .iter()
        .map(|at| (at.window_sequence, at.event_sequence))
        .collect();
    assert_eq!(at, [(43, 43), (46, 46)]);
}

#[trace("FR-280-AC-7")]
#[test]
fn tc_1555_016_a_changed_rule_ends_the_verdicts_and_the_claim() {
    let mut stream = Stream::new();
    stream.access().close().access().close().access().close();
    let ran = run(Stream::plan(), &stream.text(), &mut |window| {
        if window.sequence() == 6 {
            Judgement::RuleChanged
        } else {
            Judgement::Holds
        }
    });
    assert_eq!(ran.judged, [3, 6], "no window is run after the change");
    assert_eq!(ran.findings.outcome, SessionOutcome::Incomplete);
    assert_eq!(reasons(&ran), ["rule_changed"]);
    // The rest of a file still counts.
    assert_eq!(ran.findings.windows, 3);
    assert_eq!(ran.findings.events.seen, 6);

    // A change that is seen only when the session ends.
    let mut session = Session::new(&CONTRACTS, Stream::plan());
    for line in stream.text().lines() {
        session.line(Line::Bytes(line.as_bytes()), &mut holds);
    }
    assert!(!session.has_changed_rule());
    session.rule_changed();
    assert!(session.has_changed_rule());
    let findings = session.finish(&moment("2026-03-02T09:00:00Z"));
    assert_eq!(findings.outcome, SessionOutcome::Incomplete);
    assert_eq!(findings.reasons, BTreeSet::from([Reason::RuleChanged]));
}

#[trace("FR-280-AC-9")]
#[test]
fn tc_1555_017_a_close_before_its_opening_is_judged_but_covers_nothing() {
    let example = example("close-before-opened");
    let ran = run(plan(example), example.stream, &mut |window| {
        if window.sequence() == 46 {
            Judgement::Violated { position: Some(0) }
        } else {
            Judgement::Holds
        }
    });
    assert_eq!(ran.judged, [43, 46]);
    assert_eq!(ran.findings.outcome, SessionOutcome::Violation);
    assert_eq!(reasons(&ran), ["rule_violated", "window_mismatch"]);
    assert_eq!(
        ran.findings.covered_until,
        moment("2026-03-02T08:05:00+01:00")
    );

    // The one window of a session: the period does not end before it starts.
    let mut stream = Stream::new();
    stream
        .access()
        .close()
        .change("/window/opened", json!("2026-03-02T10:00:00Z"));
    let ran = run(Stream::plan(), &stream.text(), &mut holds);
    // No window reaches the end of that period either.
    assert_eq!(reasons(&ran), ["window_mismatch", "stream_cut"]);
    let opened = moment("2026-03-02T10:00:00Z");
    assert_eq!(ran.findings.period.start, opened);
    assert_eq!(ran.findings.period.end, opened);
    assert_eq!(ran.findings.covered_until, opened);
}

#[trace("FR-280-AC-10")]
#[test]
fn tc_1555_018_the_limits_of_a_session_are_those_of_the_requirement() {
    assert_eq!(
        Limits::default(),
        Limits {
            line_bytes: 65_536,
            window_events: 1_000,
            session_lines: 1_000_000,
        }
    );
}

#[trace("FR-280-AC-10")]
#[test]
fn tc_1555_019_a_line_over_the_limit_is_refused_and_one_at_it_is_not() {
    let limit = Limits::default().line_bytes;
    let complete = example("complete");
    for (length, reason) in [
        (limit, vec![]),
        (limit + 1, vec!["sequence_gap", "event_refused"]),
    ] {
        let mut lines: Vec<String> = complete.stream.lines().map(str::to_owned).collect();
        let padding = length - lines[1].len();
        lines[1].push_str(&" ".repeat(padding));
        assert_eq!(lines[1].len(), length);
        let ran = run(plan(complete), &lines.join("\n"), &mut holds);
        assert_eq!(reasons(&ran), reason);
        let noted: Vec<_> = ran
            .findings
            .limits
            .iter()
            .map(|note| (note.limit, note.times, note.first))
            .collect();
        let expected: &[_] = if reason.is_empty() {
            &[]
        } else {
            &[(Limit::LineLength, 1, 2)]
        };
        assert_eq!(noted, expected);
    }

    // The reader says so for a line that it did not keep.
    let mut session = Session::new(&CONTRACTS, plan(complete));
    let step = session.line(Line::TooLong, &mut holds);
    assert_eq!(
        step.refused.map(|refused| refused.refusal),
        Some(Refusal::TooLong)
    );
}

#[trace("FR-280-AC-10")]
#[test]
fn tc_1555_020_a_window_over_the_limit_of_events_is_not_run_and_one_at_it_is() {
    let mut stream = Stream::new();
    stream.access().access().close();
    for (window_events, judged, reason) in
        [(4, vec![5], vec![]), (3, vec![], vec!["verdict_undecided"])]
    {
        let mut plan = Stream::plan();
        plan.limits.window_events = window_events;
        let mut log_lines = Vec::new();
        let ran = run(plan, &stream.text(), &mut |window| {
            log_lines.push(window.log_lines());
            Judgement::Holds
        });
        assert_eq!(ran.judged, judged);
        assert_eq!(reasons(&ran), reason);
        if judged.is_empty() {
            assert_eq!(
                ran.findings.limits,
                [LimitNote {
                    limit: Limit::WindowEvents,
                    times: 1,
                    first: 5
                }]
            );
            assert_eq!(ran.findings.events.seen, 4, "its events are counted");
        } else {
            assert_eq!(ran.findings.limits, []);
            assert_eq!(log_lines, [6], "the whole window goes to the monitor");
        }
    }
}

/// The events kept for a large window are not those of the window after it.
#[trace("FR-280-AC-10")]
#[test]
fn tc_1555_021_a_window_after_one_over_the_limit_is_run_on_its_own_events() {
    let mut stream = Stream::new();
    stream.access().access().close().access().close();
    let mut plan = Stream::plan();
    plan.limits.window_events = 3;
    let mut log_lines = Vec::new();
    let ran = run(plan, &stream.text(), &mut |window| {
        log_lines.push(window.log_lines());
        Judgement::Violated { position: Some(0) }
    });
    assert_eq!(ran.judged, [8]);
    assert_eq!(log_lines, [4]);
    assert_eq!(reasons(&ran), ["rule_violated", "verdict_undecided"]);
    assert_eq!(ran.findings.violations.positions[0].event_sequence, 6);
}

#[trace("FR-280-AC-10")]
#[test]
fn tc_1555_022_a_session_ends_at_the_limit_of_lines() {
    let complete = example("complete");
    for (session_lines, reason, end) in [
        (6, vec![], None),
        (
            5,
            vec!["stream_cut", "verdict_undecided"],
            Some(End::LineLimit),
        ),
        // Whole windows alone would look complete.
        (3, vec!["verdict_undecided"], Some(End::LineLimit)),
    ] {
        let mut plan = plan(complete);
        plan.limits.session_lines = session_lines;
        let ran = run(plan, complete.stream, &mut holds);
        assert_eq!(reasons(&ran), reason, "{session_lines}");
        assert_eq!(ran.steps.iter().find_map(|step| step.end), end);
        let noted = ran.findings.limits.first().map(|note| note.first);
        assert_eq!(noted, end.map(|_| session_lines + 1));
    }
}

#[trace("FR-280-AC-11")]
#[test]
fn tc_1555_023_a_session_ends_at_the_close_that_reaches_the_period() {
    let example = example("violation-after-period-asked");
    let ran = replay(plan(example), example);
    assert_eq!(ran.steps[2].end, Some(End::PeriodReached));
    assert_eq!(ran.findings.outcome, SessionOutcome::Pass);

    // What follows changes nothing, whatever it is.
    let kept: Vec<&str> = example.stream.lines().take(3).collect();
    let only = run(plan(example), &kept.join("\n"), &mut holds);
    let more = format!("{}\nno event\n{}", example.stream.trim_end(), kept[0]);
    let ran = run(plan(example), &more, &mut holds);
    assert_eq!(ran.judged, [43]);
    assert_eq!(ran.findings, only.findings);

    // Without a period every line belongs to the session.
    let mut unasked = plan(example);
    unasked.asked = None;
    assert!(
        run(unasked, example.stream, &mut holds)
            .steps
            .iter()
            .all(|step| step.end.is_none())
    );
}

/// An empty stream did not break off: only the window is missing.
#[trace("FR-280-AC-4")]
#[test]
fn tc_1555_029_a_session_without_an_event_gives_one_reason() {
    for asked in [None, Some(("2026-03-02T08:00:00Z", "2026-03-02T08:10:00Z"))] {
        let mut plan = Stream::plan();
        plan.asked = asked.map(period);
        let ran = run(plan, "", &mut holds);
        assert_eq!(ran.findings.outcome, SessionOutcome::Incomplete);
        assert_eq!(reasons(&ran), ["no_window"]);
    }
}

/// A strict reader refuses the escape wherever it stands, also in a member that
/// the schema would refuse later.
#[trace("FR-280-AC-4")]
#[test]
fn tc_1555_036_an_unpaired_surrogate_in_any_member_is_a_damaged_line() {
    let mut stream = Stream::new();
    let line = stream.access().text().lines().next().unwrap().to_owned();
    let mut texts: Vec<String> = Vec::new();
    for value in ["\"ward-records\"", "\"2026-03-02T08:00:00Z\""] {
        assert!(line.contains(value));
        texts.push(line.replacen(value, "\"\\ud800\"", 1));
        texts.push(line.replacen(value, "\"\\udc00\"", 1));
    }
    // In a member that the schema does not know, in a name, and in a member of
    // the observation.
    texts.push(line.replacen('{', "{\"other\":\"\\ud800x\",", 1));
    texts.push(line.replacen('{', "{\"\\ud800\":1,", 1));
    texts.push(line.replacen(
        "\"observation\":{",
        "\"observation\":{\"other\":\"\\ud800\",",
        1,
    ));
    for text in texts {
        assert_ne!(text, line);
        let ran = run(Stream::plan(), &text, &mut holds);
        assert_eq!(ran.steps[0].refused.unwrap().refusal, Refusal::Damaged);
        assert_eq!(reasons(&ran), ["event_refused", "no_window"]);
    }
}

#[trace("FR-280-AC-4")]
#[test]
fn tc_1555_037_a_refused_close_cuts_the_stream_only_after_an_event() {
    let unasked = || Plan {
        asked: None,
        ..Stream::plan()
    };
    let refused = |stream: &mut Stream| {
        stream
            .close()
            .change("/time", json!("2026-02-30T08:00:00Z"));
    };

    let mut alone = Stream::new();
    refused(&mut alone);
    let ran = run(unasked(), &alone.text(), &mut holds);
    assert_eq!(reasons(&ran), ["event_refused", "no_window"]);

    let mut first = Stream::new();
    refused(&mut first);
    let ran = run(unasked(), &first.access().close().text(), &mut holds);
    assert_eq!(reasons(&ran), ["event_refused"]);
    assert_eq!(ran.findings.gaps.count, 0);

    let mut after = Stream::new();
    refused(after.access());
    let ran = run(unasked(), &after.text(), &mut holds);
    assert_eq!(reasons(&ran), ["event_refused", "stream_cut", "no_window"]);
}

#[trace("FR-280-AC-4")]
#[test]
fn tc_1555_038_the_last_line_break_makes_no_empty_line_and_an_empty_line_is_damaged() {
    let mut stream = Stream::new();
    let text = stream.access().close().text();
    assert!(text.ends_with('\n'));
    let plan = || Plan {
        asked: None,
        ..Stream::plan()
    };
    let ran = run(plan(), &text, &mut holds);
    assert_eq!(ran.findings.outcome, SessionOutcome::Pass);
    let ran = run(plan(), &format!("{text}\n"), &mut holds);
    assert_eq!(reasons(&ran), ["event_refused"]);
}

#[trace("FR-280-AC-15")]
#[test]
fn tc_1555_024_a_session_that_joins_begins_after_the_next_close() {
    let complete = example("complete");
    let text = format!("damaged\n{}", complete.stream);
    let mut joining = plan(complete);
    joining.join = true;
    let ran = run(joining.clone(), &text, &mut holds);
    assert_eq!(ran.judged, [46]);
    assert_eq!(ran.findings.outcome, SessionOutcome::Pass);
    assert_eq!(ran.findings.windows, 1);
    assert_eq!(
        ran.findings.events,
        Counts {
            expected: 2,
            seen: 2
        }
    );
    assert_eq!(
        ran.findings.period.start,
        moment("2026-03-02T08:05:00+01:00")
    );

    // The event after the close is lost: the count of the next close shows it.
    let mut lines: Vec<&str> = complete.stream.lines().collect();
    lines.remove(3);
    let ran = run(joining, &lines.join("\n"), &mut holds);
    assert_eq!(ran.findings.outcome, SessionOutcome::Incomplete);
    assert_eq!(
        ran.findings.gaps.ranges,
        [GapRange {
            first: 44,
            last: 44
        }]
    );

    let ran = run(plan(complete), &text, &mut holds);
    assert_eq!(ran.judged, [43, 46]);
    assert_eq!(reasons(&ran), ["event_refused"]);
}

#[trace("FR-280-AC-2", "FR-280-AC-68")]
#[test]
fn tc_1555_025_only_an_event_with_the_same_members_is_a_duplicate() {
    let complete = example("complete");
    let lines: Vec<&str> = complete.stream.lines().collect();
    let same = lines[0].to_owned();
    let respelled = same.replace("08:01:12.250+01:00", "07:01:12.25Z");
    let changed = same.replace("08:01:12.250+01:00", "08:01:12.251+01:00");
    assert!(respelled != same && changed != same);
    let conflict = vec!["sequence_conflict"];
    for (copy, reason) in [
        (same, vec![]),
        // The same instant, and not the same event.
        (respelled, conflict.clone()),
        (changed, conflict),
    ] {
        let text = format!("{}\n{copy}\n{}", lines[0], lines[1..].join("\n"));
        let ran = run(plan(complete), &text, &mut holds);
        assert_eq!(reasons(&ran), reason, "{copy}");
        assert_eq!(ran.findings.events.seen, 4);
    }
}

/// The event 1 is in no window: the first close states two events, 3 and 4.
#[trace("FR-280-AC-68")]
#[test]
fn tc_2566_011_an_event_in_no_range_leaves_the_window_after_it_uncovered() {
    let with_event = |has_event: bool| {
        let mut stream = Stream::new();
        stream.access().access().close();
        let mut lines: Vec<Value> = stream
            .text()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        lines[4]["window"]["events"] = json!(2);
        lines[4]["window"]["accesses"] = json!(1);
        // 2 is lost, so nothing shows that the window began earlier.
        lines.remove(1);
        if !has_event {
            lines.remove(0);
        }
        lines
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("\n")
    };
    let plan = || Plan {
        asked: None,
        ..Stream::plan()
    };
    let control = run(plan(), &with_event(false), &mut holds);
    assert_eq!(control.findings.outcome, SessionOutcome::Pass);
    let ran = run(plan(), &with_event(true), &mut holds);
    assert_eq!(ran.judged, [5], "the window itself is whole");
    assert_eq!(reasons(&ran), ["sequence_gap", "window_mismatch"]);
    assert_eq!(ran.findings.covered_until, ran.findings.period.start);
}

/// The window is not run for the first reason, and too large all the same.
#[trace("FR-280-AC-68")]
#[test]
fn tc_2566_012_a_window_over_the_limit_says_so_beside_every_other_reason() {
    let mut plan = Stream::plan();
    plan.limits.window_events = 3;
    let mut lost = Stream::new();
    lost.access().access().lose().close();
    let ran = run(plan.clone(), &lost.text(), &mut holds);
    assert_eq!(reasons(&ran), ["sequence_gap", "verdict_undecided"]);
    let noted = [LimitNote {
        limit: Limit::WindowEvents,
        times: 1,
        first: 6,
    }];
    assert_eq!(ran.findings.limits, noted);

    let mut changed = Stream::new();
    changed.access().close().access().access().close();
    let ran = run(plan, &changed.text(), &mut |_| Judgement::RuleChanged);
    assert_eq!(ran.judged, [3]);
    assert_eq!(reasons(&ran), ["verdict_undecided", "rule_changed"]);
}

#[trace("FR-280-AC-8")]
#[test]
fn tc_1555_026_a_refused_line_is_named_by_its_number_and_a_closed_reason() {
    let complete = example("complete");
    let access = complete.stream.lines().next().unwrap();
    let close = complete.stream.lines().nth(2).unwrap();
    let with = |line: &str, from: &str, to: &str| {
        let changed = line.replace(from, to);
        assert_ne!(changed, line, "{from}");
        changed.into_bytes()
    };
    let cases: Vec<(Vec<u8>, Refusal)> = vec![
        (Vec::new(), Refusal::Damaged),
        (
            access.as_bytes()[..access.len() - 9].to_vec(),
            Refusal::Damaged,
        ),
        ([access.as_bytes(), b"{}"].concat(), Refusal::Damaged),
        (
            with(access, "\"sequence\":41", "\"sequence\":7,\"sequence\":41"),
            Refusal::Damaged,
        ),
        (
            with(access, "\"text\":\"u1\"", "\"text\":\"u9\",\"text\":\"u1\""),
            Refusal::Damaged,
        ),
        (
            [&b"\"\xff"[..], access.as_bytes()].concat(),
            Refusal::NotText,
        ),
        (b"{}".to_vec(), Refusal::AgainstSchema(EventSchema::Access)),
        (
            with(access, "\"0\"", "\"3\""),
            Refusal::AgainstSchema(EventSchema::Access),
        ),
        (
            with(access, "+01:00", ""),
            Refusal::AgainstSchema(EventSchema::Access),
        ),
        (with(access, ":41,", ":41.0,"), Refusal::NotWhole),
        (with(access, ":41,", ":4.1e1,"), Refusal::NotWhole),
        (
            with(close, "\"events\":2", "\"events\":2.0"),
            Refusal::NotWhole,
        ),
        (
            with(close, "\"accesses\":1", "\"accesses\":-0"),
            Refusal::NotWhole,
        ),
        (
            with(
                access,
                "2026-03-02T08:01:12.250+01:00",
                "2026-03-02T23:59:60Z",
            ),
            Refusal::NoSuchTime,
        ),
        (
            with(access, "2026-03-02", "2026-02-30"),
            Refusal::NoSuchTime,
        ),
        (
            with(close, "2026-03-02T08:00:00", "2026-02-30T08:00:00"),
            Refusal::NoSuchTime,
        ),
        (
            with(access, "ward-records", "ward-other"),
            Refusal::OtherSource,
        ),
    ];
    for (line, refusal) in cases {
        let mut session = Session::new(&CONTRACTS, plan(complete));
        session.line(Line::Bytes(b"no event"), &mut holds);
        let step = session.line(Line::Bytes(&line), &mut holds);
        let refused = step
            .refused
            .unwrap_or_else(|| panic!("accepted {}", String::from_utf8_lossy(&line)));
        assert_eq!(
            (refused.line, refused.refusal),
            (2, refusal),
            "{}",
            String::from_utf8_lossy(&line)
        );
        for content in ["u1", "r1", "read", "health", "ward"] {
            assert!(!refusal.to_string().contains(content), "{refusal}");
        }
        let findings = session.finish(&moment("2026-03-02T09:00:00Z"));
        assert!(findings.reasons.contains(&Reason::EventRefused));
        assert_eq!(findings.windows, 0);
    }
}

#[trace("FR-280-AC-2")]
#[test]
fn tc_1555_027_the_lists_hold_the_first_hundred_entries_and_the_counts_all() {
    let mut stream = Stream::new();
    // The first number of the session is 1, which only the first close shows.
    stream.lose();
    for _ in 0..=LISTED {
        stream.access().close().lose();
    }
    stream.close();
    let ran = run(Stream::plan(), &stream.text(), &mut violated);
    let gaps = &ran.findings.gaps;
    assert_eq!(gaps.count, 102);
    assert_eq!(gaps.ranges.len(), LISTED);
    assert_eq!(gaps.ranges[0], GapRange { first: 1, last: 1 });
    assert_eq!(gaps.ranges[1], GapRange { first: 5, last: 5 });
    assert!(
        gaps.ranges
            .windows(2)
            .all(|pair| pair[0].last < pair[1].first)
    );

    let mut stream = Stream::new();
    for _ in 0..=LISTED {
        stream.access().close();
    }
    let ran = run(Stream::plan(), &stream.text(), &mut violated);
    assert_eq!(ran.findings.violations.count, 101);
    assert_eq!(ran.findings.violations.positions.len(), LISTED);
    assert_eq!(ran.findings.violations.positions[0].window_sequence, 3);
}

#[trace("FR-280-AC-2")]
#[test]
fn tc_1555_028_a_count_stops_at_the_largest_number_of_the_result() {
    let mut stream = Stream::new();
    for _ in 0..2 {
        stream
            .access()
            .close()
            .change("/window/accesses", json!(LARGEST));
    }
    let ran = run(Stream::plan(), &stream.text(), &mut holds);
    assert_eq!(ran.judged, [] as [u64; 0]);
    assert_eq!(reasons(&ran), ["window_mismatch"]);
    assert_eq!(
        ran.findings.subjects,
        Counts {
            expected: LARGEST,
            seen: 2
        }
    );
    let document = result(ran.findings);
    let bytes = document.bytes().unwrap();
    assert_eq!(
        quoin_evidence::monitoring::read_result(&CONTRACTS, &bytes),
        Ok(document)
    );
}
