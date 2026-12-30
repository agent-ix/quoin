// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The typed FR-293 report.

use std::collections::BTreeSet;

use ix_trace_rs::implements;
use quoin_evidence::monitoring::Period;
use quoin_quire::paths::{Address, PathGap, QueryMember, ReportStatus, Truncation};
use serde::Serialize;

use super::coverage::{CoverageState, CoveredItem};
use super::log::{Problem, RowNumbers};
use super::request::{Flow, Names};
use super::wire::Event;
use crate::effective_access::{ConditionInput, Decision};
use crate::error::{CoreError, CoreErrorCode};
use crate::field_lineage::LineageGap;

/// What the report does not establish. It is part of every report.
pub const NOT_ESTABLISHED: [&str; 5] = [
    "Each row is a statement of the source that exported it. Quoin did not observe the action, and this comparison is no monitor.",
    "A missing row does not mean that nothing happened, also not in a covered period: a source reports only what it records.",
    "That an export is complete is a statement of its source. That a row was changed before the export is not visible here.",
    "The periods in which the approved records were in force, whether the condition of a grant held, the meaning of the names and the clock tolerances are statements of the person who made the request.",
    "That an action was allowed does not say that it was done correctly, or that the data arrived.",
];

/// What a report says beside [`NOT_ESTABLISHED`] when the rows of a source have
/// numbers with holes and the request does not say what a hole means.
pub const NUMBERS_NOT_JUDGED: &str = "Some row numbers are missing in the logs of a source. Whether rows are missing is open, because the request does not state it with numbers_every_row.";

/// The answer about one entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum List {
    /// Done, allowed, and sent to a declared place if it sends data.
    AllowedAndDone,
    /// Done although the access was denied.
    DoneWithoutPermission,
    /// Done, with a destination that no declared flow leads to.
    SentToUnexpectedPlace,
    /// Done although the source denied the same attempt.
    DeniedButDone,
    /// Denied by the source, which reports no execution.
    DeniedNotReportedDone,
    /// The evidence decides at least one question about the entry not.
    Undecided,
}

impl List {
    /// The lists in the order of a report.
    pub const ALL: [Self; 6] = [
        Self::AllowedAndDone,
        Self::DoneWithoutPermission,
        Self::SentToUnexpectedPlace,
        Self::DeniedButDone,
        Self::DeniedNotReportedDone,
        Self::Undecided,
    ];

    /// Whether an entry in this list is a finding against the approved access.
    #[must_use]
    pub const fn is_finding(self) -> bool {
        match self {
            Self::DoneWithoutPermission | Self::SentToUnexpectedPlace | Self::DeniedButDone => true,
            Self::AllowedAndDone | Self::DeniedNotReportedDone | Self::Undecided => false,
        }
    }
}

/// Why an entry is undecided.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    /// No known principal.
    UnknownActor,
    /// No known permission verb.
    UnknownAction,
    /// No known asset.
    UnknownItem,
    /// The row has no time.
    TimeNotStated,
    /// The time names no zone.
    TimeWithoutZone,
    /// The time is no RFC 3339 time.
    TimeUnreadable,
    /// The time is later than the export.
    TimeAfterExport,
    /// No approved period holds the time.
    NoAccessInForce,
    /// FR-268 cannot decide.
    AccessUnknown,
    /// Every grant behind the allowance has an approval finding.
    AccessNotApproved,
    /// The answer changes within the clock tolerance.
    NearAChange,
    /// An action that sends data has no destination.
    DestinationNotStated,
    /// The request names no flow for the action.
    FlowNotNamed,
    /// The declared flow is incomplete.
    FlowUnknown,
    /// An attempt has neither a denial nor an execution.
    NoOutcomeReported,
    /// A denial can belong to an execution, and no common id says so.
    DenialNotLinked,
    /// Rows that belong together contradict each other.
    RowsDisagree,
}

impl Reason {
    /// Whether it leaves open only if the action was permitted. That does not
    /// matter for an action that was not done.
    pub(super) const fn is_about_permission(self) -> bool {
        matches!(
            self,
            Self::NoAccessInForce
                | Self::AccessUnknown
                | Self::AccessNotApproved
                | Self::NearAChange
        )
    }

    /// The spelling in a report.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::UnknownActor => "unknown_actor",
            Self::UnknownAction => "unknown_action",
            Self::UnknownItem => "unknown_item",
            Self::TimeNotStated => "time_not_stated",
            Self::TimeWithoutZone => "time_without_zone",
            Self::TimeUnreadable => "time_unreadable",
            Self::TimeAfterExport => "time_after_export",
            Self::NoAccessInForce => "no_access_in_force",
            Self::AccessUnknown => "access_unknown",
            Self::AccessNotApproved => "access_not_approved",
            Self::NearAChange => "near_a_change",
            Self::DestinationNotStated => "destination_not_stated",
            Self::FlowNotNamed => "flow_not_named",
            Self::FlowUnknown => "flow_unknown",
            Self::NoOutcomeReported => "no_outcome_reported",
            Self::DenialNotLinked => "denial_not_linked",
            Self::RowsDisagree => "rows_disagree",
        }
    }
}

/// A row by its identity in the source.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct RowRef {
    /// The source.
    pub source: String,
    /// The row.
    pub id: String,
    /// What it reports.
    pub event: Event,
    /// Its time as the source wrote it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time: Option<String>,
    /// The destination that it states.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub destination: Option<String>,
}

/// One reported action, or one attempt that was not reported as done.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Entry {
    /// The answers. An entry is in at least one list.
    pub lists: BTreeSet<List>,
    /// Why it is undecided, if it is.
    pub reasons: BTreeSet<Reason>,
    /// The rows behind it. The judged one is first.
    pub rows: Vec<RowRef>,
    /// The account, in the words of the source.
    pub actor: Option<String>,
    /// The action, in the words of the source.
    pub action: Option<String>,
    /// The item, in the words of the source.
    pub item: Option<String>,
    /// The destination of an execution, in the words of the source. For an action
    /// that sends no data, one that only another row of the attempt states counts.
    pub destination: Option<String>,
    /// The FR-268 decision at the time of the action.
    pub access: Decision,
    /// The grants and role assignments behind the decision.
    pub grants: BTreeSet<Address>,
    /// Those of them whose condition the caller evaluated. Quoin did not check it.
    pub conditional_grants: BTreeSet<Address>,
}

/// One log that was read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LogRead {
    /// The source that the request expects.
    pub source: String,
    /// The log as the request names it.
    pub log: String,
    /// Identity of the export, if its first line is readable.
    pub export_id: Option<String>,
    /// When it was made, if its first line is readable.
    pub exported_at: Option<String>,
    /// How many rows were read.
    pub rows: usize,
}

/// The records of one approved period and what the queries missed in them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ApprovedAccess {
    /// When the records were in force, as the request states it.
    pub in_force: Period,
    /// The approved snapshots.
    pub members: Vec<QueryMember>,
    /// The conditions of grants, as the caller evaluated them for this period.
    pub conditions: Vec<ConditionInput>,
    /// Gaps in the sources or in their declarations.
    pub gaps: BTreeSet<PathGap>,
    /// Gaps in the declared data flows.
    pub flow_gaps: BTreeSet<LineageGap>,
    /// Limits that stopped a query.
    pub truncation: BTreeSet<Truncation>,
}

/// Reported actions beside the access that was approved for them.
#[derive(Debug, Clone, Serialize)]
pub struct ComparisonReport {
    /// Report schema identity.
    pub schema: &'static str,
    /// Exact tenant identifier.
    pub scope: String,
    /// The period in question.
    pub window: Period,
    /// Whether every entry is decided, every expected period is covered and no
    /// log has a problem.
    pub status: ReportStatus,
    /// The reported actions by time.
    pub entries: Vec<Entry>,
    /// Rows that no clock tolerance brings into the window. They are not judged.
    pub outside_window: BTreeSet<RowRef>,
    /// What the logs cover, for each source and item.
    pub coverage: Vec<CoveredItem>,
    /// The logs.
    pub logs: Vec<LogRead>,
    /// What is wrong with the logs.
    pub problems: Vec<Problem>,
    /// The first and last number of each source that numbers every row.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub row_numbers: Vec<RowNumbers>,
    /// The approved access.
    pub approved: Vec<ApprovedAccess>,
    /// The meaning of the words in the logs.
    pub names: Names,
    /// The flows that the request names.
    pub flows: Vec<Flow>,
    /// What this report does not establish.
    pub not_established: Vec<&'static str>,
}

impl ComparisonReport {
    /// The status of the parts of a report.
    pub(super) fn status(
        entries: &[Entry],
        coverage: &[CoveredItem],
        problems: &[Problem],
    ) -> ReportStatus {
        let is_covered = coverage
            .iter()
            .flat_map(|item| &item.periods)
            .all(|period| period.state == CoverageState::Covered);
        let is_decided = entries.iter().all(|entry| entry.reasons.is_empty());
        if is_covered && is_decided && problems.is_empty() {
            ReportStatus::Complete
        } else {
            ReportStatus::Partial
        }
    }

    /// The entries of one list.
    pub fn in_list(&self, list: List) -> impl Iterator<Item = &Entry> {
        self.entries
            .iter()
            .filter(move |entry| entry.lists.contains(&list))
    }

    /// Why the comparison is no clean pass. `None` only for a complete one
    /// without a finding.
    #[must_use]
    #[implements("FR-293-AC-9", "FR-293-AC-12")]
    pub fn qualification(&self) -> Option<CoreError> {
        let findings = (self.entries.iter())
            .filter(|entry| entry.lists.iter().any(|list| list.is_finding()))
            .count();
        if findings > 0 {
            return Some(CoreError::new(
                CoreErrorCode::Rejected,
                format!("{findings} reported actions do not agree with the approved access"),
            ));
        }
        (self.status == ReportStatus::Partial).then(|| {
            CoreError::new(
                CoreErrorCode::Inconclusive,
                "the logs or the approved access do not decide the whole window",
            )
        })
    }
}
