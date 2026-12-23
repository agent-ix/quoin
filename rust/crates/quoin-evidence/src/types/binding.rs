// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The binding graph.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::ids::{ObligationId, SuiteId, SymbolId};

/// Separation facts carried by one evidence relationship.
///
/// Every field is optional and the absence of one stays visible: a policy that
/// asks for a dimension nothing records reports the suites that are missing it,
/// rather than inferring a value (FR-094).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct EvidenceLineage {
    /// Who produced the evidence.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actor: Option<String>,
    /// The toolchain the implementation under test was built with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub implementation_toolchain: Option<String>,
    /// The verification technique used.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub technique: Option<String>,
    /// Where the inputs came from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_source: Option<String>,
    /// The review path the result travelled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review_path: Option<String>,
}

impl EvidenceLineage {
    /// Whether the lineage names nothing at all.
    ///
    /// The retained zod schema refuses a lineage with no key set, on the
    /// grounds that an empty object is a claim to have recorded separation
    /// facts while recording none.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.actor.is_none()
            && self.implementation_toolchain.is_none()
            && self.technique.is_none()
            && self.data_source.is_none()
            && self.review_path.is_none()
    }
}

/// What the source said about a test when its result was recorded (FR-030-AC-47).
///
/// A later value keeps a test from counting in more cases once it is untagged or gone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum SymbolOrigin {
    /// No such test was in the source, and no test carried the criterion.
    Absent,
    /// No such test was in the source, and another test carried the criterion.
    AbsentCriterionTagged,
    /// The test was in the source without the tag.
    Untagged,
    /// The test was in the source at an earlier recording and not at this one. It
    /// never carried the criterion's tag.
    Lost,
    /// The test was in the source and carried the criterion's tag.
    Tagged,
    /// The same as `Lost` for a test that once carried the tag.
    LostTagged,
}

/// One obligation bound to the evidence that discharges it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Binding {
    /// The obligation id the matrix keys on.
    pub obligation: ObligationId,
    /// The suite that discharged it.
    pub suite: SuiteId,
    /// Symbols within that suite carrying the obligation's trace id.
    pub symbols: Vec<SymbolId>,
    /// The origin of each symbol that has a known one.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub origins: BTreeMap<SymbolId, SymbolOrigin>,
    /// The source files, relative to the project root, in which the last recording
    /// found each symbol.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub files: BTreeMap<SymbolId, BTreeSet<String>>,
    /// The symbols that the source marked as skipped when their pass was recorded:
    /// the run executed them in spite of the mark (FR-030-AC-68).
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub skip_marked: BTreeSet<SymbolId>,
    /// Separation facts, for profile-selected independence checks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lineage: Option<EvidenceLineage>,
}

/// The unified binding graph.
///
/// Unified rather than per-suite because the graph IS cross-suite: one
/// obligation can be discharged by a unit test and a benchmark.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct BindingsFile {
    /// Always [`STORE_SCHEMA_VERSION`](super::STORE_SCHEMA_VERSION).
    pub schema_version: u32,
    /// Sorted by obligation, then by suite.
    pub bindings: Vec<Binding>,
}
