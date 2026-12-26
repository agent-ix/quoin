// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The FR-061 rules over a stream, one line at a time, for every [`Record`].
//!
//! Memory is bounded by [`Limits`]: of the events themselves only the newest
//! `window_events` are kept, and of every event a number and a digest.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use agent_ix_flow_monitor::Watches;
use ix_trace_rs::implements;
use serde::Serialize;
use serde_json::{Value, json};

use super::contracts::Contracts;
use super::document::{Counts, GapRange, Gaps, Violation, Violations};
use super::event::{self, Event, Kind, Refusal, Stated};
use super::moment::{Moment, Period};
use super::subject::{EventSchema, Record};
use super::taken::{Cause, Followed, Span, Taken, Watched};
use super::{LARGEST, LISTED, Reason, SessionOutcome};

/// The limits of FR-280 that the session itself applies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// The most bytes of one line, without its line break.
    pub line_bytes: usize,
    /// The most events of a window that is run, without its close.
    pub window_events: usize,
    /// The most lines of a session.
    pub session_lines: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            line_bytes: 64 * 1024,
            window_events: 1_000,
            session_lines: 1_000_000,
        }
    }
}

/// A limit that kept something from being judged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Limit {
    /// The length of a line.
    LineLength,
    /// The number of events in a window.
    WindowEvents,
    /// The time of one monitor run.
    RunTime,
    /// The output of one monitor run.
    RunOutput,
    /// A limit of `fsl` itself.
    Monitor,
    /// The number of lines in a session.
    SessionLines,
}

/// How often a limit was reached, and where first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LimitNote {
    /// The limit.
    pub limit: Limit,
    /// How often it was reached.
    pub times: u64,
    /// The first line that reached it for the two limits on lines, otherwise the
    /// number of the first window close.
    pub first: u64,
}

/// A kind of subject event of which a window close states another number than was
/// received, although every event of the window was received. The result document
/// has no member for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct DifferingKind {
    /// The name of the kind, from a closed list.
    pub kind: &'static str,
    /// The number of the first such window close.
    pub window_sequence: u64,
    /// The number it states.
    pub stated: u64,
    /// The number received.
    pub received: u64,
    /// How many windows there are.
    pub windows: u64,
}

/// What a session is to read and to cover.
#[derive(Debug, Clone)]
pub struct Plan {
    /// What the events state, and which of them the rule is about.
    pub record: Record,
    /// Which of the subject events the rule has to check.
    pub watches: Watches,
    /// The one source whose events are read.
    pub source: String,
    /// The period asked for.
    pub asked: Option<Period>,
    /// Whether the stream was already running, so that the session begins after
    /// the next window close.
    pub join: bool,
    /// The limits.
    pub limits: Limits,
}

/// One line as the reader delivers it.
#[derive(Debug, Clone, Copy)]
pub enum Line<'a> {
    /// The bytes of the line without its line break.
    Bytes(&'a [u8]),
    /// A line that the reader skipped because of its length.
    TooLong,
}

/// A window that the rule has to be run on.
#[derive(Debug)]
pub struct Window<'a> {
    sequence: u64,
    observations: Vec<&'a Value>,
}

impl Window<'_> {
    /// The number of its close.
    #[must_use]
    pub const fn sequence(&self) -> u64 {
        self.sequence
    }

    /// The FR-055 log: each observation, the close last, then the end line.
    #[must_use]
    pub fn log(&self) -> String {
        let mut log = String::new();
        for (stamp, observation) in self.observations.iter().enumerate() {
            let line = json!({ "observation": observation, "stamp": stamp.to_string() });
            log.push_str(&line.to_string());
            log.push('\n');
        }
        log.push_str("{\"end\":true}\n");
        log
    }

    /// The number of lines of [`Self::log`].
    #[must_use]
    pub fn log_lines(&self) -> usize {
        self.observations.len() + 1
    }
}

/// What the monitor said about one window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Judgement {
    /// The rule holds.
    Holds,
    /// The rule does not hold.
    Violated {
        /// The stamp in the window's log at which it was decided, if it names one.
        position: Option<u64>,
    },
    /// The rule does not hold, and the monitor refused a reading of the window.
    ViolatedBesideRefusal {
        /// As in [`Judgement::Violated`].
        position: Option<u64>,
    },
    /// Decided neither way, and the limit that caused it, if one did.
    Undecided(Option<Limit>),
    /// The monitor failed.
    Failed,
    /// The rule file or the request is not the one the session began with.
    RuleChanged,
}

/// A line that was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Refused {
    /// The number of the line, from 1.
    pub line: u64,
    /// Why.
    pub refusal: Refusal,
}

/// Why no further line belongs to the session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    /// A window close reached the end of the period asked for.
    PeriodReached,
    /// This line is the first event after that period that is no fault, over
    /// readings. It is no part of the session.
    PeriodPassed,
    /// The limit of lines was reached before this line.
    LineLimit,
}

/// What one line led to.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Step {
    /// The line was refused.
    pub refused: Option<Refused>,
    /// The line closed a window in which the rule does not hold.
    pub violation: Option<Violation>,
    /// The session ended with this line.
    pub end: Option<End>,
}

/// What a session has to report, apart from the names of the source, the rule
/// and the monitor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Findings {
    /// The outcome.
    pub outcome: SessionOutcome,
    /// The reasons, in the order of [`Reason`].
    pub reasons: BTreeSet<Reason>,
    /// The period.
    pub period: Period,
    /// The end of the coverage that is complete from the start of the period.
    pub covered_until: Moment,
    /// The window closes received.
    pub windows: u64,
    /// The events of the windows.
    pub events: Counts,
    /// The subject events of the windows.
    pub subjects: Counts,
    /// The missing numbers.
    pub gaps: Gaps,
    /// The violations.
    pub violations: Violations,
    /// The limits that were reached.
    pub limits: Vec<LimitNote>,
    /// The kinds that a window close counts otherwise, in the order of the record.
    pub differing: Vec<DifferingKind>,
    /// Which lines the session took, where it stands among others and what its rule
    /// had to check.
    pub followed: Followed,
}

/// The close of a window that has been received.
#[derive(Debug)]
struct Closed {
    number: u64,
    time: Moment,
}

/// An event received since the last window close.
#[derive(Debug)]
struct Open {
    number: u64,
    kind: Kind,
    time: Moment,
    /// Whether the rule has to check it.
    is_watched: bool,
    /// Whether it states no category where it has to state one.
    is_unclassified: bool,
}

/// Applies the FR-061 outcome precedence after the stream has been counted.
#[implements("FR-280-AC-4", "FR-280-AC-5", "FR-280-AC-6")]
const fn session_outcome(
    has_violation: bool,
    has_reason: bool,
    saw_subject: bool,
) -> (SessionOutcome, Option<Reason>) {
    if has_violation {
        (SessionOutcome::Violation, Some(Reason::RuleViolated))
    } else if has_reason {
        (SessionOutcome::Incomplete, None)
    } else if saw_subject {
        (SessionOutcome::Pass, None)
    } else {
        (
            SessionOutcome::NothingObserved,
            Some(Reason::NoSubjectEvent),
        )
    }
}

#[cfg(kani)]
mod proofs {
    use ix_trace_rs::trace;

    use super::{Reason, SessionOutcome, session_outcome};

    /// Bound: all eight combinations of violation, other reason and subject event.
    #[trace("FR-280-AC-4", "FR-280-AC-5", "FR-280-AC-6")]
    #[kani::proof]
    fn adding_a_violation_dominates_each_session_outcome() {
        let has_reason = kani::any();
        let saw_subject = kani::any();
        let before = session_outcome(false, has_reason, saw_subject);
        let expected = match (saw_subject, has_reason) {
            (_, true) => (SessionOutcome::Incomplete, None),
            (false, false) => (
                SessionOutcome::NothingObserved,
                Some(Reason::NoSubjectEvent),
            ),
            (true, false) => (SessionOutcome::Pass, None),
        };
        assert_eq!(before, expected);
        let after = session_outcome(true, has_reason, saw_subject);
        assert_eq!(
            after,
            (SessionOutcome::Violation, Some(Reason::RuleViolated))
        );

        kani::cover!(before.0 == SessionOutcome::Pass && after.0 == SessionOutcome::Violation);
        kani::cover!(
            before.0 == SessionOutcome::Incomplete && after.0 == SessionOutcome::Violation
        );
    }
}

/// Where a session is in its stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    /// Before the first window close of a stream that was already running.
    Joining,
    Running,
    /// Over readings: the period is reached, and only faults still belong.
    PeriodReached,
    /// No further line belongs to it.
    Ended,
}

/// A session that is running.
#[derive(Debug)]
pub struct Session<'c> {
    contracts: &'c Contracts,
    plan: Plan,
    lines: u64,
    taken: Taken,
    stage: Stage,
    rule_changed: bool,
    reasons: BTreeSet<Reason>,
    limits: BTreeMap<Limit, LimitNote>,
    /// By the place of the kind in the record.
    differing: BTreeMap<usize, DifferingKind>,
    /// Every event received, by number, with its identity.
    received: Vec<(u64, String)>,
    /// The time of the last event received, and whether it is a window close.
    last: Option<(Moment, bool)>,
    /// The events received since the last window close.
    open: Vec<Open>,
    /// Their newest observations.
    observations: VecDeque<Value>,
    /// Numbers of conflicting events above the last window close.
    conflicts: Vec<u64>,
    first_opened: Option<Moment>,
    /// The first number of the session, from its first window close on.
    first_number: Option<u64>,
    previous: Option<Closed>,
    /// Whether the last line was a window close that was received.
    is_at_close: bool,
    windows: u64,
    events: Counts,
    subjects: Counts,
    watched: Watched,
    /// The causes of the faults received.
    faults: BTreeSet<Cause>,
    gaps: Gaps,
    violations: Violations,
    /// Whether every window so far is covered, and until when.
    unbroken: bool,
    covered: Option<Moment>,
    /// Over readings, the last covered close until the next number is known: a
    /// fault with that number is about a reading of its window.
    pending: Option<Closed>,
}

impl<'c> Session<'c> {
    /// A session over no line yet.
    #[must_use]
    pub fn new(contracts: &'c Contracts, plan: Plan) -> Self {
        Self {
            contracts,
            stage: if plan.join {
                Stage::Joining
            } else {
                Stage::Running
            },
            plan,
            lines: 0,
            taken: Taken::default(),
            rule_changed: false,
            reasons: BTreeSet::new(),
            limits: BTreeMap::new(),
            differing: BTreeMap::new(),
            received: Vec::new(),
            last: None,
            open: Vec::new(),
            observations: VecDeque::new(),
            conflicts: Vec::new(),
            first_opened: None,
            first_number: None,
            previous: None,
            is_at_close: false,
            windows: 0,
            events: Counts::default(),
            subjects: Counts::default(),
            watched: Watched::default(),
            faults: BTreeSet::new(),
            gaps: Gaps::default(),
            violations: Violations::default(),
            unbroken: true,
            covered: None,
            pending: None,
        }
    }

    /// Take the next line. `judge` is asked for each window that FR-061 lets the
    /// rule run on, when its close arrives, and for no other. A line after the
    /// end of the session changes nothing.
    #[implements(
        "FR-280-AC-10",
        "FR-280-AC-11",
        "FR-280-AC-15",
        "FR-280-AC-41",
        "FR-280-AC-42"
    )]
    pub fn line(
        &mut self,
        line: Line<'_>,
        judge: &mut dyn FnMut(&Window<'_>) -> Judgement,
    ) -> Step {
        let mut step = Step::default();
        // A line after the end is not the close that ended the session.
        self.is_at_close = false;
        if self.stage == Stage::Ended {
            return step;
        }
        let read = match line {
            Line::Bytes(bytes) if bytes.len() <= self.plan.limits.line_bytes => {
                event::read(self.contracts, &self.plan.record, &self.plan.source, bytes)
            }
            Line::Bytes(_) | Line::TooLong => Err(Refusal::TooLong),
        };
        // Before the limit of lines: this one is not of the session.
        if self.stage == Stage::PeriodReached
            && let Ok(event) = &read
            && self.passes_the_period(event)
        {
            step.end = Some(End::PeriodPassed);
            return step;
        }
        if self.lines >= self.plan.limits.session_lines {
            self.stage = Stage::Ended;
            self.undecided(Some(Limit::SessionLines), self.lines.saturating_add(1));
            step.end = Some(End::LineLimit);
            return step;
        }
        self.lines += 1;
        if self.stage == Stage::Joining {
            if matches!(&read, Ok(event) if event.kind == Kind::Close) {
                self.stage = Stage::Running;
            }
            return step;
        }
        match line {
            Line::Bytes(bytes) if bytes.len() <= self.plan.limits.line_bytes => {
                self.taken.line(bytes);
            }
            Line::Bytes(_) | Line::TooLong => self.taken.too_long(self.plan.limits.line_bytes),
        }
        match read {
            Ok(event) => self.take(event, judge, &mut step),
            Err(refusal) => {
                self.reasons.insert(Reason::EventRefused);
                if refusal == Refusal::TooLong {
                    self.note(Limit::LineLength, self.lines);
                }
                step.refused = Some(Refused {
                    line: self.lines,
                    refusal,
                });
            }
        }
        step
    }

    /// Say that the rule file or the request changed after the last verdict.
    #[implements("FR-280-AC-7")]
    pub fn rule_changed(&mut self) {
        self.rule_changed = true;
        self.reasons.insert(Reason::RuleChanged);
    }

    /// Whether the rule file or the request changed, so that no window is run.
    #[must_use]
    pub const fn has_changed_rule(&self) -> bool {
        self.rule_changed
    }

    /// End the session at `ended`, which is reported only when the events and
    /// the period asked for give no time.
    #[must_use]
    #[implements(
        "FR-280-AC-2",
        "FR-280-AC-4",
        "FR-280-AC-6",
        "FR-280-AC-9",
        "FR-280-AC-32"
    )]
    pub fn finish(self, ended: &Moment) -> Findings {
        self.findings(self.period(ended), false)
    }

    /// The session as if it had been asked to end at the window close that was
    /// just received, when it has found a violation by then. `None` after any other
    /// line. The session goes on.
    #[must_use]
    #[implements("FR-280-AC-60")]
    pub fn unfinished(&self) -> Option<Findings> {
        let close = self.previous.as_ref().filter(|_| self.is_at_close)?;
        if self.violations.count == 0 {
            return None;
        }
        let asked = self.plan.asked.as_ref().map(|asked| &asked.start);
        let start = asked.or(self.first_opened.as_ref())?.clone();
        let end = start.clone().later(close.time.clone());
        Some(self.findings(Period { start, end }, true))
    }

    fn findings(&self, period: Period, is_unfinished: bool) -> Findings {
        let mut reasons = self.reasons.clone();
        if self.previous.is_none() {
            reasons.insert(Reason::NoWindow);
        }
        if matches!(self.last, Some((_, false))) {
            reasons.insert(Reason::StreamCut);
        }
        let mut covered_until = period.start.clone();
        if let (Some(opened), Some(last)) = (&self.first_opened, &self.previous) {
            if *opened > period.start || last.time < period.end {
                reasons.insert(Reason::StreamCut);
            }
            let pending = self.pending.as_ref().map(|close| &close.time);
            if let Some(covered) = pending.or(self.covered.as_ref())
                && *opened <= period.start
                && *covered >= period.start
            {
                covered_until.clone_from(covered);
            }
        }
        if self.gaps.count > 0 {
            reasons.insert(Reason::SequenceGap);
        }
        let (outcome, reason) = session_outcome(
            self.violations.count > 0,
            !reasons.is_empty(),
            self.subjects != Counts::default(),
        );
        reasons.extend(reason);
        Findings {
            outcome,
            reasons,
            period,
            covered_until,
            windows: self.windows,
            events: self.events,
            subjects: self.subjects,
            gaps: self.gaps.clone(),
            violations: self.violations.clone(),
            limits: self.limits.values().copied().collect(),
            differing: self.differing.values().copied().collect(),
            followed: self.followed(is_unfinished),
        }
    }

    /// Where the session stands among others, and what its rule had to check.
    #[implements("FR-280-AC-46", "FR-280-AC-48")]
    fn followed(&self, is_unfinished: bool) -> Followed {
        let span = self
            .first_number
            .zip(self.first_opened.as_ref())
            .zip(self.previous.as_ref())
            .map(|((first, opened), last)| Span {
                first,
                last: last.number,
                opened: opened.clone(),
                closed: last.time.clone(),
            });
        Followed {
            record: self.plan.record.schema(),
            span,
            watched: self.watched.clone(),
            lines: self.taken.lines(),
            faults: self.faults.clone(),
            ended: !is_unfinished,
        }
    }

    fn period(&self, ended: &Moment) -> Period {
        if let Some(asked) = &self.plan.asked {
            return asked.clone();
        }
        let Some(start) = &self.first_opened else {
            return Period {
                start: ended.clone(),
                end: ended.clone(),
            };
        };
        let closed = self.previous.iter().map(|close| &close.time);
        let received = self.last.iter().map(|(time, _)| time);
        let end = closed
            .chain(received)
            .fold(start.clone(), |end, time| end.later(time.clone()));
        Period {
            start: start.clone(),
            end,
        }
    }

    /// Receive an event, or drop it as a duplicate or a conflict.
    fn take(
        &mut self,
        event: Event,
        judge: &mut dyn FnMut(&Window<'_>) -> Judgement,
        step: &mut Step,
    ) {
        let newest = self.received.last().map(|(number, _)| *number);
        if newest.is_some_and(|newest| event.number <= newest) {
            self.repeated(&event);
            return;
        }
        if let Some(newest) = newest
            && event.number - newest > 1
        {
            self.gaps.push(GapRange {
                first: newest + 1,
                last: event.number - 1,
            });
        }
        self.settle(event.number, event.kind);
        let open = self.opened(&event);
        self.received.push((event.number, event.identity));
        self.last = Some((event.time.clone(), event.stated.is_some()));
        // The monitor gets no fault.
        if let Some(cause) = event.cause {
            self.faults.insert(cause);
            self.open.push(open);
            return;
        }
        self.observations.push_back(event.observation);
        // One more than a window may have, for its close.
        if self.observations.len() > self.plan.limits.window_events.saturating_add(1) {
            self.observations.pop_front();
        }
        let Some(stated) = event.stated else {
            self.open.push(open);
            return;
        };
        step.violation = self.close(event.number, &event.time, &stated, judge);
        if let Some(asked) = &self.plan.asked
            && event.time >= asked.end
        {
            // Over readings, the faults that directly follow still belong.
            if self.plan.record.schema() == EventSchema::Reading {
                self.stage = Stage::PeriodReached;
            } else {
                self.stage = Stage::Ended;
                step.end = Some(End::PeriodReached);
            }
        }
        self.previous = Some(Closed {
            number: event.number,
            time: event.time,
        });
        self.is_at_close = true;
        self.open.clear();
        self.observations.clear();
        self.conflicts.clear();
    }

    /// Whether this event shows that no further fault follows the close that
    /// ended the period: a newer one that is no fault. A number between it and
    /// the last one received can have been a fault, so it is a gap.
    #[implements("FR-292-AC-13")]
    fn passes_the_period(&mut self, event: &Event) -> bool {
        let newest = self.received.last().map_or(0, |(number, _)| *number);
        if event.number <= newest || event.kind == Kind::Fault {
            return false;
        }
        self.stage = Stage::Ended;
        if event.number - newest > 1 {
            self.gaps.push(GapRange {
                first: newest + 1,
                last: event.number - 1,
            });
            self.settle(event.number, event.kind);
        }
        true
    }

    /// Decide on the close that is held back, now that an event after it is known.
    /// It stays covered only if the next number is here and is no fault.
    #[implements("FR-292-AC-13")]
    fn settle(&mut self, number: u64, kind: Kind) {
        let Some(close) = self.pending.take() else {
            return;
        };
        if close.number.checked_add(1) == Some(number) && kind != Kind::Fault {
            self.covered = Some(close.time);
        } else {
            self.unbroken = false;
        }
    }

    /// What is kept of an event until its window is closed.
    fn opened(&self, event: &Event) -> Open {
        let is_subject = matches!(event.kind, Kind::Subject(_));
        let (is_watched, is_unclassified) = if is_subject {
            let record = &self.plan.record;
            record.watched(&self.plan.watches, &event.observation)
        } else {
            (false, false)
        };
        Open {
            number: event.number,
            kind: event.kind,
            time: event.time.clone(),
            is_watched,
            is_unclassified,
        }
    }

    /// An event whose number is not above the newest one: the same event again,
    /// or a conflict.
    fn repeated(&mut self, event: &Event) {
        let stands = self
            .received
            .binary_search_by_key(&event.number, |(number, _)| *number)
            .ok()
            .and_then(|index| self.received.get(index));
        if stands.is_some_and(|(_, identity)| *identity == event.identity) {
            return;
        }
        self.reasons.insert(Reason::SequenceConflict);
        let closed = self.previous.as_ref().map_or(0, |close| close.number);
        if event.number > closed {
            self.conflicts.push(event.number);
        }
    }

    /// Judge the window that a close ends.
    #[implements(
        "FR-280-AC-5",
        "FR-280-AC-9",
        "FR-280-AC-34",
        "FR-280-AC-68",
        "FR-292-AC-3",
        "FR-292-AC-5"
    )]
    fn close(
        &mut self,
        number: u64,
        time: &Moment,
        stated: &Stated,
        judge: &mut dyn FnMut(&Window<'_>) -> Judgement,
    ) -> Option<Violation> {
        self.windows += 1;
        let before = self.previous.as_ref().map_or(0, |close| close.number);
        // The first number of the range, where the window has one.
        let start = number
            .checked_sub(stated.events)
            .filter(|start| *start > before);
        if self.first_opened.is_none() {
            self.first_opened = Some(stated.opened.clone());
            let first = self.received.first().map_or(number, |(number, _)| *number);
            // The range says where the session begins. An event below it is of a
            // window whose close was lost, or is a fault, which is in no window.
            self.first_number = Some(start.unwrap_or(first));
            if let Some(start) = start.filter(|start| *start < first) {
                self.gaps.put_first(GapRange {
                    first: start,
                    last: first - 1,
                });
            }
        }
        let follows = self.previous.as_ref().is_none_or(|previous| {
            start == Some(previous.number + 1) && stated.opened == previous.time
        });
        let has_fault = self.open.iter().any(|open| open.kind == Kind::Fault);
        let mut sound = start.is_some() && follows && stated.opened <= *time && !has_fault;
        let mut decided = false;
        let mut violation = None;
        let (mut has_earlier, mut may_hold_earlier) = (false, false);
        if let Some(start) = start {
            let outside = self.open.partition_point(|open| open.number < start);
            let (earlier, range) = self.open.split_at_checked(outside).unwrap_or_default();
            let in_window = range.iter().filter(|open| open.kind != Kind::Fault);
            let seen = Counts::length(in_window.count());
            self.events.add(stated.events, seen);
            let whole = seen == stated.events;
            let unclassified = range.iter().filter(|open| open.is_unclassified);
            self.watched.unclassified += Counts::length(unclassified.count());
            for open in range.iter().filter(|open| open.is_watched) {
                self.watched.add(&open.time);
            }
            // Each kind by itself: the totals can be equal when two kinds differ.
            let mut agrees = true;
            for (index, name) in self.plan.record.subjects() {
                let of_kind = range
                    .iter()
                    .filter(|open| open.kind == Kind::Subject(index));
                let received = Counts::length(of_kind.count());
                let stated = stated.counts.get(index).copied().unwrap_or_default();
                self.subjects.add(stated, received);
                if stated == received {
                    continue;
                }
                agrees = false;
                // With an event missing, the numbers differ for that reason.
                if whole {
                    self.differing
                        .entry(index)
                        .and_modify(|differing| differing.windows += 1)
                        .or_insert(DifferingKind {
                            kind: name,
                            window_sequence: number,
                            stated,
                            received,
                            windows: 1,
                        });
                }
            }
            let began_earlier = earlier
                .last()
                .is_some_and(|open| open.kind != Kind::Fault && open.number + 1 == start);
            has_earlier = !earlier.is_empty();
            // One from before the window opened is of an earlier window.
            may_hold_earlier = earlier.iter().any(|open| open.time >= stated.opened);
            let doubtful = self.conflicts.iter().any(|conflict| *conflict >= start);
            // Also when the window is not run for another reason: each is named.
            let is_too_large = self.is_over_limit(stated.events);
            if is_too_large {
                self.undecided(Some(Limit::WindowEvents), number);
            }
            sound &= !whole || agrees;
            if whole && agrees && !began_earlier && !doubtful && !is_too_large {
                (decided, violation) = self.judge(number, start, judge);
            }
        }
        // An event in no range is a mismatch whichever window it is of.
        if !sound || has_earlier {
            self.reasons.insert(Reason::WindowMismatch);
        }
        // One that may belong to this window leaves it uncovered.
        self.unbroken &= sound && decided && !may_hold_earlier;
        if self.unbroken && self.plan.record.schema() == EventSchema::Reading {
            self.pending = Some(Closed {
                number,
                time: time.clone(),
            });
        } else if self.unbroken {
            self.covered = Some(time.clone());
        }
        violation
    }

    /// Have the rule run on the window from `start` to its close `sequence`, of
    /// which every event was received and is still held. Returns whether the rule was decided.
    fn judge(
        &mut self,
        sequence: u64,
        start: u64,
        judge: &mut dyn FnMut(&Window<'_>) -> Judgement,
    ) -> (bool, Option<Violation>) {
        if self.rule_changed {
            return (false, None);
        }
        let events = usize::try_from(sequence - start).unwrap_or(usize::MAX);
        let held = self.observations.len();
        let judgement = judge(&Window {
            sequence,
            // The newest are those of the window and then its close.
            observations: self
                .observations
                .iter()
                .skip(held.saturating_sub(events.saturating_add(1)))
                .collect(),
        });
        match judgement {
            Judgement::Holds => (true, None),
            Judgement::Violated { position } => {
                let violation = self.violated(sequence, start, position);
                (violation.is_some(), violation)
            }
            Judgement::ViolatedBesideRefusal { position } => {
                let violation = self.violated(sequence, start, position);
                self.reasons.insert(Reason::MonitorFailed);
                // A refused reading leaves the window uncovered.
                (false, violation)
            }
            Judgement::Undecided(limit) => {
                self.undecided(limit, sequence);
                (false, None)
            }
            Judgement::Failed => {
                self.reasons.insert(Reason::MonitorFailed);
                (false, None)
            }
            Judgement::RuleChanged => {
                self.rule_changed();
                (false, None)
            }
        }
    }

    /// Record the violation that the monitor found in the window from `start` to
    /// its close `sequence`. A position outside the window is a failed monitor.
    fn violated(&mut self, sequence: u64, start: u64, position: Option<u64>) -> Option<Violation> {
        let event = position.map_or(Some(sequence), |position| {
            start
                .checked_add(position)
                .filter(|event| *event <= sequence)
        });
        let Some(event_sequence) = event else {
            self.reasons.insert(Reason::MonitorFailed);
            return None;
        };
        let violation = Violation {
            window_sequence: sequence,
            event_sequence,
        };
        self.violations.push(violation);
        Some(violation)
    }

    /// Whether a window with this number of events is too large to be run.
    fn is_over_limit(&self, events: u64) -> bool {
        usize::try_from(events).map_or(true, |events| events > self.plan.limits.window_events)
    }

    fn undecided(&mut self, limit: Option<Limit>, at: u64) {
        self.reasons.insert(Reason::VerdictUndecided);
        if let Some(limit) = limit {
            self.note(limit, at);
        }
    }

    fn note(&mut self, limit: Limit, at: u64) {
        self.limits
            .entry(limit)
            .and_modify(|note| note.times += 1)
            .or_insert(LimitNote {
                limit,
                times: 1,
                first: at,
            });
    }
}

impl Counts {
    /// The number of events of a window. A session has fewer lines than 2^64.
    fn length(length: usize) -> u64 {
        u64::try_from(length).unwrap_or(LARGEST)
    }

    /// Add one window. A source can state any number of subject events, so the
    /// sum stops at the largest number the result can hold.
    fn add(&mut self, expected: u64, seen: u64) {
        self.expected = self.expected.saturating_add(expected).min(LARGEST);
        self.seen = self.seen.saturating_add(seen).min(LARGEST);
    }
}

impl Gaps {
    fn push(&mut self, range: GapRange) {
        self.count += 1;
        if self.ranges.len() < LISTED {
            self.ranges.push(range);
        }
    }

    /// The gap before the first event is known only at the first window close.
    fn put_first(&mut self, range: GapRange) {
        self.count += 1;
        self.ranges.insert(0, range);
        self.ranges.truncate(LISTED);
    }
}

impl Violations {
    fn push(&mut self, violation: Violation) {
        self.count += 1;
        if self.positions.len() < LISTED {
            self.positions.push(violation);
        }
    }
}
