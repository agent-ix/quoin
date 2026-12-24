// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Run entries, findings and the two record envelopes built from them.

use ix_trace_rs::implements;
use serde::{Deserialize, Serialize};

use crate::ids::{SuiteId, SymbolId};
use crate::types::RunSource;
pub use quoin_evidence_types::{
    IMAGE_CONFIG_KEY, ImageDigest, MAX_SURVIVOR_CHARS, MAX_SURVIVORS_PER_ENTRY,
    MUTATION_SCORE_METRIC, Outcome, RunEntry, Survivor,
};

/// A test that recorded a failure when the source held it, and that no file of the
/// source holds now.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct GoneTest {
    /// The suite that recorded the failure.
    pub suite: SuiteId,
    /// The test.
    pub symbol: SymbolId,
}

/// One run of ONE suite.
///
/// The suite is the atomic unit of evidence: aggregation is a view, and a
/// partial run must never be able to masquerade as a full one. A re-run at the
/// same timestamp must be the identical record; a different one is refused.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[implements("FR-100-CON-1")]
pub struct RunRecord {
    /// [`SOURCE_RUN_VERSION`](super::SOURCE_RUN_VERSION) with a `source`,
    /// [`SESSION_RUN_VERSION`](super::SESSION_RUN_VERSION) for a monitoring session,
    /// else [`STORE_SCHEMA_VERSION`](super::STORE_SCHEMA_VERSION).
    pub schema_version: u32,
    /// The suite this run covered.
    pub suite: SuiteId,
    /// Tool and version, as the adapter reported them.
    pub tool: String,
    /// The declared `test_type` this run produced, when the caller names one.
    ///
    /// Its absence is not an invitation to guess: method conformance once
    /// inferred "this was a test run" from a non-empty entry list, which is
    /// true of a transcribed inspection too (agent-ix/quoin#105).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence_kind: Option<String>,
    /// Canonical UTC timestamp, supplied by the caller — never read from the clock here.
    pub timestamp: String,
    /// One entry per symbol the producer reported.
    pub entries: Vec<RunEntry>,
    /// The source that the run covered. Without it nobody knows (FR-296).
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
    use super::{Outcome, RunEntry, RunRecord};

    #[test]
    fn run_reader_refuses_unmodeled_record_fields() {
        let text = r#"{"schemaVersion":1,"suite":"SUITE-001","tool":"runner 1","timestamp":"2026-08-17T00:00:00Z","entries":[],"retiredMember":true}"#;
        assert!(serde_json::from_str::<RunRecord>(text).is_err());
    }

    #[test]
    fn an_absent_optional_is_omitted_and_never_written_as_null() {
        // `...(x === undefined ? {} : {x})` in the retained source. A `null`
        // here would change every record byte the store already holds.
        let entry = RunEntry::new("tests::tc001", Outcome::Pass);
        assert_eq!(
            serde_json::to_string(&entry).unwrap(),
            r#"{"symbol":"tests::tc001","outcome":"pass"}"#
        );
    }

    #[test]
    fn outcomes_spell_themselves_the_way_the_store_holds_them() {
        for (outcome, text) in [
            (Outcome::Pass, "pass"),
            (Outcome::Fail, "fail"),
            (Outcome::Skip, "skip"),
            (Outcome::Error, "error"),
        ] {
            assert_eq!(outcome.as_str(), text);
            assert_eq!(
                serde_json::to_string(&outcome).unwrap(),
                format!("\"{text}\"")
            );
        }
    }
}
