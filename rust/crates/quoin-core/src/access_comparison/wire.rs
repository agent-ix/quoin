// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The lines of an exported activity log for FR-293. Writers and the reader use
//! these types.

use std::collections::BTreeSet;

use ix_trace_rs::implements;
use quoin_evidence::monitoring::{Moment, Period};
use serde::{Deserialize, Serialize};

/// The JSON Schema for one line of an activity log.
pub const LOG_SCHEMA: &str = include_str!("../../schemas/activity-log-v1.schema.json");

/// The accepted log format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LogVersion {
    /// One exported log.
    #[serde(rename = "quoin.activity-log/v1")]
    V1,
}

/// One line of an activity log.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Line {
    /// The first line.
    Log(Header),
    /// One reported event.
    Row(Row),
    /// The last line.
    End(End),
}

/// What the source states about its export.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Header {
    /// Contract version.
    pub schema: LogVersion,
    /// Stable identity of the export within its source.
    pub export_id: String,
    /// The system that recorded the rows.
    pub source: String,
    /// When the export was made.
    pub exported_at: Moment,
    /// The items that the export covers, in the words of the source.
    pub items: BTreeSet<String>,
    /// For which periods the export is complete. `None` if the source does not say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coverage: Option<StatedCoverage>,
}

/// The periods that a source states for its export.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StatedCoverage {
    /// Every row of these periods is in the export.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub complete: Vec<Period>,
    /// Rows of these periods can be missing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub partial: Vec<Period>,
}

/// What the source reports about an action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Event {
    /// Somebody asked for the action.
    Attempted,
    /// The source refused the action.
    Denied,
    /// The action was done.
    Executed,
}

impl Event {
    /// The spelling in a log.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Attempted => "attempted",
            Self::Denied => "denied",
            Self::Executed => "executed",
        }
    }
}

/// One reported event in the words of the source.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Row {
    /// Identity of the row within its source.
    pub id: String,
    /// When it happened, by the clock of the source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time: Option<String>,
    /// The account that acted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actor: Option<String>,
    /// What it did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<String>,
    /// On what.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
    /// What the source reports about it.
    pub event: Event,
    /// Identity that all rows of one attempt share.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attempt: Option<String>,
    /// Where the data went.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub destination: Option<String>,
}

/// The end of a log, by which a reader knows that nothing was cut off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct End {
    /// The number of rows in the log.
    pub rows: u64,
}

impl Line {
    /// Read one line. `None` for anything that is no line of the format.
    #[must_use]
    #[implements("FR-293-AC-10", "FR-293-AC-13")]
    pub fn read(bytes: &[u8]) -> Option<Self> {
        let line: Self = serde_json::from_slice(bytes).ok()?;
        let valid = match &line {
            Self::Log(header) => header.is_valid(),
            Self::Row(row) => row.words().all(is_word),
            Self::End(_) => true,
        };
        valid.then_some(line)
    }
}

impl Header {
    fn is_valid(&self) -> bool {
        let words = [&self.export_id, &self.source];
        let stated = self.coverage.iter();
        words
            .into_iter()
            .chain(&self.items)
            .all(|word| is_word(word))
            && stated
                .flat_map(|stated| stated.complete.iter().chain(&stated.partial))
                .all(|period| period.start < period.end)
    }
}

impl Row {
    fn words(&self) -> impl Iterator<Item = &str> {
        let optional = [
            &self.time,
            &self.actor,
            &self.action,
            &self.item,
            &self.attempt,
            &self.destination,
        ];
        std::iter::once(self.id.as_str()).chain(optional.into_iter().filter_map(Option::as_deref))
    }
}

/// The published token rule: 1 to 256 characters, no space at either end, no
/// control character.
pub(super) fn is_word(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 256
        && value.trim() == value
        && !value.chars().any(char::is_control)
}
