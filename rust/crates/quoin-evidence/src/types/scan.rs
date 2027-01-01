// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Finding-shaped scan records.
//!
//! Not a [`RunRecord`](super::RunRecord): five of the eight formats quoin reads
//! emit findings, not run outcomes, and forced into a run entry a clean semgrep
//! run and a semgrep run that never executed are indistinguishable. The
//! record's existence is the proof the scan executed; `findings: []` on a
//! present record means ran and found nothing.

use ix_trace_rs::implements;
use serde::{Deserialize, Serialize};

use crate::ids::SuiteId;
use crate::mcdc::McdcEvidence;
use crate::types::RunSource;

/// Whether a reference is a fully qualified authored specification identity.
///
/// Foreign and currently absent targets are valid references; the evidence
/// store records links but does not resolve their targets.
#[implements("FR-278-AC-5")]
pub(crate) fn qualified_spec_reference(value: &str) -> bool {
    if value.trim() != value {
        return false;
    }
    let Some(identity) = value.strip_prefix("ix://") else {
        return false;
    };
    let segments = identity.split('/').collect::<Vec<_>>();
    let [org, repo, "spec", path @ .., id] = segments.as_slice() else {
        return false;
    };
    if path.is_empty()
        || [org, repo]
            .into_iter()
            .chain(path)
            .any(|segment| !reference_segment(segment))
    {
        return false;
    }
    let Some((kind, sequence)) = id.split_once('-') else {
        return false;
    };
    kind.as_bytes().first().is_some_and(u8::is_ascii_uppercase)
        && kind
            .bytes()
            .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit())
        && sequence.bytes().all(|byte| byte.is_ascii_digit())
        && !sequence.is_empty()
}

fn reference_segment(segment: &str) -> bool {
    !segment.is_empty()
        && segment != "."
        && segment != ".."
        && segment
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
        && segment
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
}

/// Typed context carried by a security testing scan (FR-278).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "testType", rename_all = "kebab-case", deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[implements("FR-278-AC-1", "FR-278-AC-2", "FR-278-AC-3")]
pub enum SecurityTestEvidence {
    /// A penetration-test engagement and its linked finding records.
    PenTest {
        /// The systems or boundaries in scope.
        scope: Vec<String>,
        /// The person or organization that performed the test.
        tester: String,
        /// Whether the tester was independent of the implementation team.
        independent: bool,
        /// Zoned UTC start instant.
        started_at: String,
        /// Zoned UTC end instant, strictly after `started_at`.
        ended_at: String,
        /// Vulnerability references and the retest state for each finding.
        findings: Vec<PenTestFindingEvidence>,
    },
    /// A fuzzing campaign and its reported metrics and anomaly links.
    Fuzzing {
        /// Fuzz target under test.
        target: String,
        /// Harness used by the target.
        harness: String,
        /// Positive wall-clock duration in seconds.
        duration_seconds: u64,
        /// Corpus identifier or immutable artifact reference.
        corpus: String,
        /// Corpus unit count reported by libFuzzer, when present.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        corpus_count: Option<u64>,
        /// Corpus size as reported by libFuzzer (for example `9b` or `10Kb`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        corpus_size: Option<String>,
        /// Coverage values exactly as the producer reported them.
        coverage: Vec<FuzzMetric>,
        /// AFL++ execution counters retained exactly as the producer reported them.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        execution_metrics: Vec<FuzzMetric>,
        /// Crash artifact to anomaly record link.
        crashes: Vec<FuzzCrashEvidence>,
    },
}

/// One penetration-test finding and its explicitly declared vulnerability link.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[implements("FR-278-AC-1")]
pub struct PenTestFindingEvidence {
    /// Finding identity in the report.
    pub finding_id: String,
    /// Qualified vulnerability record reference.
    pub vulnerability_ref: String,
    /// Retest state from the report.
    pub retest: RetestState,
}

/// One producer-reported fuzz metric.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[implements("FR-278-AC-2", "FR-278-AC-3")]
pub struct FuzzMetric {
    /// Metric name, such as `edges` or `features`.
    pub name: String,
    /// Non-negative count reported by the fuzzer.
    pub value: u64,
}

/// One fuzz crash artifact and its explicitly declared anomaly link.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[implements("FR-278-AC-2", "FR-278-AC-3")]
pub struct FuzzCrashEvidence {
    /// Crash artifact name as reported by the producer.
    pub artifact: String,
    /// Qualified anomaly record reference.
    pub anomaly_ref: String,
}

/// Retest state reported for a penetration-test finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[implements("FR-278-AC-1")]
pub enum RetestState {
    /// No retest has been recorded.
    NotRetested,
    /// The finding remains open after retest.
    Open,
    /// The finding was closed by retest.
    Closed,
}

/// One scanner result, transcribed.
///
/// `severity` is the scanner's own word, never normalized (FR-034-CON-2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Finding {
    /// The scanner's rule identity.
    pub rule_id: String,
    /// The scanner's own severity word.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub severity: Option<String>,
    /// The scanner's message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// The path the finding is about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// The line the finding is about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u64>,
    /// Criterion ids the scanner named.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace_ids: Option<Vec<String>>,
    /// Why the scanner itself says that this is no open problem, when it does: the kind
    /// of a SARIF result, or `suppressed` (FR-034-AC-44).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closed: Option<String>,
    /// Who accepts it, when a person does; `closed` is then `excepted` (FR-310-AC-3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accepted: Option<Acceptance>,
}

/// The person who accepts a finding, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Acceptance {
    /// Who accepts it.
    pub name: String,
    /// Why.
    pub reason: String,
    /// When, `YYYY-MM-DD`.
    pub date: String,
}

impl Finding {
    /// A finding carrying only its rule identity.
    #[must_use]
    pub fn new(rule_id: impl Into<String>) -> Self {
        Self {
            rule_id: rule_id.into(),
            severity: None,
            message: None,
            path: None,
            line: None,
            trace_ids: None,
            closed: None,
            accepted: None,
        }
    }
}

/// One finding-shaped scan of ONE suite.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[implements("FR-034-AC-38", "FR-278-AC-4")]
pub struct FindingRecord {
    /// Always [`STORE_SCHEMA_VERSION`](super::STORE_SCHEMA_VERSION).
    pub schema_version: u32,
    /// The suite this scan covered.
    pub suite: SuiteId,
    /// Tool and version, as the adapter reported them.
    pub tool: String,
    /// The declared `test_type` this scan produced, when the caller names one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence_kind: Option<String>,
    /// Canonical UTC timestamp, supplied by the caller — never read from the clock here.
    pub timestamp: String,
    /// What the scan covered, as the tool reported it.
    ///
    /// Load-bearing for vacuity: a scan that ran with no rules enabled also
    /// reports zero findings and cannot be told apart by the findings alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ruleset: Option<String>,
    /// Number of rules the scan actually evaluated, when the tool reports it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rules_evaluated: Option<u64>,
    /// One entry per finding the scanner reported.
    pub findings: Vec<Finding>,
    /// The symbols of the components the scan evaluated (FR-034-AC-27). Present
    /// only where the adapter's tool evaluates a stated inventory; absent claims
    /// nothing about coverage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evaluated: Option<Vec<String>>,
    /// What the report leaves open about what the scan checked, in sentences
    /// (FR-034-AC-38). Left out where there is nothing to say.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
    /// Penetration-test or fuzzing campaign context, when applicable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub security_test: Option<SecurityTestEvidence>,
    /// Decisions and conditions, when the scan is an MC/DC measurement (FR-298).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub structural_coverage: Option<McdcEvidence>,
    /// The files that a static analysis read, when the store declares them for its suite
    /// (FR-310-AC-6).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<RunSource>,
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]
mod tests {
    use super::Finding;

    #[test]
    fn a_finding_carrying_only_its_rule_writes_only_that_key() {
        assert_eq!(
            serde_json::to_string(&Finding::new("no-eval")).unwrap(),
            r#"{"ruleId":"no-eval"}"#
        );
    }
}
