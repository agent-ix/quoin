// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! A monitoring session: numbered events in, one session result out (FR-280).
//!
//! The rules are those of FR-061 of spec-objects-security, which also owns the
//! schemas of the event and of the result. Everything here is pure: lines, the
//! verdict of each window and the time of the end are inputs. No process is
//! started, no clock is read, no file is touched, and no rule is evaluated: only
//! `fsl monitor` decides whether a rule holds in a window, and the caller runs it.

mod closing;
mod contracts;
mod document;
mod event;
mod moment;
mod report;
mod series;
mod series_report;
mod session;
mod stored;
mod subject;
mod taken;

pub use agent_ix_flow_monitor::{Watches, reading_watches_forms, watches, watches_line};
pub(crate) use closing::STORE;
pub use closing::{ClosedBy, Closing, Introduced, Listed, listed_sessions};
pub use contracts::Contracts;
pub(crate) use document::check_rules;
pub use document::{
    Counts, GapRange, Gaps, ResultRefusal, Rule, SessionIdentity, SessionResult, Violation,
    Violations, read_result,
};
pub use event::Refusal;
pub use moment::{Moment, Period};
pub use report::{
    MonitoringReport, MonitoringStop, SessionEvents, SessionFault, SessionReport, ViolationReport,
    ViolationStanding, coverage_words, judge_sessions, outcome_words, suite_series,
};
pub use series::{
    Claim, Fault, Hole, HoleKind, Lack, NoPeriod, PeriodClaim, Received, RuleChange, RuleVersion,
    Series, Standing, Stretch, Subject, WatchedBetween, lost, period_claim, series,
};
pub use series_report::{ClaimReport, RuleSince, SeriesReport};
pub use session::{
    DifferingKind, End, Findings, Judgement, Limit, LimitNote, Limits, Line, Plan, Refused,
    Session, Step, Window,
};
pub use stored::{
    OrphanDocument, SESSION_ADAPTER, SessionKey, StoredSession, StoredSessions,
    is_bound_by_session, is_session_run, is_support, session_run, session_symbol, session_tool,
};
pub(crate) use stored::{
    criterion_of, differing_member, document_says_violation, entry_says_violation, source_of,
};
pub use subject::{EventSchema, Record};
pub use taken::{Cause, Followed, Lines, Span, Track, Watched};

use serde::{Deserialize, Serialize};

/// The most entries a list of gaps or violations holds; its count is always full.
pub const LISTED: usize = 100;

/// The largest number an event or a count can have: 2^53 - 1.
pub const LARGEST: u64 = 9_007_199_254_740_991;

/// What a session found, in the order in which FR-061 applies the outcomes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionOutcome {
    /// The rule does not hold in a window it was run on.
    Violation,
    /// Something is missing or doubtful, so nothing is claimed.
    Incomplete,
    /// The source confirmed that it sent no subject event.
    NothingObserved,
    /// The rule held in every window, and the period is covered.
    Pass,
}

impl SessionOutcome {
    /// The spelling of the result document.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Violation => "violation",
            Self::Incomplete => "incomplete",
            Self::NothingObserved => "nothing_observed",
            Self::Pass => "pass",
        }
    }
}

/// Why an outcome is not `pass`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    /// The rule does not hold in a window it was run on.
    RuleViolated,
    /// The source confirmed that it sent no subject event.
    NoSubjectEvent,
    /// A sequence number is missing.
    SequenceGap,
    /// A number is not above the last one received, and the event is no duplicate.
    SequenceConflict,
    /// A line is damaged, breaks the event schema or names another source.
    EventRefused,
    /// A window close disagrees with the events or with the close before it.
    WindowMismatch,
    /// The windows do not reach to the end of the events or of the period.
    StreamCut,
    /// No window close was received.
    NoWindow,
    /// The monitor decided neither way, or a limit was reached.
    VerdictUndecided,
    /// The monitor did not start, was killed or refused its input.
    MonitorFailed,
    /// The rule file or the request changed during the session.
    RuleChanged,
}

impl Reason {
    /// The spelling of the result document.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::RuleViolated => "rule_violated",
            Self::NoSubjectEvent => "no_subject_event",
            Self::SequenceGap => "sequence_gap",
            Self::SequenceConflict => "sequence_conflict",
            Self::EventRefused => "event_refused",
            Self::WindowMismatch => "window_mismatch",
            Self::StreamCut => "stream_cut",
            Self::NoWindow => "no_window",
            Self::VerdictUndecided => "verdict_undecided",
            Self::MonitorFailed => "monitor_failed",
            Self::RuleChanged => "rule_changed",
        }
    }
}
