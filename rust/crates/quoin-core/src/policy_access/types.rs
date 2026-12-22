// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The `quoin.policy-access/v1` report.

use std::collections::{BTreeMap, BTreeSet};

use engineering_assurance::policy_analysis::{
    QuestionKind, QuestionResult, RequestEnvironment, StepResult, Verdict,
};
use engineering_assurance::policy_change_impact::ChangeImpact;
use quoin_quire::paths::{Address, UtcTime};
use serde::{Deserialize, Serialize};

use crate::effective_access::{Decision, read_time};
use crate::entitlement_snapshots::DriftReport;

/// The report: recorded answers about the policy text beside configured access.
#[derive(Debug, Serialize)]
pub struct PolicyAccessReport<'history> {
    /// Version of the report.
    pub schema: &'static str,
    /// The policy text and the runs that all rows share.
    pub policy: PolicyStatement,
    /// One row for each `never_permits` question.
    pub rows: Vec<Row>,
    /// Recorded change-impact results of this policy.
    pub comparisons: Vec<Comparison>,
    /// The FR-270 report of each asset.
    pub access: BTreeMap<Address, DriftReport<'history>>,
    /// Results that no row shows.
    pub unmatched: Vec<Unmatched>,
    /// What this report never establishes.
    pub limits: &'static [&'static str],
}

/// What is known about the policy text.
#[derive(Debug, Serialize)]
pub struct PolicyStatement {
    /// The authorization-policy record.
    pub record: Address,
    /// The text that the named run is said to have read.
    pub analysed_input: AnalysedInput,
    /// The run that answered the questions.
    pub analysis: RunKey,
    /// The run that compared two revisions.
    pub comparison: Option<RunKey>,
    /// The deployed text at the current point.
    pub deployed: Option<Deployed>,
    /// The deployed text at the earlier point.
    pub previously_deployed: Option<Deployed>,
    /// How the two deployed texts differ.
    pub text_change: TextChange,
    /// Gaps that concern every row.
    pub gaps: BTreeSet<Gap>,
}

/// The staged application policy and why it counts as the analysed text.
#[derive(Debug, Serialize)]
pub struct AnalysedInput {
    /// The file, as the request names its directory.
    pub path: String,
    /// Always `caller_statement`: no recorded result names a policy text.
    pub basis: &'static str,
}

/// The key of one recorded run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunKey {
    /// Its suite.
    pub suite: String,
    /// Its timestamp.
    pub timestamp: String,
}

/// Where and when a deployed policy text was observed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextObservation {
    /// The file, as the request names it.
    pub file: String,
    /// Where the text was observed.
    pub source: String,
    /// When it was observed.
    #[serde(deserialize_with = "read_time")]
    pub observed_at: UtcTime,
    /// The exclusive end of its use as evidence.
    #[serde(deserialize_with = "read_time")]
    pub fresh_until: UtcTime,
}

/// One deployed policy text.
#[derive(Debug, Serialize)]
pub struct Deployed {
    /// The observation.
    #[serde(flatten)]
    pub observation: TextObservation,
    /// Whether the point is at or after `fresh_until`.
    pub stale: bool,
    /// The byte comparison with the analysed input.
    pub text: TextMatch,
}

/// The byte comparison of a deployed text with the analysed input.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum TextMatch {
    /// Every byte is equal.
    #[serde(rename = "text_equals_analysed_input")]
    Equal,
    /// Some byte differs.
    #[serde(rename = "text_differs_from_analysed_input")]
    Different,
}

/// The byte comparison of the deployed texts of two points.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TextChange {
    /// Both texts are fresh and equal.
    Same,
    /// Both texts are fresh and differ.
    Different,
    /// A text is missing or stale.
    Unknown,
}

/// One question, its recorded answer and the people it is about.
#[derive(Debug, Serialize)]
pub struct Row {
    /// Question id.
    pub question: String,
    /// The role.
    pub role: Address,
    /// The asset.
    pub asset: Address,
    /// The permission verb.
    pub verb: String,
    /// The analysed environment.
    pub environment: RequestEnvironment,
    /// The recorded answer.
    pub analysis: Option<Answer>,
    /// The ids of the comparisons of this environment.
    pub comparisons: Vec<String>,
    /// Each person who holds the role at one of the points.
    pub holders: Vec<Holder>,
    /// What prevents a complete reading of this row.
    pub gaps: BTreeSet<Gap>,
}

/// What one run recorded for one question.
#[derive(Debug, Serialize)]
pub struct Answer {
    /// The run.
    pub run: RunKey,
    /// The verdict, as recorded.
    pub verdict: Verdict,
    /// The recorded counterexamples, verbatim, by the step that printed them.
    pub counterexamples: BTreeMap<String, String>,
}

impl Answer {
    pub(super) fn new(run: &RunKey, result: &QuestionResult) -> Self {
        let text =
            |step: &StepResult| Some((step.id.clone(), step.observation.counterexample.clone()?));
        Self {
            run: run.clone(),
            verdict: result.verdict,
            counterexamples: result.steps.iter().filter_map(text).collect(),
        }
    }
}

/// One recorded change-impact result of this policy.
#[derive(Debug, Serialize)]
pub struct Comparison {
    /// Its question id.
    pub id: String,
    /// The compared environment.
    pub environment: RequestEnvironment,
    /// The earlier revision, as its caller wrote it.
    pub from: String,
    /// The later revision, as its caller wrote it.
    pub to: String,
    /// How the permitted requests changed, `unchanged` included, when the run
    /// established it.
    pub change: Option<ChangeImpact>,
    /// The recorded answer.
    pub analysis: Answer,
}

/// One person who holds the role at one of the points.
#[derive(Debug, Serialize)]
pub struct Holder {
    /// The person or service.
    pub principal: Address,
    /// The current point.
    pub current: HolderAccess,
    /// The earlier point.
    pub previous: Option<HolderAccess>,
}

/// The access of one person at one point, in two separate statements.
#[derive(Debug, Serialize)]
pub struct HolderAccess {
    /// Whether the person holds the role.
    pub holds_role: bool,
    /// The decision of the approved declarations.
    pub approved: Decision,
    /// The decision of the configured grants.
    pub configured: Decision,
}

/// A recorded result that no row shows.
#[derive(Debug, Serialize)]
pub struct Unmatched {
    /// Its question id.
    pub id: String,
    /// Its question kind.
    pub kind: QuestionKind,
    /// Its environment.
    pub environment: RequestEnvironment,
    /// The recorded answer.
    pub analysis: Answer,
    /// Why no row shows it.
    pub reason: UnmatchedReason,
}

impl Unmatched {
    pub(super) fn new(run: &RunKey, result: &QuestionResult, reason: UnmatchedReason) -> Self {
        Self {
            id: result.id.clone(),
            kind: result.kind,
            environment: result.request_env.clone(),
            analysis: Answer::new(run, result),
            reason,
        }
    }
}

/// Why no row shows a result.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UnmatchedReason {
    /// The question set has no question with this id.
    QuestionNotInSet,
    /// The run was not named for questions of this kind.
    OtherQuestionKind,
    /// The comparison read another policy or schema path.
    OtherSourcePaths,
    /// No question has this environment.
    EnvironmentNotAsked,
}

/// What prevents a complete reading. The list is closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Gap {
    /// The set has no `never_permits` question.
    NoQuestions,
    /// The records now give other questions.
    QuestionsDifferFromRecords,
    /// A named run is not the last policy analysis of its suite.
    LaterAnalysisRecorded,
    /// The run answered other questions than the set asks.
    SetAndResultDiffer,
    /// No deployed text for the current point.
    DeployedPolicyNotSupplied,
    /// The deployed text is not the analysed input.
    DeployedPolicyDiffers,
    /// The deployed text was observed too long ago.
    DeployedPolicyStale,
    /// The request names no earlier point.
    NoPreviousPoint,
    /// The deployed texts of the two points cannot be compared.
    TextChangeUnknown,
    /// The run has no result for the question.
    NoResult,
    /// The run did not establish an answer.
    NoVerdict,
    /// No run established how the environment changed.
    NoComparison,
    /// The role or the asset is not exactly one record.
    UnresolvedRecord,
    /// Nobody holds the role now.
    NoRoleHolder,
    /// The list of holders may be too short.
    RoleHoldersIncomplete,
    /// No selected grant names the asset.
    AssetNotInExports,
    /// A shown decision is unknown.
    DecisionUnknown,
}

/// What this report never establishes. FR-279 explains each one.
pub(super) const LIMITS: &[&str] = &[
    "resource_type_level",
    "no_field_level_statement",
    "granted_access_not_analysed",
    "other_policy_files_not_analysed",
    "deployed_schema_not_compared",
    "cedar_role_membership_not_observed",
    "comparison_revisions_not_bound",
    "comparison_covers_every_role",
    "assignment_scope_not_applied",
];
