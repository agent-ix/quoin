// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! A reference model of the verdicts of monitoring sessions.
//!
//! It follows the text of FR-280, FR-032 and FR-061 of spec-objects-security and
//! is kept as plain as the text; `mod.rs` says which parts are older than any
//! look at the code.
//! It evaluates no monitor rule: the verdict of a window is an input.

use std::collections::{BTreeMap, BTreeSet};

/// The most events in one window that is run (FR-280, Limits), by default.
pub(crate) const EVENT_LIMIT: u64 = 1_000;
/// How far a period may end after its record and still count (FR-280).
pub(crate) const CLOCK_TOLERANCE: i64 = 300;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Access,
    Audit,
    Close {
        opened: i64,
        events: u64,
        accesses: u64,
    },
}

/// One numbered event. `body` stands for its actor and item, and for the category of
/// an access: see [`Event::category`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Event {
    pub(crate) seq: u64,
    pub(crate) time: i64,
    pub(crate) kind: Kind,
    pub(crate) body: u8,
    /// The offset, in hours, with which `time` is written. The instant is `time`.
    pub(crate) offset: u8,
}

/// What an access is about. The rule here watches health data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Category {
    Health,
    /// Nobody can tell.
    None,
    Other,
}

impl Event {
    pub(crate) fn category(&self) -> Category {
        match self.body % 3 {
            0 => Category::Health,
            1 => Category::None,
            _ => Category::Other,
        }
    }
}

/// Why a consumer refuses a line. The rules treat all of them alike.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Bad {
    Empty,
    CutShort,
    TwoObjects,
    RepeatedMember,
    ImpossibleDay,
    Second60,
    FractionalSequence,
    OtherSource,
    OtherRecord,
    /// The end line of an FR-055 log, which is no numbered event.
    EndLine,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Line {
    Event(Event),
    Refused(Bad),
}

/// What the monitor said about one window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Verdict {
    Holds,
    /// The event the monitor names, or none for the window close.
    Broken(Option<u64>),
    Undecided,
    Failed,
}

/// When the rule file or the request was seen to differ.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Change {
    Never,
    /// After the run with this number, counted from 1.
    AfterRun(usize),
    AtEnd,
}

#[derive(Clone, Debug)]
pub(crate) struct Input {
    pub(crate) lines: Vec<Line>,
    pub(crate) asked: Option<(i64, i64)>,
    /// By the number of the window close. A window without an entry holds.
    pub(crate) verdicts: BTreeMap<u64, Verdict>,
    pub(crate) change: Change,
    pub(crate) ended: i64,
    /// The stream was already running: the session begins after the next close.
    pub(crate) join: bool,
    /// The most events of a window that is run.
    pub(crate) limit: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Outcome {
    Pass,
    NothingObserved,
    Violation,
    Incomplete,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Reason {
    RuleViolated,
    NoSubjectEvent,
    SequenceGap,
    SequenceConflict,
    EventRefused,
    WindowMismatch,
    StreamCut,
    NoWindow,
    VerdictUndecided,
    MonitorFailed,
    RuleChanged,
}

/// A decision on the text of FR-280 that the owner of the rule took after this
/// model was first written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Decided {
    /// An event in no range uncovers the window that closes after it.
    StrayEventUncovers,
    /// The same number and instant with another offset is no duplicate.
    OtherOffsetConflicts,
    /// A window over the limit of events gives `verdict_undecided` beside what
    /// else keeps it from being run.
    LimitReasonAddsUp,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Session {
    pub(crate) outcome: Outcome,
    pub(crate) reasons: BTreeSet<Reason>,
    pub(crate) period: (i64, i64),
    pub(crate) covered_until: i64,
    pub(crate) windows: u64,
    /// Expected and seen.
    pub(crate) events: (u64, u64),
    pub(crate) subjects: (u64, u64),
    pub(crate) gaps: Vec<(u64, u64)>,
    /// The window close and the event.
    pub(crate) violations: Vec<(u64, u64)>,
    /// The closes of the windows on which the rule was run.
    pub(crate) runs: Vec<u64>,
    /// The first number and the last close, with the first opening and the last time.
    pub(crate) span: Option<((u64, u64), (i64, i64))>,
    /// The accesses that the rule had to check, and those without a category.
    pub(crate) watched: (u64, u64),
    /// The earliest and the latest time of one that it had to check.
    pub(crate) watched_between: Option<(i64, i64)>,
    /// The lines that the session took.
    pub(crate) lines: u64,
    /// The decisions that this session depends on.
    pub(crate) decided: BTreeSet<Decided>,
}

struct Close {
    seq: u64,
    time: i64,
    opened: i64,
    accesses: u64,
    /// The first number of the range; the range ends before `seq`.
    from: Option<u64>,
    events: u64,
}

/// What a session over these lines states.
pub(crate) fn session(input: &Input) -> Session {
    let mut reasons = BTreeSet::new();
    let mut decided = BTreeSet::new();
    let mut received: BTreeMap<u64, Event> = BTreeMap::new();
    // Each conflicting number, with the last number received when it came.
    let mut conflicts: Vec<(u64, u64)> = Vec::new();

    // "What the consumer counts as received"
    let mut joining = input.join;
    let mut lines = 0;
    for line in &input.lines {
        if joining {
            joining = !matches!(
                line,
                Line::Event(Event {
                    kind: Kind::Close { .. },
                    ..
                })
            );
            continue;
        }
        lines += 1;
        let Line::Event(event) = line else {
            reasons.insert(Reason::EventRefused);
            continue;
        };
        if let Some((&last, _)) = received.last_key_value()
            && event.seq <= last
        {
            let first = received.get(&event.seq);
            if first != Some(event) {
                if first.is_some_and(|first| {
                    Event {
                        offset: first.offset,
                        ..*event
                    } == *first
                }) {
                    decided.insert(Decided::OtherOffsetConflicts);
                }
                reasons.insert(Reason::SequenceConflict);
                conflicts.push((event.seq, last));
            }
            continue;
        }
        received.insert(event.seq, *event);
        if let (Kind::Close { .. }, Some((_, end))) = (event.kind, input.asked)
            && event.time >= end
        {
            break;
        }
    }

    // "Windows and gaps"
    let mut closes: Vec<Close> = Vec::new();
    for event in received.values() {
        if let Kind::Close {
            opened,
            events,
            accesses,
        } = event.kind
        {
            let before = closes.last().map_or(0, |close| close.seq);
            let from = event.seq.checked_sub(events).filter(|from| *from > before);
            closes.push(Close {
                seq: event.seq,
                time: event.time,
                opened,
                accesses,
                from,
                events,
            });
        }
    }
    let is_plain = |event: &Event| !matches!(event.kind, Kind::Close { .. });
    let in_range =
        |close: &Close, seq: u64| close.from.is_some_and(|f| f <= seq && seq < close.seq);

    let mut gaps: Vec<(u64, u64)> = Vec::new();
    let mut begins = None;
    if let (Some((&first, _)), Some((&last, _))) =
        (received.first_key_value(), received.last_key_value())
    {
        let from = closes.first().and_then(|close| close.from);
        // "The first number is that of the range of the first window"
        begins = Some(from.unwrap_or(first));
        let first = from.map_or(first, |from| from.min(first));
        let mut next = first;
        for &seq in received.keys() {
            if seq > next {
                gaps.push((next, seq - 1));
            }
            next = seq + 1;
        }
        debug_assert_eq!(next, last + 1);
    }
    if !gaps.is_empty() {
        reasons.insert(Reason::SequenceGap);
    }

    let mut mismatched: BTreeSet<u64> = BTreeSet::new();
    let mut runs = Vec::new();
    let mut violations = Vec::new();
    let mut covered: BTreeSet<u64> = BTreeSet::new();
    let mut strayed: BTreeSet<u64> = BTreeSet::new();
    let mut events = (0, 0);
    let mut subjects = (0, 0);
    let mut watched = (0, 0);
    let mut watched_at: Vec<i64> = Vec::new();
    let mut changed = false;
    for (index, close) in closes.iter().enumerate() {
        let inside: Vec<&Event> = received
            .values()
            .filter(|event| in_range(close, event.seq))
            .collect();
        let accesses = inside.iter().filter(|e| e.kind == Kind::Access).count() as u64;
        let whole = close.from.is_some() && inside.len() as u64 == close.events;
        if close.from.is_some() {
            events.0 += close.events;
            events.1 += inside.len() as u64;
            subjects.0 += close.accesses;
            subjects.1 += accesses;
            for access in inside.iter().filter(|e| e.kind == Kind::Access) {
                match access.category() {
                    Category::Health => {
                        watched.0 += 1;
                        watched_at.push(access.time);
                    }
                    Category::None => watched.1 += 1,
                    Category::Other => {}
                }
            }
        }
        let previous = index.checked_sub(1).and_then(|at| closes.get(at));
        let follows = previous.is_none_or(|previous| {
            close.from == Some(previous.seq + 1) && close.opened == previous.time
        });
        // An event since the close before, and before the range, is in no range. It
        // may belong to this window when it is not from before the window opened.
        let before = previous.map_or(0, |previous| previous.seq);
        if let Some(from) = close.from {
            let stray: Vec<_> = received
                .range(before + 1..from)
                .filter(|(_, event)| is_plain(event))
                .collect();
            if !stray.is_empty() {
                reasons.insert(Reason::WindowMismatch);
            }
            if stray.iter().any(|(_, event)| event.time >= close.opened) {
                strayed.insert(close.seq);
            }
        }
        if close.from.is_none()
            || (whole && accesses != close.accesses)
            || !follows
            || close.time < close.opened
        {
            mismatched.insert(close.seq);
        }

        // "Which windows are run and which are covered"
        let begins_there = close
            .from
            .is_some_and(|from| !received.get(&(from - 1)).is_some_and(is_plain));
        let doubtful = conflicts
            .iter()
            .any(|&(seq, last)| last < close.seq && in_range(close, seq));
        let runs_here = whole && accesses == close.accesses && begins_there && !doubtful;
        let over = close.from.is_some() && close.events > input.limit;
        if over {
            reasons.insert(Reason::VerdictUndecided);
            if !runs_here || changed {
                decided.insert(Decided::LimitReasonAddsUp);
            }
        }
        if !runs_here || over || changed {
            continue;
        }
        runs.push(close.seq);
        if input.change == Change::AfterRun(runs.len()) {
            // Whether that run failed too is not part of the input: the caller
            // only says that the rule changed.
            changed = true;
            reasons.insert(Reason::RuleChanged);
            continue;
        }
        match input.verdicts.get(&close.seq).unwrap_or(&Verdict::Holds) {
            Verdict::Holds => {
                covered.insert(close.seq);
            }
            Verdict::Broken(at) => {
                covered.insert(close.seq);
                violations.push((close.seq, at.unwrap_or(close.seq)));
            }
            Verdict::Undecided => {
                reasons.insert(Reason::VerdictUndecided);
            }
            Verdict::Failed => {
                reasons.insert(Reason::MonitorFailed);
            }
        }
    }
    if input.change == Change::AtEnd {
        reasons.insert(Reason::RuleChanged);
    }
    if !mismatched.is_empty() {
        reasons.insert(Reason::WindowMismatch);
    }
    // "The tool that writes the result"
    let last_event = received.last_key_value().map(|(_, event)| event);
    let period = input.asked.unwrap_or_else(|| {
        let times = closes.first().zip(closes.last()).zip(last_event);
        times.map_or((input.ended, input.ended), |((first, last), event)| {
            (first.opened, first.opened.max(last.time).max(event.time))
        })
    });
    if closes.is_empty() {
        reasons.insert(Reason::NoWindow);
    }
    if last_event.is_some_and(is_plain) {
        reasons.insert(Reason::StreamCut);
    }
    if let (Some(first), Some(last)) = (closes.first(), closes.last())
        && (first.opened > period.0 || last.time < period.1)
    {
        reasons.insert(Reason::StreamCut);
    }

    let mut covered_until = period.0;
    if closes.first().is_some_and(|first| first.opened <= period.0) {
        for close in &closes {
            if !covered.contains(&close.seq) || mismatched.contains(&close.seq) {
                break;
            }
            if strayed.contains(&close.seq) {
                decided.insert(Decided::StrayEventUncovers);
                break;
            }
            covered_until = close.time.max(period.0);
        }
    }

    let outcome = if !violations.is_empty() {
        reasons.insert(Reason::RuleViolated);
        Outcome::Violation
    } else if !reasons.is_empty() {
        Outcome::Incomplete
    } else if subjects == (0, 0) {
        reasons.insert(Reason::NoSubjectEvent);
        Outcome::NothingObserved
    } else {
        Outcome::Pass
    };
    Session {
        outcome,
        reasons,
        period,
        covered_until,
        windows: closes.len() as u64,
        events,
        subjects,
        gaps,
        violations,
        runs,
        span: closes
            .first()
            .zip(closes.last())
            .zip(begins)
            .map(|((first, last), begins)| ((begins, last.seq), (first.opened, last.time))),
        watched,
        watched_between: watched_at
            .iter()
            .min()
            .copied()
            .zip(watched_at.iter().max().copied()),
        lines,
        decided,
    }
}

/// What a reader finds of one stored session (FR-280, Storing and reading back).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Files {
    /// Run and document are accepted.
    Sound,
    /// The run is there and the document is not.
    NoDocument,
    /// Both are there and at least one breaks a rule.
    Damaged,
    /// The run names another criterion than the document.
    OtherCriterion,
    /// The run cannot be read.
    RunUnreadable,
    /// The document is there and the run is not.
    NoRun,
}

/// What only version 2 of the document says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Track {
    /// The first number and the last window close. The first window opened when the
    /// period began, and the last one closed when it ended. None when it received lines
    /// and no window close. Its period is then the one that was asked for, or the instant
    /// at which it ended.
    pub(crate) numbers: Option<(u64, u64)>,
    /// Whether the rule had something to check.
    pub(crate) watched: bool,
    /// The rule file that this one replaces, as a person said.
    pub(crate) replaces: Option<u8>,
    /// The close of its first window was lost.
    pub(crate) lost: Option<LostClose>,
}

/// Missing numbers below the first number of a session, as its document states them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct LostClose {
    /// How many are below the first number.
    pub(crate) below: u64,
    /// The gap goes on into the window, as when the event after the close is lost too.
    pub(crate) goes_on: bool,
}

/// One recorded session of a suite.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Record {
    pub(crate) criterion: u8,
    pub(crate) recorded: i64,
    pub(crate) period: (i64, i64),
    pub(crate) outcome: Outcome,
    pub(crate) files: Files,
    /// A signed closing attestation that counts lists it.
    pub(crate) closed: bool,
    pub(crate) source: u8,
    /// Which rule file it was judged with: its digest. Only the document says it.
    pub(crate) rule: u8,
    /// None for a document of version 1.
    pub(crate) track: Option<Track>,
}

impl Record {
    fn is_violation(&self) -> bool {
        self.outcome == Outcome::Violation
    }

    fn has_document(&self) -> bool {
        self.files != Files::NoDocument
    }

    /// "A session supports its criterion"
    pub(crate) fn supports(&self) -> bool {
        self.outcome == Outcome::Pass && self.track.is_some_and(|track| track.watched)
    }

    /// The criteria that its run and its document name. Version 1 names none.
    fn names(&self) -> Vec<u8> {
        match (self.files, self.track) {
            (Files::RunUnreadable, None) => vec![],
            (Files::OtherCriterion, _) => vec![self.criterion, 1 - self.criterion],
            _ => vec![self.criterion],
        }
    }

    /// Whether nothing leaves open which criterion it is about. In version 1 only the
    /// run says it, and only a pass hides nothing when that is wrong.
    fn is_confirmed(&self) -> bool {
        self.files == Files::Sound && (self.track.is_some() || self.outcome == Outcome::Pass)
    }

    /// The first number and the last window close, when it says them. "A session that is
    /// not accepted does not say its numbers either"
    fn numbers(&self) -> Option<(u64, u64)> {
        let track = self.track.filter(|_| self.files == Files::Sound);
        track.and_then(|track| track.numbers)
    }

    /// "A beginning whose document states a missing number below its first number":
    /// the numbers from the first missing one to the one before its first number.
    fn lost_before(&self) -> Option<(u64, u64)> {
        let first = self.numbers()?.0;
        let lost = self.track?.lost?;
        Some((first - lost.below, first - 1))
    }

    /// "S follows P"
    fn follows(&self, before: &Self) -> bool {
        let (Some(own), Some(other)) = (self.numbers(), before.numbers()) else {
            return false;
        };
        let number = own.0 - 1;
        let (opened, closed) = before.period;
        if number == other.1 {
            self.period.0 >= closed
        } else {
            let has_it = other.0 <= number && number < other.1;
            has_it && opened <= self.period.0 && self.period.0 < closed
        }
    }

    /// Whether it comes before `later`, which says its numbers, or can have received
    /// events from before it.
    fn is_before(&self, later: &Self) -> bool {
        let has_lower_number = || {
            let both = self.numbers().zip(later.numbers());
            both.is_some_and(|(own, other)| own.0 < other.0)
        };
        let (start, end) = self.period;
        let has_no_window = self.track.is_some_and(|track| track.numbers.is_none());
        let is_after = start < end && start >= later.period.1;
        !self.has_document()
            || start < later.period.0
            || has_lower_number()
            || has_no_window && !is_after
    }

    /// "A statement covers an earlier session"
    fn covers(&self, earlier: &Self) -> bool {
        let states = self
            .track
            .is_some_and(|track| track.replaces == Some(earlier.rule));
        self.has_document()
            && self.recorded > earlier.recorded
            && (self.rule == earlier.rule || states)
    }
}

/// How a suite comes to be named in the bindings of a criterion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Binding {
    pub(crate) criterion: u8,
    pub(crate) suite: usize,
}

/// What keeps a criterion from being healthy, the first that applies.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Fault {
    OpenViolation,
    NotAccepted,
    BindingDoesNotCount,
    OtherSubject,
    RuleNotStated,
    /// The last four of the table: they have one finding.
    NewestIsNoPass,
}

/// Whether the audit stops, because a violation could be missed.
pub(crate) fn stops(suites: &[Vec<Record>]) -> bool {
    suites.iter().any(|suite| {
        suite.iter().any(|record| record.files == Files::NoRun)
            || (!suite.is_empty() && suite.iter().all(|record| record.names().is_empty()))
    })
}

/// The other sessions of a suite.
fn others(at: usize, suite: &[Record]) -> impl Iterator<Item = &Record> {
    let all = suite.iter().enumerate();
    all.filter(move |(index, _)| *index != at)
        .map(|(_, other)| other)
}

/// "S is behind a hole when it is no beginning and follows no session", and "A
/// beginning whose document states a missing number below its first number is behind a
/// hole too"
pub(crate) fn is_behind_hole(at: usize, suite: &[Record]) -> bool {
    let session = &suite[at];
    session.numbers().is_some()
        && (session.lost_before().is_some()
            || others(at, suite).any(|other| other.is_before(session)))
        && !others(at, suite).any(|other| session.follows(other))
}

/// What was lost before a session.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Hole {
    /// From when to when.
    pub(crate) between: (i64, i64),
    /// The first and the last number that no session has.
    pub(crate) missing: Option<(u64, u64)>,
    /// When the sessions were recorded that can have received what came before, if
    /// nothing else is known of it.
    pub(crate) sessions: Vec<i64>,
}

/// The hole that the session is behind. "The hole reaches from the last close before S
/// opened to that opening, and holds the numbers between them"
fn hole(at: usize, suite: &[Record]) -> Hole {
    let session = &suite[at];
    let opened = session.period.0;
    let before = || others(at, suite).filter(|other| other.is_before(session));
    if before().next().is_none() {
        return Hole {
            between: (opened, opened),
            missing: session.lost_before(),
            sessions: Vec::new(),
        };
    }
    let numbered = before().filter_map(|other| Some((other.period, other.numbers()?.1)));
    let known: Vec<_> = numbered.filter(|((from, _), _)| *from <= opened).collect();
    let ends = known.iter().map(|((_, closed), last)| (*closed, *last));
    let last_before = ends.clone().filter(|(closed, _)| *closed <= opened).max();
    // "When each of them was still running"
    let Some((closed, last)) = last_before.or_else(|| ends.min()) else {
        let mut sessions: Vec<i64> = before().map(|other| other.recorded).collect();
        sessions.sort_unstable();
        return Hole {
            between: (opened, opened),
            missing: None,
            sessions,
        };
    };
    let next = session.numbers().expect("a session that says them").0;
    Hole {
        between: (closed.min(opened), closed.max(opened)),
        missing: (last + 1 < next).then(|| (last + 1, next - 1)),
        sessions: Vec::new(),
    }
}

/// Every hole of a suite, also those that a later session healed.
pub(crate) fn holes(suite: &[Record]) -> BTreeSet<Hole> {
    let behind = (0..suite.len()).filter(|at| is_behind_hole(*at, suite));
    behind.map(|at| hole(at, suite)).collect()
}

/// "When that number is the last of P, the first window of S opened when the last one of P
/// closed, or later. A later opening is a pause": the time from the latest of those closes.
pub(crate) fn pauses(suite: &[Record]) -> BTreeSet<(i64, i64)> {
    let pause = |(at, session): (usize, &Record)| {
        let followed = others(at, suite).filter(|other| session.follows(other));
        let closed = followed.map(|other| other.period.1).max()?;
        (closed < session.period.0).then_some((closed, session.period.0))
    };
    suite.iter().enumerate().filter_map(pause).collect()
}

/// The parts of `times` that lie outside `part`.
fn outside(times: Vec<(i64, i64)>, part: (i64, i64)) -> Vec<(i64, i64)> {
    let split = |(from, to): (i64, i64)| [(from, to.min(part.0)), (from.max(part.1), to)];
    let parts = times.into_iter().flat_map(split);
    parts.filter(|(from, to)| from < to).collect()
}

/// "What is lost is a hole, and the part of an incomplete session that no other session
/// covers. A pause is not a loss." The holes are [`holes`]; this is the second part, for
/// a suite whose files are all sound.
pub(crate) fn unjudged(suite: &[Record]) -> BTreeSet<(i64, i64)> {
    let from = suite.iter().map(|record| record.period.0).min();
    let to = suite.iter().map(|record| record.period.1).max();
    let mut open: Vec<(i64, i64)> = from
        .zip(to)
        .filter(|(from, to)| from < to)
        .into_iter()
        .collect();
    for record in suite {
        let covers = record.numbers().is_some()
            && record.outcome != Outcome::Incomplete
            && record.period.0 < record.period.1
            && record.period.1 <= record.recorded + CLOCK_TOLERANCE;
        if covers {
            open = outside(open, record.period);
        }
    }
    for hole in holes(suite) {
        if hole.between.0 < hole.between.1 {
            open = outside(open, hole.between);
        }
    }
    for pause in pauses(suite) {
        open = outside(open, pause);
    }
    let incomplete = suite
        .iter()
        .filter(|record| record.outcome == Outcome::Incomplete);
    let within = |record: &Record| {
        let period = record.period;
        let parts = open
            .iter()
            .map(move |time| (time.0.max(period.0), time.1.min(period.1)));
        parts.filter(|(from, to)| from < to)
    };
    incomplete.flat_map(within).collect()
}

/// "The state of a suite", over the sessions that count for one criterion: every
/// fault of it. A suite without one is good.
pub(crate) fn faults(suite: &[Record]) -> BTreeSet<Fault> {
    let mut found = BTreeSet::new();
    let documents = suite.iter().filter(|record| record.has_document());
    let in_force = documents.max_by_key(|record| record.recorded);
    for record in suite {
        if record.is_violation() && !record.closed {
            found.insert(Fault::OpenViolation);
        }
        let excused = record.is_violation() && record.closed && !record.has_document();
        if record.files != Files::Sound && !excused {
            found.insert(Fault::NotAccepted);
        }
        let Some(in_force) = in_force else { continue };
        if record.source != in_force.source {
            found.insert(Fault::OtherSubject);
        }
        // Nobody can read the rule of a session without its document.
        if record.has_document()
            && record.rule != in_force.rule
            && !suite.iter().any(|later| later.covers(record))
        {
            found.insert(Fault::RuleNotStated);
        }
    }
    let counts = |at: usize| {
        let record = &suite[at];
        record.files == Files::Sound
            && record.supports()
            && record.period.1 <= record.recorded + CLOCK_TOLERANCE
            && !is_behind_hole(at, suite)
    };
    // A document that cannot be read has no period, so its record's time stands in.
    let end = |record: &Record| {
        if record.has_document() {
            record.period.1
        } else {
            record.recorded
        }
    };
    let by_period = (0..suite.len())
        .filter(|at| suite[*at].has_document())
        .max_by_key(|at| {
            let record = &suite[*at];
            (record.period.1, record.period.0, record.recorded)
        });
    let by_time = (0..suite.len()).max_by_key(|at| suite[*at].recorded);
    let later = by_period.is_some_and(|newest| {
        let mut violations = suite.iter().filter(|record| record.is_violation());
        violations.all(|record| suite[newest].period.1 > end(record))
    });
    let good = by_period.is_some_and(counts) && by_time.is_some_and(counts) && later;
    if !suite.is_empty() && !good {
        found.insert(Fault::NewestIsNoPass);
    }
    found
}

/// The sessions of a suite that count for a criterion: those that are about it, and
/// those of which nothing confirms what they are about. None when no session names it.
pub(crate) fn counting(id: u8, suite: &[Record]) -> Option<Vec<Record>> {
    let is_named = |record: &Record| record.names().contains(&id);
    suite.iter().any(is_named).then(|| {
        suite
            .iter()
            .filter(|record| !record.is_confirmed() || is_named(record))
            .copied()
            .collect()
    })
}

/// The first fault over every suite of the criterion and every binding of it.
/// None says that its monitoring sessions do not keep it from being healthy.
/// Every binding here is one that a session made.
pub(crate) fn criterion(id: u8, suites: &[Vec<Record>], bindings: &[Binding]) -> Option<Fault> {
    let uncounted = bindings
        .iter()
        .filter(|binding| binding.criterion == id)
        .any(|binding| {
            let suite = suites.get(binding.suite);
            suite.and_then(|suite| counting(id, suite)).is_none()
        });
    suites
        .iter()
        .filter_map(|suite| counting(id, suite))
        .flat_map(|suite| faults(&suite))
        .chain(uncounted.then_some(Fault::BindingDoesNotCount))
        .min()
}

/// Whether the audit lists the criterion as healthy, when sessions are its only
/// evidence and the mocks of each bound suite are inspected.
pub(crate) fn healthy(id: u8, suites: &[Vec<Record>], bindings: &[Binding]) -> bool {
    bindings.iter().any(|binding| binding.criterion == id)
        && criterion(id, suites, bindings).is_none()
}
