// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Modified condition/decision coverage read from `llvm-cov` (FR-298).
//!
//! Quoin measures nothing: [`export`] transcribes what llvm-cov wrote,
//! [`exceptions`] reads the justified exceptions a person wrote, and [`report`]
//! says what is covered. Every part is pure.

pub mod exceptions;
pub mod export;
pub mod report;

use std::collections::BTreeMap;

use ix_trace_rs::implements;
use serde::{Deserialize, Serialize};

use crate::ids::SuiteId;
use crate::types::SourceObject;

/// The name of the adapter, and the value `--adapter` takes.
pub const MCDC_ADAPTER: &str = "llvm-cov-mcdc";

/// The rule id of the finding of a condition that is not covered.
pub const UNCOVERED_RULE: &str = "mcdc-uncovered-condition";

/// The recorded run of the tests that produced the profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct TestRun {
    /// Its suite.
    pub suite: SuiteId,
    /// Its timestamp.
    pub timestamp: String,
}

/// What an MC/DC scan record holds beside its findings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[implements("FR-298-AC-1")]
pub struct McdcEvidence {
    /// The test run that the recorder named.
    pub test_run: TestRun,
    /// The Git object of each source file of the export.
    pub objects: BTreeMap<String, SourceObject>,
    /// The Git object of each file and folder that the test run states.
    pub test_objects: BTreeMap<String, SourceObject>,
    /// Each function of the export that was measured.
    pub functions: Vec<McdcFunction>,
    /// Each function that was not: see [`export::ExportFunction::not_run`].
    #[serde(default)]
    pub not_measured: Vec<McdcFunction>,
    /// Each decision that llvm-cov measured.
    pub decisions: Vec<McdcDecision>,
}

/// A compiled function: the file and lines of its body.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct McdcFunction {
    /// Its name as llvm-cov states it.
    pub name: String,
    /// The file of its body, relative to the repository.
    pub path: String,
    /// The first line of the body.
    pub line: u64,
    /// The last line of the body.
    pub end_line: u64,
}

/// One decision with its conditions.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct McdcDecision {
    /// The file where the decision is written; a macro puts it elsewhere than
    /// the function.
    pub path: String,
    /// Its first line.
    pub line: u64,
    /// Its first column.
    pub column: u64,
    /// The function that holds it.
    pub function: McdcFunction,
    /// The conditions, in the order of llvm-cov.
    pub conditions: Vec<Condition>,
}

/// What is known of one condition of a decision.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "kebab-case", deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum Condition {
    /// The tests showed that it alone changes the outcome.
    Covered,
    /// They did not.
    Uncovered,
    /// They did not, and a person justified it.
    Excepted {
        /// Who justified it.
        name: String,
        /// Why.
        reason: String,
        /// When, `YYYY-MM-DD`.
        date: String,
    },
}
