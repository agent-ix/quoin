//! A reference model of the verdicts of monitoring sessions.
//!
//! It is written from the text of FR-280, FR-032 and FR-061 of
//! spec-objects-security, not from the code, and it is kept as plain as the text.
//! It evaluates no monitor rule: the verdict of a window is an input.

use std::collections::{BTreeMap, BTreeSet};

/// The most events in one window that is run (FR-280, Limits).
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

/// One numbered event. `body` stands for every member that no session rule reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Event {
    pub(crate) seq: u64,
    pub(crate) time: i64,
    pub(crate) kind: Kind,
    pub(crate) body: u8,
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

/// A case that the text leaves open. The outcome does not depend on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Open {
    /// Without a period asked for, the last close is earlier than the first
    /// `opened`. Do the windows then "reach" `period.end` or not?
    ReachOfAClockThatRanBackwards,
    /// An event before the range of a window that is run is a `window_mismatch`.
    /// Does that window "give" it, so that the window is not covered?
    WindowOfAnEventInNoRange,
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
    pub(crate) open: BTreeSet<Open>,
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
    let mut open = BTreeSet::new();
    let mut received: BTreeMap<u64, Event> = BTreeMap::new();
    // Each conflicting number, with the last number received when it came.
    let mut conflicts: Vec<(u64, u64)> = Vec::new();

    // "What the consumer counts as received"
    for line in &input.lines {
        let Line::Event(event) = line else {
            reasons.insert(Reason::EventRefused);
            continue;
        };
        if let Some((&last, _)) = received.last_key_value()
            && event.seq <= last
        {
            if received.get(&event.seq) != Some(event) {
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
    if let (Some((&first, _)), Some((&last, _))) =
        (received.first_key_value(), received.last_key_value())
    {
        let first = closes
            .first()
            .and_then(|close| close.from)
            .map_or(first, |from| from.min(first));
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
    let mut events = (0, 0);
    let mut subjects = (0, 0);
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
        }
        let previous = index.checked_sub(1).and_then(|at| closes.get(at));
        let follows = previous.is_none_or(|previous| {
            close.from == Some(previous.seq + 1) && close.opened == previous.time
        });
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
        if !(whole && accesses == close.accesses && begins_there && !doubtful) || changed {
            continue;
        }
        if close.events > EVENT_LIMIT {
            reasons.insert(Reason::VerdictUndecided);
            continue;
        }
        runs.push(close.seq);
        if input.change == Change::AfterRun(runs.len()) {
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
    if let Some(last) = closes.last() {
        for event in received
            .values()
            .filter(|e| is_plain(e) && e.seq < last.seq)
        {
            if !closes.iter().any(|close| in_range(close, event.seq)) {
                reasons.insert(Reason::WindowMismatch);
                let next = closes.iter().find(|close| close.seq > event.seq);
                if next.is_some_and(|close| {
                    covered.contains(&close.seq) && !mismatched.contains(&close.seq)
                }) {
                    open.insert(Open::WindowOfAnEventInNoRange);
                }
            }
        }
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
    if let (Some(first), Some(last)) = (closes.first(), closes.last()) {
        if first.opened > period.0 || last.time < period.1 {
            if input.asked.is_none() && !last_event.is_some_and(is_plain) {
                open.insert(Open::ReachOfAClockThatRanBackwards);
            }
            reasons.insert(Reason::StreamCut);
        }
    }

    let mut covered_until = period.0;
    if closes.first().is_some_and(|first| first.opened <= period.0) {
        for close in closes
            .iter()
            .take_while(|close| covered.contains(&close.seq) && !mismatched.contains(&close.seq))
        {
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
        open,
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
    NewestIsNoPass,
}

/// "The state of a suite": every fault of it. A suite without one is good.
pub(crate) fn faults(suite: &[Record]) -> BTreeSet<Fault> {
    let mut found = BTreeSet::new();
    let violation = |r: &Record| r.outcome == Outcome::Violation;
    for record in suite {
        if violation(record) && !record.closed {
            found.insert(Fault::OpenViolation);
        }
        let excused = violation(record) && record.closed && record.files == Files::NoDocument;
        if record.files != Files::Sound && !excused {
            found.insert(Fault::NotAccepted);
        }
    }
    let counts = |r: &Record| {
        r.files == Files::Sound
            && r.outcome == Outcome::Pass
            && r.period.1 <= r.recorded + CLOCK_TOLERANCE
    };
    // A document that cannot be read has no period, so its record's time stands in.
    let end = |r: &Record| match r.files {
        Files::NoDocument => r.recorded,
        Files::Sound | Files::Damaged => r.period.1,
    };
    let by_period = suite
        .iter()
        .filter(|r| r.files != Files::NoDocument)
        .max_by_key(|r| (r.period.1, r.period.0, r.recorded));
    let by_time = suite.iter().max_by_key(|r| r.recorded);
    let later = by_period.is_some_and(|newest| {
        suite
            .iter()
            .filter(|r| violation(r))
            .all(|r| newest.period.1 > end(r))
    });
    if !suite.is_empty() && !(by_period.is_some_and(counts) && by_time.is_some_and(counts) && later)
    {
        found.insert(Fault::NewestIsNoPass);
    }
    found
}

/// The first fault over every suite of the criterion and every binding of it.
/// None says that its monitoring sessions do not keep it from being healthy.
/// Every binding here is one that a session made.
pub(crate) fn criterion(id: u8, suites: &[Vec<Record>], bindings: &[Binding]) -> Option<Fault> {
    let names = |suite: &[Record]| suite.iter().any(|record| record.criterion == id);
    let uncounted = bindings
        .iter()
        .filter(|binding| binding.criterion == id)
        .any(|binding| !suites.get(binding.suite).is_some_and(|suite| names(suite)));
    suites
        .iter()
        .filter(|suite| names(suite))
        .flat_map(|suite| faults(suite))
        .chain(uncounted.then_some(Fault::BindingDoesNotCount))
        .min()
}

/// Whether the audit lists the criterion as healthy, when sessions are its only
/// evidence and the mocks of each bound suite are inspected.
pub(crate) fn healthy(id: u8, suites: &[Vec<Record>], bindings: &[Binding]) -> bool {
    bindings.iter().any(|binding| binding.criterion == id)
        && criterion(id, suites, bindings).is_none()
}
