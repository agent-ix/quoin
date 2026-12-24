// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The coverage record: how much of each file a test run executed (FR-290).
//!
//! A family of its own beside runs and scans. A coverage figure has no outcome
//! and is no finding, so nothing that reads those records can meet one.

use serde::{Deserialize, Serialize};

use crate::ids::SuiteId;

/// `covered` of `valid` lines or branches. `0` of `0` is a count: there was
/// nothing to cover.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Count {
    /// How many were executed.
    pub covered: u64,
    /// How many there are.
    pub valid: u64,
}

/// The branches of a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum Branches {
    /// The tool looked for branches and this is what it counted.
    Measured(Count),
    /// The report does not show that the tool looked for branches. This is no
    /// number and must not become one.
    NotMeasured,
}

/// The figures of one file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct FileCoverage {
    /// The file, relative to the repository root.
    pub path: String,
    /// The lines that the report lists.
    pub lines: Count,
    /// The branches that the report lists.
    pub branches: Branches,
}

/// What a report states for all its files together, of each kind that differs
/// from the lines or branches it lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct StatedTotals {
    /// The stated lines, when they differ.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lines: Option<Count>,
    /// The stated branches, when they differ.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branches: Option<Count>,
}

/// The line and branch coverage of one test run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct CoverageRecord {
    /// Always [`STORE_SCHEMA_VERSION`](super::STORE_SCHEMA_VERSION).
    pub schema_version: u32,
    /// The suite whose run was measured.
    pub suite: SuiteId,
    /// Tool and version, as the caller names them.
    pub tool: String,
    /// Canonical UTC timestamp, supplied by the caller — never read from the clock here.
    pub timestamp: String,
    /// One item per file, sorted by path.
    pub files: Vec<FileCoverage>,
    /// The totals of the report, when they differ from `files` and were accepted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stated_totals: Option<StatedTotals>,
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]
mod tests {
    use ix_trace_rs::trace;

    use super::{Branches, Count, CoverageRecord, FileCoverage, StatedTotals};
    use crate::ids::SuiteId;

    #[trace("FR-290-AC-3", "FR-290-CON-3")]
    #[test]
    fn a_record_holds_counts_and_says_when_branches_were_not_measured() {
        let count = |covered, valid| Count { covered, valid };
        let file = |path: &str, branches| FileCoverage {
            path: path.to_owned(),
            lines: count(6, 9),
            branches,
        };
        let record = CoverageRecord {
            schema_version: 1,
            suite: SuiteId::new("SUITE-1"),
            tool: "vitest 5.1.2".to_owned(),
            timestamp: "2026-12-22T00:00:00Z".to_owned(),
            files: vec![
                file("a.ts", Branches::Measured(count(4, 9))),
                file("b.ts", Branches::Measured(count(0, 0))),
                file("c.ts", Branches::NotMeasured),
            ],
            stated_totals: Some(StatedTotals {
                lines: None,
                branches: Some(count(4, 10)),
            }),
        };
        let text = r#"{"schemaVersion":1,"suite":"SUITE-1","tool":"vitest 5.1.2","timestamp":"2026-12-22T00:00:00Z","files":[{"path":"a.ts","lines":{"covered":6,"valid":9},"branches":{"measured":{"covered":4,"valid":9}}},{"path":"b.ts","lines":{"covered":6,"valid":9},"branches":{"measured":{"covered":0,"valid":0}}},{"path":"c.ts","lines":{"covered":6,"valid":9},"branches":"not-measured"}],"statedTotals":{"branches":{"covered":4,"valid":10}}}"#;
        assert_eq!(serde_json::to_string(&record).unwrap(), text);
        assert_eq!(
            serde_json::from_str::<CoverageRecord>(text).unwrap(),
            record
        );
    }

    /// Branches that a record does not mention are refused, not read as covered.
    #[trace("FR-290-CON-2", "FR-290-CON-3")]
    #[test]
    fn a_file_without_branches_or_with_a_score_is_refused() {
        let file = |members: &str| {
            serde_json::from_str::<FileCoverage>(&format!(
                r#"{{"path":"a.ts","lines":{{"covered":6,"valid":9}}{members}}}"#
            ))
        };
        assert!(file(r#","branches":"not-measured""#).is_ok());
        for refused in [
            "",
            r#","branches":null"#,
            r#","branches":"measured""#,
            r#","branches":"not-measured","score":1"#,
            r#","branches":"not-measured","outcome":"pass""#,
        ] {
            assert!(file(refused).is_err(), "{refused:?}");
        }
    }
}
