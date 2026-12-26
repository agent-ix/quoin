// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Cases worked by hand from the requirement text, at least one for each clause.
//!
//! Each expected value was written down from the text, before the code that
//! decides it was read and before the model ran on it.

use std::collections::BTreeMap;

use super::model::{
    Bad, Binding, Change, EVENT_LIMIT, Event, Fault, Files, Hole, Input, Kind, Line, LostClose,
    Outcome, Reason, Record, Track, Verdict,
};

/// The time at which every session here ended.
pub(crate) const ENDED: i64 = 1_000;

fn event(seq: u64, time: i64, kind: Kind) -> Line {
    Line::Event(Event {
        seq,
        time,
        kind,
        body: 0,
        offset: 0,
    })
}
/// An access.
fn a(seq: u64, time: i64) -> Line {
    event(seq, time, Kind::Access)
}
/// An audit.
fn u(seq: u64, time: i64) -> Line {
    event(seq, time, Kind::Audit)
}
/// A window close: number, time, opened, events, accesses.
fn c(seq: u64, time: i64, opened: i64, events: u64, accesses: u64) -> Line {
    event(
        seq,
        time,
        Kind::Close {
            opened,
            events,
            accesses,
        },
    )
}
fn bad(why: Bad) -> Line {
    Line::Refused(why)
}
/// The same number with other content.
fn other(line: Line) -> Line {
    match line {
        Line::Event(event) => Line::Event(Event { body: 1, ..event }),
        Line::Refused(_) => line,
    }
}

/// Two whole windows: 0 to 20 and 20 to 40, each with an access and its audit.
fn two_windows() -> Vec<Line> {
    vec![
        a(1, 10),
        u(2, 11),
        c(3, 20, 0, 2, 1),
        a(4, 30),
        u(5, 31),
        c(6, 40, 20, 2, 1),
    ]
}
/// Three windows, of which the close of the second, number 6, was lost.
fn lost_close() -> Vec<Line> {
    [swap(5, &[]), vec![a(7, 50), u(8, 51), c(9, 60, 40, 2, 1)]].concat()
}
/// `two_windows` with the line at `at` replaced by `with`.
fn swap(at: usize, with: &[Line]) -> Vec<Line> {
    let mut lines = two_windows();
    lines.splice(at..=at, with.iter().copied());
    lines
}

pub(crate) struct SessionCase {
    pub(crate) name: &'static str,
    /// The clause that decides it. Requirements of FR-061 by section.
    pub(crate) clause: &'static str,
    pub(crate) input: Input,
    pub(crate) outcome: Outcome,
    pub(crate) reasons: Vec<Reason>,
    pub(crate) covered_until: i64,
}

fn case(
    name: &'static str,
    clause: &'static str,
    lines: Vec<Line>,
    asked: Option<(i64, i64)>,
    expected: (Outcome, &[Reason], i64),
) -> SessionCase {
    SessionCase {
        name,
        clause,
        input: Input {
            lines,
            asked,
            verdicts: BTreeMap::new(),
            change: Change::Never,
            ended: ENDED,
            join: false,
            limit: EVENT_LIMIT,
        },
        outcome: expected.0,
        reasons: expected.1.to_vec(),
        covered_until: expected.2,
    }
}
fn verdict(mut case: SessionCase, close: u64, verdict: Verdict) -> SessionCase {
    case.input.verdicts.insert(close, verdict);
    case
}
fn change(mut case: SessionCase, change: Change) -> SessionCase {
    case.input.change = change;
    case
}

pub(crate) fn sessions() -> Vec<SessionCase> {
    let mut all = received();
    all.extend(windows());
    all.extend(verdicts());
    all
}

/// "What the consumer counts as received" and the end of a session.
fn received() -> Vec<SessionCase> {
    use Outcome::{Incomplete, NothingObserved, Pass};
    use Reason::{
        EventRefused, NoSubjectEvent, NoWindow, SequenceConflict, SequenceGap, StreamCut,
        WindowMismatch,
    };
    const PERIOD: Option<(i64, i64)> = Some((0, 40));
    let whole = two_windows;
    vec![
        case("complete", "outcome 4", whole(), PERIOD, (Pass, &[], 40)),
        case(
            "complete, no period asked for",
            "outcome 4",
            whole(),
            None,
            (Pass, &[], 40),
        ),
        case(
            "no event",
            "a session that received no event gives no_window and no stream_cut",
            vec![],
            PERIOD,
            (Incomplete, &[NoWindow], 0),
        ),
        case(
            "no event, no period asked for",
            "without a window close, both are the time at which the session ended",
            vec![],
            None,
            (Incomplete, &[NoWindow], ENDED),
        ),
        case(
            "open: events and no close",
            "stream_cut, no_window",
            vec![a(1, 10), u(2, 11)],
            PERIOD,
            (Incomplete, &[NoWindow, StreamCut], 0),
        ),
        case(
            "truncated inside the second window",
            "an event after the last window close is in an unfinished window",
            whole()[..4].to_vec(),
            PERIOD,
            (Incomplete, &[StreamCut], 20),
        ),
        case(
            "truncated inside the second window, no period asked for",
            "stream_cut",
            whole()[..4].to_vec(),
            None,
            (Incomplete, &[StreamCut], 20),
        ),
        case(
            "truncated at a window close",
            "the windows do not reach to period.end",
            whole()[..3].to_vec(),
            PERIOD,
            (Incomplete, &[StreamCut], 20),
        ),
        case(
            "truncated at a window close, no period asked for",
            "What stays undetected: a loss after the last event received",
            whole()[..3].to_vec(),
            None,
            (Pass, &[], 20),
        ),
        case(
            "only an end line",
            "a line that breaks the event schema is refused",
            vec![bad(Bad::EndLine)],
            PERIOD,
            (Incomplete, &[EventRefused, NoWindow], 0),
        ),
        case(
            "every line from another system",
            "names another source: event_refused",
            vec![bad(Bad::OtherSource); 6],
            PERIOD,
            (Incomplete, &[EventRefused, NoWindow], 0),
        ),
        case(
            "one line of another system in a whole stream",
            "event_refused",
            swap(1, &[u(2, 11), bad(Bad::OtherSource)]),
            PERIOD,
            (Incomplete, &[EventRefused], 40),
        ),
        case(
            "an empty line at the end",
            "an empty line is damaged",
            swap(5, &[c(6, 40, 20, 2, 1), bad(Bad::Empty)]),
            None,
            (Incomplete, &[EventRefused], 40),
        ),
        case(
            "a refused close in the middle is a lost one",
            "its number is a gap; the window after it is still run",
            vec![
                a(1, 10),
                u(2, 11),
                c(3, 20, 0, 2, 1),
                a(4, 30),
                bad(Bad::Second60),
                c(6, 50, 40, 0, 0),
            ],
            Some((0, 50)),
            (Incomplete, &[SequenceGap, EventRefused, WindowMismatch], 20),
        ),
        case(
            "an access twice",
            "duplicates count once",
            swap(0, &[a(1, 10), a(1, 10)]),
            PERIOD,
            (Pass, &[], 40),
        ),
        case(
            "a late copy of an event of an earlier window",
            "duplicates count once",
            swap(4, &[u(5, 31), a(1, 10)]),
            PERIOD,
            (Pass, &[], 40),
        ),
        case(
            "closed twice with the same close",
            "duplicates count once",
            swap(2, &[c(3, 20, 0, 2, 1), c(3, 20, 0, 2, 1)]),
            PERIOD,
            (Pass, &[], 40),
        ),
        case(
            "closed twice with the same number and other counts",
            "sequence_conflict; the first event received with a number stands",
            swap(2, &[c(3, 20, 0, 2, 1), c(3, 20, 0, 2, 0)]),
            PERIOD,
            (Incomplete, &[SequenceConflict], 40),
        ),
        case(
            "closed twice, the second with a number of its own",
            "zero is a valid count",
            vec![a(1, 10), u(2, 11), c(3, 20, 0, 2, 1), c(4, 40, 20, 0, 0)],
            PERIOD,
            (Pass, &[], 40),
        ),
        case(
            "two events of a window in the wrong order",
            "a late event is a conflict and fills no gap; the window is not run",
            vec![u(2, 11), a(1, 10), c(3, 20, 0, 2, 1)],
            Some((0, 20)),
            (Incomplete, &[SequenceGap, SequenceConflict], 0),
        ),
        case(
            "a number used twice before the close",
            "no conflict with a number of the range came before the close",
            swap(1, &[u(2, 11), other(u(2, 11))]),
            PERIOD,
            (Incomplete, &[SequenceConflict], 0),
        ),
        case(
            "a number used twice, seen after the close",
            "the window was run and is covered",
            swap(3, &[other(u(2, 11)), a(4, 30)]),
            PERIOD,
            (Incomplete, &[SequenceConflict], 40),
        ),
        verdict(
            case(
                "a violation and a cut line after the end of the period",
                "a session ends at the first close not before period.end",
                [
                    whole(),
                    vec![a(7, 50), u(8, 51), c(9, 60, 40, 2, 1), bad(Bad::CutShort)],
                ]
                .concat(),
                PERIOD,
                (Pass, &[], 40),
            ),
            9,
            Verdict::Broken(Some(7)),
        ),
        case(
            "a period of one instant",
            "the two may be the same instant",
            whole(),
            Some((5, 5)),
            (Pass, &[], 20),
        ),
        case(
            "only closes, no event in them",
            "outcome 3",
            vec![c(1, 20, 0, 0, 0), c(2, 40, 20, 0, 0)],
            PERIOD,
            (NothingObserved, &[NoSubjectEvent], 40),
        ),
        case(
            "audits and no access",
            "outcome 3",
            vec![u(1, 10), c(2, 40, 0, 1, 0)],
            PERIOD,
            (NothingObserved, &[NoSubjectEvent], 40),
        ),
        case(
            "confirmed empty, with a refused line",
            "outcome 2 comes before outcome 3",
            vec![bad(Bad::RepeatedMember), c(1, 40, 0, 0, 0)],
            PERIOD,
            (Incomplete, &[EventRefused], 40),
        ),
    ]
}

/// "Windows and gaps".
fn windows() -> Vec<SessionCase> {
    use Outcome::{Incomplete, Pass};
    use Reason::{SequenceGap, StreamCut, VerdictUndecided, WindowMismatch};
    const PERIOD: Option<(i64, i64)> = Some((0, 40));
    let long = |events: u64| {
        let mut lines = vec![a(1, 1)];
        lines.extend((2..=events).map(|seq| u(seq, 2)));
        lines.push(c(events + 1, 40, 0, events, 1));
        lines
    };
    vec![
        case(
            "a lost access",
            "sequence_gap; a window with a lost event is not run",
            swap(3, &[]),
            PERIOD,
            (Incomplete, &[SequenceGap], 20),
        ),
        case(
            "a lost audit",
            "sequence_gap",
            swap(4, &[]),
            PERIOD,
            (Incomplete, &[SequenceGap], 20),
        ),
        case(
            "a lost first event",
            "the first number is the lower of the first received and of the first range",
            swap(0, &[]),
            None,
            (Incomplete, &[SequenceGap], 0),
        ),
        case(
            "a lost close",
            "the range does not begin after the close before it; events in no range",
            lost_close(),
            Some((0, 60)),
            (Incomplete, &[SequenceGap, WindowMismatch], 20),
        ),
        case(
            "a gap in time between two windows",
            "opened is not the time of the close before it",
            swap(5, &[c(6, 40, 25, 2, 1)]),
            PERIOD,
            (Incomplete, &[WindowMismatch], 20),
        ),
        case(
            "a jump in the numbers between two windows",
            "a restart that continues above every number",
            vec![
                a(1, 10),
                u(2, 11),
                c(3, 20, 0, 2, 1),
                a(7, 30),
                u(8, 31),
                c(9, 40, 20, 2, 1),
            ],
            PERIOD,
            (Incomplete, &[SequenceGap, WindowMismatch], 20),
        ),
        case(
            "the first window opens after the period starts",
            "the windows do not reach from period.start",
            swap(2, &[c(3, 20, 5, 2, 1)]),
            PERIOD,
            (Incomplete, &[StreamCut], 0),
        ),
        case(
            "the period asked for is longer",
            "the windows do not reach to period.end",
            two_windows(),
            Some((0, 50)),
            (Incomplete, &[StreamCut], 40),
        ),
        case(
            "a close states one access too few",
            "every event was received, but not the number of subject events",
            swap(2, &[c(3, 20, 0, 2, 0)]),
            PERIOD,
            (Incomplete, &[WindowMismatch], 0),
        ),
        case(
            "a close states one access too many",
            "every event was received, but not the number of subject events",
            swap(5, &[c(6, 40, 20, 2, 2)]),
            PERIOD,
            (Incomplete, &[WindowMismatch], 20),
        ),
        case(
            "a close states as many events as its number",
            "a window has no range when it would begin below 1",
            swap(2, &[c(3, 20, 0, 3, 1)]),
            PERIOD,
            (Incomplete, &[WindowMismatch], 0),
        ),
        case(
            "a range that reaches the close before it",
            "a window has no range when it would begin at the close before it",
            swap(5, &[c(6, 40, 20, 3, 1)]),
            PERIOD,
            (Incomplete, &[WindowMismatch], 20),
        ),
        case(
            "a close states one event too few",
            "the number before the range is that of a received event that is no close",
            swap(2, &[c(3, 20, 0, 1, 0)]),
            PERIOD,
            (Incomplete, &[WindowMismatch], 0),
        ),
        case(
            "the clock is set back inside a window",
            "a close whose time is before its opened",
            swap(5, &[c(6, 15, 20, 2, 1)]),
            PERIOD,
            (Incomplete, &[WindowMismatch, StreamCut], 20),
        ),
        case(
            "the clock of one event runs behind",
            "a consumer does not order events by time",
            swap(4, &[u(5, 3)]),
            PERIOD,
            (Pass, &[], 40),
        ),
        case(
            "a window at the limit of events",
            "at the value itself the number of events does not",
            long(EVENT_LIMIT),
            PERIOD,
            (Pass, &[], 40),
        ),
        case(
            "a window over the limit of events",
            "a window over the limit of events is not run",
            long(EVENT_LIMIT + 1),
            PERIOD,
            (Incomplete, &[VerdictUndecided], 0),
        ),
    ]
}

/// "Which windows are run and which are covered" and the order of the outcomes.
fn verdicts() -> Vec<SessionCase> {
    use Outcome::{Incomplete, Violation};
    use Reason::{
        MonitorFailed, RuleChanged, RuleViolated, SequenceGap, VerdictUndecided, WindowMismatch,
    };
    const PERIOD: Option<(i64, i64)> = Some((0, 40));
    let whole = |name, clause, expected| case(name, clause, two_windows(), PERIOD, expected);
    vec![
        verdict(
            whole(
                "a violation followed by a good window",
                "outcome 1, whatever the rest shows",
                (Violation, &[RuleViolated], 40),
            ),
            3,
            Verdict::Broken(Some(1)),
        ),
        verdict(
            whole(
                "a violation that names no event",
                "or of the close when it names none",
                (Violation, &[RuleViolated], 40),
            ),
            6,
            Verdict::Broken(None),
        ),
        verdict(
            case(
                "a violation beside a gap",
                "every incomplete reason that also applies is listed too",
                swap(3, &[]),
                PERIOD,
                (Violation, &[RuleViolated, SequenceGap], 20),
            ),
            3,
            Verdict::Broken(Some(1)),
        ),
        verdict(
            case(
                "a violation after a lost close",
                "a lost close does not stop the rule from running on the window after it",
                lost_close(),
                Some((0, 60)),
                (Violation, &[RuleViolated, SequenceGap, WindowMismatch], 20),
            ),
            9,
            Verdict::Broken(Some(7)),
        ),
        verdict(
            case(
                "a violation in an empty window",
                "a window close alone can break a rule",
                vec![c(1, 40, 0, 0, 0)],
                PERIOD,
                (Violation, &[RuleViolated], 40),
            ),
            1,
            Verdict::Broken(None),
        ),
        verdict(
            whole(
                "the monitor decided neither way",
                "verdict_undecided",
                (Incomplete, &[VerdictUndecided], 0),
            ),
            3,
            Verdict::Undecided,
        ),
        verdict(
            whole(
                "the rule was never evaluated",
                "monitor_failed",
                (Incomplete, &[MonitorFailed], 20),
            ),
            6,
            Verdict::Failed,
        ),
        change(
            verdict(
                whole(
                    "the rule changed during the run that found a violation",
                    "SHALL NOT use the verdict of that run",
                    (Incomplete, &[RuleChanged], 0),
                ),
                3,
                Verdict::Broken(Some(1)),
            ),
            Change::AfterRun(1),
        ),
        change(
            whole(
                "the rule changed after the last run",
                "and once more when the session ends",
                (Incomplete, &[RuleChanged], 40),
            ),
            Change::AtEnd,
        ),
    ]
}

/// Expected faults of a criterion over its suites; empty suites hold no session.
pub(crate) struct StateCase {
    pub(crate) name: &'static str,
    pub(crate) clause: &'static str,
    pub(crate) suites: Vec<Vec<Record>>,
    pub(crate) bindings: Vec<Binding>,
    pub(crate) fault: Option<Fault>,
}

/// How many numbers a source has used at an instant: one window of three each 50
/// seconds, long before the first session here.
fn sent(at: i64) -> u64 {
    u64::try_from((at + 1_000_000_000).div_euclid(50) * 3).expect("a time after the first")
}

/// A session over `start..end` recorded at `recorded`, for criterion 0, of a source
/// that never stops.
fn rec(start: i64, end: i64, recorded: i64, outcome: Outcome) -> Record {
    let first = sent(start) + 1;
    Record {
        criterion: 0,
        recorded,
        period: (start, end),
        outcome,
        files: Files::Sound,
        closed: false,
        source: 0,
        rule: 0,
        track: Some(Track {
            numbers: Some((first, sent(end).max(first + 2))),
            watched: true,
            replaces: None,
            lost: None,
        }),
    }
}
/// The session with another part of what version 2 says.
fn track(record: Record, change: impl FnOnce(&mut Track)) -> Record {
    let track = record.track.map(|mut track| {
        change(&mut track);
        track
    });
    Record { track, ..record }
}
/// The source had begun to number again, or had skipped numbers.
fn numbered(record: Record, first: u64) -> Record {
    track(record, |track| {
        track.numbers = track
            .numbers
            .map(|(before, last)| (first, first + last - before));
    })
}
/// The close of its first window was lost, the number before its first one.
fn lost_first_close(record: Record, goes_on: bool) -> Record {
    track(record, |track| {
        track.lost = Some(LostClose { below: 1, goes_on });
    })
}
/// It received lines and no window close in the period that was asked for.
fn asked_without_window(record: Record) -> Record {
    track(record, |track| track.numbers = None)
}
/// It received lines and no window close, and nobody asked for a period.
fn without_window(record: Record) -> Record {
    let ended = record.period.1;
    Record {
        period: (ended, ended),
        ..asked_without_window(record)
    }
}
fn unwatched(record: Record) -> Record {
    track(record, |track| track.watched = false)
}
fn first_version(record: Record) -> Record {
    Record {
        track: None,
        ..record
    }
}
fn under(record: Record, rule: u8, replaces: Option<u8>) -> Record {
    let record = track(record, |track| track.replaces = replaces);
    Record { rule, ..record }
}
fn from_source(record: Record, source: u8) -> Record {
    Record { source, ..record }
}
fn closed(record: Record) -> Record {
    Record {
        closed: true,
        ..record
    }
}
fn files(record: Record, files: Files) -> Record {
    Record { files, ..record }
}
fn about(record: Record, criterion: u8) -> Record {
    Record {
        criterion,
        ..record
    }
}

/// One suite, bound to criterion 0.
fn one(
    name: &'static str,
    clause: &'static str,
    suite: &[Record],
    fault: Option<Fault>,
) -> StateCase {
    many(name, clause, &[suite], fault)
}
/// Several suites, each bound to criterion 0.
fn many(
    name: &'static str,
    clause: &'static str,
    suites: &[&[Record]],
    fault: Option<Fault>,
) -> StateCase {
    StateCase {
        name,
        clause,
        suites: suites.iter().map(|suite| suite.to_vec()).collect(),
        bindings: (0..suites.len())
            .map(|suite| Binding {
                criterion: 0,
                suite,
            })
            .collect(),
        fault,
    }
}

pub(crate) fn states() -> Vec<StateCase> {
    let mut cases = one_rule_and_no_loss();
    cases.extend(losses());
    cases.extend(rules_and_subjects());
    cases.extend(criteria());
    cases
}

/// A suite of one criterion that has lost something. Its last session follows one before
/// it, so that the state is good and only the hole says it.
pub(crate) struct Healed {
    pub(crate) name: &'static str,
    pub(crate) suite: Vec<Record>,
    /// The sessions behind a hole, by index.
    pub(crate) behind: Vec<usize>,
    pub(crate) holes: Vec<Hole>,
}

pub(crate) fn healed() -> Vec<Healed> {
    use Outcome::{Incomplete, Pass, Violation};
    let case = |name, suite, behind: &[usize], holes| Healed {
        name,
        suite,
        behind: behind.to_vec(),
        holes,
    };
    // Lines that nothing places before the first session, which opened at 100.
    let unplaced = |recorded: i64| Hole {
        between: (100, 100),
        missing: None,
        sessions: vec![recorded],
    };
    let numbers = |between, first, last| Hole {
        between,
        missing: Some((first, last)),
        sessions: vec![],
    };
    let first = rec(100, 200, 200, Pass);
    let last = rec(200, 300, 300, Pass);
    // From another first number, with as many numbers as its time has.
    let again = numbered(first, 1);
    let after_again = numbered(last, sent(200) - sent(100) + 1);
    let jumped = numbered(rec(100, 300, 300, Pass), sent(200) + 10);
    let after_jumped = numbered(
        rec(300, 400, 400, Pass),
        sent(200) + 10 + sent(300) - sent(100),
    );
    let torn = lost_first_close(rec(100, 200, 200, Incomplete), true);
    vec![
        case("two that follow", vec![first, last], &[], vec![]),
        case(
            "a lost close of the first window of the first session",
            vec![torn, last],
            &[0],
            vec![numbers((100, 100), sent(100), sent(100))],
        ),
        case(
            "events that no session has",
            vec![rec(-100, 0, 0, Pass), first, last],
            &[1],
            vec![numbers((0, 100), sent(0) + 1, sent(100))],
        ),
        case(
            "two holes",
            vec![
                rec(-100, 0, 0, Pass),
                first,
                rec(300, 400, 400, Pass),
                rec(400, 500, 500, Pass),
            ],
            &[1, 2],
            vec![
                numbers((0, 100), sent(0) + 1, sent(100)),
                numbers((200, 300), sent(200) + 1, sent(300)),
            ],
        ),
        case(
            "numbers that a source began again",
            // The later two have lower numbers than the first, so they come before it.
            vec![rec(0, 100, 100, Pass), again, after_again],
            &[0, 1],
            vec![
                Hole {
                    between: (0, 0),
                    missing: None,
                    sessions: vec![200, 300],
                },
                Hole {
                    between: (100, 100),
                    missing: None,
                    sessions: vec![],
                },
            ],
        ),
        case(
            "numbers that jumped while the other one was running",
            vec![rec(0, 200, 200, Pass), jumped, after_jumped],
            &[1],
            vec![numbers((100, 200), sent(200) + 1, sent(200) + 9)],
        ),
        case(
            "a closed violation without its document",
            vec![
                closed(files(rec(0, 100, 100, Violation), Files::NoDocument)),
                first,
                last,
            ],
            &[1],
            vec![unplaced(100)],
        ),
        case(
            "lines without a window close, recorded before the first",
            vec![without_window(rec(0, 150, 150, Incomplete)), first, last],
            &[1],
            vec![unplaced(150)],
        ),
        case(
            "lines without a window close, recorded after the first",
            vec![first, without_window(rec(0, 250, 250, Incomplete)), last],
            &[0],
            vec![unplaced(250)],
        ),
        case(
            "lines of a period that begins before the last close of the first",
            vec![
                first,
                asked_without_window(rec(199, 250, 250, Incomplete)),
                last,
            ],
            &[0],
            vec![unplaced(250)],
        ),
        case(
            "lines of a period that begins at the last close of the first",
            vec![
                first,
                asked_without_window(rec(200, 250, 250, Incomplete)),
                last,
            ],
            &[],
            vec![],
        ),
        case(
            "lines of such a period, recorded before the first",
            vec![
                asked_without_window(rec(200, 300, 310, Incomplete)),
                rec(100, 200, 320, Pass),
                rec(200, 300, 330, Pass),
            ],
            &[],
            vec![],
        ),
    ]
}

/// "What was lost between two sessions", and what the rule had to check.
fn losses() -> Vec<StateCase> {
    use Fault::{NewestIsNoPass, OpenViolation};
    use Outcome::{Incomplete, Pass, Violation};
    let pass = rec(0, 100, 100, Pass);
    let after = rec(200, 300, 300, Pass);
    let follows = rec(300, 400, 400, Pass);
    let quiet = "says its numbers, and version 1 does not";
    vec![
        one(
            "events between two sessions that nobody received",
            "it is no beginning and follows no session",
            &[pass, after],
            Some(NewestIsNoPass),
        ),
        one(
            "a hole, and a session that follows",
            "the next session that follows the one behind the hole makes it good",
            &[pass, after, follows],
            None,
        ),
        one(
            "a hole, and two sessions that overlap",
            "two sessions that overlap do so at once",
            &[pass, after, rec(250, 350, 350, Pass)],
            None,
        ),
        one(
            "a hole that a file filled later",
            "recording the missing part from saved events fills it",
            &[pass, after, rec(100, 200, 500, Pass)],
            None,
        ),
        one(
            "a pause",
            "the source did not record, and no event is missing",
            &[pass, numbered(after, sent(100) + 1)],
            None,
        ),
        one(
            "a source that began to number again",
            "when no number is missing there, the source began to number again",
            &[pass, numbered(rec(100, 200, 200, Pass), 1)],
            Some(NewestIsNoPass),
        ),
        one(
            "the next number at an earlier time",
            "and the times agree",
            &[pass, numbered(rec(50, 150, 200, Pass), sent(100) + 1)],
            Some(NewestIsNoPass),
        ),
        one(
            "two sessions that begin at the same event",
            "none has a lower first number, and none opened earlier",
            &[pass, rec(0, 200, 200, Pass)],
            None,
        ),
        one(
            "an incomplete session behind a hole, and one that follows",
            "the next session that supports the criterion and follows",
            &[pass, rec(200, 300, 300, Incomplete), follows],
            None,
        ),
        one(
            "no window close, and a session with a window from before that one ended",
            "it comes before S unless its document shows that it cannot",
            &[
                without_window(rec(0, 150, 150, Incomplete)),
                rec(100, 200, 200, Pass),
            ],
            Some(NewestIsNoPass),
        ),
        one(
            "the same, and one that follows",
            "the next session that supports the criterion and follows",
            &[
                without_window(rec(0, 150, 150, Incomplete)),
                rec(100, 200, 200, Pass),
                after,
            ],
            None,
        ),
        one(
            "no window close, and one that follows the session before it",
            "it is no beginning and follows no session",
            &[
                pass,
                without_window(rec(100, 150, 150, Incomplete)),
                rec(100, 200, 200, Pass),
            ],
            None,
        ),
        one(
            "a closed violation without its document, and one later pass",
            "a session without a readable document comes before every one",
            &[
                closed(files(rec(0, 100, 100, Violation), Files::NoDocument)),
                rec(100, 200, 200, Pass),
            ],
            Some(NewestIsNoPass),
        ),
        one(
            "nothing to check in the newest session",
            "a pass without a watched event supports nothing",
            &[pass, unwatched(rec(100, 200, 200, Pass))],
            Some(NewestIsNoPass),
        ),
        one(
            "nothing to check in an older session",
            "a later session with a watched event makes it good",
            &[pass, unwatched(rec(100, 200, 200, Pass)), after],
            None,
        ),
        one(
            "a pass of version 1",
            "its pass supports nothing",
            &[first_version(pass)],
            Some(NewestIsNoPass),
        ),
        one(
            "one session after version 1",
            quiet,
            &[first_version(pass), rec(100, 200, 200, Pass)],
            Some(NewestIsNoPass),
        ),
        one(
            "two sessions after version 1",
            quiet,
            &[first_version(pass), rec(100, 200, 200, Pass), after],
            None,
        ),
        one(
            "a violation of version 1",
            "its violation counts in full",
            &[
                first_version(rec(0, 100, 100, Violation)),
                rec(100, 200, 200, Pass),
                after,
            ],
            Some(OpenViolation),
        ),
    ]
}

/// "Another version of the rule", and another subject.
fn rules_and_subjects() -> Vec<StateCase> {
    use Fault::{NewestIsNoPass, OpenViolation, OtherSubject, RuleNotStated};
    use Outcome::{Incomplete, Pass, Violation};
    let old = rec(0, 100, 100, Pass);
    let second = rec(100, 200, 200, Pass);
    let third = rec(200, 300, 300, Pass);
    let speaks = "a statement speaks only for sessions before it";
    vec![
        one(
            "a rule that changed in silence",
            "no later session covers it",
            &[old, under(second, 1, None)],
            Some(RuleNotStated),
        ),
        one(
            "a rule that changed with a statement",
            "or one that the later session says it replaces",
            &[old, under(second, 1, Some(0))],
            None,
        ),
        one(
            "a statement that names another rule",
            "or one that the later session says it replaces",
            &[old, under(second, 1, Some(3))],
            Some(RuleNotStated),
        ),
        one(
            "a statement that was forgotten and made later",
            "a statement that was forgotten can be made by any later session",
            &[old, under(second, 1, None), under(third, 1, Some(0))],
            None,
        ),
        one(
            "the old rule once more after the statement",
            speaks,
            &[
                old,
                under(second, 1, Some(0)),
                rec(150, 200, 250, Pass),
                under(third, 1, None),
            ],
            Some(RuleNotStated),
        ),
        one(
            "an old version that comes back in silence",
            "when an old version comes back, that needs a statement of its own",
            &[old, under(second, 1, Some(0)), third],
            Some(RuleNotStated),
        ),
        one(
            "an old version that comes back with a statement",
            "when an old version comes back, that needs a statement of its own",
            &[old, under(second, 1, Some(0)), under(third, 0, Some(1))],
            None,
        ),
        one(
            "a change that was taken back",
            "the version in force is that of the newest session by timestamp",
            &[old, under(rec(100, 200, 150, Incomplete), 1, None), third],
            Some(RuleNotStated),
        ),
        one(
            "a violation under the rule that was replaced",
            "a violation that a monitor finds under a replaced rule counts",
            &[
                old,
                under(second, 1, Some(0)),
                rec(150, 250, 250, Violation),
            ],
            Some(OpenViolation),
        ),
        one(
            "a changed rule behind a hole",
            "the first of these that applies",
            &[old, under(third, 1, None)],
            Some(RuleNotStated),
        ),
        one(
            "a stated rule behind a hole",
            "it is no beginning and follows no session",
            &[old, under(third, 1, Some(0))],
            Some(NewestIsNoPass),
        ),
        many(
            "two suites under two rules",
            "Quoin does not compare two suites",
            &[&[old], &[under(old, 1, None)]],
            None,
        ),
        one(
            "two sources in one suite",
            "has another source than the one in force",
            &[from_source(old, 1), second],
            Some(OtherSubject),
        ),
        one(
            "a closed violation of another source, without its document",
            "its run names the source",
            &[
                closed(files(
                    from_source(rec(0, 100, 100, Violation), 1),
                    Files::NoDocument,
                )),
                second,
                third,
            ],
            Some(OtherSubject),
        ),
    ]
}

/// Which sessions of a suite count for a criterion.
fn criteria() -> Vec<StateCase> {
    use Fault::{NotAccepted, OpenViolation};
    use Outcome::{Incomplete, Pass, Violation};
    let pass = rec(0, 100, 100, Pass);
    let confirmed = "a document of version 2 confirms the criterion";
    let unconfirmed = "a session that nothing confirms counts for every criterion";
    vec![
        one(
            "a violation about another criterion",
            confirmed,
            &[about(rec(0, 100, 50, Violation), 1), pass],
            None,
        ),
        one(
            "a violation of version 1 about another criterion",
            unconfirmed,
            &[
                first_version(about(rec(-100, 0, 50, Violation), 1)),
                pass,
                rec(100, 200, 200, Pass),
            ],
            Some(OpenViolation),
        ),
        one(
            "a pass of version 1 about another criterion",
            "only a pass hides nothing",
            &[first_version(about(rec(100, 200, 200, Pass), 1)), pass],
            None,
        ),
        one(
            "an older session of version 1 about another criterion",
            unconfirmed,
            &[
                first_version(about(rec(-100, 0, 50, Incomplete), 1)),
                pass,
                rec(100, 200, 200, Pass),
            ],
            None,
        ),
        one(
            "a pass whose run names another criterion than its document",
            unconfirmed,
            &[
                files(about(rec(100, 200, 200, Pass), 1), Files::OtherCriterion),
                pass,
            ],
            Some(NotAccepted),
        ),
        one(
            "a violation whose run cannot be read, about another criterion",
            unconfirmed,
            &[
                files(about(rec(0, 100, 50, Violation), 1), Files::RunUnreadable),
                pass,
            ],
            Some(OpenViolation),
        ),
    ]
}

/// Sessions of version 2 under one rule that follow each other.
fn one_rule_and_no_loss() -> Vec<StateCase> {
    use Fault::{BindingDoesNotCount, NewestIsNoPass, NotAccepted, OpenViolation};
    use Outcome::{Incomplete, NothingObserved, Pass, Violation};
    let pass = rec(0, 100, 100, Pass);
    let later = rec(100, 200, 200, Pass);
    let broken = rec(0, 100, 100, Violation);
    vec![
        one("a pass", "all five rules hold", &[pass], None),
        one(
            "a pass that ended long ago",
            "no age limit applies to it",
            &[rec(-900_000_000, -800_000_000, -800_000_000, Pass)],
            None,
        ),
        one(
            "nothing observed",
            "the newest session is a pass",
            &[rec(0, 100, 100, NothingObserved)],
            Some(NewestIsNoPass),
        ),
        one(
            "an incomplete session after a pass",
            "the newest session is a pass",
            &[pass, rec(100, 200, 200, Incomplete)],
            Some(NewestIsNoPass),
        ),
        one(
            "a pass after an incomplete session",
            "a later pass makes it healthy again",
            &[rec(0, 100, 100, Incomplete), later],
            None,
        ),
        one(
            "a violation, then a pass",
            "a later pass does not close it",
            &[broken, later],
            Some(OpenViolation),
        ),
        one(
            "a violation in an older period, recorded last",
            "no violation is open",
            &[later, rec(0, 100, 300, Violation)],
            Some(OpenViolation),
        ),
        one(
            "a closed violation alone",
            "closing is not evidence that the rule holds",
            &[closed(broken)],
            Some(NewestIsNoPass),
        ),
        one(
            "a closed violation and a later pass",
            "good again only when a session whose period ends later passed",
            &[closed(broken), later],
            None,
        ),
        one(
            "a closed violation and a pass of the same period",
            "period.end is after that of every violation",
            &[closed(broken), rec(0, 100, 200, Pass)],
            Some(NewestIsNoPass),
        ),
        one(
            "a closed violation and a pass of an earlier period",
            "period.end is after that of every violation",
            &[closed(rec(0, 100, 100, Violation)), rec(0, 50, 200, Pass)],
            Some(NewestIsNoPass),
        ),
        one(
            "two violations, one closed",
            "one attestation closes the sessions it lists and no other",
            &[
                closed(broken),
                rec(100, 200, 200, Violation),
                rec(200, 300, 300, Pass),
            ],
            Some(OpenViolation),
        ),
        one(
            "an older period passes after an incomplete session",
            "newest by covered period",
            &[rec(100, 200, 200, Incomplete), rec(0, 100, 300, Pass)],
            Some(NewestIsNoPass),
        ),
        one(
            "the latest period passes, but was recorded before an incomplete one",
            "newest by timestamp",
            &[rec(100, 200, 200, Pass), rec(0, 100, 300, Incomplete)],
            Some(NewestIsNoPass),
        ),
        one(
            "the same end, the later start is incomplete",
            "among those the latest period.start",
            &[rec(50, 100, 100, Incomplete), rec(0, 100, 200, Pass)],
            Some(NewestIsNoPass),
        ),
        one(
            "the same end, the later start is a pass",
            "among those the latest period.start",
            &[rec(0, 100, 100, Incomplete), rec(50, 100, 200, Pass)],
            None,
        ),
        one(
            "the same period twice, first incomplete",
            "among those the latest timestamp",
            &[rec(0, 100, 100, Incomplete), rec(0, 100, 200, Pass)],
            None,
        ),
        one(
            "a pass that ends 300 seconds after its record",
            "at 300 seconds it does",
            &[rec(0, 400, 100, Pass)],
            None,
        ),
        one(
            "a pass that ends 301 seconds after its record",
            "it states something about a time that had not come yet",
            &[rec(0, 401, 100, Pass)],
            Some(NewestIsNoPass),
        ),
        one(
            "a pass far in the future stays the newest",
            "a correct later session ends earlier",
            &[rec(0, 9_000_000, 100, Pass), later],
            Some(NewestIsNoPass),
        ),
        one(
            "a pass without its document",
            "every session is accepted",
            &[files(pass, Files::NoDocument), later],
            Some(NotAccepted),
        ),
        one(
            "a damaged older pass",
            "a damaged session never looks better than a sound one",
            &[files(pass, Files::Damaged), later],
            Some(NotAccepted),
        ),
        one(
            "a violation without its document",
            "a violation when its document or its entry says so",
            &[files(broken, Files::NoDocument), later],
            Some(OpenViolation),
        ),
        one(
            "a closed violation without its document, and two later passes",
            "except a violation without a document that a person has closed",
            &[
                closed(files(broken, Files::NoDocument)),
                later,
                rec(200, 300, 300, Pass),
            ],
            None,
        ),
        one(
            "a closed violation without its document, and a pass to its timestamp",
            "the timestamp of the record takes the place of period.end",
            &[
                closed(files(rec(0, 100, 200, Violation), Files::NoDocument)),
                rec(0, 200, 300, Pass),
            ],
            Some(NewestIsNoPass),
        ),
        one(
            "a closed violation with a damaged document, and a later pass",
            "a damaged document is removed first",
            &[closed(files(broken, Files::Damaged)), later],
            Some(NotAccepted),
        ),
        many(
            "two suites, one incomplete",
            "healthy only when each of them is in a good state",
            &[&[later], &[rec(0, 100, 100, Incomplete)]],
            Some(NewestIsNoPass),
        ),
        many(
            "two good suites",
            "healthy when each of them is in a good state",
            &[&[pass], &[later]],
            None,
        ),
        many(
            "a violation in one suite, damage in another",
            "the first of these that applies over all its suites",
            &[&[files(pass, Files::Damaged)], &[broken]],
            Some(OpenViolation),
        ),
        many(
            "a second suite whose sessions were all removed",
            "a binding that a session made, to a suite that holds none",
            &[&[pass], &[]],
            Some(BindingDoesNotCount),
        ),
        many(
            "a second suite whose sessions name another criterion",
            "a binding counts only when a session in the suite names the criterion",
            &[&[pass], &[about(later, 1)]],
            Some(BindingDoesNotCount),
        ),
        StateCase {
            name: "a suite that never bound the criterion",
            clause: "whether or not a session ever bound the criterion",
            suites: vec![vec![pass], vec![rec(0, 100, 100, NothingObserved)]],
            bindings: vec![Binding {
                criterion: 0,
                suite: 0,
            }],
            fault: Some(NewestIsNoPass),
        },
        StateCase {
            name: "no session at all",
            clause: "a criterion that no session names is judged as before: undischarged",
            suites: vec![],
            bindings: vec![],
            fault: None,
        },
    ]
}
