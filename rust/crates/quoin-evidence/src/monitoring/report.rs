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
use super::moment::Moment;
use super::series::{Fault, RuleVersion, Series, Standing, series};
use super::series_report::SeriesReport;
use super::stored::{
    SESSION_ADAPTER, StoredSession, StoredSessions, is_bound_by_session, session_tool,
};
use super::subject::EventSchema;
use super::taken::{Cause, Followed};
use crate::ids::SuiteId;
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

/// What the events of a session over readings were.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SessionEvents {
    /// `reading`.
    pub record: String,
    /// The causes that the source states.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub faults: Vec<Cause>,
}

impl SessionEvents {
    /// `None` for a session over accesses or writes.
    #[implements("FR-292-AC-8")]
    fn of(result: &SessionResult) -> Option<Self> {
        readings(result).map(|followed| Self {
            record: "reading".to_owned(),
            faults: followed.faults.iter().copied().collect(),
        })
    }
}

/// What the session followed, when it was over readings.
fn readings(result: &SessionResult) -> Option<&Followed> {
    result
        .followed()
        .filter(|followed| followed.record == EventSchema::Reading)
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
    /// For a session over readings, what its events were. Absent for the others.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub events: Option<SessionEvents>,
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
    /// The sessions of each suite together, by suite and criterion.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub series: Vec<SeriesReport>,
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

    /// The suites of sessions of one criterion.
    pub fn series_of<'a>(&'a self, obligation: &'a str) -> impl Iterator<Item = &'a SeriesReport> {
        self.series
            .iter()
            .filter(move |series| series.obligation == obligation)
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

/// The sessions of one suite that count for one criterion.
struct Counted {
    /// The place of each in the suite.
    places: Vec<usize>,
    standings: Vec<Standing>,
    series: Series,
}

impl Counted {
    fn place(&self, index: Option<usize>) -> Option<usize> {
        self.places.get(index?).copied()
    }

    fn version(&self, index: Option<usize>) -> Option<&RuleVersion> {
        self.standings.get(index?)?.version.as_ref()
    }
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
        let mut newest = BTreeSet::new();
        for criterion in &suite.criteria {
            let counted = suite.counted(criterion);
            for (index, fault) in &counted.series.faults {
                let fault = suite.fault(criterion, &counted, *index, *fault);
                report.faults.extend(fault);
            }
            newest.extend(counted.place(counted.series.by_period));
            newest.extend(counted.place(counted.series.by_timestamp));
            let Counted {
                standings, series, ..
            } = &counted;
            let series = SeriesReport::new(criterion, name, standings, series);
            report.series.push(series);
        }
        report.faults.extend(suite.unnamed(name, bindings));
        report.sessions.extend(suite.shown(&newest));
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

/// What the sessions of `suite` about `criterion` say together. `None` without one.
#[implements("FR-280-AC-65")]
#[must_use]
pub fn suite_series(
    stored: &StoredSessions,
    suite: &SuiteId,
    criterion: &str,
) -> Option<SeriesReport> {
    let standings: Vec<Standing> = stored
        .sessions
        .iter()
        .filter(|session| session.suite == *suite)
        .filter(|session| session.counts_for(criterion))
        // Whether a violation was closed changes nothing in the series.
        .map(|session| session.standing(false))
        .collect();
    let found = series(&standings);
    let report = || SeriesReport::new(criterion, suite.as_str(), &standings, &found);
    (!standings.is_empty()).then(report)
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
        // A document that is not valid can name anything. What it names is held back only
        // when it is a criterion.
        let of_document = session.document_criterion.as_deref();
        let of_document = of_document.filter(|it| session.result.is_some() || known.contains(it));
        for criterion in session.criterion.as_deref().into_iter().chain(of_document) {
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
    /// The sessions that count for `criterion`.
    #[implements("FR-280-AC-25", "FR-280-AC-69", "FR-280-AC-70")]
    fn counted(&self, criterion: &str) -> Counted {
        let (places, standings): (Vec<usize>, Vec<Standing>) = self
            .sessions
            .iter()
            .zip(&self.closed)
            .enumerate()
            .filter(|(_, (session, _))| session.counts_for(criterion))
            .map(|(place, (session, closed))| (place, session.standing(closed.is_some())))
            .unzip();
        Counted {
            series: series(&standings),
            places,
            standings,
        }
    }

    /// The criteria that are bound to this suite and that no session in it names. The
    /// newest session stands for the suite.
    #[implements("FR-280-AC-29")]
    fn unnamed(&self, name: &str, bindings: &[Binding]) -> Vec<SessionFault> {
        let recorded = |session: &StoredSession| Moment::parse(&session.timestamp);
        let newest = self.sessions.iter().max_by_key(|session| recorded(session));
        let Some(session) = newest else {
            return Vec::new();
        };
        let bound = bindings
            .iter()
            .filter(|binding| binding.suite.as_str() == name)
            .map(|binding| binding.obligation.as_str());
        let unnamed: BTreeSet<&str> = bound
            .filter(|criterion| !self.criteria.contains(criterion))
            .collect();
        let of = |criterion: &str| {
            let text = format!(
                "is the newest of a suite whose sessions name {}, and none names {criterion}, which is bound to it",
                self.criteria.join(" and ")
            );
            session_fault(session, criterion, Fault::NotNamed, text)
        };
        unnamed.into_iter().map(of).collect()
    }

    fn at(&self, index: usize) -> Option<(&'a StoredSession, Option<&'a ClosedBy>, &[String])> {
        Some((
            *self.sessions.get(index)?,
            *self.closed.get(index)?,
            self.refused.get(index)?,
        ))
    }

    fn fault(
        &self,
        criterion: &str,
        counted: &Counted,
        index: usize,
        fault: Fault,
    ) -> Option<SessionFault> {
        let (session, closed, refused) = self.at(counted.place(Some(index))?)?;
        let found = outcome_text(session, closed);
        let mut text = match fault {
            Fault::OpenViolation => {
                let mut text = format!("recorded a violation that is open ({found})");
                // The words of a session over readings say it themselves.
                let result = session.result.as_ref();
                if result.is_some_and(|it| is_unfinished(it) && readings(it).is_none()) {
                    let _ = write!(text, ", and {NOT_ENDED}");
                }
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
            // The caller says it, for a session about another criterion.
            Fault::NotNamed => return None,
            Fault::OtherSubject => {
                "is about another source or another rule than the newest of its suite".to_owned()
            }
            Fault::RuleNotStated => {
                let (own, in_force) = (
                    counted.version(Some(index))?,
                    counted.version(counted.series.in_force)?,
                );
                format!(
                    "has another version of the rule ({own}) than the newest of its suite ({in_force}), and no later session says that it was replaced: give the next session {}",
                    own.options(in_force)
                )
            }
            Fault::NoLaterPass => format!(
                "recorded a violation that is closed{}, and no later period has passed ({found})",
                closed.map_or_else(String::new, |closed| format!(" by {}", closed.by))
            ),
            Fault::NotAPass => match &session.result {
                Some(result) if result.outcome == SessionOutcome::Pass => format!(
                    "is the newest of its suite and does not support the criterion: {}",
                    outcome_words(result)
                ),
                _ => format!("is the newest of its suite and is no pass ({found})"),
            },
            Fault::BehindHole => format!(
                "is the newest of its suite and does not follow another one: {}",
                counted.series.behind.get(&index)?
            ),
            Fault::Ahead => format!(
                "does not count as a pass: its period ends at {}, more than 300 seconds after it was recorded",
                session
                    .result
                    .as_ref()
                    .map_or("a later time", |result| result.period.end.as_str())
            ),
        };
        if !session.criteria().any(|named| named == criterion) {
            text.push_str(
                "; no document confirms which criterion of the suite it is about, so it counts for each",
            );
        }
        Some(session_fault(session, criterion, fault, text))
    }

    /// The two newest sessions for each criterion, every violation and every session
    /// that is not accepted, each once.
    fn shown(&self, newest: &BTreeSet<usize>) -> Vec<SessionReport> {
        let first = self.criteria.first().copied().unwrap_or_default();
        self.sessions
            .iter()
            .enumerate()
            .filter(|(index, session)| {
                newest.contains(index) || session.violation || session.error.is_some()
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
                let accepted = session.result.clone().filter(|_| session.error.is_none());
                Some(SessionReport {
                    events: accepted.as_ref().and_then(SessionEvents::of),
                    obligation: session.criterion.as_deref().unwrap_or(first).to_owned(),
                    suite: session.suite.as_str().to_owned(),
                    timestamp: session.timestamp.clone(),
                    session: accepted,
                    violation: session.violation.then(|| violation_report(closed)),
                    error: (!error.is_empty()).then_some(error),
                })
            })
            .collect()
    }
}

/// What the text says of a session that had not ended when it was recorded.
const NOT_ENDED: &str =
    "the session did not end, is still running, or was recorded again at its end";

fn is_unfinished(result: &SessionResult) -> bool {
    result.followed().is_some_and(|followed| !followed.ended)
}

fn session_fault(
    session: &StoredSession,
    criterion: &str,
    fault: Fault,
    text: String,
) -> SessionFault {
    let symbol = session.symbol.clone();
    SessionFault {
        obligation: criterion.to_owned(),
        suite: session.suite.as_str().to_owned(),
        timestamp: Some(session.timestamp.clone()),
        symbol: symbol.unwrap_or_else(|| SESSION_ADAPTER.to_owned()),
        fault,
        text,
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

/// The outcome of a session with its reasons, as the document spells them. For
/// readings, the words of FR-292.
fn outcome_text(session: &StoredSession, closed: Option<&ClosedBy>) -> String {
    let Some(result) = &session.result else {
        return "its document cannot be read".to_owned();
    };
    if readings(result).is_some() {
        return if result.outcome == SessionOutcome::Violation {
            let closed = closed.map(|closed| (closed.by.as_str(), closed.at.as_str()));
            violation_words(Some(result), closed)
        } else {
            outcome_words(result)
        };
    }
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
            (Some(violation), session) => {
                let closed = violation.closed_by.as_deref();
                let closed = closed.zip(violation.closed_at.as_deref());
                line.push_str(&violation_words(session.as_ref(), closed));
            }
            (None, Some(session)) => line.push_str(&outcome_words(session)),
            (None, None) => line.push_str("not accepted"),
        }
        if let Some(session) = &self.session {
            line.push_str(", ");
            line.push_str(&coverage_words(session));
            if session.track.is_none() {
                line.push_str(", its document is of version 1 and names no criterion");
            }
        }
        for reason in self.error.iter().flat_map(|error| error.lines()) {
            let _ = write!(line, "\n  - {reason}");
        }
        line
    }
}

/// The words for a violation that is open, or closed by a signer at a time.
#[implements("FR-280-AC-6", "FR-292-AC-8")]
fn violation_words(result: Option<&SessionResult>, closed: Option<(&str, &str)>) -> String {
    let mut words = closed.map_or_else(
        || "violation, open".to_owned(),
        |(by, at)| format!("violation, closed by {by} on {}", day(at)),
    );
    let Some(result) = result else {
        return words;
    };
    let followed = readings(result);
    if is_unfinished(result) {
        words.push_str(", ");
        words.push_str(if followed.is_some() {
            "the session did not end, or is still running"
        } else {
            NOT_ENDED
        });
    }
    if let Some(followed) = followed {
        // Writing to a string cannot fail.
        let _ = write!(words, "; reasons: {}{}", reasons(result), stated(followed));
    }
    words
}

/// What the source of the readings states, when it states something.
fn stated(followed: &Followed) -> String {
    if followed.faults.is_empty() {
        return String::new();
    }
    let causes: Vec<&str> = followed.faults.iter().map(|cause| cause.as_str()).collect();
    format!("; the source states: {}", causes.join(", "))
}

/// The wording of an outcome, which is the same for accesses and for writes.
/// FR-292 has the words for readings.
#[implements("FR-280-AC-6", "FR-280-AC-49", "FR-292-AC-8")]
#[must_use]
pub fn outcome_words(result: &SessionResult) -> String {
    let Some(followed) = readings(result) else {
        return words_of_events(result);
    };
    let words = match result.outcome {
        SessionOutcome::Violation => return violation_words(Some(result), None),
        SessionOutcome::Pass if followed.watched.count == 0 => format!(
            "complete, but the rule had nothing to check: 0 of {} readings meet the condition that it watches",
            result.subjects.seen
        ),
        _ => words_of_events(result),
    };
    words + &stated(followed)
}

fn words_of_events(result: &SessionResult) -> String {
    match (result.outcome, result.followed()) {
        (SessionOutcome::Pass, Some(followed)) if followed.watched.count == 0 => format!(
            "complete, but the rule had nothing to check: 0 of {} subject events have a category that it watches",
            result.subjects.seen
        ),
        (SessionOutcome::Pass, Some(_)) => "held in every window of this session".to_owned(),
        (SessionOutcome::Pass, None) => {
            "complete, but a document of version 1 does not say what the session followed or watched"
                .to_owned()
        }
        (SessionOutcome::NothingObserved, _) => {
            "nothing observed that the rule is about".to_owned()
        }
        (SessionOutcome::Incomplete, _) => format!("incomplete: {}", reasons(result)),
        (SessionOutcome::Violation, _) => "violation".to_owned(),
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
