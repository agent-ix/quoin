// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The `monitoring-session-result` document: written as version 2 from the findings of
//! a session, and read back in both versions with the rules that JSON Schema does not
//! enforce.

use std::collections::BTreeSet;

use ix_trace_rs::implements;
use quoin_jsonschema::SchemaErrorParams;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::contracts::Contracts;
use super::moment::{Moment, Period};
use super::session::Findings;
use super::subject::EventSchema;
use super::taken::{Cause, Followed, Lines, Span, Track, Watched};
use super::{LISTED, Reason, SessionOutcome};
use crate::error::EvidenceError;
use crate::store::codec::canonical_bytes_of;

/// The version of a document.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum Version {
    #[serde(rename = "monitoring-session-result/v1")]
    V1,
    #[serde(rename = "monitoring-session-result/v2")]
    V2,
}

/// What a source says it sent, and what arrived.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Counts {
    /// The number the window closes state.
    pub expected: u64,
    /// The number received.
    pub seen: u64,
}

/// A run of missing numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GapRange {
    /// The first missing number.
    pub first: u64,
    /// The last missing number.
    pub last: u64,
}

/// The missing numbers.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Gaps {
    /// The number of ranges.
    pub count: u64,
    /// The first [`LISTED`] of them.
    pub ranges: Vec<GapRange>,
}

/// The first violation in one window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Violation {
    /// The number of the window close.
    pub window_sequence: u64,
    /// The number of the event the monitor named, or of the close.
    pub event_sequence: u64,
}

/// The windows in which the rule does not hold.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Violations {
    /// Their number.
    pub count: u64,
    /// The first [`LISTED`] of them.
    pub positions: Vec<Violation>,
}

/// The rule that was run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    /// The authority of the request's program source.
    pub authority: String,
    /// The identity of the request's program source.
    pub identity: String,
    /// The one clause.
    pub clause: String,
    /// `sha256:<hex>` over the bytes of the rule file.
    pub digest: String,
    /// `sha256:<hex>` over the bytes of the monitor request.
    pub request_digest: String,
}

/// What a session is about, fixed before its first event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionIdentity {
    /// The source.
    pub source: String,
    /// The rule.
    pub rule: Rule,
    /// The version that the `fsl` executable printed.
    pub fsl_version: String,
    /// The one criterion that the rule checks.
    pub criterion: String,
    /// The digests of rule files and requests that a person said this rule replaces.
    pub replaces_rule: BTreeSet<String>,
}

/// One monitoring session result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Written", into = "Written")]
pub struct SessionResult {
    /// The source.
    pub source: String,
    /// The period the session was to cover.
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
    /// The rule.
    pub rule: Rule,
    /// The version of `fsl`.
    pub fsl_version: String,
    /// The outcome.
    pub outcome: SessionOutcome,
    /// Why the outcome is not `pass`.
    pub reasons: Vec<Reason>,
    /// What version 2 adds. `None` for a document of version 1.
    pub track: Option<Track>,
}

/// The members of a document as they are written, in both versions.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Written {
    schema: Version,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    criterion: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    record: Option<EventSchema>,
    source: String,
    period: Period,
    covered_until: Moment,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    span: Option<Span>,
    windows: u64,
    events: Counts,
    subjects: Counts,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    watched: Option<Watched>,
    gaps: Gaps,
    violations: Violations,
    /// The causes that only a source of readings states.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    faults: Option<BTreeSet<Cause>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    lines: Option<Lines>,
    rule: Rule,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    replaces_rule: Option<BTreeSet<String>>,
    fsl_version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ended: Option<bool>,
    outcome: SessionOutcome,
    reasons: Vec<Reason>,
}

impl From<SessionResult> for Written {
    fn from(result: SessionResult) -> Self {
        let mut written = Self {
            schema: Version::V1,
            criterion: None,
            record: None,
            source: result.source,
            period: result.period,
            covered_until: result.covered_until,
            span: None,
            windows: result.windows,
            events: result.events,
            subjects: result.subjects,
            watched: None,
            gaps: result.gaps,
            violations: result.violations,
            faults: None,
            lines: None,
            rule: result.rule,
            replaces_rule: None,
            fsl_version: result.fsl_version,
            ended: None,
            outcome: result.outcome,
            reasons: result.reasons,
        };
        if let Some(track) = result.track {
            written.schema = Version::V2;
            written.criterion = Some(track.criterion);
            written.replaces_rule = Some(track.replaces_rule);
            written.faults = Some(track.followed.faults);
            written.record = Some(track.followed.record);
            written.span = track.followed.span;
            written.watched = Some(track.followed.watched);
            written.lines = Some(track.followed.lines);
            written.ended = Some(track.followed.ended);
        }
        written
    }
}

impl TryFrom<Written> for SessionResult {
    type Error = &'static str;

    fn try_from(written: Written) -> Result<Self, Self::Error> {
        let added = (
            written.criterion,
            written.record,
            written.watched,
            written.faults,
            written.lines,
            written.replaces_rule,
            written.ended,
        );
        let track = match (written.schema, added, written.span) {
            (Version::V1, (None, None, None, None, None, None, None), None) => None,
            (
                Version::V2,
                (
                    Some(criterion),
                    Some(record),
                    Some(watched),
                    Some(faults),
                    Some(lines),
                    Some(replaces_rule),
                    Some(ended),
                ),
                span,
            ) => Some(Track {
                criterion,
                replaces_rule,
                followed: Followed {
                    record,
                    span,
                    watched,
                    lines,
                    faults,
                    ended,
                },
            }),
            _ => return Err("the members do not fit the version of the document"),
        };
        Ok(Self {
            source: written.source,
            period: written.period,
            covered_until: written.covered_until,
            windows: written.windows,
            events: written.events,
            subjects: written.subjects,
            gaps: written.gaps,
            violations: written.violations,
            rule: written.rule,
            fsl_version: written.fsl_version,
            outcome: written.outcome,
            reasons: written.reasons,
            track,
        })
    }
}

impl SessionResult {
    /// The result of a session, as version 2.
    #[must_use]
    pub fn new(identity: SessionIdentity, findings: Findings) -> Self {
        Self {
            source: identity.source,
            period: findings.period,
            covered_until: findings.covered_until,
            windows: findings.windows,
            events: findings.events,
            subjects: findings.subjects,
            gaps: findings.gaps,
            violations: findings.violations,
            rule: identity.rule,
            fsl_version: identity.fsl_version,
            outcome: findings.outcome,
            reasons: findings.reasons.into_iter().collect(),
            track: Some(Track {
                criterion: identity.criterion,
                replaces_rule: identity.replaces_rule,
                followed: findings.followed,
            }),
        }
    }

    /// What the session followed. `None` for a document of version 1.
    #[must_use]
    pub fn followed(&self) -> Option<&Followed> {
        self.track.as_ref().map(|track| &track.followed)
    }

    /// The canonical bytes that the store keeps.
    ///
    /// # Errors
    ///
    /// When the store's canonical JSON refuses the value.
    pub fn bytes(&self) -> Result<Vec<u8>, EvidenceError> {
        canonical_bytes_of("monitoring session result", self)
    }
}

/// Why a stored document is no session result. It names a member and a rule, and
/// never quotes a value.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ResultRefusal {
    /// The document is not UTF-8 JSON, or an object in it repeats a member.
    #[error("it is no JSON document without a repeated member")]
    Damaged,
    /// The schema refuses it.
    #[error("{member}: the schema refuses it at `{keyword}`")]
    AgainstSchema {
        /// The JSON pointer of the member, or `/`.
        member: String,
        /// The schema keyword that refuses it.
        keyword: &'static str,
    },
    /// It breaks a rule of FR-061 that a schema cannot state.
    #[error("{member}: {rule}")]
    AgainstRule {
        /// The JSON pointer of the member.
        member: &'static str,
        /// The rule.
        rule: &'static str,
    },
}

/// Read a session result.
///
/// # Errors
///
/// [`ResultRefusal`] for anything FR-061 calls on a reader to refuse.
#[implements(
    "FR-280-AC-16",
    "FR-280-AC-17",
    "FR-280-AC-47",
    "FR-280-AC-67",
    "FR-292-AC-7"
)]
pub fn read_result(contracts: &Contracts, bytes: &[u8]) -> Result<SessionResult, ResultRefusal> {
    quoin_store::parse_strict_json(bytes).map_err(|_| ResultRefusal::Damaged)?;
    let value: Value = quoin_store::parse_external(bytes).map_err(|_| ResultRefusal::Damaged)?;
    let schema = contracts.result(value.get("schema").and_then(Value::as_str));
    if let Some(error) = schema.errors(&value).into_iter().next() {
        let mut member = error.instance_path;
        if let SchemaErrorParams::MissingProperty(name) = &error.params {
            member.push('/');
            member.push_str(name);
        }
        if member.is_empty() {
            member.push('/');
        }
        return Err(ResultRefusal::AgainstSchema {
            member,
            keyword: error.keyword.as_str(),
        });
    }
    check_times(&value)?;
    check_order(&value)?;
    let result: SessionResult =
        serde_json::from_value(value).map_err(|_| ResultRefusal::AgainstRule {
            member: "/",
            rule: "an integer is written without a fraction or an exponent",
        })?;
    check_rules(&result)?;
    Ok(result)
}

/// Refuse a result that breaks a rule of FR-061 that a schema cannot state.
pub(crate) fn check_rules(result: &SessionResult) -> Result<(), ResultRefusal> {
    check(result)?;
    result
        .followed()
        .map_or(Ok(()), |followed| check_followed(result, followed))
}

/// The pattern of a time accepts a day that a month does not have.
fn check_times(value: &Value) -> Result<(), ResultRefusal> {
    for member in [
        "/period/start",
        "/period/end",
        "/covered_until",
        "/span/opened",
        "/span/closed",
        "/watched/first",
        "/watched/last",
    ] {
        // The schema says which of them have to be there.
        let Some(time) = value.pointer(member) else {
            continue;
        };
        let real = time.as_str().and_then(Moment::parse);
        require(real.is_some(), member, "the time names a real instant")?;
    }
    Ok(())
}

/// A list that is kept as a set has one order.
fn check_order(value: &Value) -> Result<(), ResultRefusal> {
    for member in ["/replaces_rule", "/faults"] {
        let list = value.pointer(member).and_then(Value::as_array);
        let list = list.into_iter().flatten().map(Value::as_str);
        require(list.is_sorted(), member, "it is in alphabetical order")?;
    }
    Ok(())
}

fn check(result: &SessionResult) -> Result<(), ResultRefusal> {
    let start = &result.period.start;
    require(
        result.period.end >= *start,
        "/period/end",
        "it is not before `period.start`",
    )?;
    require(
        result.covered_until >= *start,
        "/covered_until",
        "it is not before `period.start`",
    )?;
    require(
        result.windows > 0 || result.covered_until == *start,
        "/covered_until",
        "it is `period.start` without a window",
    )?;
    require(
        result.events.seen <= result.events.expected,
        "/events",
        "`seen` is not above `expected`",
    )?;
    require(
        result.violations.count <= result.windows,
        "/violations/count",
        "it is not above `windows`",
    )?;
    if matches!(
        result.outcome,
        SessionOutcome::Pass | SessionOutcome::NothingObserved
    ) {
        for (counts, member) in [(result.events, "/events"), (result.subjects, "/subjects")] {
            require(
                counts.expected == counts.seen,
                member,
                "`expected` equals `seen` for this outcome",
            )?;
        }
        require(
            result.covered_until >= result.period.end,
            "/covered_until",
            "it is not before `period.end` for this outcome",
        )?;
    }
    require(
        result
            .gaps
            .ranges
            .iter()
            .all(|range| range.first <= range.last),
        "/gaps/ranges",
        "no range ends before it begins",
    )?;
    require(
        result
            .gaps
            .ranges
            .iter()
            .zip(result.gaps.ranges.iter().skip(1))
            .all(|(range, next)| next.first.saturating_sub(range.last) > 1),
        "/gaps/ranges",
        "they are in order, with a received number between two of them",
    )?;
    let fits = |count: u64, listed: usize| {
        usize::try_from(count).unwrap_or(usize::MAX).min(LISTED) == listed
    };
    require(
        fits(result.gaps.count, result.gaps.ranges.len()),
        "/gaps/count",
        "it fits its list",
    )?;
    require(
        fits(result.violations.count, result.violations.positions.len()),
        "/violations/count",
        "it fits its list",
    )
}

/// The rules for the members that version 2 adds.
#[implements("FR-292-AC-7")]
fn check_followed(result: &SessionResult, followed: &Followed) -> Result<(), ResultRefusal> {
    let Followed {
        record,
        watched,
        lines,
        faults,
        ..
    } = followed;
    require(
        faults.is_empty() || *record == EventSchema::Reading,
        "/faults",
        "only a session over readings has a cause",
    )?;
    require(
        faults.is_empty()
            || !matches!(
                result.outcome,
                SessionOutcome::Pass | SessionOutcome::NothingObserved
            ),
        "/faults",
        "no cause stands beside this outcome",
    )?;
    require(
        watched.unclassified == 0 || *record != EventSchema::Reading,
        "/watched/unclassified",
        "no reading is without a category",
    )?;
    for (number, member) in [
        (watched.count, "/watched/count"),
        (watched.unclassified, "/watched/unclassified"),
    ] {
        require(
            number <= result.subjects.seen,
            member,
            "it is not above `subjects.seen`",
        )?;
    }
    require(
        watched.first <= watched.last,
        "/watched/first",
        "it is not after `watched.last`",
    )?;
    // Each window close and each event that was seen in a window is a line.
    let received = result.windows.saturating_add(result.events.seen);
    require(
        lines.count >= received,
        "/lines/count",
        "it is not below `windows` and `events.seen` together",
    )?;
    let causes = u64::try_from(faults.len()).unwrap_or(u64::MAX);
    require(
        lines.count >= received.saturating_add(causes),
        "/lines/count",
        "it is not below `windows`, `events.seen` and the number of causes together",
    )?;
    require(
        *record != EventSchema::Reading || result.events.seen == result.subjects.seen,
        "/subjects/seen",
        "it is `events.seen` over readings",
    )?;
    let Some(span) = &followed.span else {
        return Ok(());
    };
    require(
        span.first <= span.last,
        "/span/last_sequence",
        "it is not below `span.first_sequence`",
    )?;
    let numbers = span.first..=span.last;
    require(
        result.violations.positions.iter().all(|at| {
            numbers.contains(&at.window_sequence) && numbers.contains(&at.event_sequence)
        }),
        "/span",
        "each listed violation lies in it",
    )?;
    if matches!(
        result.outcome,
        SessionOutcome::Pass | SessionOutcome::NothingObserved
    ) {
        require(
            span.last - span.first == received.saturating_sub(1),
            "/span",
            "it has as many numbers as `windows` and `events.seen` together for this outcome",
        )?;
        require(
            span.opened <= result.period.start,
            "/span/opened",
            "it is not after `period.start` for this outcome",
        )?;
        require(
            span.closed >= result.period.end,
            "/span/closed",
            "it is not before `period.end` for this outcome",
        )?;
    }
    Ok(())
}

/// Refuse the document unless its `member` keeps `rule`.
fn require(kept: bool, member: &'static str, rule: &'static str) -> Result<(), ResultRefusal> {
    if kept {
        Ok(())
    } else {
        Err(ResultRefusal::AgainstRule { member, rule })
    }
}
