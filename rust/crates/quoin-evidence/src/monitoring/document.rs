// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The `monitoring-session-result/v1` document: written from the findings of a
//! session, and read back with the rules that JSON Schema does not enforce.

use ix_trace_rs::implements;
use quoin_jsonschema::SchemaErrorParams;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::contracts::Contracts;
use super::moment::{Moment, Period};
use super::session::Findings;
use super::{LISTED, Reason, SessionOutcome};
use crate::error::EvidenceError;
use crate::store::codec::canonical_bytes_of;

/// The name of the one result schema that is read and written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ResultSchema {
    /// Version 1.
    #[serde(rename = "monitoring-session-result/v1")]
    V1,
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
}

/// One monitoring session result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionResult {
    /// The schema.
    pub schema: ResultSchema,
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
}

impl SessionResult {
    /// The result of a session that has ended.
    #[must_use]
    pub fn new(identity: SessionIdentity, findings: Findings) -> Self {
        Self {
            schema: ResultSchema::V1,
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
        }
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
#[implements("FR-280-AC-16", "FR-280-AC-17", "FR-280-AC-67")]
pub fn read_result(contracts: &Contracts, bytes: &[u8]) -> Result<SessionResult, ResultRefusal> {
    quoin_store::parse_strict_json(bytes).map_err(|_| ResultRefusal::Damaged)?;
    let value: Value = quoin_store::parse_external(bytes).map_err(|_| ResultRefusal::Damaged)?;
    if let Some(error) = contracts.result.errors(&value).into_iter().next() {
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
    let result: SessionResult =
        serde_json::from_value(value).map_err(|_| ResultRefusal::AgainstRule {
            member: "/",
            rule: "an integer is written without a fraction or an exponent",
        })?;
    check(&result)?;
    Ok(result)
}

/// The pattern of a time accepts a day that a month does not have.
fn check_times(value: &Value) -> Result<(), ResultRefusal> {
    for member in ["/period/start", "/period/end", "/covered_until"] {
        let real = value
            .pointer(member)
            .and_then(Value::as_str)
            .and_then(Moment::parse);
        require(real.is_some(), member, "the time names a real instant")?;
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

/// Refuse the document unless its `member` keeps `rule`.
fn require(kept: bool, member: &'static str, rule: &'static str) -> Result<(), ResultRefusal> {
    if kept {
        Ok(())
    } else {
        Err(ResultRefusal::AgainstRule { member, rule })
    }
}
