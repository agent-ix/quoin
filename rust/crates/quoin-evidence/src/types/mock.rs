// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Source-level mock-substitution inspection records.

use serde::{Deserialize, Serialize};

use crate::ids::{SuiteId, SymbolId};

/// One test symbol observed substituting a stand-in for real behaviour.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct MockInjection {
    /// The suite whose source was inspected.
    pub suite: SuiteId,
    /// The test symbol containing the substitution.
    pub symbol: SymbolId,
    /// Identifiers substituted for real behaviour, sorted and deduplicated.
    pub injects: Vec<String>,
    /// Repo-relative source location, when the inspection can name one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// The line the call was seen on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u64>,
}

/// Why an inspection does not answer for a test.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum UninspectedReason {
    /// The test is, or may be, in a language the inspection does not read.
    LanguageNotRead,
    /// The result names a file that the inspection did not read.
    FileNotRead,
    /// The suite declares source in a separate repository.
    ExternalSource,
    /// The result names a file outside the repository.
    PathOutsideRepository,
    /// No file the inspection reads holds a test function of this name.
    NoTestFound,
    /// Several tests can have this name, and not all of them are without a
    /// stand-in.
    SeveralTests,
    /// The test was found, and where it ends could not be determined.
    EndNotFound,
    /// A stand-in in the test's file is in no test function that is known to
    /// have run, so it can be part of this test.
    UnplacedStandIn,
    /// The record was written before inspections said which tests they read.
    /// Never stored: a reader says it of such a record.
    NotStated,
    /// The inspection does not speak for the suite's newest run. Never stored
    /// either.
    Outdated,
}

impl UninspectedReason {
    /// Whether another run of `quoin evidence inspect-mocks` can answer.
    #[must_use]
    pub const fn is_outdated(self) -> bool {
        matches!(self, Self::NotStated | Self::Outdated)
    }
}

/// One test an inspection does not answer for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct UninspectedTest {
    /// The test, as the run names it.
    pub symbol: SymbolId,
    /// Why.
    pub reason: UninspectedReason,
    /// The file that decides it, repo-relative; or the path as the result
    /// recorded it, when it matches no file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// The line of the stand-in that decides it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u64>,
}

impl UninspectedTest {
    /// A test that was not inspected, and why.
    #[must_use]
    pub fn new(symbol: &SymbolId, reason: UninspectedReason, path: Option<String>) -> Self {
        Self {
            symbol: symbol.clone(),
            reason,
            path,
            line: None,
        }
    }
}

/// What to do about a path that matches no file.
const RECORD_PATHS: &str = "record the results with paths relative to the repository or to the \
                            package folder";

impl std::fmt::Display for UninspectedTest {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}: ", self.symbol)?;
        let path = self.path.as_deref();
        let file = path.unwrap_or("the file that the result names");
        match self.reason {
            UninspectedReason::LanguageNotRead => match path {
                Some(path) => write!(
                    formatter,
                    "its test can be in {path}, which is in a language that is not inspected"
                ),
                None => formatter.write_str("its tests are in a language that is not inspected"),
            },
            UninspectedReason::FileNotRead => {
                write!(formatter, "{file} was not read; {RECORD_PATHS}")
            }
            UninspectedReason::ExternalSource => formatter.write_str(
                "the external source was not inspected; use evidence audit with --external-source",
            ),
            UninspectedReason::PathOutsideRepository => {
                write!(
                    formatter,
                    "{file} is outside this repository; {RECORD_PATHS}"
                )
            }
            UninspectedReason::NoTestFound => formatter.write_str(
                "no Rust, Python, JavaScript or TypeScript test function of this name was found",
            ),
            UninspectedReason::SeveralTests => match path {
                Some(path) => write!(
                    formatter,
                    "several tests can have this name: {path} is in a folder that is not read"
                ),
                None => formatter
                    .write_str("several tests have this name, and one or more use a stand-in"),
            },
            UninspectedReason::EndNotFound => write!(
                formatter,
                "where its test ends in {file} could not be determined"
            ),
            UninspectedReason::UnplacedStandIn => {
                write!(formatter, "{file}")?;
                if let Some(line) = self.line {
                    write!(formatter, ":{line}")?;
                }
                formatter.write_str(
                    " uses a stand-in that is in no test known to have run, so this test may \
                     confirm the stand-in and not the real thing",
                )
            }
            UninspectedReason::NotStated => {
                formatter.write_str("the inspection record does not say which tests it read")
            }
            UninspectedReason::Outdated => {
                formatter.write_str("the inspection does not cover the suite's newest run")
            }
        }
    }
}

/// Which tests of a suite's newest run an inspection answers for
/// (FR-032-AC-35).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct InspectedTests {
    /// The timestamp of the run whose tests these are, when one was readable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<String>,
    /// The tests whose test function was read, sorted.
    pub inspected: Vec<SymbolId>,
    /// Every other test of the run, sorted by symbol.
    pub not_inspected: Vec<UninspectedTest>,
}

/// The tests of one suite that its newest inspection does not answer for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SuiteUninspected {
    /// The inspected suite.
    pub suite: SuiteId,
    /// Its tests with no answer, sorted by symbol.
    pub tests: Vec<UninspectedTest>,
}

/// One completed source inspection for mock substitutions.
///
/// The record may contain no injections. It then says "looked and found none",
/// but only for the tests it names as inspected; no record at all means "nobody
/// looked" (agent-ix/quoin#204).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct MockInspectionRecord {
    /// Always [`STORE_SCHEMA_VERSION`](super::STORE_SCHEMA_VERSION).
    pub schema_version: u32,
    /// The suite whose source was inspected.
    pub suite: SuiteId,
    /// The inspecting tool and its version.
    pub tool: String,
    /// Canonical UTC timestamp, supplied by the caller.
    pub timestamp: String,
    /// One entry per substituting symbol, sorted.
    pub injections: Vec<MockInjection>,
    /// Which tests the inspection answers for. Absent from a record written
    /// before this member existed, which answers for none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tests: Option<InspectedTests>,
}
