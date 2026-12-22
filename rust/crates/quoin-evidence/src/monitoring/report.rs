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
use super::state::{Fault, SuiteSessions, SuiteState, suite_states};
use super::stored::{SESSION_ADAPTER, StoredSession, StoredSessions, session_tool};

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

/// The retirement of the suite of a session, as the report shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct RetirementReport {
    /// Who retired it.
    pub retired_by: String,
    /// When.
    pub retired_at: String,
    /// The attestation.
    pub record: String,
    /// Why.
    pub notes: Vec<String>,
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
    /// The retirement of its suite.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retired: Option<RetirementReport>,
    /// Why the session, or the attestation that lists it, is not accepted. For
    /// the newest session also why its suite is not retired.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// One session that keeps its criterion from being healthy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SessionFault {
    /// The criterion.
    pub obligation: String,
    /// The suite.
    pub suite: String,
    /// The timestamp of the record.
    pub timestamp: String,
    /// The symbol of the entry.
    pub symbol: String,
    /// The reason.
    pub fault: Fault,
    /// The same in words, with the outcome and its reasons.
    pub text: String,
}

impl std::fmt::Display for SessionFault {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "the session {} of {} {}",
            self.timestamp, self.suite, self.text
        )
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
    /// The suites that a person retired. Nothing in them speaks for a criterion.
    pub retired: Vec<String>,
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
    /// Why an attestation that lists a file of the session does not close it.
    refused: Vec<Option<String>>,
    retired: Option<&'a ClosedBy>,
    /// Why an attestation that asks to retire the suite does not.
    not_retired: Option<String>,
}

/// Judge the sessions of a store.
///
/// `known` holds the criteria that a requirement states. `None` asks nothing,
/// for a reader that has no such list.
///
/// # Errors
///
/// [`MonitoringStop`] when a violation could be missed.
#[implements(
    "FR-280-AC-16",
    "FR-280-AC-17",
    "FR-280-AC-19",
    "FR-280-AC-24",
    "FR-280-AC-29",
    "FR-280-AC-30"
)]
pub fn judge_sessions(
    stored: &StoredSessions,
    closings: &[Closing],
    known: Option<&BTreeSet<&str>>,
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
    let mut suites = BTreeMap::new();
    let mut of_criterion: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (name, sessions) in by_suite {
        let judged = judge_suite(sessions, closings, known)?;
        for criterion in &judged.criteria {
            of_criterion.entry(criterion).or_default().push(name);
        }
        suites.insert(name, judged);
    }

    let mut report = MonitoringReport {
        retired: suites
            .iter()
            .filter(|(_, suite)| suite.retired.is_some())
            .map(|(name, _)| (*name).to_owned())
            .collect(),
        ..MonitoringReport::default()
    };
    let mut states: BTreeMap<&str, SuiteState> = BTreeMap::new();
    for (criterion, names) in of_criterion {
        let named: Vec<(&str, &Judged<'_>)> = names
            .iter()
            .filter_map(|name| Some((*name, suites.get(name)?)))
            .collect();
        let standings: Vec<SuiteSessions> = named
            .iter()
            .map(|(_, suite)| SuiteSessions {
                sessions: suite.standings(),
                retired: suite.retired.is_some(),
            })
            .collect();
        let mut faults = Vec::new();
        for ((name, suite), state) in named.into_iter().zip(suite_states(&standings)) {
            for (index, fault) in &state.faults {
                faults.extend(suite.fault(criterion, *index, *fault));
            }
            states.insert(name, state);
        }
        faults.sort_by(|left, right| {
            (left.fault, &left.suite, &left.timestamp).cmp(&(
                right.fault,
                &right.suite,
                &right.timestamp,
            ))
        });
        report.faults.extend(faults);
    }
    for (name, suite) in &suites {
        if let Some(state) = states.get(name) {
            report.sessions.extend(suite.shown(state));
        }
    }
    Ok(report)
}

fn judge_suite<'a>(
    sessions: Vec<&'a StoredSession>,
    closings: &'a [Closing],
    known: Option<&BTreeSet<&str>>,
) -> Result<Judged<'a>, MonitoringStop> {
    let mut criteria: Vec<&str> = Vec::new();
    for session in &sessions {
        let Some(criterion) = session.criterion.as_deref() else {
            continue;
        };
        if known.is_some_and(|known| !known.contains(criterion)) {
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
        .map(|session| {
            let one = std::slice::from_ref(session);
            decide(closings.iter(), one, &criteria, "closes nothing here")
        })
        .unzip();
    let retiring = closings.iter().filter(|closing| closing.retires);
    let (retired, not_retired) =
        decide(retiring, &sessions, &criteria, "does not retire the suite");
    Ok(Judged {
        sessions,
        criteria,
        closed,
        refused,
        retired,
        not_retired,
    })
}

/// The first closing that holds for all of `sessions`. Without one, why the
/// first that lists a file of any of them does not.
fn decide<'a>(
    closings: impl Iterator<Item = &'a Closing>,
    sessions: &[&StoredSession],
    criteria: &[&str],
    fails: &str,
) -> (Option<&'a ClosedBy>, Option<String>) {
    let mut reason = None;
    for closing in closings.filter(|closing| sessions.iter().any(|session| closing.lists(session)))
    {
        let refusal = sessions
            .iter()
            .find_map(|session| closing.refusal(session, criteria));
        match (refusal, &closing.signed) {
            (None, Ok(signed)) => return (Some(signed), None),
            (refusal, _) => {
                let refusal = refusal.unwrap_or_default();
                reason.get_or_insert_with(|| format!("{} {fails}: {refusal}", closing.record));
            }
        }
    }
    (None, reason)
}

impl<'a> Judged<'a> {
    fn standings(&self) -> Vec<super::state::Standing> {
        self.sessions
            .iter()
            .zip(&self.closed)
            .map(|(session, closed)| session.standing(closed.is_some()))
            .collect()
    }

    fn at(&self, index: usize) -> Option<(&'a StoredSession, Option<&'a ClosedBy>, Option<&str>)> {
        Some((
            *self.sessions.get(index)?,
            *self.closed.get(index)?,
            self.refused.get(index)?.as_deref(),
        ))
    }

    fn fault(&self, criterion: &str, index: usize, fault: Fault) -> Option<SessionFault> {
        let (session, closed, refused) = self.at(index)?;
        let found = outcome_text(session);
        let text = match fault {
            Fault::OpenViolation => {
                let mut text = format!("recorded a violation that is open ({found})");
                if let Some(refused) = refused {
                    // Writing to a string cannot fail.
                    let _ = write!(text, "; {refused}");
                }
                text
            }
            Fault::NotAccepted => format!(
                "is not accepted: {}",
                session.error.as_deref().unwrap_or("its files disagree")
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
            Fault::NothingFurther => format!(
                "is the last of a suite that was retired{}, and no other suite of sessions in a good state reaches further",
                self.retired.map_or_else(String::new, |by| {
                    format!(" by {} on {}", by.by, day(&by.at))
                })
            ),
        };
        Some(SessionFault {
            obligation: criterion.to_owned(),
            suite: session.suite.as_str().to_owned(),
            timestamp: session.timestamp.clone(),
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
                let not_retired = self
                    .not_retired
                    .as_deref()
                    .filter(|_| state.by_period == Some(index));
                let error = [session.error.as_deref(), refused, not_retired]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join("; ");
                Some(SessionReport {
                    obligation: session.criterion.as_deref().unwrap_or(first).to_owned(),
                    suite: session.suite.as_str().to_owned(),
                    timestamp: session.timestamp.clone(),
                    session: session.result.clone().filter(|_| session.error.is_none()),
                    violation: session.violation.then(|| violation_report(closed)),
                    retired: self.retired.map(|by| RetirementReport {
                        retired_by: by.by.clone(),
                        retired_at: by.at.clone(),
                        record: by.record.clone(),
                        notes: by.notes.clone(),
                    }),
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
    /// The one line of the text report.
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
        if let Some(retired) = &self.retired {
            // Writing to a string cannot fail.
            let _ = write!(
                line,
                ", retired by {} on {}",
                retired.retired_by,
                day(&retired.retired_at)
            );
        }
        if let Some(session) = &self.session {
            line.push_str(", ");
            line.push_str(&coverage_words(session));
        }
        if let Some(error) = &self.error {
            let _ = write!(line, " ({error})");
        }
        line
    }
}

/// The wording of an outcome. An access is the only subject event there is, so
/// it is the same for every rule.
#[must_use]
pub fn outcome_words(result: &SessionResult) -> String {
    match result.outcome {
        SessionOutcome::Pass => "held in every window".to_owned(),
        SessionOutcome::NothingObserved => "no access observed".to_owned(),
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
