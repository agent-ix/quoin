// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! What the sessions of one suite say together: sequences whose state and whose
//! claims were worked out by hand, and rules that hold for every store.

#![allow(
    clippy::panic,
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use std::collections::BTreeSet;

use ix_trace_rs::trace;
use quoin_evidence::monitoring::{
    Claim, Fault, HoleKind, Moment, Period, PeriodClaim, Received, RuleVersion, Series, Span,
    Standing, Subject, WatchedBetween, lost, period_claim, series,
};

const HOUR: u64 = 60;

/// A time in minutes.
fn at(minute: u64) -> Moment {
    let (day, hour) = (1 + minute / HOUR / 24, minute / HOUR % 24);
    let text = format!("2026-12-{day:02}T{hour:02}:{:02}:00Z", minute % HOUR);
    Moment::parse(&text).expect("a time")
}

fn period(start: u64, end: u64) -> Period {
    Period {
        start: at(start),
        end: at(end),
    }
}

fn digest(rule: u8) -> String {
    format!("{rule:x}").repeat(64)
}

/// The rule with this number. Its request has the number after 8.
fn version(rule: u8) -> RuleVersion {
    RuleVersion {
        clause: "Access".to_owned(),
        digest: format!("sha256:{}", digest(rule)),
        request_digest: format!("sha256:{}", digest(rule + 8)),
    }
}

/// What a session came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// A pass with a watched event.
    Held,
    /// A pass whose rule had nothing to check.
    Empty,
    Incomplete,
    NothingObserved,
    Violation,
}
use Kind::{Empty, Held, Incomplete, NothingObserved, Violation};

/// A session under rule 1 that received the numbers `first` to `last` between two
/// times. It is recorded when it ends.
fn session(kind: Kind, (first, last): (u64, u64), (opened, closed): (u64, u64)) -> Standing {
    // A `nothing_observed` result covers its period too (FR-061).
    let passed = matches!(kind, Held | Empty | NothingObserved);
    Standing {
        recorded: Some(at(closed)),
        period: Some(period(opened, closed)),
        covered_until: Some(at(if passed { closed } else { opened })),
        accepted: true,
        supports: kind == Held,
        violation: kind == Violation,
        received: Received::Windows,
        is_incomplete: kind == Incomplete,
        source: Some("ward".to_owned()),
        subject: Some(Subject {
            source: "ward".to_owned(),
            authority: "agent-ix".to_owned(),
            identity: "access-logging".to_owned(),
        }),
        version: Some(version(1)),
        span: Some(Span {
            first,
            last,
            opened: at(opened),
            closed: at(closed),
        }),
        watched_between: (kind == Held).then(|| WatchedBetween {
            first: at(opened),
            last: at(opened),
        }),
        ..Standing::default()
    }
}

/// The changes that a sequence makes to a session.
trait Change: Sized {
    fn change(self, change: impl FnOnce(&mut Standing)) -> Standing;

    fn rule(self, rule: u8) -> Standing {
        self.change(|it| it.version = Some(version(rule)))
    }

    fn replacing(self, rules: &[u8]) -> Standing {
        self.change(|it| {
            let both = |rule: &u8| [digest(*rule), digest(rule + 8)];
            it.replaces = rules.iter().flat_map(both).collect();
        })
    }

    fn closed(self) -> Standing {
        self.change(|it| it.closed = true)
    }

    fn by_hand(self) -> Standing {
        self.change(|it| {
            (it.supports, it.span, it.watched_between) = (false, None, None);
        })
    }

    fn without_document(self) -> Standing {
        self.change(|it| {
            *it = Standing {
                recorded: it.recorded.clone(),
                violation: it.violation,
                closed: it.closed,
                source: it.source.clone(),
                document_missing: true,
                ..Standing::default()
            };
        })
    }

    fn not_accepted(self) -> Standing {
        self.by_hand().change(|it| it.accepted = false)
    }

    /// It received nothing.
    fn without_lines(self) -> Standing {
        self.by_hand().change(|it| it.received = Received::Nothing)
    }

    /// It received lines and no window close, and nobody asked for a period, so that its
    /// period is the instant at which it ended.
    fn without_window(self, ended: u64) -> Standing {
        self.by_hand().change(|it| {
            it.received = Received::Lines;
            it.period = Some(period(ended, ended));
            (it.covered_until, it.recorded) = (Some(at(ended)), Some(at(ended)));
        })
    }

    /// About this source, or one that nobody can tell.
    fn with_source(self, source: Option<&str>) -> Standing {
        self.change(|it| {
            it.source = source.map(str::to_owned);
            if let (Some(subject), Some(source)) = (&mut it.subject, source) {
                source.clone_into(&mut subject.source);
            }
        })
    }
}

impl Change for Standing {
    fn change(mut self, change: impl FnOnce(&mut Standing)) -> Standing {
        change(&mut self);
        self
    }
}

/// The sessions, recorded in this order.
fn recorded_in_order(mut sessions: Vec<Standing>) -> Vec<Standing> {
    let mut latest = None;
    for session in &mut sessions {
        if session.recorded <= latest {
            let minute = (0..10_000).find(|minute| Some(at(*minute)) > latest);
            session.recorded = minute.map(at);
        }
        latest.clone_from(&session.recorded);
    }
    sessions
}

fn faults(sessions: &[Standing]) -> Vec<(usize, Fault)> {
    series(sessions).faults.into_iter().collect()
}

/// A name, the sessions and the faults they have.
type Case = (&'static str, Vec<Standing>, Vec<(usize, Fault)>);

/// Each sequence with the first fault of each session that has one.
#[trace(
    "FR-280-AC-18",
    "FR-280-AC-21",
    "FR-280-AC-23",
    "FR-280-AC-25",
    "FR-280-AC-46",
    "FR-280-AC-51",
    "FR-280-AC-52",
    "FR-280-AC-53"
)]
#[allow(clippy::too_many_lines, reason = "a table of sequences")]
#[test]
fn tc_2566_030_each_sequence_gives_the_state_that_was_worked_out_by_hand() {
    use Fault::{
        Ahead, BehindHole, NoLaterPass, NotAPass, NotAccepted, OpenViolation, OtherSubject,
        RuleNotStated,
    };
    // Numbers 1 to 9, and what follows them.
    let first = |kind| session(kind, (1, 9), (0, 10));
    let second = |kind| session(kind, (10, 19), (10, 20));
    let third = |kind| session(kind, (20, 29), (20, 30));
    let fourth = |kind| session(kind, (30, 39), (30, 40));
    // Behind a hole of 10 to 499, and what follows that.
    let far = |kind| session(kind, (500, 502), (20, 30));
    let further = |kind| session(kind, (503, 510), (30, 40));
    let filling = |kind| session(kind, (10, 499), (10, 20));
    let cases: Vec<Case> = vec![
        ("nothing", vec![], vec![]),
        ("one", vec![first(Held)], vec![]),
        ("two that follow", vec![first(Held), second(Held)], vec![]),
        (
            "a pause",
            vec![first(Held), session(Held, (10, 19), (15, 20))],
            vec![],
        ),
        (
            "a hole",
            vec![first(Held), far(Held)],
            vec![(1, BehindHole)],
        ),
        (
            "a lost first window close is no pause",
            vec![first(Held), session(Held, (13, 15), (15, 20))],
            vec![(1, BehindHole)],
        ),
        (
            "a hole and two that follow each other",
            vec![first(Held), far(Held), further(Held)],
            vec![],
        ),
        (
            "a hole that a file fills",
            vec![first(Held), far(Held), filling(Held)],
            vec![],
        ),
        (
            "a hole that a file with nothing to check fills",
            vec![first(Held), far(Held), filling(Empty)],
            vec![(2, NotAPass)],
        ),
        (
            "a hole that a file with a violation fills",
            vec![first(Held), far(Held), filling(Violation)],
            vec![(2, OpenViolation)],
        ),
        (
            "two that overlap after a hole, the later one last",
            vec![
                first(Held),
                session(Held, (20, 60), (20, 40)),
                session(Held, (40, 80), (30, 50)),
            ],
            vec![],
        ),
        (
            "two that overlap after a hole, the earlier one last",
            vec![
                first(Held),
                session(Held, (40, 80), (30, 50)),
                session(Held, (20, 60), (20, 40)),
            ],
            vec![(2, BehindHole)],
        ),
        (
            "two monitors from the first number",
            vec![
                session(Held, (1, 50), (0, 50)),
                session(Held, (1, 70), (0, 70)),
            ],
            vec![],
        ),
        (
            "one that joined while another ran",
            vec![
                session(Held, (1, 50), (0, 50)),
                session(Held, (30, 90), (29, 90)),
            ],
            vec![],
        ),
        (
            "the same events twice",
            vec![first(Incomplete), first(Held)],
            vec![],
        ),
        (
            "numbered again from the first number",
            vec![
                session(Held, (1, 100), (0, 100)),
                session(Held, (1, 50), (110, 160)),
            ],
            vec![(1, BehindHole)],
        ),
        (
            "numbered again, with a number that the other one has",
            vec![
                session(Held, (1, 100), (0, 100)),
                session(Held, (51, 150), (110, 200)),
            ],
            vec![(1, BehindHole)],
        ),
        (
            "an older file later",
            vec![second(Held), first(Held)],
            vec![],
        ),
        (
            "a pass after an incomplete one",
            vec![first(Incomplete), second(Held)],
            vec![],
        ),
        (
            "an incomplete one last",
            vec![first(Held), second(Incomplete)],
            vec![(1, NotAPass)],
        ),
        (
            "nothing observed last",
            vec![first(Held), second(NothingObserved)],
            vec![(1, NotAPass)],
        ),
        (
            "one that received nothing last",
            vec![first(Held), second(Incomplete).without_lines()],
            vec![(1, NotAPass)],
        ),
        (
            "a session that received nothing first",
            vec![first(Incomplete).without_lines(), second(Held)],
            vec![],
        ),
        (
            "a session that received lines and no window close first",
            vec![first(Incomplete).without_window(9), second(Held)],
            vec![(1, BehindHole)],
        ),
        (
            "one with lines and no window close that ended in the first window of the next",
            vec![first(Incomplete).without_window(12), second(Held)],
            vec![(1, BehindHole)],
        ),
        (
            "the same and one that follows",
            vec![
                first(Incomplete).without_window(12),
                second(Held),
                third(Held),
            ],
            vec![],
        ),
        (
            "the same after a session that the next one follows",
            vec![
                first(Held),
                second(Incomplete).without_window(12),
                second(Held),
            ],
            vec![],
        ),
        (
            "lines without a window close after a session that another one follows",
            vec![
                second(Held),
                first(Incomplete).without_window(25),
                third(Held),
            ],
            vec![],
        ),
        (
            "a hole after an incomplete one",
            vec![first(Incomplete), far(Held)],
            vec![(1, BehindHole)],
        ),
        (
            "nothing to check between two that held",
            vec![first(Held), second(Empty), third(Empty), fourth(Held)],
            vec![],
        ),
        (
            "an open violation and two passes",
            vec![first(Violation), second(Held), third(Held)],
            vec![(0, OpenViolation)],
        ),
        (
            "a closed violation and two passes",
            vec![first(Violation).closed(), second(Held), third(Held)],
            vec![],
        ),
        (
            "an open violation, a hole and two passes",
            vec![first(Violation), far(Held), further(Held)],
            vec![(0, OpenViolation)],
        ),
        (
            "a closed violation and a pass behind a hole",
            vec![first(Violation).closed(), far(Held)],
            vec![(1, BehindHole)],
        ),
        (
            "an unfinished violation and the same session at its end",
            vec![first(Violation), session(Violation, (1, 19), (0, 20))],
            vec![(0, OpenViolation), (1, OpenViolation)],
        ),
        (
            "a closed violation and nothing later",
            vec![first(Violation).closed()],
            vec![(0, NoLaterPass)],
        ),
        (
            "a closed violation and nothing to check after it",
            vec![first(Violation).closed(), second(Empty)],
            vec![(1, NotAPass)],
        ),
        (
            "a closed violation without its document",
            vec![first(Violation).closed().without_document(), second(Held)],
            vec![(1, BehindHole)],
        ),
        (
            "a closed violation without its document and two passes",
            vec![
                first(Violation).closed().without_document(),
                second(Held),
                third(Held),
            ],
            vec![],
        ),
        (
            "a closed violation of another source without its document",
            vec![
                first(Violation)
                    .closed()
                    .without_document()
                    .with_source(Some("other")),
                second(Held),
                third(Held),
            ],
            vec![(0, OtherSubject)],
        ),
        (
            "a closed violation without its document and without a source",
            vec![
                first(Violation)
                    .closed()
                    .without_document()
                    .with_source(None),
                second(Held),
                third(Held),
            ],
            vec![(0, OtherSubject)],
        ),
        ("nothing to check", vec![first(Empty)], vec![(0, NotAPass)]),
        (
            "nothing to check last",
            vec![first(Held), second(Empty)],
            vec![(1, NotAPass)],
        ),
        (
            "nothing to check, twice, after a hole",
            vec![first(Held), far(Empty), further(Empty)],
            vec![(2, NotAPass)],
        ),
        (
            "nothing to check after an incomplete one",
            vec![first(Held), second(Incomplete), third(Empty)],
            vec![(2, NotAPass)],
        ),
        (
            "nothing to check under the new rule",
            vec![first(Held), second(Empty).rule(2).replacing(&[1])],
            vec![(1, NotAPass)],
        ),
        (
            "a stated change",
            vec![first(Held), second(Held).rule(2).replacing(&[1])],
            vec![],
        ),
        (
            "a change that nothing states",
            vec![first(Held), second(Held).rule(2)],
            vec![(0, RuleNotStated)],
        ),
        (
            "a change stated later",
            vec![
                first(Held),
                second(Held).rule(2),
                third(Held).rule(2).replacing(&[1]),
            ],
            vec![],
        ),
        (
            "a rule that comes back, stated once",
            vec![
                first(Held),
                second(Held).rule(2).replacing(&[1]),
                third(Held).replacing(&[2]),
                fourth(Held).rule(2),
            ],
            vec![(2, RuleNotStated)],
        ),
        (
            "three rules, the last change stated",
            vec![
                first(Held),
                second(Held).rule(2),
                third(Held).rule(3).replacing(&[2]),
            ],
            vec![(0, RuleNotStated)],
        ),
        (
            "three rules, each change stated",
            vec![
                first(Held),
                second(Held).rule(2).replacing(&[1]),
                third(Held).rule(3).replacing(&[2]),
            ],
            vec![],
        ),
        (
            "a change taken back, and that stated",
            vec![
                first(Held),
                second(Held).rule(2),
                third(Held).replacing(&[2]),
            ],
            vec![],
        ),
        (
            "only the request changed",
            vec![
                first(Held),
                second(Held).change(|it| {
                    let changed = it.version.as_mut().unwrap();
                    changed.request_digest = version(2).request_digest;
                }),
            ],
            vec![(0, RuleNotStated)],
        ),
        (
            "a monitor with the old rule that ends after the change",
            vec![
                first(Held),
                second(Held).rule(2).replacing(&[1]),
                session(Held, (10, 29), (10, 30)),
            ],
            vec![(1, RuleNotStated)],
        ),
        (
            "a monitor with the old rule that finds a violation after the change",
            vec![
                first(Held),
                second(Held).rule(2).replacing(&[1]),
                session(Violation, (10, 29), (10, 30)),
            ],
            vec![(1, RuleNotStated), (2, OpenViolation)],
        ),
        (
            "an open violation under the old rule",
            vec![first(Violation), second(Held).rule(2).replacing(&[1])],
            vec![(0, OpenViolation)],
        ),
        (
            "two sources",
            vec![first(Held).with_source(Some("other")), second(Held)],
            vec![(0, OtherSubject)],
        ),
        (
            "recorded by hand",
            vec![first(Held).by_hand()],
            vec![(0, NotAPass)],
        ),
        (
            "after one recorded by hand",
            vec![first(Held).by_hand(), second(Held)],
            vec![(1, BehindHole)],
        ),
        (
            "a clock that was ahead",
            vec![first(Held).change(|it| it.recorded = Some(at(4)))],
            vec![(0, Ahead)],
        ),
        (
            "one that is not accepted",
            vec![first(Held).not_accepted(), second(Held), third(Held)],
            vec![(0, NotAccepted)],
        ),
    ];
    for (name, sessions, expected) in cases {
        let sessions = recorded_in_order(sessions);
        assert_eq!(faults(&sessions), expected, "{name}");
    }
}

/// The hole has its numbers and times, and stays listed when it is healed.
#[trace("FR-280-AC-51", "FR-280-AC-64")]
#[test]
fn tc_2610_010_a_hole_is_named_with_its_numbers_and_times() {
    let named = |sessions: Vec<Standing>| {
        let holes = series(&recorded_in_order(sessions)).holes;
        let words = |hole: &quoin_evidence::monitoring::Hole| (hole.kind, hole.to_string());
        holes.iter().map(words).collect::<Vec<_>>()
    };
    let first = session(Held, (1, 9), (480, 540));
    let far = session(Held, (500, 502), (600, 660));
    let missing =
        "events 10 to 499 are in no session, 2026-12-01T09:00:00Z to 2026-12-01T10:00:00Z";
    let expected = [(HoleKind::EventsMissing, missing.to_owned())];
    assert_eq!(named(vec![first.clone(), far.clone()]), expected);
    let healed = session(Held, (503, 510), (660, 720));
    assert_eq!(named(vec![first.clone(), far, healed]), expected);
    assert_eq!(
        named(vec![first.clone(), session(Held, (12, 20), (540, 600))]),
        [(
            HoleKind::EventsMissing,
            "events 10 to 11 are in no session, at 2026-12-01T09:00:00Z".to_owned()
        )]
    );
    let again = named(vec![first.clone(), session(Held, (1, 9), (600, 660))]);
    assert_eq!(again.len(), 1);
    assert_eq!(again[0].0, HoleKind::NumberedAgain);
    let unknown = named(vec![first.by_hand(), session(Held, (10, 19), (540, 600))]);
    assert_eq!(unknown.len(), 1);
    assert_eq!(unknown[0].0, HoleKind::Unknown);
    // Nothing says when the lines of the second session were sent.
    let unplaced = named(vec![
        session(Held, (10, 19), (540, 600)),
        session(Incomplete, (1, 9), (480, 540)).without_window(620),
        session(Held, (20, 29), (600, 660)),
    ]);
    let before = format!("nothing says what came before 2026-12-01T09:00:00Z: {BY_LINES}");
    assert_eq!(unplaced, [(HoleKind::Unknown, before)]);
}

/// Why nothing says what came before a session, when [`with_lines_between`] has it.
const BY_LINES: &str = "the session 2026-12-01T10:20:00Z can have received events from before that";

/// When sessions with lines and no window close ended.
const ENDS: [u64; 5] = [620, 630, 640, 650, 655];

/// Two monitors began at the same event, so neither of them is what came before the
/// other one. The text names three sessions at most.
#[trace("FR-280-AC-51", "FR-280-AC-64")]
#[test]
fn tc_2610_014_a_hole_names_the_sessions_that_can_have_received_what_came_before() {
    let unknown = |count: usize| {
        let mut sessions = vec![
            session(Held, (10, 19), (540, 600)),
            session(Held, (10, 20), (540, 610)),
        ];
        let lines = session(Incomplete, (1, 9), (480, 540));
        let late = ENDS[..count].iter().rev();
        sessions.extend(late.map(|ended| lines.clone().without_window(*ended)));
        let holes = series(&sessions).holes;
        assert_eq!(holes.len(), 1, "{holes:?}");
        assert_eq!(holes[0].kind, HoleKind::Unknown);
        holes[0].to_string()
    };
    let [one, two, three] = ["20", "30", "40"].map(|minute| format!("2026-12-01T10:{minute}:00Z"));
    for (count, named) in [
        (1, format!("the session {one}")),
        (2, format!("the sessions {one} and {two}")),
        (3, format!("the sessions {one}, {two} and {three}")),
        (5, format!("the sessions {one}, {two}, {three} and 2 more")),
    ] {
        let words = format!(
            "nothing says what came before 2026-12-01T09:00:00Z: {named} can have received events from before that"
        );
        assert_eq!(unknown(count), words);
    }
}

/// A session that follows the first one, with one between them that received lines and
/// no window close and ended twenty minutes after the last close of the first one.
fn with_lines_between() -> Vec<Standing> {
    vec![
        over(Held, (10, 19), 9, 10),
        over(Incomplete, (1, 9), 8, 9).without_window(620),
        over(Held, (20, 29), 10, 11),
    ]
}

/// Every change is listed with the session that states it.
#[trace("FR-280-AC-53", "FR-280-AC-54")]
#[test]
fn tc_2567_010_a_change_of_the_rule_names_the_session_that_states_it() {
    let first = session(Held, (1, 9), (0, 10));
    let second = session(Held, (10, 19), (10, 20)).rule(2);
    let third = session(Held, (20, 29), (20, 30));
    let changes = |sessions: Vec<Standing>| -> Vec<(Option<Moment>, bool)> {
        let changes = series(&sessions).changes;
        let facts = changes.into_iter();
        facts.map(|it| (it.stated_by, it.is_taken_back)).collect()
    };
    assert_eq!(
        changes(vec![first.clone(), second.clone().replacing(&[1])]),
        [(Some(at(20)), false)]
    );
    assert_eq!(
        changes(vec![first.clone(), second.clone()]),
        [(None, false)]
    );
    assert_eq!(
        changes(vec![
            first.clone(),
            second.clone(),
            third.clone().rule(2).replacing(&[1])
        ]),
        [(Some(at(30)), false)]
    );
    assert_eq!(
        changes(vec![first, second, third.replacing(&[2])]),
        [(None, true), (Some(at(30)), false)]
    );
    let options = version(1).options(&version(2));
    let expected = [1, 9].map(|rule| format!("--replaces-rule {}", digest(rule)));
    assert_eq!(options, expected.join(" "));
    assert_eq!(version(1).options(&version(1)), "");
}

fn claim(sessions: &[Standing], asked: Option<(u64, u64)>) -> PeriodClaim {
    let asked = asked.map(|(start, end)| period(start, end));
    period_claim(sessions, &series(sessions), asked.as_ref()).expect("a period")
}

/// A session over whole hours whose rule had something to check in the middle.
fn over(kind: Kind, numbers: (u64, u64), from: u64, to: u64) -> Standing {
    let middle = (from + to) * HOUR / 2;
    session(kind, numbers, (from * HOUR, to * HOUR)).change(|it| {
        it.watched_between = (kind == Held).then(|| WatchedBetween {
            first: at(middle),
            last: at(middle),
        });
    })
}

/// Each store with a period in minutes, the claim, and a part of what it lacks.
#[trace("FR-280-AC-57")]
#[allow(clippy::too_many_lines, reason = "a table of sequences")]
#[test]
fn tc_2610_011_each_period_gives_the_claim_that_was_worked_out_by_hand() {
    use Claim::{CoveredOnly, NotComplete};
    let healed = vec![
        over(Held, (1, 9), 8, 9),
        over(Held, (500, 502), 10, 11),
        over(Held, (503, 510), 11, 12),
    ];
    let mut filled = healed.clone();
    filled.push(over(Held, (10, 499), 9, 10).change(|it| it.recorded = Some(at(13 * HOUR))));
    let instant = vec![
        over(Held, (1, 9), 8, 9),
        over(Held, (12, 20), 9, 10),
        over(Held, (21, 30), 10, 11),
    ];
    let paused = vec![over(Held, (1, 9), 8, 9), over(Held, (10, 19), 10, 11)];
    let with_empty = vec![
        over(Held, (1, 9), 8, 9),
        over(Empty, (10, 19), 9, 10),
        over(Held, (20, 29), 10, 11),
    ];
    let long = vec![over(Held, (1, 99), 8, 12).change(|it| {
        it.watched_between = Some(WatchedBetween {
            first: at(485),
            last: at(710),
        });
    })];
    let wider = vec![session(Held, (1, 9), (475, 545)).change(|it| {
        it.period = Some(period(480, 540));
        it.covered_until = Some(at(540));
        it.watched_between = Some(WatchedBetween {
            first: at(490),
            last: at(520),
        });
    })];
    let gap = vec![
        over(Incomplete, (1, 9), 8, 9).change(|it| it.covered_until = Some(at(500))),
        over(Held, (10, 19), 9, 10),
    ];
    let violated = vec![
        over(Violation, (1, 9), 8, 9).closed(),
        over(Held, (10, 19), 9, 10),
    ];
    let changed = |second: Standing| vec![over(Held, (1, 9), 8, 9), second];
    let next = |kind| over(kind, (10, 19), 9, 10).rule(2);
    let stated = changed(next(Held).replacing(&[1]));
    let not_stated = changed(next(Held));
    let nothing_new = changed(next(Empty).replacing(&[1]));
    let failed = vec![
        session(Held, (1, 9), (480, 530)),
        session(Incomplete, (10, 19), (530, 550)).change(|it| {
            it.period = Some(period(540, 600));
            it.covered_until = Some(at(540));
        }),
    ];
    let conflicting = vec![
        over(Held, (1, 9), 8, 9),
        over(Incomplete, (10, 19), 9, 10).change(|it| {
            it.covered_until = Some(at(600));
            it.is_doubtful = true;
        }),
    ];
    let unplaced = with_lines_between();
    let asked_from = |start| {
        let mut sessions = with_lines_between();
        sessions[1].period = Some(period(start, 620));
        sessions[1].covered_until = Some(at(start));
        sessions
    };
    let (placed, overlapping) = (asked_from(600), asked_from(599));
    // The later hour was recorded first, without a window close, and again at the end.
    let mut archive = asked_from(600);
    archive.swap(0, 1);
    for (session, recorded) in archive.iter_mut().zip([700, 710, 720]) {
        session.recorded = Some(at(recorded));
    }
    let mut damaged = healed.clone();
    damaged.push(over(Held, (511, 520), 12, 13).not_accepted());

    let hole = "events 10 to 499 are in no session, 2026-12-01T09:00:00Z to 2026-12-01T10:00:00Z";
    let pause = "Every recorded session held. No event number is missing. The source did not record from 2026-12-01T09:00:00Z to 2026-12-01T10:00:00Z.";
    for (name, sessions, asked, expected, lacks) in [
        ("before a hole", &healed, Some((480, 540)), Claim::Held, ""),
        ("after a hole", &healed, Some((600, 720)), Claim::Held, ""),
        ("over a hole", &healed, Some((480, 720)), NotComplete, hole),
        ("into a hole", &healed, Some((510, 570)), NotComplete, hole),
        (
            "out of a hole",
            &healed,
            Some((570, 630)),
            NotComplete,
            hole,
        ),
        ("in a hole", &healed, Some((555, 585)), NotComplete, hole),
        ("all with a hole", &healed, None, NotComplete, hole),
        (
            "before the first session",
            &healed,
            Some((420, 540)),
            NotComplete,
            "from 2026-12-01T07:00:00Z to 2026-12-01T08:00:00Z",
        ),
        ("a filled hole", &filled, Some((480, 720)), Claim::Held, ""),
        (
            "numbers missing at its end",
            &instant,
            Some((480, 540)),
            NotComplete,
            "events 10 to 11",
        ),
        (
            "numbers missing at its start",
            &instant,
            Some((540, 600)),
            NotComplete,
            "events 10 to 11",
        ),
        ("after them", &instant, Some((600, 660)), Claim::Held, ""),
        (
            "over a pause",
            &paused,
            Some((480, 660)),
            NotComplete,
            pause,
        ),
        ("after a pause", &paused, Some((600, 660)), Claim::Held, ""),
        (
            "nothing to check",
            &with_empty,
            Some((540, 600)),
            CoveredOnly,
            "",
        ),
        (
            "nothing to check in a part",
            &with_empty,
            Some((480, 660)),
            Claim::Held,
            "",
        ),
        (
            "between the watched events",
            &long,
            Some((540, 600)),
            CoveredOnly,
            "",
        ),
        ("a wider session", &wider, Some((480, 540)), Claim::Held, ""),
        (
            "after a gap",
            &gap,
            Some((480, 600)),
            NotComplete,
            "from 2026-12-01T08:20:00Z to 2026-12-01T09:00:00Z",
        ),
        (
            "with a closed violation",
            &violated,
            Some((480, 600)),
            Claim::Violation,
            "",
        ),
        (
            "after a closed violation",
            &violated,
            Some((540, 600)),
            Claim::Held,
            "",
        ),
        ("two rules", &stated, Some((480, 600)), Claim::Held, ""),
        (
            "two rules and no statement",
            &not_stated,
            Some((480, 600)),
            NotComplete,
            "no session states the change",
        ),
        (
            "nothing to check under the new rule",
            &nothing_new,
            Some((480, 600)),
            CoveredOnly,
            "",
        ),
        (
            "a session that covers nothing",
            &failed,
            Some((480, 540)),
            NotComplete,
            "from 2026-12-01T08:50:00Z to 2026-12-01T09:00:00Z",
        ),
        (
            "events in conflict",
            &conflicting,
            Some((480, 600)),
            NotComplete,
            "from 2026-12-01T09:00:00Z to 2026-12-01T10:00:00Z",
        ),
        (
            "one that is not accepted",
            &damaged,
            Some((480, 540)),
            NotComplete,
            "is not accepted",
        ),
        (
            "lines that ended at a later time",
            &unplaced,
            None,
            NotComplete,
            BY_LINES,
        ),
        (
            "after the session that they can come before",
            &unplaced,
            Some((600, 660)),
            Claim::Held,
            "",
        ),
        (
            "lines of a period that begins at the last close",
            &placed,
            None,
            Claim::Held,
            "",
        ),
        (
            "lines of a period that begins at the close of a session recorded later",
            &archive,
            None,
            Claim::Held,
            "",
        ),
        (
            "lines of a period that begins before the last close",
            &overlapping,
            None,
            NotComplete,
            BY_LINES,
        ),
        ("no session", &vec![], None, NotComplete, "no session"),
    ] {
        let found = claim(sessions, asked);
        assert_eq!(found.claim, expected, "{name}: {:?}", found.lacks);
        let words: Vec<String> = found.lacks.iter().map(ToString::to_string).collect();
        if lacks.is_empty() && expected != Claim::Violation {
            assert_eq!(words, Vec::<String>::new(), "{name}");
        }
        let is_named = lacks.is_empty() || words.iter().any(|word| word.contains(lacks));
        assert!(is_named, "{name}: {words:?}");
    }
    for asked in [(540, 540), (540, 480)] {
        let asked = period(asked.0, asked.1);
        let refused = period_claim(&healed, &series(&healed), Some(&asked));
        assert_eq!(
            refused.unwrap_err().to_string(),
            "a period has to end after it starts"
        );
    }
}

/// A pause is no loss. A hole is one, and so is what an incomplete session did not
/// judge, unless another session did.
#[trace("FR-280-AC-64")]
#[test]
fn tc_2610_012_only_events_that_no_session_judged_are_lost() {
    let words = |sessions: &[Standing]| -> Vec<String> {
        let lost = lost(sessions, &series(sessions));
        lost.iter().map(ToString::to_string).collect()
    };
    let none = Vec::<String>::new();
    let first = over(Held, (1, 9), 8, 9);
    assert_eq!(words(&[]), none);
    assert_eq!(words(&[first.clone(), over(Held, (10, 19), 10, 11)]), none);
    let holed = words(&[first.clone(), over(Held, (500, 502), 10, 11)]);
    assert_eq!(holed.len(), 1);
    assert!(holed[0].starts_with("events 10 to 499"), "{holed:?}");
    let gap = over(Incomplete, (10, 19), 9, 10).change(|it| it.covered_until = Some(at(560)));
    assert_eq!(
        words(&[first.clone(), gap.clone()]),
        ["no session judged every event from 2026-12-01T09:20:00Z to 2026-12-01T10:00:00Z"]
    );
    let again = over(Held, (10, 19), 9, 10).change(|it| it.recorded = Some(at(700)));
    assert_eq!(words(&[first, gap, again]), none);
    let before = format!("nothing says what came before 2026-12-01T09:00:00Z: {BY_LINES}");
    assert_eq!(words(&with_lines_between()), [before]);
}

/// Numbers that look random and are the same in every run.
struct Dice(u64);

impl Dice {
    fn below(&mut self, limit: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % limit
    }

    fn one_in(&mut self, chances: u64) -> bool {
        self.below(chances) == 0
    }
}

/// Up to five sessions, with holes, overlaps, events judged twice, statements and
/// sessions that say less than they should. Each has its own time of record.
fn store(dice: &mut Dice) -> Vec<Standing> {
    let mut sessions: Vec<Standing> = Vec::new();
    let (mut number, mut minute) = (1, 0);
    for index in 0..=dice.below(5) {
        if dice.one_in(4) {
            number += dice.below(4);
        }
        if dice.one_in(4) {
            minute += dice.below(4);
        }
        if dice.one_in(5) {
            (number, minute) = (1 + dice.below(number), dice.below(minute + 1));
        }
        let kind = match dice.below(12) {
            0 => Empty,
            1 => Incomplete,
            2 => NothingObserved,
            3 => Violation,
            _ => Held,
        };
        let length = 2 + dice.below(6);
        let own = session(kind, (number, number + length), (minute, minute + length));
        let own = own.change(|it| {
            let recorded = 200 + index * 10 + dice.below(10);
            it.recorded = Some(at(if dice.one_in(6) {
                recorded - 100
            } else {
                recorded
            }));
            it.closed = kind == Violation && !dice.one_in(3);
            it.is_doubtful = kind == Incomplete && dice.one_in(2);
        });
        let own = own.rule(1 + u8::from(dice.one_in(4)));
        let own = if dice.one_in(3) {
            own.replacing(&[1, 2])
        } else {
            own
        };
        sessions.push(match dice.below(30) {
            0 => own.by_hand(),
            1 => own.not_accepted(),
            2 => own.without_document(),
            3 => {
                let recorded = own.recorded.clone();
                let own = own.without_window(minute + length);
                own.change(|it| it.recorded = recorded)
            }
            _ => own,
        });
        number += length + 1;
        minute += length;
    }
    sessions
}

fn is_healthy(sessions: &[Standing]) -> bool {
    series(sessions).faults.is_empty()
}

/// The state is that of the set of sessions, a healthy criterion has what it needs,
/// a session that supports nothing never makes one healthy, and two new sessions
/// always can.
#[trace(
    "FR-280-AC-18",
    "FR-280-AC-23",
    "FR-280-AC-46",
    "FR-280-AC-51",
    "FR-280-AC-52",
    "FR-280-AC-53"
)]
#[test]
fn tc_2566_031_the_state_keeps_its_rules_for_every_store() {
    let mut dice = Dice(0x2566);
    let (mut healthy, mut unhealthy) = (0, 0);
    for _ in 0..20_000 {
        let sessions = store(&mut dice);
        let found: Series = series(&sessions);

        let backwards: Vec<Standing> = sessions.iter().rev().cloned().collect();
        let mirrored = series(&backwards).faults.into_iter();
        let mirrored: BTreeSet<(usize, Fault)> = mirrored
            .map(|(index, fault)| (sessions.len() - 1 - index, fault))
            .collect();
        let of_order: BTreeSet<(usize, Fault)> = found.faults.clone().into_iter().collect();
        assert_eq!(of_order, mirrored, "{sessions:?}");

        if found.faults.is_empty() {
            healthy += 1;
            let is_open = |it: &Standing| it.violation && !it.closed;
            assert!(!sessions.iter().any(is_open), "{sessions:?}");
            for newest in [found.by_period, found.by_timestamp] {
                let newest = newest.expect("a newest session");
                assert!(sessions[newest].supports, "{sessions:?}");
                assert!(!found.behind.contains_key(&newest), "{sessions:?}");
            }
            let newest = &sessions[found.in_force.expect("a rule in force")];
            for one in sessions.iter().filter(|it| it.version.is_some()) {
                let states =
                    |it: &Standing| it.recorded > one.recorded && it.replaces.contains(&digest(1));
                let is_stated = one.version == newest.version || sessions.iter().any(states);
                assert!(is_stated, "{sessions:?}");
            }
        } else {
            unhealthy += 1;
        }

        for kind in [Empty, Incomplete, NothingObserved, Violation] {
            let mut more = sessions.clone();
            let next = session(kind, (90, 99), (90, 99)).replacing(&[1, 2]);
            more.push(next.change(|it| it.recorded = Some(at(900))));
            assert!(!is_healthy(&more), "{kind:?} after {sessions:?}");
        }

        if sessions
            .iter()
            .all(|it| it.accepted || it.violation && it.document_missing)
        {
            let mut more: Vec<Standing> = sessions
                .into_iter()
                .map(|it| if it.violation { it.closed() } else { it })
                .collect();
            for (numbers, times) in [((900, 909), (900, 910)), ((910, 919), (910, 920))] {
                more.push(session(Held, numbers, times).replacing(&[1, 2]));
            }
            assert_eq!(faults(&more), [], "{more:?}");
        }
    }
    assert!(healthy > 1_000, "{healthy}");
    assert!(unhealthy > 1_000, "{unhealthy}");
}

/// No period that a hole reaches into is called complete, and none is called better
/// than a period inside it, except that a longer one can have something to check.
#[trace("FR-280-AC-58")]
#[test]
fn tc_2610_013_a_longer_period_never_has_a_better_claim() {
    let mut dice = Dice(0x2610);
    let mut seen = BTreeSet::new();
    for _ in 0..20_000 {
        let sessions = store(&mut dice);
        let found = series(&sessions);
        // A store covers some twenty minutes, so most periods have to be shorter.
        let start = dice.below(30);
        let end = start + 1 + dice.below(20);
        let inner_start = start + dice.below(10);
        let inner_end = end.saturating_sub(dice.below(10));
        if inner_start >= inner_end {
            continue;
        }
        let outer = claim(&sessions, Some((start, end))).claim;
        let inner = claim(&sessions, Some((inner_start, inner_end))).claim;
        let has_more = (outer, inner) == (Claim::Held, Claim::CoveredOnly);
        assert!(
            outer <= inner || has_more,
            "{outer:?} {inner:?} {sessions:?}"
        );
        seen.insert(outer);
        let asked = period(start, end);
        for hole in &found.holes {
            if hole.from <= asked.end && asked.start <= hole.to && hole.from == hole.to {
                assert!(outer <= Claim::NotComplete, "{sessions:?}");
            }
            if hole.from < asked.end && asked.start < hole.to {
                assert!(outer <= Claim::NotComplete, "{sessions:?}");
            }
        }
    }
    assert_eq!(seen.len(), 4, "{seen:?}");
}
