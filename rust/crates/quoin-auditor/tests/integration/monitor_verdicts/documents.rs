// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Which result documents a reader accepts: a document that contradicts itself
//! must not carry a verdict (FR-280, Storing and reading back; the rules are
//! those of FR-061-AC-10 and "What the schemas do not enforce").

use std::collections::BTreeSet;

use ix_trace_rs::trace;
use proptest::prelude::*;
use proptest::strategy::ValueTree as _;
use proptest::test_runner::TestRunner;
use quoin_evidence::monitoring::{ResultRefusal, read_result};
use serde_json::{Value, json};

use super::drive::{CONTRACTS, stamp};
use super::model::{Files, Outcome, Reason, Record, Track};
use super::suites::document;

/// The members of a document on which its reader rules depend.
#[derive(Clone, Debug)]
struct Stated {
    outcome: Outcome,
    reasons: BTreeSet<Reason>,
    period: (i64, i64),
    covered_until: i64,
    windows: u64,
    events: (u64, u64),
    subjects: (u64, u64),
    gaps: (u64, Vec<(u64, u64)>),
    /// The count and the number of positions listed.
    violations: (u64, usize),
    /// None for a document of version 1.
    followed: Option<Followed>,
}

/// What version 2 adds.
#[derive(Clone, Debug)]
struct Followed {
    /// The first number and the last close, the first opening and the last time.
    span: Option<((u64, u64), (i64, i64))>,
    /// The watched accesses and the unclassified ones.
    watched: (u64, u64),
    times: Option<(i64, i64)>,
    lines: u64,
    ended: bool,
}

/// The window close and the event of a listed violation.
fn position(at: usize) -> (u64, u64) {
    let close = at as u64 * 3;
    (close, close - 1)
}

/// The rules for the members of version 2, in the order of the text.
fn is_consistent(stated: &Stated, followed: &Followed) -> bool {
    let seen = stated.events.1 + stated.windows;
    let is_complete = matches!(stated.outcome, Outcome::Pass | Outcome::NothingObserved);
    let of_span = followed
        .span
        .is_none_or(|((first, last), (opened, closed))| {
            let holds = |number: u64| first <= number && number <= last;
            let holds_violations = (1..=stated.violations.1)
                .map(position)
                .all(|(close, event)| holds(close) && holds(event));
            let is_whole = first <= last
                && last + 1 - first == seen
                && opened <= stated.period.0
                && closed >= stated.period.1;
            first <= last && holds_violations && (is_whole || !is_complete)
        });
    let (watched, unclassified) = followed.watched;
    of_span
        && followed.span.is_some() == (stated.windows > 0)
        && watched <= stated.subjects.1
        && unclassified <= stated.subjects.1
        && followed.times.is_some() == (watched > 0)
        && followed.times.is_none_or(|(first, last)| first <= last)
        && followed.lines >= seen
        && (followed.ended || stated.outcome == Outcome::Violation)
}

/// The rules, in the order of the text.
fn is_acceptable(stated: &Stated) -> bool {
    let has = |reason| stated.reasons.contains(&reason);
    let of_incomplete =
        |reason: &Reason| !matches!(reason, Reason::RuleViolated | Reason::NoSubjectEvent);
    let complete = stated.events.0 == stated.events.1
        && stated.subjects.0 == stated.subjects.1
        && stated.covered_until >= stated.period.1;
    let of_outcome = match stated.outcome {
        Outcome::Pass => {
            stated.reasons.is_empty()
                && stated.violations.0 == 0
                && stated.gaps.0 == 0
                && stated.windows > 0
                && stated.events.0 > 0
                && stated.subjects.0 > 0
                && complete
        }
        Outcome::NothingObserved => {
            stated.reasons == BTreeSet::from([Reason::NoSubjectEvent])
                && stated.violations.0 == 0
                && stated.gaps.0 == 0
                && stated.windows > 0
                && stated.subjects == (0, 0)
                && complete
        }
        Outcome::Violation => {
            stated.windows > 0
                && stated.violations.0 > 0
                && has(Reason::RuleViolated)
                && !has(Reason::NoSubjectEvent)
        }
        Outcome::Incomplete => {
            stated.violations.0 == 0
                && !stated.reasons.is_empty()
                && stated.reasons.iter().all(of_incomplete)
        }
    };
    let fits = |count: u64, listed: usize| count.min(100) == listed as u64;
    of_outcome
        && (stated.gaps.0 > 0) == has(Reason::SequenceGap)
        && (stated.windows == 0) == has(Reason::NoWindow)
        && (stated.windows > 0
            || (stated.events, stated.subjects) == ((0, 0), (0, 0))
                && stated.covered_until == stated.period.0)
        && stated.events.1 <= stated.events.0
        && stated.violations.0 <= stated.windows
        && stated.period.1 >= stated.period.0
        && stated.covered_until >= stated.period.0
        && stated.gaps.1.iter().all(|(first, last)| last >= first)
        // A number was received between two gaps, or they would be one.
        && stated.gaps.1.windows(2).all(|two| two[1].0 > two[0].1 + 1)
        && fits(stated.gaps.0, stated.gaps.1.len())
        && fits(stated.violations.0, stated.violations.1)
        && stated
            .followed
            .as_ref()
            .is_none_or(|followed| is_consistent(stated, followed))
}

fn text(stated: &Stated) -> String {
    let mut value = document(&Record {
        criterion: 0,
        recorded: 0,
        period: stated.period,
        outcome: stated.outcome,
        files: Files::Sound,
        closed: false,
        source: 0,
        rule: 1,
        track: stated.followed.as_ref().map(|_| Track {
            numbers: Some((1, 3)),
            watched: false,
            replaces: None,
            lost: None,
        }),
    });
    let reasons: Vec<&str> = stated.reasons.iter().map(|r| r.as_str()).collect();
    let pair = |(expected, seen): (u64, u64)| json!({ "expected": expected, "seen": seen });
    let ranges: Vec<Value> = stated
        .gaps
        .1
        .iter()
        .map(|(first, last)| json!({ "first": first, "last": last }))
        .collect();
    let positions: Vec<Value> = (1..=stated.violations.1)
        .map(position)
        .map(|(close, event)| json!({ "window_sequence": close, "event_sequence": event }))
        .collect();
    value["covered_until"] = json!(stamp(stated.covered_until));
    value["windows"] = json!(stated.windows);
    value["events"] = pair(stated.events);
    value["subjects"] = pair(stated.subjects);
    value["gaps"] = json!({ "count": stated.gaps.0, "ranges": ranges });
    value["violations"] = json!({ "count": stated.violations.0, "positions": positions });
    value["reasons"] = json!(reasons);
    if let Some(followed) = &stated.followed {
        let members = value.as_object_mut().expect("a document");
        members.remove("span");
        if let Some(((first, last), (opened, closed))) = followed.span {
            let span = json!({
                "first_sequence": first,
                "last_sequence": last,
                "opened": stamp(opened),
                "closed": stamp(closed),
            });
            members.insert("span".to_owned(), span);
        }
        let (count, unclassified) = followed.watched;
        let mut watched = json!({ "count": count, "unclassified": unclassified });
        if let Some((first, last)) = followed.times {
            watched["first"] = json!(stamp(first));
            watched["last"] = json!(stamp(last));
        }
        value["watched"] = watched;
        value["lines"]["count"] = json!(followed.lines);
        value["ended"] = json!(followed.ended);
    }
    value.to_string()
}

/// A document that a session gives.
fn sound(outcome: Outcome) -> Stated {
    let whole = Stated {
        outcome,
        reasons: BTreeSet::new(),
        period: (0, 100),
        covered_until: 100,
        windows: 2,
        events: (4, 4),
        subjects: (2, 2),
        gaps: (0, vec![]),
        violations: (0, 0),
        followed: Some(Followed {
            span: Some(((1, 6), (0, 100))),
            watched: (1, 0),
            times: Some((10, 10)),
            lines: 6,
            ended: true,
        }),
    };
    match outcome {
        Outcome::Pass => whole,
        Outcome::NothingObserved => Stated {
            reasons: BTreeSet::from([Reason::NoSubjectEvent]),
            subjects: (0, 0),
            followed: whole.followed.clone().map(|followed| Followed {
                watched: (0, 0),
                times: None,
                ..followed
            }),
            ..whole
        },
        Outcome::Violation => Stated {
            reasons: BTreeSet::from([Reason::RuleViolated]),
            violations: (1, 1),
            ..whole
        },
        Outcome::Incomplete => Stated {
            reasons: BTreeSet::from([Reason::SequenceGap]),
            covered_until: 50,
            events: (4, 3),
            gaps: (1, vec![(6, 6)]),
            ..whole
        },
    }
}

/// One member that somebody changed.
#[derive(Clone, Debug)]
enum Edit {
    Outcome(Outcome),
    Toggle(Reason),
    PeriodEnd(i64),
    CoveredUntil(i64),
    Windows(u64),
    Events(u64, u64),
    Subjects(u64, u64),
    Gaps(u64, Vec<(u64, u64)>),
    Violations(u64, usize),
    /// More violations than a document lists, in as many windows.
    ManyViolations,
    Span(Option<((u64, u64), (i64, i64))>),
    Watched(u64, u64),
    Times(Option<(i64, i64)>),
    Lines(u64),
    NotEnded,
}

const OUTCOMES: [Outcome; 4] = [
    Outcome::Pass,
    Outcome::NothingObserved,
    Outcome::Violation,
    Outcome::Incomplete,
];

fn edit() -> impl Strategy<Value = Edit> {
    let number = || prop::sample::select(vec![0_u64, 1, 2, 4]);
    let time = || prop::sample::select(vec![-1_i64, 0, 50, 99, 100, 101]);
    let long = || {
        (0..100)
            .map(|at| (at * 2 + 1, at * 2 + 1))
            .collect::<Vec<_>>()
    };
    prop_oneof![
        prop::sample::select(OUTCOMES.to_vec()).prop_map(Edit::Outcome),
        prop::sample::select(vec![
            Reason::RuleViolated,
            Reason::NoSubjectEvent,
            Reason::SequenceGap,
            Reason::EventRefused,
            Reason::NoWindow,
        ])
        .prop_map(Edit::Toggle),
        time().prop_map(Edit::PeriodEnd),
        time().prop_map(Edit::CoveredUntil),
        number().prop_map(Edit::Windows),
        (number(), number()).prop_map(|(expected, seen)| Edit::Events(expected, seen)),
        (number(), number()).prop_map(|(expected, seen)| Edit::Subjects(expected, seen)),
        prop::sample::select(vec![
            (0, vec![]),
            (1, vec![(2, 3)]),
            (1, vec![(3, 2)]),
            (1, vec![]),
            (0, vec![(2, 2)]),
            (2, vec![(2, 2)]),
            (2, vec![(2, 2), (4, 4)]),
            (2, vec![(2, 3), (4, 5)]),
            (2, vec![(5, 7), (6, 8)]),
            (2, vec![(6, 6), (2, 2)]),
            (101, long()),
            (99, long()),
        ])
        .prop_map(|(count, ranges)| Edit::Gaps(count, ranges)),
        prop::sample::select(vec![
            (0, 0),
            (1, 1),
            (1, 0),
            (0, 1),
            (2, 1),
            (101, 100),
            (99, 100)
        ])
        .prop_map(|(count, listed)| Edit::Violations(count, listed)),
        Just(Edit::ManyViolations),
        prop::sample::select(vec![
            None,
            Some(((1, 6), (0, 100))),
            Some(((41, 46), (0, 100))),
            Some(((1, 7), (0, 100))),
            Some(((3, 3), (0, 100))),
            Some(((6, 1), (0, 100))),
            Some(((1, 6), (1, 100))),
            Some(((1, 6), (-1, 99))),
        ])
        .prop_map(Edit::Span),
        (number(), number()).prop_map(|(count, none)| Edit::Watched(count, none)),
        prop::sample::select(vec![None, Some((10, 20)), Some((20, 10))]).prop_map(Edit::Times),
        prop::sample::select(vec![0_u64, 5, 6, 7]).prop_map(Edit::Lines),
        Just(Edit::NotEnded),
    ]
}

fn stated() -> impl Strategy<Value = Stated> {
    let edits = prop::collection::vec(edit(), 0..4);
    let outcome = prop::sample::select(OUTCOMES.to_vec());
    let is_first_version = prop::bool::weighted(0.3);
    (outcome, edits, is_first_version).prop_map(|(outcome, edits, is_first_version)| {
        let mut stated = sound(outcome);
        let mut followed = stated.followed.take().expect("a document of version 2");
        for edit in edits {
            match edit {
                Edit::Outcome(outcome) => stated.outcome = outcome,
                Edit::Toggle(reason) => {
                    if !stated.reasons.remove(&reason) {
                        stated.reasons.insert(reason);
                    }
                }
                Edit::PeriodEnd(end) => stated.period.1 = end,
                Edit::CoveredUntil(until) => stated.covered_until = until,
                Edit::Windows(windows) => stated.windows = windows,
                Edit::Events(expected, seen) => stated.events = (expected, seen),
                Edit::Subjects(expected, seen) => stated.subjects = (expected, seen),
                Edit::Gaps(count, ranges) => stated.gaps = (count, ranges),
                Edit::Violations(count, listed) => stated.violations = (count, listed),
                Edit::ManyViolations => {
                    stated.violations = (101, 100);
                    stated.windows = 200;
                    followed.span = Some(((1, 600), (0, 100)));
                    followed.lines = 600;
                }
                Edit::Span(span) => followed.span = span,
                Edit::Watched(count, none) => followed.watched = (count, none),
                Edit::Times(times) => followed.times = times,
                Edit::Lines(lines) => followed.lines = lines,
                Edit::NotEnded => followed.ended = false,
            }
        }
        stated.followed = (!is_first_version).then_some(followed);
        stated
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4_096))]

    #[test]
    #[trace("FR-280-AC-16", "FR-280-AC-17", "FR-280-AC-47", "FR-280-AC-67")]
    fn a_reader_accepts_exactly_the_documents_that_agree_with_themselves(stated in stated()) {
        let read = read_result(&CONTRACTS, text(&stated).as_bytes());
        prop_assert_eq!(read.is_ok(), is_acceptable(&stated), "{:?}", read.err());
    }
}

#[test]
fn the_documents_reach_both_answers_for_every_outcome() {
    const SAMPLES: usize = 4_000;
    let mut runner = TestRunner::deterministic();
    let strategy = stated();
    let mut reached = std::collections::BTreeMap::new();
    for _ in 0..SAMPLES {
        let stated = strategy
            .new_tree(&mut runner)
            .expect("a document")
            .current();
        *reached
            .entry((
                stated.outcome,
                stated.followed.is_some(),
                is_acceptable(&stated),
            ))
            .or_insert(0) += 1;
    }
    println!("{reached:?}");
    for outcome in OUTCOMES {
        for reached_by in [(true, true), (true, false), (false, true), (false, false)] {
            let key = (outcome, reached_by.0, reached_by.1);
            let count: usize = reached.get(&key).copied().unwrap_or(0);
            assert!(count * 100 / SAMPLES >= 1, "{key:?}: {reached:?}");
        }
    }
}

/// Each document has one thing that no session gives, in both versions.
#[test]
#[trace("FR-280-AC-67")]
fn a_reader_refuses_a_document_that_no_session_gives() {
    let gap = sound(Outcome::Incomplete);
    let broken = sound(Outcome::Violation);
    let cases = [
        (
            "more events seen than stated, although a range holds no more",
            Stated {
                events: (3, 4),
                ..gap.clone()
            },
        ),
        (
            "more violations than windows",
            Stated {
                windows: 1,
                violations: (2, 2),
                ..broken
            },
        ),
        (
            "gaps that overlap",
            Stated {
                gaps: (2, vec![(5, 7), (6, 8)]),
                ..gap.clone()
            },
        ),
        (
            "covered beyond the start without a window",
            Stated {
                windows: 0,
                events: (0, 0),
                subjects: (0, 0),
                gaps: (0, vec![]),
                reasons: BTreeSet::from([Reason::NoWindow]),
                followed: gap.followed.clone().map(|followed| Followed {
                    span: None,
                    watched: (0, 0),
                    times: None,
                    ..followed
                }),
                ..gap
            },
        ),
    ];
    for (name, second) in cases {
        let first = Stated {
            followed: None,
            ..second.clone()
        };
        for stated in [first, second] {
            assert!(!is_acceptable(&stated), "{name}");
            let read = read_result(&CONTRACTS, text(&stated).as_bytes());
            let is_by_rule = matches!(read, Err(ResultRefusal::AgainstRule { .. }));
            assert!(is_by_rule, "{name}: {read:?}");
        }
    }
}
