// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The state of the suites of sessions of one criterion (FR-280): one pure rule
//! for the audit, the matrix, the exports and the collection of old records.

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;
use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};

/// How far the period of a pass may reach past the time of its record.
const AHEAD: Duration = Duration::seconds(300);

/// What one session contributes to the state of its suite.
#[allow(
    clippy::struct_excessive_bools,
    reason = "five facts that vary independently of each other"
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Standing {
    /// The timestamp of the record. `None` when nothing legible states it.
    pub recorded: Option<OffsetDateTime>,
    /// The start and end of the period. `None` when the document cannot be read.
    pub period: Option<(OffsetDateTime, OffsetDateTime)>,
    /// Whether a reader accepts the run with its document.
    pub accepted: bool,
    /// Whether it is accepted and its outcome is `pass`.
    pub pass: bool,
    /// Whether its document or its entry says that it recorded a violation.
    pub violation: bool,
    /// Whether its document is missing.
    pub document_missing: bool,
    /// Whether a person closed the violation it recorded.
    pub closed: bool,
}

impl Standing {
    /// The end of the period, or the time of the record in its place.
    fn end(&self) -> Option<OffsetDateTime> {
        self.period.map(|(_, end)| end).or(self.recorded)
    }

    fn start(&self) -> Option<OffsetDateTime> {
        self.period.map(|(start, _)| start).or(self.recorded)
    }

    /// Whether the period reaches further than the clock did at the record.
    fn is_ahead(&self) -> bool {
        match (self.end(), self.recorded) {
            (Some(end), Some(recorded)) => end - recorded > AHEAD,
            _ => false,
        }
    }
}

/// Why a session keeps its criterion from being healthy. The order is the order
/// in which the audit reports them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "kebab-case")]
pub enum Fault {
    /// It recorded a violation that nobody closed.
    OpenViolation,
    /// Its run and document cannot be accepted.
    NotAccepted,
    /// Its violation is closed, and no later period has passed.
    NoLaterPass,
    /// It is a newest session of its suite and no pass.
    NotAPass,
    /// It is a newest session, and a pass over a time that had not come yet.
    Ahead,
    /// Its suite is retired, or may be, and no other suite reaches further.
    NothingFurther,
}

/// Whether a person retired a suite.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Retirement {
    /// Nobody did.
    #[default]
    None,
    /// An inspection asks for it, and the reader cannot tell whether a person
    /// did: its signature was not read, or a file it lists changed after it.
    /// The suite keeps its faults and does not speak for the criterion either.
    Asked,
    /// A person did.
    Signed,
}

/// One suite of sessions of a criterion.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SuiteSessions {
    /// Its sessions, in any order.
    pub sessions: Vec<Standing>,
    /// Whether a person retired it.
    pub retirement: Retirement,
}

/// What the rule says about one suite. It keeps the criterion from being
/// healthy when a session has a fault.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SuiteState {
    /// The first fault of each session that has one, by its index.
    pub faults: BTreeMap<usize, Fault>,
    /// The newest session by covered period.
    pub by_period: Option<usize>,
    /// The newest session by timestamp.
    pub by_timestamp: Option<usize>,
}

fn newest<K: Ord>(sessions: &[Standing], key: impl Fn(&Standing) -> K) -> Option<usize> {
    sessions
        .iter()
        .enumerate()
        .max_by_key(|(_, session)| key(session))
        .map(|(index, _)| index)
}

/// The newest session by covered period: the latest end, among those the latest
/// start, and among those the latest record.
fn newest_by_period(sessions: &[Standing]) -> Option<usize> {
    newest(sessions, |session| {
        (session.end(), session.start(), session.recorded)
    })
}

/// The state of each suite of one criterion. The criterion can be healthy only
/// when no suite has a fault.
#[implements(
    "FR-280-AC-18",
    "FR-280-AC-21",
    "FR-280-AC-23",
    "FR-280-AC-25",
    "FR-280-AC-26",
    "FR-280-AC-29"
)]
#[must_use]
pub fn suite_states(suites: &[SuiteSessions]) -> Vec<SuiteState> {
    let mut states: Vec<SuiteState> = suites.iter().map(suite_state).collect();
    let reached = suites
        .iter()
        .zip(&states)
        .filter(|(suite, state)| suite.retirement == Retirement::None && state.faults.is_empty())
        .filter_map(|(suite, state)| suite.sessions.get(state.by_period?)?.end())
        .max();
    for (suite, state) in suites.iter().zip(&mut states) {
        let is_passed = |session: &Standing| is_after(reached, session.end());
        if suite.retirement != Retirement::None
            && !suite.sessions.iter().all(is_passed)
            && let Some(last) = state.by_period
        {
            state.faults.entry(last).or_insert(Fault::NothingFurther);
        }
    }
    states
}

/// The state of a suite on its own. A retired one is neither good nor bad.
fn suite_state(suite: &SuiteSessions) -> SuiteState {
    let sessions = suite.sessions.as_slice();
    let by_period = newest_by_period(sessions);
    let by_timestamp = newest(sessions, |session| session.recorded);
    let mut faults = BTreeMap::new();
    if suite.retirement != Retirement::Signed {
        let reached = by_period.and_then(|index| sessions.get(index)?.end());
        for (index, session) in sessions.iter().enumerate() {
            let is_newest = [by_period, by_timestamp].contains(&Some(index));
            if let Some(fault) = fault(session, is_newest, reached) {
                faults.insert(index, fault);
            }
        }
    }
    SuiteState {
        faults,
        by_period,
        by_timestamp,
    }
}

/// An end that is not known is never passed.
fn is_after(reached: Option<OffsetDateTime>, end: Option<OffsetDateTime>) -> bool {
    matches!((reached, end), (Some(reached), Some(end)) if reached > end)
}

fn fault(session: &Standing, is_newest: bool, reached: Option<OffsetDateTime>) -> Option<Fault> {
    if session.violation && !session.closed {
        Some(Fault::OpenViolation)
    } else if !(session.accepted || session.violation && session.document_missing) {
        Some(Fault::NotAccepted)
    } else if session.violation && !is_after(reached, session.end()) {
        Some(Fault::NoLaterPass)
    } else if is_newest && !session.pass {
        Some(Fault::NotAPass)
    } else if is_newest && session.is_ahead() {
        Some(Fault::Ahead)
    } else {
        None
    }
}

/// The sessions of a suite that may be deleted without changing its state: all
/// but the violations and the two newest, and none of a suite with a session
/// that is not accepted. `is_asked` says that an inspection asks to retire the
/// suite. Then all stay, because its list would become whole when a session that
/// it leaves out is gone.
#[implements("FR-280-AC-22", "FR-030-AC-51")]
#[must_use]
pub fn collectable(sessions: &[Standing], is_asked: bool) -> BTreeSet<usize> {
    if is_asked || sessions.iter().any(|session| !session.accepted) {
        return BTreeSet::new();
    }
    let kept = [
        newest_by_period(sessions),
        newest(sessions, |session| session.recorded),
    ];
    sessions
        .iter()
        .enumerate()
        .filter(|(index, session)| !session.violation && !kept.contains(&Some(*index)))
        .map(|(index, _)| index)
        .collect()
}
