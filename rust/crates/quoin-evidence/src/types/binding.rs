// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The binding graph.

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;
use serde::{Deserialize, Serialize};

use super::{Outcome, RunEntry, RunRecord};
use crate::ids::{ObligationId, SuiteId, SymbolId};
use crate::marks::{id_mark, open_mark, silent_marks};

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
    /// found each symbol, and `?` with the path of each result that it left open. In a
    /// counted binding they are the files whose results are the symbol's, with `#` and
    /// each id that states the obligation, and [`Binding::holds`] reads them.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub files: BTreeMap<SymbolId, BTreeSet<String>>,
    /// The symbols that the source marked as skipped when their pass was recorded:
    /// the run executed them in spite of the mark (FR-030-AC-71).
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub skip_marked: BTreeSet<SymbolId>,
    /// Separation facts, for profile-selected independence checks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lineage: Option<EvidenceLineage>,
}

impl Binding {
    /// Whether a result of `symbol` with this path and these trace ids belongs to the
    /// binding.
    ///
    /// The one question every reader of a counted binding asks, of each result by
    /// itself. A test of the same name in another file is another test, and a result
    /// that does not say which test ran is not taken for the bound one's.
    #[implements("FR-030-AC-57")]
    #[must_use]
    pub fn holds(
        &self,
        symbol: &str,
        path: Option<&str>,
        outcome: Outcome,
        trace_ids: Option<&[String]>,
    ) -> bool {
        let Some(symbol) = self.symbols.iter().find(|own| own.as_str() == symbol) else {
            return false;
        };
        let Some(files) = self.files.get(symbol) else {
            return true;
        };
        if path.is_some_and(|path| !files.contains(path)) {
            return false;
        }
        let states = |id: &String| *id == self.obligation.as_str() || files.contains(&id_mark(id));
        matches!(outcome, Outcome::Fail | Outcome::Error)
            || !files.contains(&open_mark(path))
            || trace_ids.into_iter().flatten().any(states)
    }

    /// The results of `symbol` in `run` that belong to the binding.
    pub fn results<'r>(
        &self,
        symbol: &SymbolId,
        run: &'r RunRecord,
    ) -> impl Iterator<Item = &'r RunEntry> {
        let named = run.entries.iter().filter(move |it| it.symbol == *symbol);
        named.filter(move |it| {
            let ids = it.trace_ids.as_deref();
            self.holds(it.symbol.as_str(), it.path.as_deref(), it.outcome, ids)
        })
    }

    /// Bind `symbol` by what `run` states, for this reading only: the store does not have
    /// it, so a pass or a skip that states nothing does not count.
    #[implements("FR-115-AC-33")]
    pub fn add_stated(&mut self, symbol: &SymbolId, run: &RunRecord) {
        if self.symbols.contains(symbol) {
            return;
        }
        let marks = silent_marks(self.obligation.as_str(), symbol, run);
        if !marks.is_empty() {
            self.files.insert(symbol.clone(), marks);
        }
        self.symbols.push(symbol.clone());
        self.symbols.sort();
    }

    /// Whether a bound test passed in `run`, so the suite says something about the
    /// obligation. A skipped suite, and one that only scanned, exercised nothing.
    #[implements("FR-032-AC-8", "FR-094-AC-6", "FR-160-AC-4")]
    #[must_use]
    pub fn has_passed(&self, run: &RunRecord) -> bool {
        let mut symbols = self.symbols.iter();
        symbols.any(|symbol| self.outcome(symbol, run) == Some(Outcome::Pass))
    }

    /// What `symbol` did in `run`, whatever the order of its results: an error before a
    /// failure, before a pass, before a skip. `None` when it has no result.
    ///
    /// A binding without files does not tell namesakes apart, so a pass does not hide
    /// that a result of another file was skipped.
    #[must_use]
    pub fn outcome(&self, symbol: &SymbolId, run: &RunRecord) -> Option<Outcome> {
        let results: Vec<&RunEntry> = self.results(symbol, run).collect();
        let has = |outcome| results.iter().any(|entry| entry.outcome == outcome);
        let paths: BTreeSet<Option<&str>> = results.iter().map(|it| it.path.as_deref()).collect();
        let is_unclear = !self.files.contains_key(symbol) && paths.len() > 1 && has(Outcome::Skip);
        let order = [Outcome::Error, Outcome::Fail, Outcome::Pass, Outcome::Skip];
        let mut order = order.into_iter();
        order.find(|outcome| has(*outcome) && !(is_unclear && *outcome == Outcome::Pass))
    }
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
