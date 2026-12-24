// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The outcome of a session over generated streams, against the model.

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::trace;
use proptest::prelude::*;
use proptest::strategy::ValueTree as _;
use proptest::test_runner::{TestCaseResult, TestRunner};

use super::cases::{self, ENDED};
use super::drive::{moment, outcome, run};
use super::model::{
    self, Bad, Change, Decided, EVENT_LIMIT, Event, Input, Kind, Line, Outcome, Reason, Verdict,
};

const CASES: u32 = 4_096;

/// What the implementation has to report for `input`.
fn agrees(input: &Input) -> TestCaseResult {
    let expected = model::session(input);
    let ran = run(input);
    let found = ran.findings;
    prop_assert_eq!(outcome(found.outcome), expected.outcome);
    let reasons: BTreeSet<&str> = found.reasons.iter().map(|r| r.as_str()).collect();
    let wanted: BTreeSet<&str> = expected.reasons.iter().map(|r| r.as_str()).collect();
    prop_assert_eq!(reasons, wanted);
    prop_assert_eq!(&found.period.start, &moment(expected.period.0));
    prop_assert_eq!(&found.period.end, &moment(expected.period.1));
    prop_assert_eq!(&found.covered_until, &moment(expected.covered_until));
    prop_assert_eq!(found.windows, expected.windows);
    prop_assert_eq!((found.events.expected, found.events.seen), expected.events);
    prop_assert_eq!(
        (found.subjects.expected, found.subjects.seen),
        expected.subjects
    );
    let gaps: Vec<_> = found
        .gaps
        .ranges
        .iter()
        .map(|g| (g.first, g.last))
        .collect();
    prop_assert_eq!(found.gaps.count, gaps.len() as u64);
    prop_assert_eq!(gaps, expected.gaps);
    let violations: Vec<_> = found
        .violations
        .positions
        .iter()
        .map(|at| (at.window_sequence, at.event_sequence))
        .collect();
    prop_assert_eq!(found.violations.count, violations.len() as u64);
    prop_assert_eq!(violations, expected.violations);
    prop_assert_eq!(ran.runs, expected.runs);

    let followed = found.followed;
    let span = followed
        .span
        .map(|span| ((span.first, span.last), span.opened, span.closed));
    let wanted = expected
        .span
        .map(|(numbers, (opened, closed))| (numbers, moment(opened), moment(closed)));
    prop_assert_eq!(span, wanted);
    let watched = followed.watched;
    prop_assert_eq!((watched.count, watched.unclassified), expected.watched);
    let wanted = expected
        .watched_between
        .map(|(first, last)| (moment(first), moment(last)));
    prop_assert_eq!(watched.first.zip(watched.last), wanted);
    prop_assert_eq!(followed.lines.count, expected.lines);
    prop_assert!(followed.ended);
    Ok(())
}

/// One thing that goes wrong with a stream. Each index is taken modulo the length.
#[derive(Clone, Copy, Debug)]
enum Fault {
    Lose(usize),
    CutFrom(usize),
    /// Send the line again, so many places later.
    Repeat(usize, usize),
    /// The same number with other content, so many places later.
    Conflict(usize, usize),
    /// The same event with its time in another offset, so many places later.
    OtherOffset(usize, usize),
    SwapWithNext(usize),
    Damage(usize, Bad),
    Insert(usize, Bad),
    /// Every number from here on is higher.
    Jump(usize, u64),
    /// The clock of one event is off.
    Clock(usize, i64),
    /// A close states another `opened`, another number of events or accesses.
    Opened(usize, i64),
    Events(usize, i64),
    Accesses(usize, i64),
    /// An access is about something else.
    Category(usize, u8),
    /// A close states two events fewer, and the later of those two is lost: the
    /// earlier one is in no range, and the window is still run.
    Stray(usize),
}

fn bad() -> impl Strategy<Value = Bad> {
    prop::sample::select(vec![
        Bad::Empty,
        Bad::CutShort,
        Bad::TwoObjects,
        Bad::RepeatedMember,
        Bad::ImpossibleDay,
        Bad::Second60,
        Bad::FractionalSequence,
        Bad::OtherSource,
        Bad::OtherRecord,
        Bad::EndLine,
    ])
}

fn fault() -> impl Strategy<Value = Fault> {
    let at = 0..16_usize;
    let later = 1..5_usize;
    let shift = prop::sample::select(vec![-20_i64, -1, 1, 20]);
    let count = prop::sample::select(vec![-2_i64, -1, 1, 2, 30]);
    prop_oneof![
        at.clone().prop_map(Fault::Lose),
        at.clone().prop_map(Fault::CutFrom),
        (at.clone(), later.clone()).prop_map(|(at, by)| Fault::Repeat(at, by)),
        (at.clone(), later.clone()).prop_map(|(at, by)| Fault::Conflict(at, by)),
        (at.clone(), later).prop_map(|(at, by)| Fault::OtherOffset(at, by)),
        at.clone().prop_map(Fault::SwapWithNext),
        (at.clone(), bad()).prop_map(|(at, bad)| Fault::Damage(at, bad)),
        (at.clone(), bad()).prop_map(|(at, bad)| Fault::Insert(at, bad)),
        (at.clone(), 1..4_u64).prop_map(|(at, by)| Fault::Jump(at, by)),
        (at.clone(), shift.clone()).prop_map(|(at, by)| Fault::Clock(at, by)),
        (at.clone(), shift).prop_map(|(at, by)| Fault::Opened(at, by)),
        (at.clone(), count.clone()).prop_map(|(at, by)| Fault::Events(at, by)),
        (at.clone(), count).prop_map(|(at, by)| Fault::Accesses(at, by)),
        (at.clone(), 1..3_u8).prop_map(|(at, by)| Fault::Category(at, by)),
        at.prop_map(Fault::Stray),
    ]
}

/// What a source that follows FR-061 sends: windows of 10 seconds, each with so
/// many audited accesses and so many audits more, from the number `first` on.
fn honest(first: u64, windows: &[(u8, u8)]) -> Vec<Line> {
    let mut lines = Vec::new();
    let mut seq = first;
    let mut push = |lines: &mut Vec<Line>, time, kind, body| {
        lines.push(Line::Event(Event {
            seq,
            time,
            kind,
            body,
            offset: 0,
        }));
        seq += 1;
    };
    for (index, &(accesses, audits)) in (0..).zip(windows) {
        let opened = index * 10;
        for body in 0..accesses {
            push(&mut lines, opened + 1, Kind::Access, body);
            push(&mut lines, opened + 2, Kind::Audit, body);
        }
        for body in 0..audits {
            push(&mut lines, opened + 3, Kind::Audit, body);
        }
        let kind = Kind::Close {
            opened,
            events: u64::from(accesses) * 2 + u64::from(audits),
            accesses: u64::from(accesses),
        };
        push(&mut lines, opened + 10, kind, 0);
    }
    lines
}

/// The event at `at`, when that line is one.
fn event_at(lines: &mut [Line], at: usize) -> Option<&mut Event> {
    let length = lines.len().max(1);
    match lines.get_mut(at % length) {
        Some(Line::Event(event)) => Some(event),
        _ => None,
    }
}

/// `opened`, `events` and `accesses` of the first close from `at` on.
fn close_at(lines: &mut [Line], at: usize) -> Option<(&mut i64, &mut u64, &mut u64)> {
    let from = at % lines.len().max(1);
    lines.iter_mut().skip(from).find_map(|line| match line {
        Line::Event(Event {
            kind:
                Kind::Close {
                    opened,
                    events,
                    accesses,
                },
            ..
        }) => Some((opened, events, accesses)),
        _ => None,
    })
}

fn stray(lines: &mut Vec<Line>, at: usize) {
    let from = at % lines.len().max(1);
    // The first number of the first window from there that has two events.
    let window = (from..lines.len()).find_map(|index| match lines.get(index)? {
        Line::Event(event) => match event.kind {
            Kind::Close { events, .. } if events >= 2 => {
                Some((index, event.seq.checked_sub(events)?))
            }
            _ => None,
        },
        Line::Refused(_) => None,
    });
    let Some((index, first)) = window else {
        return;
    };
    let lost = first + 1;
    let accesses_gone = lines
        .iter()
        .filter(|line| {
            matches!(line, Line::Event(event)
                if [first, lost].contains(&event.seq) && event.kind == Kind::Access)
        })
        .count() as u64;
    if let Some((_, events, accesses)) = close_at(lines, index) {
        *events -= 2;
        *accesses = accesses.saturating_sub(accesses_gone);
        if *events == 0 {
            *accesses = 0;
        }
    }
    lines.retain(|line| !matches!(line, Line::Event(event) if event.seq == lost));
}

/// Send the event at `at` again, changed, `by` places later.
fn again(lines: &mut Vec<Line>, at: usize, by: usize, change: fn(&mut Event)) {
    if let Some(mut event) = event_at(lines, at).copied() {
        change(&mut event);
        let to = (at % lines.len() + by).min(lines.len());
        lines.insert(to, Line::Event(event));
    }
}

fn spoil(lines: &mut Vec<Line>, fault: Fault) {
    let length = lines.len();
    if length == 0 {
        return;
    }
    match fault {
        Fault::Repeat(at, by) => again(lines, at, by, |_| {}),
        Fault::OtherOffset(at, by) => again(lines, at, by, |event| event.offset += 1),
        // The content of an event that is no close; of a close, only its time.
        Fault::Conflict(at, by) => again(lines, at, by, |event| {
            event.time += 1;
            if !matches!(event.kind, Kind::Close { .. }) {
                event.body += 1;
            }
        }),
        Fault::Lose(at) => {
            lines.remove(at % length);
        }
        Fault::CutFrom(at) => lines.truncate(at % length),
        Fault::SwapWithNext(at) => {
            let at = at % length;
            if at + 1 < length {
                lines.swap(at, at + 1);
            }
        }
        Fault::Damage(at, bad) => lines[at % length] = Line::Refused(bad),
        Fault::Insert(at, bad) => lines.insert(at % length, Line::Refused(bad)),
        Fault::Jump(at, by) => {
            for line in lines.iter_mut().skip(at % length) {
                if let Line::Event(event) = line {
                    event.seq += by;
                }
            }
        }
        Fault::Clock(at, by) => {
            if let Some(event) = event_at(lines, at) {
                event.time += by;
            }
        }
        Fault::Opened(at, by) => {
            if let Some((opened, ..)) = close_at(lines, at) {
                *opened += by;
            }
        }
        Fault::Events(at, by) => {
            if let Some((_, events, accesses)) = close_at(lines, at) {
                *events = events.saturating_add_signed(by);
                // The event schema refuses a close with accesses and no event.
                if *events == 0 {
                    *accesses = 0;
                }
            }
        }
        Fault::Category(at, by) => {
            if let Some(event) = event_at(lines, at)
                && event.kind == Kind::Access
            {
                event.body += by;
            }
        }
        Fault::Stray(at) => stray(lines, at),
        Fault::Accesses(at, by) => {
            if let Some((_, events, accesses)) = close_at(lines, at)
                && *events > 0
            {
                *accesses = accesses.saturating_add_signed(by);
            }
        }
    }
}

/// A verdict that is not yet about a window: which event of it, from the close
/// backwards, broke the rule.
#[derive(Clone, Copy, Debug)]
enum Said {
    Holds,
    BrokenAt(u64),
    Broken,
    Undecided,
    Failed,
}

fn said() -> impl Strategy<Value = Said> {
    prop_oneof![
        20 => Just(Said::Holds),
        2 => (0..5_u64).prop_map(Said::BrokenAt),
        1 => Just(Said::Broken),
        1 => Just(Said::Undecided),
        1 => Just(Said::Failed),
    ]
}

/// The verdicts by window close. Copies of a close can state other numbers of
/// events, so an event is named that is in the window of each of them.
fn verdicts(lines: &[Line], said: &[Said]) -> BTreeMap<u64, Verdict> {
    let mut smallest: BTreeMap<u64, u64> = BTreeMap::new();
    for line in lines {
        if let Line::Event(event) = line
            && let Kind::Close { events, .. } = event.kind
        {
            let least = smallest.entry(event.seq).or_insert(events);
            *least = events.min(*least);
        }
    }
    let said = said.iter().chain(std::iter::repeat(&Said::Holds));
    smallest
        .into_iter()
        .zip(said)
        .map(|((close, events), said)| {
            let verdict = match said {
                Said::Holds => Verdict::Holds,
                Said::BrokenAt(back) => {
                    Verdict::Broken(Some(close - (*back).min(events).min(close)))
                }
                Said::Broken => Verdict::Broken(None),
                Said::Undecided => Verdict::Undecided,
                Said::Failed => Verdict::Failed,
            };
            (close, verdict)
        })
        .collect()
}

fn change() -> impl Strategy<Value = Change> {
    prop_oneof![
        10 => Just(Change::Never),
        1 => (1..4_usize).prop_map(Change::AfterRun),
        1 => Just(Change::AtEnd),
    ]
}

/// A period asked for: the first `reach` windows, begun and ended so much off.
fn asked() -> impl Strategy<Value = Option<(i64, i64)>> {
    let off = prop::sample::select(vec![0_i64, 0, 0, -1, 1, 5]);
    prop_oneof![
        1 => Just(None),
        2 => (1..5_i64, off.clone(), off).prop_map(|(reach, start, end)| {
            Some((start, (reach * 10 + end).max(start)))
        }),
    ]
}

prop_compose! {
    fn input()(
        first in prop::sample::select(vec![1_u64, 1, 41]),
        windows in prop_oneof![
            4 => prop::collection::vec((0..3_u8, 0..2_u8), 0..5),
            1 => prop::collection::vec((Just(0_u8), 0..2_u8), 1..4),
        ],
        faults in prop_oneof![
            1 => Just(Vec::new()),
            1 => prop::collection::vec(fault(), 1..4),
        ],
        said in prop::collection::vec(said(), 0..5),
        asked in asked(),
        change in change(),
        join in prop::bool::weighted(0.1),
        limit in prop::sample::select(vec![EVENT_LIMIT, EVENT_LIMIT, EVENT_LIMIT, 3]),
    ) -> Input {
        let mut lines = honest(first, &windows);
        for fault in faults {
            spoil(&mut lines, fault);
        }
        let verdicts = verdicts(&lines, &said);
        Input { lines, asked, verdicts, change, ended: ENDED, join, limit }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(CASES))]

    #[test]
    #[trace(
        "FR-280-AC-4", "FR-280-AC-5", "FR-280-AC-6", "FR-280-AC-9", "FR-280-AC-46",
        "FR-280-AC-48", "FR-280-AC-68"
    )]
    fn a_session_reports_what_the_text_says(input in input()) {
        agrees(&input)?;
    }

    /// Silence is never read as compliance, stated without the model: whatever
    /// one line is lost before the end of the period, no verdict is good.
    #[test]
    #[trace("FR-280-AC-4")]
    fn a_lost_line_is_never_a_good_verdict(
        first in prop::sample::select(vec![1_u64, 41]),
        windows in prop::collection::vec((0..3_u8, 0..2_u8), 1..5),
        lost in 0..32_usize,
    ) {
        let lines = honest(first, &windows);
        let end = i64::try_from(windows.len()).expect("few windows") * 10;
        let mut input = Input {
            lines,
            asked: Some((0, end)),
            verdicts: BTreeMap::new(),
            change: Change::Never,
            ended: ENDED,
            join: false,
            limit: EVENT_LIMIT,
        };
        let good = [Outcome::Pass, Outcome::NothingObserved];
        prop_assert!(good.contains(&outcome(run(&input).findings.outcome)));
        let lost = lost % input.lines.len();
        input.lines.remove(lost);
        prop_assert_eq!(outcome(run(&input).findings.outcome), Outcome::Incomplete);
    }
}

#[test]
#[trace("FR-280-AC-9", "FR-280-AC-10")]
fn a_session_reports_what_was_worked_by_hand() {
    for case in cases::sessions() {
        let found = run(&case.input).findings;
        assert_eq!(outcome(found.outcome), case.outcome, "{}", case.name);
        let reasons: BTreeSet<&str> = found.reasons.iter().map(|r| r.as_str()).collect();
        let wanted: BTreeSet<&str> = case.reasons.iter().map(|r| r.as_str()).collect();
        assert_eq!(reasons, wanted, "{} ({})", case.name, case.clause);
        let until = moment(case.covered_until);
        assert_eq!(
            found.covered_until, until,
            "{} ({})",
            case.name, case.clause
        );
        agrees(&case.input).unwrap_or_else(|error| panic!("{}: {error}", case.name));
    }
}

/// Search for an input that depends on `decision` alone and on which the
/// implementation differs, and shrink it.
fn follows(decision: Decided) {
    let mut runner = TestRunner::new(ProptestConfig {
        failure_persistence: None,
        max_local_rejects: 1_000_000,
        ..ProptestConfig::with_cases(64)
    });
    let input = input().prop_filter("depends on the decision", move |input| {
        model::session(input).decided == BTreeSet::from([decision])
    });
    if let Err(error) = runner.run(&input, |input| agrees(&input)) {
        panic!("{error}");
    }
}

#[test]
#[trace("FR-280-AC-68")]
fn an_event_in_no_range_uncovers_the_window_after_it() {
    follows(Decided::StrayEventUncovers);
}

#[test]
#[trace("FR-280-AC-68")]
fn the_same_event_with_another_offset_is_a_conflict() {
    follows(Decided::OtherOffsetConflicts);
}

#[test]
#[trace("FR-280-AC-68")]
fn a_window_over_the_limit_says_so_beside_its_other_reasons() {
    follows(Decided::LimitReasonAddsUp);
}

/// The generator has to reach every outcome and every reason often enough for
/// the properties to mean something.
#[test]
fn the_streams_reach_every_outcome_and_reason() {
    const SAMPLES: u32 = 10_000;
    let mut runner = TestRunner::deterministic();
    let strategy = input();
    let mut outcomes: BTreeMap<Outcome, u32> = BTreeMap::new();
    let mut reasons: BTreeMap<Reason, u32> = BTreeMap::new();
    let mut decided: BTreeMap<Decided, u32> = BTreeMap::new();
    let mut unwatched = 0;
    for _ in 0..SAMPLES {
        let input = strategy.new_tree(&mut runner).expect("an input").current();
        let session = model::session(&input);
        *outcomes.entry(session.outcome).or_default() += 1;
        unwatched += u32::from(session.outcome == Outcome::Pass && session.watched.0 == 0);
        for reason in session.reasons {
            *reasons.entry(reason).or_default() += 1;
        }
        for decision in session.decided {
            *decided.entry(decision).or_default() += 1;
        }
    }
    println!("{outcomes:?}\n{reasons:?}\n{decided:?}");
    let share = |count: Option<&u32>| count.copied().unwrap_or(0) * 100 / SAMPLES;
    for (outcome, least) in [
        (Outcome::Pass, 4),
        (Outcome::NothingObserved, 1),
        (Outcome::Violation, 5),
        (Outcome::Incomplete, 30),
    ] {
        assert!(
            share(outcomes.get(&outcome)) >= least,
            "{outcome:?}: {outcomes:?}"
        );
    }
    for reason in [
        Reason::RuleViolated,
        Reason::NoSubjectEvent,
        Reason::SequenceGap,
        Reason::SequenceConflict,
        Reason::EventRefused,
        Reason::WindowMismatch,
        Reason::StreamCut,
        Reason::NoWindow,
        Reason::VerdictUndecided,
        Reason::MonitorFailed,
        Reason::RuleChanged,
    ] {
        assert!(share(reasons.get(&reason)) >= 1, "{reason:?}: {reasons:?}");
    }
    assert_eq!(decided.len(), 3, "{decided:?}");
    assert!(unwatched > 0, "every pass has a watched access");
}
