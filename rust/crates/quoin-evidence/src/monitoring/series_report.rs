// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The sessions of one suite about one criterion, as a reader is shown them
//! (FR-280): the versions of the rule, what was lost, and what may be claimed.

use std::collections::BTreeSet;

use ix_trace_rs::implements;
use serde::{Deserialize, Serialize};

use super::moment::Moment;
use super::series::{
    Claim, Hole, RuleChange, RuleVersion, Series, Standing, Stretch, lost, period_claim,
};

/// A version of the rule and its first session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct RuleSince {
    /// The version.
    pub version: RuleVersion,
    /// The timestamp of the first session with it.
    #[cfg_attr(feature = "schema", schemars(with = "String"))]
    pub since: Moment,
}

/// What may be claimed for the whole series.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ClaimReport {
    /// The claim.
    pub claim: Claim,
    /// What keeps the series from being complete, in words.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lacks: Vec<String>,
}

/// The sessions of one suite that count for one criterion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct SeriesReport {
    /// The criterion.
    pub obligation: String,
    /// The suite.
    pub suite: String,
    /// The source. Absent, as the two members after it, when no document can be read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// The authority of the rule.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub authority: Option<String>,
    /// The identity of the rule.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity: Option<String>,
    /// The versions of the rule, each once, by their first session.
    pub rules: Vec<RuleSince>,
    /// The first event of the session that opened first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_event: Option<u64>,
    /// When it opened.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "schema", schemars(with = "Option<String>"))]
    pub since: Option<Moment>,
    /// The holes, also those that a later session healed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub holes: Vec<Hole>,
    /// When the source paused.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pauses: Vec<Stretch>,
    /// The changes of the rule.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rule_changes: Vec<RuleChange>,
    /// What was lost, in words. A pause is no loss.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lost: Vec<String>,
    /// What may be claimed for the whole series.
    pub claim: ClaimReport,
}

impl SeriesReport {
    /// Describe what [`series`](super::series::series) says of these sessions.
    pub(super) fn new(
        obligation: &str,
        suite: &str,
        sessions: &[Standing],
        series: &Series,
    ) -> Self {
        let in_force = series.in_force.and_then(|index| sessions.get(index));
        let subject = in_force.and_then(|session| session.subject.as_ref());
        let spans = sessions.iter().filter_map(|session| session.span.as_ref());
        let first = spans.min_by_key(|span| (&span.opened, span.first));
        let mut stated: Vec<(&Moment, &RuleVersion)> = sessions
            .iter()
            .filter_map(|it| Some((it.recorded.as_ref()?, it.version.as_ref()?)))
            .collect();
        stated.sort();
        let mut seen = BTreeSet::new();
        stated.retain(|(_, version)| seen.insert(*version));
        let words = |lacks: &[super::series::Lack]| lacks.iter().map(ToString::to_string).collect();
        let claim = period_claim(sessions, series, None).map_or(
            ClaimReport {
                claim: Claim::NotComplete,
                lacks: Vec::new(),
            },
            |found| ClaimReport {
                claim: found.claim,
                lacks: words(&found.lacks),
            },
        );
        Self {
            obligation: obligation.to_owned(),
            suite: suite.to_owned(),
            source: subject.map(|subject| subject.source.clone()),
            authority: subject.map(|subject| subject.authority.clone()),
            identity: subject.map(|subject| subject.identity.clone()),
            rules: stated
                .into_iter()
                .map(|(since, version)| RuleSince {
                    version: version.clone(),
                    since: since.clone(),
                })
                .collect(),
            first_event: first.map(|span| span.first),
            since: first.map(|span| span.opened.clone()),
            holes: series.holes.clone(),
            pauses: series.pauses.clone(),
            rule_changes: series.changes.clone(),
            lost: words(&lost(sessions, series)),
            claim,
        }
    }

    /// Whether something was lost in it, or it has a violation.
    #[must_use]
    pub fn is_impaired(&self) -> bool {
        !self.lost.is_empty() || self.claim.claim == Claim::Violation
    }

    /// The lines of a text report, the first without an indent.
    #[implements("FR-280-AC-64", "FR-280-AC-66")]
    #[must_use]
    pub fn lines(&self) -> Vec<String> {
        let part = |part: &Option<String>| part.clone().unwrap_or_else(|| "unknown".to_owned());
        let mut lines = vec![format!(
            "{} {}: source {}, rule {} {}",
            self.obligation,
            self.suite,
            part(&self.source),
            part(&self.authority),
            part(&self.identity)
        )];
        let rules = self.rules.iter();
        lines.extend(
            rules.map(|rule| format!("  - {}, since the session {}", rule.version, rule.since)),
        );
        if let (Some(first), Some(since)) = (self.first_event, &self.since) {
            lines.push(format!("  - first event {first}, from {since}"));
        }
        lines.extend(self.lost.iter().map(|lost| format!("  - lost: {lost}")));
        lines.extend(self.pauses.iter().map(|pause| {
            format!(
                "  - paused: the source did not record from {} to {}, and no event number is missing",
                pause.from, pause.to
            )
        }));
        let changes = self.rule_changes.iter();
        lines.extend(changes.map(|change| format!("  - rule changed {change}")));
        lines.push(format!("  - the whole series: {}", self.claim.claim));
        lines
    }
}
