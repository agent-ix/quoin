// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The state of a suite of sessions, over every short history, held against the rule
//! stated a second time. The sessions follow each other under one rule, except in the
//! histories of two suites, which have holes, changes of the rule and sessions with
//! nothing to check.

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
    Fault, Moment, Period, Received, RuleVersion, Span, Standing, series,
};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

const HOUR: i64 = 3_600;
const DAY: i64 = 24 * HOUR;

/// A session as the test sees it. Times are seconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Seen {
    recorded: i64,
    period: Option<(i64, i64)>,
    outcome: Kind,
    is_accepted: bool,
    has_document: bool,
    is_closed: bool,
}

/// `Neither` stands for `nothing_observed` and for `incomplete`, which are the
/// same to the rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Pass,
    Neither,
    Violation,
}

fn at(seconds: i64) -> Moment {
    let time = OffsetDateTime::from_unix_timestamp(seconds).unwrap();
    Moment::parse(&time.format(&Rfc3339).unwrap()).unwrap()
}

impl Seen {
    fn new(outcome: Kind, recorded: i64, period: (i64, i64)) -> Self {
        Self {
            recorded,
            period: Some(period),
            outcome,
            is_accepted: true,
            has_document: true,
            is_closed: false,
        }
    }

    fn standing(&self) -> Standing {
        Standing {
            recorded: Some(at(self.recorded)),
            period: self.period.map(|(start, end)| Period {
                start: at(start),
                end: at(end),
            }),
            accepted: self.is_accepted,
            supports: self.is_accepted && self.outcome == Kind::Pass,
            violation: self.outcome == Kind::Violation,
            document_missing: !self.has_document,
            closed: self.is_closed,
            ..Standing::default()
        }
    }

    // The rule once more, in the words of FR-280 and not in those of the code.

    fn start(&self) -> i64 {
        self.period.map_or(self.recorded, |(start, _)| start)
    }

    fn end(&self) -> i64 {
        self.period.map_or(self.recorded, |(_, end)| end)
    }

    fn counts_as_pass(&self) -> bool {
        self.is_accepted && self.outcome == Kind::Pass && self.end() <= self.recorded + 300
    }

    /// By covered period: the latest end, then the latest start, then the record.
    fn reaches_further_than(&self, other: &Self) -> bool {
        if self.end() != other.end() {
            return self.end() > other.end();
        }
        if self.start() != other.start() {
            return self.start() > other.start();
        }
        self.recorded > other.recorded
    }

    fn stands(&self) -> bool {
        let is_violation = self.outcome == Kind::Violation;
        if is_violation && !self.is_closed {
            return false;
        }
        self.is_accepted || (is_violation && !self.has_document)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Suite {
    sessions: Vec<Seen>,
}

impl Suite {
    fn is_good(&self) -> bool {
        let all = &self.sessions;
        let newest = all
            .iter()
            .find(|one| all.iter().all(|other| !other.reaches_further_than(one)));
        let last = all
            .iter()
            .find(|one| all.iter().all(|other| other.recorded <= one.recorded));
        let (Some(newest), Some(last)) = (newest, last) else {
            return true;
        };
        all.iter().all(Seen::stands)
            && newest.counts_as_pass()
            && last.counts_as_pass()
            && all
                .iter()
                .filter(|session| session.outcome == Kind::Violation)
                .all(|violation| newest.end() > violation.end())
    }
}

fn standings(suite: &Suite) -> Vec<Standing> {
    suite.sessions.iter().map(Seen::standing).collect()
}

/// What the code under test says.
fn is_healthy(suite: &Suite) -> bool {
    series(&standings(suite)).faults.is_empty()
}

#[derive(Debug, Clone, Copy)]
enum Reach {
    Later,
    Same,
    Earlier,
}

#[derive(Debug, Clone, Copy)]
enum Clock {
    /// Recorded when it ended.
    Right,
    /// A clock that was slow, so that it is recorded before every other one.
    Slow,
    /// A clock that was fast, so that later sessions are recorded before it.
    Fast,
}

#[derive(Debug, Clone, Copy)]
enum Step {
    Session(Kind, Reach, Clock),
    /// The run of the last session cannot be read any more.
    DamageRun,
    DamageDocument,
    RemoveDocument,
    /// One attestation lists every violation that is open.
    Close,
}

fn steps() -> Vec<Step> {
    let mut steps = vec![
        Step::DamageRun,
        Step::DamageDocument,
        Step::RemoveDocument,
        Step::Close,
    ];
    for kind in [Kind::Pass, Kind::Neither, Kind::Violation] {
        for reach in [Reach::Later, Reach::Same, Reach::Earlier] {
            for clock in [Clock::Right, Clock::Slow, Clock::Fast] {
                steps.push(Step::Session(kind, reach, clock));
            }
        }
    }
    steps
}

/// The suite after `step`, as the store would hold it. `None` when the step has
/// nothing to act on.
fn after(suite: &Suite, step: Step, day: i64) -> Option<Suite> {
    let mut suite = suite.clone();
    let periods = suite.sessions.iter().filter_map(|session| session.period);
    let furthest = periods.map(|(_, end)| end).max();
    match step {
        Step::Session(kind, reach, clock) => {
            let end = match (reach, furthest) {
                (Reach::Later, None) => 0,
                (_, None) => return None,
                (Reach::Later, Some(end)) => end + HOUR,
                (Reach::Same, Some(end)) => end,
                (Reach::Earlier, Some(end)) => end - 10 * HOUR,
            };
            let recorded = match clock {
                Clock::Right => day * DAY,
                Clock::Slow => -day * DAY,
                Clock::Fast => (100 + day) * DAY,
            };
            suite
                .sessions
                .push(Seen::new(kind, recorded, (end - HOUR, end)));
        }
        Step::DamageRun | Step::DamageDocument | Step::RemoveDocument => {
            let last = suite.sessions.last_mut()?;
            last.is_accepted = false;
            if !matches!(step, Step::DamageRun) {
                last.period = None;
                last.has_document = matches!(step, Step::DamageDocument);
            }
            // The attestation that lists the changed file closes nothing any
            // more, and it can list every violation of the suite.
            if last.is_closed {
                for session in &mut suite.sessions {
                    session.is_closed = false;
                }
            }
        }
        Step::Close => {
            let is_open =
                |session: &&mut Seen| session.outcome == Kind::Violation && !session.is_closed;
            let mut closes = false;
            for session in suite.sessions.iter_mut().filter(is_open) {
                session.is_closed = true;
                closes = true;
            }
            closes.then_some(())?;
        }
    }
    Some(suite)
}

/// Every history of up to four steps. A state that two histories lead to is
/// looked at once, because the function sees nothing but the state.
#[trace("FR-280-AC-25")]
#[test]
fn tc_1555_040_every_short_history_gives_the_state_that_the_rule_gives() {
    let steps = steps();
    let mut reached = BTreeSet::from([Suite::default()]);
    let (mut healthy, mut unhealthy) = (0_u32, 0_u32);
    for day in 1..=4 {
        let mut next = BTreeSet::new();
        for before in &reached {
            for step in &steps {
                let Some(suite) = after(before, *step, day) else {
                    continue;
                };
                let expected = suite.is_good();
                assert_eq!(is_healthy(&suite), expected, "{step:?} on {before:?}");
                if expected {
                    healthy += 1;
                } else {
                    unhealthy += 1;
                }
                if day < 4 {
                    next.insert(suite);
                }
            }
        }
        reached = next;
    }
    assert!(healthy > 1_000, "{healthy}");
    assert!(unhealthy > 1_000, "{unhealthy}");
}

/// What a step adds to one of two suites. The sessions of a suite come one after the
/// other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Next {
    Held,
    /// Complete, with nothing that the rule had to check.
    Empty,
    Incomplete,
    Violated,
    /// Held, after events that no session received.
    AfterHole,
    /// Held, under a rule that the suite did not have.
    NewRule,
    /// The same, and it says that the rule before it was replaced.
    StatedRule,
    /// A person closes every violation of the suite.
    Closing,
}

const NEXT: [Next; 8] = [
    Next::Held,
    Next::Empty,
    Next::Incomplete,
    Next::Violated,
    Next::AfterHole,
    Next::NewRule,
    Next::StatedRule,
    Next::Closing,
];

/// The sessions of one suite, each with what it was, its rule, and whether its violation
/// is closed.
#[derive(Debug, Clone, Default)]
struct Told {
    sessions: Vec<(Next, u8, bool)>,
}

impl Told {
    /// The suite after `next`. `None` when there is nothing to close.
    fn then(&self, next: Next) -> Option<Self> {
        let mut told = self.clone();
        if next == Next::Closing {
            let sessions = told.sessions.iter_mut();
            let mut open = sessions.filter(|(kind, _, closed)| *kind == Next::Violated && !closed);
            open.next()?.2 = true;
            open.for_each(|(_, _, closed)| *closed = true);
            return Some(told);
        }
        let rule = told.sessions.last().map_or(1, |(_, rule, _)| *rule);
        let is_new = matches!(next, Next::NewRule | Next::StatedRule);
        told.sessions.push((next, rule + u8::from(is_new), false));
        Some(told)
    }

    fn standings(&self) -> Vec<Standing> {
        let digits = |rule: u8| format!("{rule:x}").repeat(64);
        let mut number = 1;
        let mut standings = Vec::new();
        for (hour, (kind, rule, closed)) in (0..).zip(&self.sessions) {
            number += if *kind == Next::AfterHole { 5 } else { 0 };
            let (opened, end) = (at(hour * HOUR), at((hour + 1) * HOUR));
            let has_held = matches!(
                kind,
                Next::Held | Next::AfterHole | Next::NewRule | Next::StatedRule
            );
            standings.push(Standing {
                recorded: Some(end.clone()),
                period: Some(Period {
                    start: opened.clone(),
                    end: end.clone(),
                }),
                accepted: true,
                supports: has_held,
                violation: *kind == Next::Violated,
                closed: *closed,
                received: Received::Windows,
                version: Some(RuleVersion {
                    clause: "Access".to_owned(),
                    digest: format!("sha256:{}", digits(*rule)),
                    request_digest: format!("sha256:{}", digits(0)),
                }),
                replaces: (*kind == Next::StatedRule)
                    .then(|| digits(rule - 1))
                    .into_iter()
                    .collect(),
                span: Some(Span {
                    first: number,
                    last: number + 8,
                    opened,
                    closed: end,
                }),
                ..Standing::default()
            });
            number += 9;
        }
        standings
    }

    // The rule in the words of FR-280 once more.

    fn is_good(&self) -> bool {
        let Some(((last, ..), before)) = self.sessions.split_last() else {
            return true;
        };
        let has_open = |(kind, _, closed): &(Next, u8, bool)| *kind == Next::Violated && !closed;
        // A new rule has the next number, so the session that brings it has to state it.
        let is_silent = |(kind, ..): &(Next, u8, bool)| *kind == Next::NewRule;
        let has_changed = self.sessions.iter().skip(1).any(is_silent);
        let is_support = match last {
            Next::Held | Next::NewRule | Next::StatedRule => true,
            Next::AfterHole => before.is_empty(),
            Next::Empty | Next::Incomplete | Next::Violated | Next::Closing => false,
        };
        !self.sessions.iter().any(has_open) && !has_changed && is_support
    }
}

/// Every history of up to four steps in two suites. No suite makes up for the other.
#[trace(
    "FR-280-AC-23",
    "FR-280-AC-25",
    "FR-280-AC-49",
    "FR-280-AC-51",
    "FR-280-AC-53"
)]
#[test]
fn tc_2566_032_every_short_history_of_two_suites_gives_the_state_that_the_rule_gives() {
    let is_healthy = |told: &Told| series(&told.standings()).faults.is_empty();
    let mut reached = vec![[Told::default(), Told::default()]];
    let (mut healthy, mut unhealthy) = (0_u32, 0_u32);
    for _ in 1..=4 {
        let mut next = Vec::new();
        for before in &reached {
            for (step, suite) in NEXT.iter().flat_map(|step| [(*step, 0), (*step, 1)]) {
                let Some(told) = before[suite].then(step) else {
                    continue;
                };
                let mut suites = before.clone();
                suites[suite] = told;
                let expected = suites.iter().all(Told::is_good);
                let found = suites.iter().all(is_healthy);
                assert_eq!(found, expected, "{suites:?}");
                if expected {
                    healthy += 1;
                } else {
                    unhealthy += 1;
                }
                next.push(suites);
            }
        }
        reached = next;
    }
    assert!(healthy > 1_000, "{healthy}");
    assert!(unhealthy > 1_000, "{unhealthy}");
}

fn faults(suites: &[Suite]) -> Vec<Vec<(usize, Fault)>> {
    suites
        .iter()
        .map(|suite| series(&standings(suite)).faults.into_iter().collect())
        .collect()
}

fn suite(sessions: &[Seen]) -> Suite {
    Suite {
        sessions: sessions.to_vec(),
    }
}

/// A session over one day that is recorded on another.
fn over(kind: Kind, day: i64, recorded: i64) -> Seen {
    Seen::new(kind, recorded * DAY, ((day - 1) * DAY, day * DAY))
}

/// A day far in the future.
const FAR: i64 = 30_000;

#[trace("FR-280-AC-23", "FR-280-AC-26")]
#[test]
fn tc_1555_041_the_newest_session_decides_in_both_orders() {
    use Kind::{Neither, Pass};
    for (name, sessions, expected) in [
        ("a pass", vec![over(Pass, 1, 1)], vec![]),
        (
            "nothing ever passed",
            vec![over(Neither, 1, 1)],
            vec![(0, Fault::NotAPass)],
        ),
        (
            "an older period recorded later",
            vec![over(Neither, 2, 2), over(Pass, 1, 3)],
            vec![(0, Fault::NotAPass)],
        ),
        (
            "the latest period recorded earlier",
            vec![over(Pass, 3, 3), over(Neither, 2, 4)],
            vec![(1, Fault::NotAPass)],
        ),
        (
            "a later pass",
            vec![over(Neither, 2, 2), over(Pass, 3, 3)],
            vec![],
        ),
        (
            "a mistaken end far ahead",
            vec![over(Pass, FAR, 1), over(Neither, 31, 31), over(Pass, 5, 32)],
            vec![(0, Fault::Ahead)],
        ),
    ] {
        assert_eq!(faults(&[suite(&sessions)]), [expected], "{name}");
    }
}

#[trace("FR-280-AC-26")]
#[test]
fn tc_1555_042_a_period_may_end_300_seconds_after_its_record() {
    let ahead = |seconds: i64| {
        let session = Seen::new(Kind::Pass, DAY, (0, DAY + seconds));
        faults(&[suite(&[session])])
    };
    assert_eq!(ahead(300), [vec![]]);
    assert_eq!(ahead(301), [vec![(0, Fault::Ahead)]]);
}

#[trace("FR-280-AC-18", "FR-280-AC-19", "FR-280-AC-21", "FR-280-AC-26")]
#[test]
fn tc_1555_043_a_violation_is_open_until_closed_and_then_needs_a_later_pass() {
    use Kind::{Pass, Violation};
    let closed = |day, recorded| Seen {
        is_closed: true,
        ..over(Violation, day, recorded)
    };
    let open = vec![(0, Fault::OpenViolation)];
    let nothing_later = vec![(0, Fault::NoLaterPass)];
    let other = suite(&[over(Pass, 9, 9)]);
    let later = over(Pass, 3, 3);
    let violated = suite(&[over(Violation, 1, 1), later]);
    assert_eq!(
        faults(std::slice::from_ref(&violated)),
        std::slice::from_ref(&open),
        "a later pass closes nothing"
    );
    assert_eq!(faults(&[violated, other.clone()]), [open.clone(), vec![]]);
    assert_eq!(faults(&[suite(&[closed(1, 1), later])]), [vec![]]);
    for sessions in [
        vec![closed(2, 2)],
        vec![closed(2, 2), over(Pass, 1, 3)],
        vec![closed(2, 2), over(Pass, 2, 3)],
    ] {
        let found = faults(&[suite(&sessions), other.clone()]);
        assert_eq!(found, [nothing_later.clone(), vec![]], "{sessions:?}");
    }
    assert_eq!(
        faults(&[suite(&[over(Violation, 1, 1), closed(2, 2), later])]),
        [open],
        "closing one leaves the other open"
    );
    // The pass that reaches furthest is over a time that had not come yet.
    assert_eq!(
        faults(&[suite(&[
            over(Pass, FAR, 1),
            closed(31, 31),
            over(Pass, 5, 32)
        ])]),
        [vec![(0, Fault::Ahead)]]
    );
}
