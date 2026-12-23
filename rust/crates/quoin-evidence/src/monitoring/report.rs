// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! What the audit says about the monitoring sessions of a store (FR-280): the
//! state of each criterion, and the sessions that a reader is shown.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use ix_trace_rs::implements;
use serde::{Deserialize, Serialize};

use super::SessionOutcome;
use super::closing::{ClosedBy, Closing};
use super::document::SessionResult;
use super::state::{Fault, SuiteState, suite_state};
use super::stored::{
    SESSION_ADAPTER, StoredSession, StoredSessions, is_bound_by_session, session_tool,
};
use crate::types::Binding;

/// Whether a person closed a violation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum ViolationStanding {
    /// Nobody did.
    Open,
    /// A signed attestation did.
    Closed,
}

/// The violation of a session, as the report shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ViolationReport {
    /// Whether it is closed.
    pub state: ViolationStanding,
    /// Who closed it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closed_by: Option<String>,
    /// When.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closed_at: Option<String>,
    /// The attestation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub record: Option<String>,
    /// Why.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<Vec<String>>,
}

/// One session in the report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SessionReport {
    /// The criterion.
    pub obligation: String,
    /// The suite.
    pub suite: String,
    /// The timestamp of the record.
    pub timestamp: String,
    /// The result document, when the session is accepted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "schema", schemars(with = "Option<serde_json::Value>"))]
    pub session: Option<SessionResult>,
    /// The violation, when it recorded one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub violation: Option<ViolationReport>,
    /// Why the session is not accepted, and why each attestation that lists it
    /// does not close it, one line for each.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// One session, or a suite without one, that keeps a criterion from being healthy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SessionFault {
    /// The criterion.
    pub obligation: String,
    /// The suite.
    pub suite: String,
    /// The timestamp of the record. `None` when the suite holds no session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timestamp: Option<String>,
    /// The symbol of the entry.
    pub symbol: String,
    /// The reason.
    pub fault: Fault,
    /// The same in words, with the outcome and its reasons.
    pub text: String,
}

impl std::fmt::Display for SessionFault {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.timestamp {
            Some(timestamp) => write!(formatter, "the session {timestamp} of ")?,
            None => formatter.write_str("the suite ")?,
        }
        write!(formatter, "{} {}", self.suite, self.text)
    }
}

/// Everything the audit and the other readers are told about the sessions.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MonitoringReport {
    /// The sessions a reader is shown, by suite and time.
    pub sessions: Vec<SessionReport>,
    /// What keeps criteria from being healthy, by criterion and in the order in
    /// which the audit reports it. A criterion without one is not held back.
    pub faults: Vec<SessionFault>,
}

impl MonitoringReport {
    /// What keeps one criterion from being healthy, the gravest first.
    pub fn faults_of<'a>(&'a self, obligation: &'a str) -> impl Iterator<Item = &'a SessionFault> {
        self.faults
            .iter()
            .filter(move |fault| fault.obligation == obligation)
    }
}

/// Why the sessions of a store cannot be judged at all.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MonitoringStop {
    /// A document has no run, and the run may have been a violation.
    #[error(
        "{document}: this monitoring session has no run, which may have been a violation. Complete the pair with `quoin evidence record --adapter {SESSION_ADAPTER} --suite {suite} --tool \"{tool}\" --timestamp {timestamp} --discharges <criterion> --results spec/evidence/{document}`, or take both files back from the history of the repository"
    )]
    WithoutRun {
        /// The document.
        document: String,
        /// The suite.
        suite: String,
        /// The `--tool` to give.
        tool: String,
        /// The `--timestamp` to give.
        timestamp: String,
    },
    /// Nothing legible says which criterion a damaged session is about.
    #[error(
        "the monitoring session {timestamp} of {suite} is not accepted, and nothing says which criterion it is about: {error}"
    )]
    NoCriterion {
        /// The suite.
        suite: String,
        /// The timestamp.
        timestamp: String,
        /// What is wrong with it.
        error: String,
    },
    /// The criterion was renamed or removed, or the id was changed.
    #[error(
        "the monitoring session {timestamp} of {suite} is about {criterion}, which no requirement states"
    )]
    UnknownCriterion {
        /// The suite.
        suite: String,
        /// The timestamp.
        timestamp: String,
        /// The id.
        criterion: String,
    },
}

/// One suite with what the closings say of it.
struct Judged<'a> {
    sessions: Vec<&'a StoredSession>,
    /// The criteria its sessions name.
    criteria: Vec<&'a str>,
    closed: Vec<Option<&'a ClosedBy>>,
    /// Why each attestation that lists a file of the session does not close it.
    refused: Vec<Vec<String>>,
}

/// Judge the sessions of a store.
///
/// `bindings` are those the reader counts: one to a suite of sessions counts only
/// for a criterion that a session in it names. `closings` is empty for a reader
/// that checks no signature: every violation is open then. `known` holds the
/// criteria that a requirement states.
///
/// # Errors
///
/// [`MonitoringStop`] when a violation could be missed.
#[implements(
    "FR-280-AC-16",
    "FR-280-AC-17",
    "FR-280-AC-19",
    "FR-280-AC-24",
    "FR-280-AC-30"
)]
pub fn judge_sessions(
    stored: &StoredSessions,
    bindings: &[Binding],
    closings: &[Closing],
    known: &BTreeSet<&str>,
) -> Result<MonitoringReport, MonitoringStop> {
    if let Some(orphan) = stored.without_run.first() {
        return Err(MonitoringStop::WithoutRun {
            document: orphan.document.clone(),
            suite: orphan.suite.as_str().to_owned(),
            tool: session_tool(orphan.fsl_version.as_deref().unwrap_or("<version>")),
            timestamp: orphan.timestamp.clone(),
        });
    }
    let mut by_suite: BTreeMap<&str, Vec<&StoredSession>> = BTreeMap::new();
    for session in &stored.sessions {
        by_suite
            .entry(session.suite.as_str())
            .or_default()
            .push(session);
    }
    let mut report = MonitoringReport::default();
    for (name, sessions) in by_suite {
        let suite = judge_suite(sessions, closings, known)?;
        let state = suite_state(&suite.standings());
        for criterion in &suite.criteria {
            for (index, fault) in &state.faults {
                report.faults.extend(suite.fault(criterion, *index, *fault));
            }
        }
        // The newest session stands for the suite.
        if let Some(newest) = state.by_timestamp {
            for criterion in suite.unnamed(name, bindings) {
                let fault = suite.fault(criterion, newest, Fault::NotNamed);
                report.faults.extend(fault);
            }
        }
        report.sessions.extend(suite.shown(&state));
    }
    report.faults.extend(without_sessions(stored, bindings));
    report.faults.sort_by(|left, right| {
        (&left.obligation, left.fault, &left.suite, &left.timestamp).cmp(&(
            &right.obligation,
            right.fault,
            &right.suite,
            &right.timestamp,
        ))
    });
    Ok(report)
}

/// The bindings that a session made to a suite that holds none any more.
#[implements("FR-280-AC-29")]
fn without_sessions(
    stored: &StoredSessions,
    bindings: &[Binding],
) -> impl Iterator<Item = SessionFault> {
    bindings
        .iter()
        .filter(|binding| is_bound_by_session(binding))
        .filter(|binding| {
            let mut sessions = stored.sessions.iter();
            !sessions.any(|session| session.suite == binding.suite)
        })
        .map(|binding| SessionFault {
            obligation: binding.obligation.as_str().to_owned(),
            suite: binding.suite.as_str().to_owned(),
            timestamp: None,
            symbol: SESSION_ADAPTER.to_owned(),
            fault: Fault::NotNamed,
            text: format!(
                "holds no monitoring session, and one bound {} to it",
                binding.obligation.as_str()
            ),
        })
}

fn judge_suite<'a>(
    sessions: Vec<&'a StoredSession>,
    closings: &'a [Closing],
    known: &BTreeSet<&str>,
) -> Result<Judged<'a>, MonitoringStop> {
    let mut criteria: Vec<&str> = Vec::new();
    for session in &sessions {
        let Some(criterion) = session.criterion.as_deref() else {
            continue;
        };
        if !known.contains(criterion) {
            return Err(MonitoringStop::UnknownCriterion {
                suite: session.suite.as_str().to_owned(),
                timestamp: session.timestamp.clone(),
                criterion: criterion.to_owned(),
            });
        }
        if !criteria.contains(&criterion) {
            criteria.push(criterion);
        }
    }
    if let (true, Some(session)) = (criteria.is_empty(), sessions.first()) {
        return Err(MonitoringStop::NoCriterion {
            suite: session.suite.as_str().to_owned(),
            timestamp: session.timestamp.clone(),
            error: session.error.clone().unwrap_or_default(),
        });
    }
    let (closed, refused) = sessions
        .iter()
        .map(|session| closed_by(closings, session, &criteria))
        .unzip();
    Ok(Judged {
        sessions,
        criteria,
        closed,
        refused,
    })
}

/// The first closing that closes `session`. Without one, why each that lists a
/// file of it does not: the fault of one says nothing about the next.
#[implements("FR-280-AC-20")]
fn closed_by<'a>(
    closings: &'a [Closing],
    session: &StoredSession,
    criteria: &[&str],
) -> (Option<&'a ClosedBy>, Vec<String>) {
    let mut refused = Vec::new();
    for closing in closings.iter().filter(|closing| closing.lists(session)) {
        match (closing.refusal(session, criteria), &closing.signed) {
            (None, Ok(signed)) => return (Some(signed), Vec::new()),
            (refusal, _) => {
                let refusal = refusal.unwrap_or_default();
                let reason = format!("{} closes nothing here: {refusal}", closing.record);
                // It can quote the attestation, and each reason has one line.
                refused.push(reason.replace(char::is_control, " "));
            }
        }
    }
    (None, refused)
}

impl<'a> Judged<'a> {
    fn standings(&self) -> Vec<super::state::Standing> {
        self.sessions
            .iter()
            .zip(&self.closed)
            .map(|(session, closed)| session.standing(closed.is_some()))
            .collect()
    }

    /// The criteria that are bound to this suite and that no session in it names.
    #[implements("FR-280-AC-29")]
    fn unnamed<'b>(&self, name: &str, bindings: &'b [Binding]) -> BTreeSet<&'b str> {
        bindings
            .iter()
            .filter(|binding| binding.suite.as_str() == name)
            .map(|binding| binding.obligation.as_str())
            .filter(|criterion| !self.criteria.contains(criterion))
            .collect()
    }

    fn at(&self, index: usize) -> Option<(&'a StoredSession, Option<&'a ClosedBy>, &[String])> {
        Some((
            *self.sessions.get(index)?,
            *self.closed.get(index)?,
            self.refused.get(index)?,
        ))
    }

    fn fault(&self, criterion: &str, index: usize, fault: Fault) -> Option<SessionFault> {
        let (session, closed, refused) = self.at(index)?;
        let found = outcome_text(session);
        let text = match fault {
            Fault::OpenViolation => {
                let mut text = format!("recorded a violation that is open ({found})");
                for refused in refused {
                    // Writing to a string cannot fail.
                    let _ = write!(text, "; {refused}");
                }
                text
            }
            Fault::NotAccepted => format!(
                "is not accepted: {}",
                session.error.as_deref().unwrap_or("its files disagree")
            ),
            Fault::NotNamed => format!(
                "is the newest of a suite whose sessions name {}, and none names {criterion}, which is bound to it",
                self.criteria.join(" and ")
            ),
            Fault::NoLaterPass => format!(
                "recorded a violation that is closed{}, and no later period has passed ({found})",
                closed.map_or_else(String::new, |closed| format!(" by {}", closed.by))
            ),
            Fault::NotAPass => format!("is the newest of its suite and is no pass ({found})"),
            Fault::Ahead => format!(
                "does not count as a pass: its period ends at {}, more than 300 seconds after it was recorded",
                session
                    .result
                    .as_ref()
                    .map_or("a later time", |result| result.period.end.as_str())
            ),
        };
        Some(SessionFault {
            obligation: criterion.to_owned(),
            suite: session.suite.as_str().to_owned(),
            timestamp: Some(session.timestamp.clone()),
            symbol: session
                .symbol
                .clone()
                .unwrap_or_else(|| SESSION_ADAPTER.to_owned()),
            fault,
            text,
        })
    }

    /// The two newest sessions, every violation and every session that is not
    /// accepted, each once.
    fn shown(&self, state: &SuiteState) -> Vec<SessionReport> {
        let newest = [state.by_period, state.by_timestamp];
        let first = self.criteria.first().copied().unwrap_or_default();
        self.sessions
            .iter()
            .enumerate()
            .filter(|(index, session)| {
                newest.contains(&Some(*index)) || session.violation || session.error.is_some()
            })
            .filter_map(|(index, _)| {
                let (session, closed, refused) = self.at(index)?;
                let error = session
                    .error
                    .iter()
                    .chain(refused)
                    .map(String::as_str)
                    .collect::<Vec<_>>()
                    .join("\n");
                Some(SessionReport {
                    obligation: session.criterion.as_deref().unwrap_or(first).to_owned(),
                    suite: session.suite.as_str().to_owned(),
                    timestamp: session.timestamp.clone(),
                    session: session.result.clone().filter(|_| session.error.is_none()),
                    violation: session.violation.then(|| violation_report(closed)),
                    error: (!error.is_empty()).then_some(error),
                })
            })
            .collect()
    }
}

fn violation_report(closed: Option<&ClosedBy>) -> ViolationReport {
    ViolationReport {
        state: if closed.is_some() {
            ViolationStanding::Closed
        } else {
            ViolationStanding::Open
        },
        closed_by: closed.map(|closed| closed.by.clone()),
        closed_at: closed.map(|closed| closed.at.clone()),
        record: closed.map(|closed| closed.record.clone()),
        notes: closed.map(|closed| closed.notes.clone()),
    }
}

/// The outcome of a session with its reasons, as the document spells them.
fn outcome_text(session: &StoredSession) -> String {
    let Some(result) = &session.result else {
        return "its document cannot be read".to_owned();
    };
    let reasons = reasons(result);
    if reasons.is_empty() {
        result.outcome.as_str().to_owned()
    } else {
        format!("{}: {reasons}", result.outcome.as_str())
    }
}

fn reasons(result: &SessionResult) -> String {
    result
        .reasons
        .iter()
        .map(|reason| reason.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

/// The day of an RFC 3339 time.
fn day(at: &str) -> &str {
    at.get(..10).unwrap_or(at)
}

impl SessionReport {
    /// The line of the text report, and one below it for each reason in `error`.
    #[implements("FR-280-AC-6", "FR-280-AC-24")]
    #[must_use]
    pub fn line(&self) -> String {
        let mut line = format!("{} {} {}: ", self.obligation, self.suite, self.timestamp);
        match (&self.violation, &self.session) {
            (Some(violation), _) => {
                if let (Some(by), Some(at)) = (&violation.closed_by, &violation.closed_at) {
                    // Writing to a string cannot fail.
                    let _ = write!(line, "violation, closed by {by} on {}", day(at));
                } else {
                    line.push_str("violation, open");
                }
            }
            (None, Some(session)) => line.push_str(&outcome_words(session)),
            (None, None) => line.push_str("not accepted"),
        }
        if let Some(session) = &self.session {
            line.push_str(", ");
            line.push_str(&coverage_words(session));
        }
        for reason in self.error.iter().flat_map(|error| error.lines()) {
            let _ = write!(line, "\n  - {reason}");
        }
        line
    }
}

/// The wording of an outcome. A document does not name the record of its session,
/// so the words are the same for each.
#[implements("FR-280-AC-6")]
#[must_use]
pub fn outcome_words(result: &SessionResult) -> String {
    match result.outcome {
        SessionOutcome::Pass => "held in every window".to_owned(),
        SessionOutcome::NothingObserved => "nothing observed that the rule is about".to_owned(),
        SessionOutcome::Incomplete => format!("incomplete: {}", reasons(result)),
        SessionOutcome::Violation => "violation".to_owned(),
    }
}

/// How far the coverage reaches.
#[must_use]
pub fn coverage_words(result: &SessionResult) -> String {
    if result.covered_until == result.period.start {
        "no covered period".to_owned()
    } else {
        format!("covered until {}", result.covered_until)
    }
}
