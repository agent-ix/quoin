// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The state of the suites of sessions of one criterion, over every short
//! history, held against the rule stated a second time.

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
    Fault, Retirement, Standing, SuiteSessions, collectable, suite_states,
};
use time::OffsetDateTime;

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
        let at = |seconds| OffsetDateTime::from_unix_timestamp(seconds).unwrap();
        Standing {
            recorded: Some(at(self.recorded)),
            period: self.period.map(|(start, end)| (at(start), at(end))),
            accepted: self.is_accepted,
            pass: self.is_accepted && self.outcome == Kind::Pass,
            violation: self.outcome == Kind::Violation,
            document_missing: !self.has_document,
            closed: self.is_closed,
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

/// What a signed inspection asks of a suite, with how many of its sessions there
/// were then.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
enum Ask {
    #[default]
    Nothing,
    /// It lists all but the oldest.
    Part(usize),
    /// It lists all.
    Whole(usize),
    /// It lists all, and a file of them changed since.
    Changed(usize),
}

#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Suite {
    sessions: Vec<Seen>,
    ask: Ask,
}

impl Suite {
    fn is_listed(&self, index: usize) -> bool {
        match self.ask {
            Ask::Nothing => false,
            Ask::Part(count) => (1..count).contains(&index),
            Ask::Whole(count) | Ask::Changed(count) => index < count,
        }
    }

    /// A further session ends what a whole list asks for.
    fn retirement(&self) -> Retirement {
        match self.ask {
            Ask::Whole(count) if count == self.sessions.len() => Retirement::Signed,
            Ask::Changed(count) if count == self.sessions.len() => Retirement::Asked,
            _ => Retirement::None,
        }
    }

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

    fn reaches(&self) -> i64 {
        self.sessions.iter().map(Seen::end).max().unwrap()
    }
}

fn may_be_healthy(suites: &[Suite; 2]) -> bool {
    let holding: Vec<&Suite> = suites
        .iter()
        .filter(|suite| !suite.sessions.is_empty())
        .collect();
    holding.iter().all(|suite| {
        let has_successor = || {
            holding.iter().any(|other| {
                other.retirement() == Retirement::None
                    && other.is_good()
                    && other.reaches() > suite.reaches()
            })
        };
        match suite.retirement() {
            Retirement::None => suite.is_good(),
            Retirement::Asked => suite.is_good() && has_successor(),
            Retirement::Signed => has_successor(),
        }
    })
}

fn sessions(suite: &Suite) -> SuiteSessions {
    SuiteSessions {
        sessions: suite.sessions.iter().map(Seen::standing).collect(),
        retirement: suite.retirement(),
    }
}

/// What the code under test says.
fn is_healthy(suites: &[Suite; 2]) -> bool {
    let holding: Vec<SuiteSessions> = suites
        .iter()
        .filter(|suite| !suite.sessions.is_empty())
        .map(sessions)
        .collect();
    suite_states(&holding)
        .iter()
        .all(|state| state.faults.is_empty())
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
    /// One attestation lists every session and asks to retire the suite.
    Retire,
    /// One lists all but the oldest session and asks the same.
    RetireInPart,
    /// A file of a retired suite is written anew and says what it said.
    Rewrite,
    Collect,
}

fn steps() -> Vec<Step> {
    let mut steps = vec![
        Step::DamageRun,
        Step::DamageDocument,
        Step::RemoveDocument,
        Step::Close,
        Step::Retire,
        Step::RetireInPart,
        Step::Rewrite,
        Step::Collect,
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

/// The suites after `step` in one of them, as the store would hold them.
/// `None` when the step has nothing to act on.
fn after(suites: &[Suite; 2], index: usize, step: Step, day: i64) -> Option<[Suite; 2]> {
    let mut suites = suites.clone();
    // The two suites cover the same periods, so either can reach further.
    let furthest = suites
        .iter()
        .flat_map(|suite| &suite.sessions)
        .filter_map(|session| session.period)
        .map(|(_, end)| end)
        .max();
    let suite = &mut suites[index];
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
            let was_listed = suite.is_listed(suite.sessions.len().checked_sub(1)?);
            if let (true, Ask::Whole(count)) = (was_listed, suite.ask) {
                suite.ask = Ask::Changed(count);
            }
            let last = suite.sessions.last_mut()?;
            last.is_accepted = false;
            if !matches!(step, Step::DamageRun) {
                last.period = None;
                last.has_document = matches!(step, Step::DamageDocument);
            }
            // The attestation that lists the changed file closes nothing any
            // more, and it can list every violation of the suite.
            if last.is_closed || was_listed {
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
        Step::Retire => {
            if suite.sessions.is_empty() || suite.retirement() == Retirement::Signed {
                return None;
            }
            suite.ask = Ask::Whole(suite.sessions.len());
            for session in &mut suite.sessions {
                session.is_closed = session.outcome == Kind::Violation;
            }
        }
        Step::RetireInPart => {
            if suite.sessions.len() < 2 || suite.ask != Ask::Nothing {
                return None;
            }
            suite.ask = Ask::Part(suite.sessions.len());
            for session in suite.sessions.iter_mut().skip(1) {
                session.is_closed = session.outcome == Kind::Violation;
            }
        }
        Step::Rewrite => {
            let Ask::Whole(count) = suite.ask else {
                return None;
            };
            suite.ask = Ask::Changed(count);
            for session in &mut suite.sessions {
                session.is_closed = false;
            }
        }
        Step::Collect => {
            let removed = collectable(&sessions(suite).sessions, suite.ask != Ask::Nothing);
            // What an attestation lists stays.
            let kept: Vec<Seen> = suite
                .sessions
                .iter()
                .enumerate()
                .filter(|(index, _)| !removed.contains(index) || suite.is_listed(*index))
                .map(|(_, session)| *session)
                .collect();
            if kept.len() == suite.sessions.len() {
                return None;
            }
            suite.sessions = kept;
        }
    }
    Some(suites)
}

/// Every history of up to four steps. A state that two histories lead to is
/// looked at once, because the function sees nothing but the state.
#[trace("FR-280-AC-25", "FR-280-AC-22")]
#[test]
fn tc_1555_040_every_short_history_gives_the_state_that_the_rule_gives() {
    let steps = steps();
    let mut reached = BTreeSet::from([[Suite::default(), Suite::default()]]);
    let (mut healthy, mut unhealthy) = (0_u32, 0_u32);
    for day in 1..=4 {
        let mut next = BTreeSet::new();
        for before in &reached {
            for index in 0..2 {
                for step in &steps {
                    let Some(suites) = after(before, index, *step, day) else {
                        continue;
                    };
                    let expected = may_be_healthy(&suites);
                    assert_eq!(is_healthy(&suites), expected, "{step:?} on {before:?}");
                    if matches!(step, Step::Collect) {
                        assert_eq!(expected, may_be_healthy(before), "gc on {before:?}");
                    }
                    if expected {
                        healthy += 1;
                    } else {
                        unhealthy += 1;
                    }
                    if day < 4 {
                        next.insert(suites);
                    }
                }
            }
        }
        reached = next;
    }
    assert!(healthy > 1_000, "{healthy}");
    assert!(unhealthy > 1_000, "{unhealthy}");
}

fn faults(suites: &[Suite]) -> Vec<Vec<(usize, Fault)>> {
    let sessions: Vec<SuiteSessions> = suites.iter().map(sessions).collect();
    suite_states(&sessions)
        .into_iter()
        .map(|state| state.faults.into_iter().collect())
        .collect()
}

fn suite(sessions: &[Seen]) -> Suite {
    Suite {
        sessions: sessions.to_vec(),
        ask: Ask::Nothing,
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

#[trace("FR-280-AC-29")]
#[test]
fn tc_1555_044_a_retired_suite_needs_another_that_reaches_further() {
    use Kind::{Neither, Pass, Violation};
    let retire = |sessions: &[Seen]| Suite {
        ask: Ask::Whole(sessions.len()),
        ..suite(sessions)
    };
    let retired = retire(&[over(Violation, 1, 1), over(Neither, 5, 5)]);
    let behind = vec![(1, Fault::NothingFurther)];
    let with = |other: Suite| faults(&[retired.clone(), other]);
    assert_eq!(
        faults(std::slice::from_ref(&retired)),
        std::slice::from_ref(&behind)
    );
    assert_eq!(with(suite(&[over(Pass, 6, 6)])), [vec![], vec![]]);
    assert_eq!(with(suite(&[over(Pass, 5, 6)])), [behind.clone(), vec![]]);
    assert_eq!(with(suite(&[over(Pass, 4, 6)])), [behind.clone(), vec![]]);
    assert_eq!(
        with(suite(&[over(Neither, 6, 6)])),
        [behind.clone(), vec![(0, Fault::NotAPass)]]
    );
    assert_eq!(
        with(retire(&[over(Pass, 6, 6)])),
        [behind, vec![(0, Fault::NothingFurther)]]
    );
}

/// The reader cannot tell whether the suite is retired: it is healthy only when
/// it would be so both ways.
#[trace("FR-280-AC-29", "FR-185-AC-19")]
#[test]
fn tc_1555_046_a_suite_that_may_be_retired_counts_as_the_worse_of_both() {
    use Kind::{Neither, Pass, Violation};
    let asked = |sessions: &[Seen]| Suite {
        ask: Ask::Changed(sessions.len()),
        ..suite(sessions)
    };
    let good = asked(&[over(Pass, 5, 5)]);
    let behind = vec![(0, Fault::NothingFurther)];
    assert_eq!(
        faults(std::slice::from_ref(&good)),
        std::slice::from_ref(&behind)
    );
    let further = suite(&[over(Pass, 6, 6)]);
    assert_eq!(faults(&[good.clone(), further.clone()]), [vec![], vec![]]);
    let level = suite(&[over(Pass, 5, 6)]);
    assert_eq!(faults(&[good.clone(), level]), [behind.clone(), vec![]]);
    // It is no successor of another one either.
    let retired = Suite {
        ask: Ask::Whole(1),
        ..suite(&[over(Neither, 1, 1)])
    };
    assert_eq!(faults(&[retired, good]), [behind.clone(), behind]);
    // Its own faults stay.
    for (kind, fault) in [
        (Violation, Fault::OpenViolation),
        (Neither, Fault::NotAPass),
    ] {
        let bad = asked(&[over(kind, 5, 5)]);
        let found = faults(&[bad, further.clone()]);
        assert_eq!(found, [vec![(0, fault)], vec![]], "{kind:?}");
    }
}

#[trace("FR-280-AC-22")]
#[test]
fn tc_1555_045_collection_keeps_what_decides_the_state() {
    use Kind::{Neither, Pass, Violation};
    let removed = |all: &[Seen]| collectable(&sessions(&suite(all)).sessions, false);
    let all = [
        over(Pass, 1, 1),
        over(Violation, 2, 2),
        over(Pass, 9, 3),
        over(Neither, 3, 4),
        over(Pass, 4, 5),
    ];
    assert_eq!(removed(&all), BTreeSet::from([0, 3]));
    assert_eq!(
        collectable(&sessions(&suite(&all)).sessions, true),
        BTreeSet::new(),
        "an inspection asks to retire the suite"
    );
    let mut damaged = all;
    damaged[0].is_accepted = false;
    assert_eq!(removed(&damaged), BTreeSet::new());
}
