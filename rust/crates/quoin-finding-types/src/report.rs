// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The audit report envelope (quoin#383).

use serde::{Deserialize, Serialize};

use crate::OtherMembers;
use crate::finding::Finding;

/// A check that could not be run, separate from both findings and clean results.
///
/// The distinction is the whole point: an absent mock inspection means "nobody
/// looked", never "nothing was mocked", and folding it into either bucket
/// would hand a caller a clean bill it never earned (agent-ix/quoin#204).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct UnevaluatedCheck {
    /// Which check could not run.
    ///
    /// A `String` for the same reason as [`Finding::kind`]: the retained
    /// declaration is a one-member union, erased before it reaches the wire,
    /// and a second member added upstream must read here rather than fail.
    /// It holds [`UnevaluatedCheck::MOCKED_CONFIRMATION`],
    /// [`UnevaluatedCheck::TEST_ORIGIN`], [`UnevaluatedCheck::SCAN_RESULT`] or
    /// [`UnevaluatedCheck::RECORDED_FAILURES`].
    pub check: String,
    /// The obligation the check was about.
    pub obligation: String,
    /// The suites that could not be answered for, sorted.
    pub suites: Vec<String>,
    /// Why, in one sentence, including what to run.
    pub reason: String,
    /// Every member the producer wrote that this type does not declare.
    ///
    /// `src/graph-analysis/input.ts:60` validates this shape with a zod
    /// `.passthrough()` and copies the rest through unchanged (quoin#385).
    #[serde(flatten)]
    pub other: OtherMembers,
}

impl UnevaluatedCheck {
    /// Nobody inspected what a suite's tests stand in for.
    pub const MOCKED_CONFIRMATION: &'static str = "mocked-confirmation";
    /// The store cannot say whether a passing test still speaks for the
    /// criterion (FR-032-AC-33).
    pub const TEST_ORIGIN: &'static str = "test-origin";
    /// Only scans are bound, and a scan holds no pass or fail, or a scan beside a test
    /// has an open finding (FR-032-AC-59).
    pub const SCAN_RESULT: &'static str = "scan-result";
    /// The run history was left out, so nobody can say that no test of the criterion
    /// failed last (FR-032-AC-31).
    pub const RECORDED_FAILURES: &'static str = "recorded-failures";
}

/// Why the source does not back a stored test (FR-030, "Which recorded tests
/// still count").
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "kebab-case")]
pub enum UnbackedReason {
    /// The test is in the source and lost the criterion's tag.
    TagRemoved,
    /// The test was in the source and is gone.
    TestRemoved,
    /// Nothing was recorded about the test's source, and it carries no tag now.
    OriginNotRecorded,
    /// The test was never in the source, and no test carries the criterion any
    /// more.
    CriterionUntagged,
    /// The test was in the source once, and was not there when its newest
    /// result was recorded.
    AbsentWhenRecorded,
    /// The test may be in a source file that could not be read.
    SourceUnreadable,
    /// The source marks the test as skipped, and did not when its result was
    /// recorded.
    TestSkipped,
    /// The source marks the test as skipped, and nothing was recorded about its
    /// source.
    SkipNotRecorded,
    /// Several tests have, or may have, the name, and the results do not say which one
    /// ran.
    SeveralTests,
    /// A declared external test could not be checked against its retained run and source.
    ExternalSourceUnevaluated,
    /// The newest run differs from the run pinned by the external declaration.
    ExternalRunSuperseded,
}

impl UnbackedReason {
    /// Whether the source itself takes the test back, so nothing is unknown.
    #[must_use]
    pub const fn is_withdrawn(self) -> bool {
        matches!(
            self,
            Self::TagRemoved | Self::TestRemoved | Self::TestSkipped | Self::ExternalRunSuperseded
        )
    }

    const fn text(self) -> &'static str {
        match self {
            Self::TagRemoved => "the test no longer carries the criterion's tag",
            Self::TestRemoved => "the test is no longer in the source",
            Self::OriginNotRecorded => "the store does not say whether the test was in the source",
            Self::CriterionUntagged => "the test was never in the source and no test has the tag",
            Self::AbsentWhenRecorded => "the test left the source before its result was recorded",
            Self::SourceUnreadable => {
                "the test was not found and an unread file may hold it or the criterion's tag"
            }
            Self::TestSkipped => {
                "the source marks the test as skipped, and did not when its result was recorded"
            }
            Self::SkipNotRecorded => {
                "the source marks the test as skipped, and the store does not say whether it did \
                 when the result was recorded"
            }
            Self::SeveralTests => "the results do not say which test of this name ran",
            Self::ExternalSourceUnevaluated => "the external test evidence could not be evaluated",
            Self::ExternalRunSuperseded => "the external declaration does not name the latest run",
        }
    }
}

/// A stored test that the source no longer backs (FR-032-AC-32).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct UnbackedTest {
    /// The criterion the test is stored for.
    pub obligation: String,
    /// The suite that recorded it.
    pub suite: String,
    /// The test, as the producer named it.
    pub symbol: String,
    /// Why it is not backed.
    pub reason: UnbackedReason,
    /// Whether it failed in the newest run of its suite. A failed test stays in
    /// its binding, so that failure is still reported.
    pub failed: bool,
    /// Whether the newest run of its suite reports it, and only as skipped.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub skipped: bool,
    /// The unread files that may hold the test or the criterion's tag, for
    /// [`UnbackedReason::SourceUnreadable`]: at most ten, then the number left.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub unread: String,
    /// The files that hold, or may hold, a test of the name, for
    /// [`UnbackedReason::SeveralTests`]: at most ten, then the number left.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub candidates: String,
}

impl UnbackedTest {
    /// Whether the test could still count, but nothing says so.
    #[must_use]
    pub const fn is_not_evaluated(&self) -> bool {
        !self.failed && !self.reason.is_withdrawn()
    }
}

impl std::fmt::Display for UnbackedTest {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let state = if self.failed {
            "failed and stays until its suite is recorded again"
        } else if self.reason.is_withdrawn() {
            "is withdrawn"
        } else {
            "is not evaluated"
        };
        let unread = format!(
            " ({}); make each file readable, or exclude one that holds neither",
            self.unread
        );
        let candidates = format!(
            " ({}); record the run again with the file of each result, relative to the \
             repository, or give each test the criterion's tag or a name of its own",
            self.candidates
        );
        // A new pass settles what the store does not know. It says nothing about a
        // test that is withdrawn.
        let remedy = match self.reason {
            UnbackedReason::OriginNotRecorded
            | UnbackedReason::CriterionUntagged
            | UnbackedReason::SkipNotRecorded
                if self.skipped =>
            {
                "; the newest run skipped it, so it needs a run in which it passes"
            }
            UnbackedReason::OriginNotRecorded
            | UnbackedReason::CriterionUntagged
            | UnbackedReason::SkipNotRecorded => "; run the suite again and record it",
            UnbackedReason::AbsentWhenRecorded => {
                "; record a run without it, or give it the tag and a name that is in the source"
            }
            UnbackedReason::SourceUnreadable => &unread,
            UnbackedReason::SeveralTests => &candidates,
            _ => "",
        };
        if matches!(
            self.reason,
            UnbackedReason::ExternalSourceUnevaluated | UnbackedReason::ExternalRunSuperseded
        ) {
            return write!(
                formatter,
                "{}:{} {state}: {} ({})",
                self.suite,
                self.symbol,
                self.reason.text(),
                self.unread
            );
        }
        let (suite, symbol, reason) = (&self.suite, &self.symbol, self.reason.text());
        write!(formatter, "{suite}:{symbol} {state}: {reason}{remedy}")
    }
}

/// The first ten of `files`, then the number of the others.
#[must_use]
pub fn first_files<'a>(mut files: impl Iterator<Item = &'a str>) -> String {
    let named = files.by_ref().take(10).collect::<Vec<_>>().join(", ");
    match files.count() {
        0 => named,
        left => format!("{named} and {left} more"),
    }
}

/// A recorded failure no later run of its suite has passed (FR-032-AC-24).
///
/// While its test is in the source it takes the obligation out of the healthy set
/// (FR-032-AC-24); once the test is gone it is information beside the findings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct RecordedFailure {
    /// The obligation the failing entry speaks to.
    pub obligation: String,
    /// The suite that recorded it.
    pub suite: String,
    /// The failing symbol.
    pub symbol: String,
    /// `fail` or `error`, as the run recorded it.
    pub outcome: String,
    /// The timestamp of the latest run in which it failed.
    pub timestamp: String,
    /// Whether the source that was read holds no such test any more, so the failure
    /// has no effect.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_longer_in_source: bool,
    /// Whether the failure has no effect and is only listed (FR-032-AC-25). The
    /// auditor reads it; no report states it.
    #[serde(skip)]
    pub is_listed_only: bool,
}

impl std::fmt::Display for RecordedFailure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let verb = if self.outcome == "error" {
            "errored"
        } else {
            "failed"
        };
        write!(
            formatter,
            "{}:{} {verb} in the run of {}",
            self.suite, self.symbol, self.timestamp
        )?;
        if self.no_longer_in_source {
            formatter.write_str(" (no longer in the source)")?;
        }
        Ok(())
    }
}

/// The audit result, ordered so the same input yields the same report.
///
/// # Unknown fields are accepted
///
/// Same reader posture as [`Finding`]: this deserialises whatever the auditor
/// wrote, including fields a later version adds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AuditReport {
    /// Every finding, sorted by obligation then kind.
    pub findings: Vec<Finding>,
    /// Obligations with a binding that still holds, sorted.
    pub healthy: Vec<String>,
    /// Checks that could not run, sorted by obligation then check.
    pub unevaluated: Vec<UnevaluatedCheck>,
    /// Every standing failure in the runs the audit was given, sorted by
    /// obligation, suite and symbol; absent from the wire when there is none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recorded_failures: Vec<RecordedFailure>,
    /// Every stored test that the source no longer backs, sorted; absent from
    /// the wire when there is none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unbacked_tests: Vec<UnbackedTest>,
    /// Every member the producer wrote that this type does not declare —
    /// `independence` among them.
    ///
    /// `src/graph-analysis/input.ts:66` reads the report as a zod
    /// `.passthrough()` (quoin#385), and quoin#383 tried declaring
    /// `independence: Option<Vec<IndependenceAssessment>>` here because the
    /// producer writes it under `if (input.independencePolicy)`. The workspace
    /// gate refused: `quoin-graph-analysis`' captured corpus holds
    /// `independence: [{"obligation": "...", "axes": ["author"]}]`, which is
    /// not an assessment at all, and the retained reader accepted it because
    /// nothing between the producer and the view validates the member.
    ///
    /// Same ruling as [`crate::Severity`]: where the retained data is wider
    /// than the declared type, the retained data wins. The producer writes its
    /// assessments in here, typed on its own side of the boundary; no reader
    /// in this workspace reads them back.
    #[serde(flatten)]
    pub other: OtherMembers,
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]
mod tests {
    use super::{AuditReport, UnevaluatedCheck};
    use crate::OtherMembers;

    #[test]
    fn a_report_without_a_policy_writes_no_independence_key() {
        // `report.independence` is assigned only under `if
        // (input.independencePolicy)`, so an absent key is the retained shape
        // and a `null` would be a byte the store has never held.
        let report = AuditReport {
            findings: Vec::new(),
            healthy: vec!["FR-001-AC-1".to_owned()],
            unevaluated: Vec::new(),
            recorded_failures: Vec::new(),
            unbacked_tests: Vec::new(),
            other: OtherMembers::new(),
        };
        assert_eq!(
            serde_json::to_string(&report).unwrap(),
            r#"{"findings":[],"healthy":["FR-001-AC-1"],"unevaluated":[]}"#
        );
    }

    /// Carried from quoin#385: `independence` is undeclared and survives in
    /// `other`, in the two shapes the workspace actually holds — the
    /// assessment the producer writes, and the `{obligation, axes}` the
    /// graph-analysis corpus holds. A declared field would refuse the second.
    #[test]
    fn a_report_carries_members_it_does_not_declare() {
        let source = r#"{"findings":[],"healthy":["FR-1-AC-1"],"unevaluated":[{"check":"mocked-confirmation","obligation":"FR-1-AC-1","suites":["unit"],"reason":"r","inspectedAt":null}],"independence":[{"obligation":"FR-1-AC-1","axes":["author"]}]}"#;
        let report: AuditReport =
            serde_json::from_str(source).expect("the auditor's own report shape must deserialize");
        assert!(
            report.other.contains_key("independence"),
            "{:?}",
            report.other
        );
        assert_eq!(report.unevaluated[0].other.len(), 1);
        assert_eq!(report.unevaluated[0].check, "mocked-confirmation");
        assert_eq!(
            serde_json::to_value(&report).expect("writes"),
            serde_json::from_str::<serde_json::Value>(source).expect("reads"),
            "a member the auditor wrote must survive the round trip"
        );
    }

    #[test]
    fn an_unevaluated_check_round_trips_its_four_keys() {
        let check = UnevaluatedCheck {
            check: UnevaluatedCheck::MOCKED_CONFIRMATION.to_owned(),
            obligation: "FR-001-AC-1".to_owned(),
            suites: vec!["unit".to_owned()],
            reason: "no current mock inspection exists for unit.".to_owned(),
            other: OtherMembers::new(),
        };
        let text = serde_json::to_string(&check).unwrap();
        assert_eq!(
            serde_json::from_str::<UnevaluatedCheck>(&text).unwrap(),
            check
        );
        assert!(text.contains(r#""check":"mocked-confirmation""#));
    }
}
