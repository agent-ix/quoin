// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! What monitoring sessions do to an obligation (FR-280, FR-032).
//!
//! The state itself is judged where the store is read, and arrives as data.
//! This only turns it into the finding, the summary and the listed failures.

use ix_trace_rs::implements;
use quoin_evidence::monitoring::{Fault, MonitoringReport, SessionFault};
use quoin_evidence::types::Outcome;
use quoin_finding_types::{
    Finding, FindingKind, OtherMembers, RecordedFailure, Severity, StaleCause,
};
use quoin_quire_types::Obligation;

use crate::error::AuditorError;

/// The sessions that keep one obligation from being healthy, as one text.
fn named(monitoring: Option<&MonitoringReport>, obligation: &str) -> Option<(Fault, String)> {
    let faults: Vec<&SessionFault> = monitoring?.faults_of(obligation).collect();
    let gravest = faults.iter().map(|fault| fault.fault).min()?;
    let named: Vec<String> = faults.iter().map(ToString::to_string).collect();
    Some((gravest, named.join("; ")))
}

/// The one finding of a bound obligation whose suites of sessions are not all
/// in a good state. It comes before every other check of what is bound.
#[implements(
    "FR-032-AC-51",
    "FR-032-AC-53",
    "FR-280-AC-29",
    "FR-280-AC-51",
    "FR-280-AC-53"
)]
pub(super) fn finding(
    monitoring: Option<&MonitoringReport>,
    obligation: &Obligation,
) -> Option<Finding> {
    let (gravest, named) = named(monitoring, &obligation.id)?;
    let (kind, cause, what) = match gravest {
        Fault::OpenViolation => (
            FindingKind::STALE_EVIDENCE,
            Some(StaleCause::FailedRun),
            "rests on a monitoring session with a violation that no person has closed",
        ),
        Fault::NotAccepted => (
            FindingKind::STALE_EVIDENCE,
            Some(StaleCause::MissingRun),
            "rests on a monitoring session that cannot be accepted",
        ),
        Fault::NotNamed => (
            FindingKind::STALE_EVIDENCE,
            Some(StaleCause::MissingRun),
            "rests on a binding to monitoring sessions of which none names it",
        ),
        Fault::OtherSubject => (
            FindingKind::STALE_EVIDENCE,
            Some(StaleCause::MissingRun),
            "rests on a suite of monitoring sessions about more than one source or rule",
        ),
        Fault::RuleNotStated => (
            FindingKind::VACUOUS_EVIDENCE,
            None,
            "rests on monitoring sessions under a rule that changed without a statement",
        ),
        Fault::NoLaterPass | Fault::NotAPass | Fault::Ahead | Fault::BehindHole => (
            FindingKind::VACUOUS_EVIDENCE,
            None,
            "has no current pass of every suite of monitoring sessions",
        ),
    };
    let finding = Finding::new(
        kind,
        &obligation.id,
        Severity::high(),
        format!("{} {what}: {named}", obligation.id),
    );
    Some(match cause {
        Some(cause) => finding.with_cause(cause),
        None => finding,
    })
}

/// The summary of an obligation without a binding that has such sessions.
#[implements("FR-032-AC-51", "FR-032-AC-53")]
pub(super) fn undischarged(
    monitoring: Option<&MonitoringReport>,
    obligation: &str,
) -> Option<String> {
    let (_, named) = named(monitoring, obligation)?;
    Some(format!(
        "its monitoring sessions do not support it: {named}"
    ))
}

fn is_open(fault: &SessionFault) -> bool {
    fault.fault == Fault::OpenViolation
}

/// The members of the report with the sessions, each and together. They are no
/// declared members, for the reason `independence` is not one.
#[implements("FR-280-AC-24", "FR-280-AC-64")]
pub(super) fn members(monitoring: Option<&MonitoringReport>) -> Result<OtherMembers, AuditorError> {
    let mut members = OtherMembers::new();
    if let Some(monitoring) = monitoring.filter(|monitoring| !monitoring.sessions.is_empty()) {
        for (name, value) in [
            (
                "monitoringSessions",
                serde_json::to_value(&monitoring.sessions),
            ),
            ("monitoringSeries", serde_json::to_value(&monitoring.series)),
        ] {
            let value = value.map_err(|error| AuditorError::report_not_serialisable(&error))?;
            members.insert(name.to_owned(), value);
        }
    }
    Ok(members)
}

/// Whether a listed failure is an open monitoring violation.
pub(super) fn is_monitoring(
    monitoring: Option<&MonitoringReport>,
    failure: &RecordedFailure,
) -> bool {
    monitoring.is_some_and(|monitoring| {
        monitoring
            .faults
            .iter()
            .filter(|fault| is_open(fault))
            .any(|fault| {
                fault.suite == failure.suite && fault.timestamp.as_ref() == Some(&failure.timestamp)
            })
    })
}

/// List every open violation beside the failures of the run history, in the
/// same order.
#[implements("FR-032-AC-52")]
pub(super) fn with_open_violations(
    mut failures: Vec<RecordedFailure>,
    monitoring: Option<&MonitoringReport>,
) -> Vec<RecordedFailure> {
    let Some(monitoring) = monitoring else {
        return failures;
    };
    failures.extend(
        monitoring
            .faults
            .iter()
            .filter(|fault| is_open(fault))
            .filter_map(|fault| {
                Some(RecordedFailure {
                    obligation: fault.obligation.clone(),
                    suite: fault.suite.clone(),
                    symbol: fault.symbol.clone(),
                    outcome: Outcome::Fail.as_str().to_owned(),
                    timestamp: fault.timestamp.clone()?,
                    no_longer_in_source: false,
                    is_listed_only: false,
                })
            }),
    );
    failures.sort_by(|left, right| {
        (&left.obligation, &left.suite, &left.symbol, &left.timestamp).cmp(&(
            &right.obligation,
            &right.suite,
            &right.symbol,
            &right.timestamp,
        ))
    });
    failures
}
