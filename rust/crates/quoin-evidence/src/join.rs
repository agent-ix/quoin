// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Which obligations a run entry speaks to, whatever its outcome.
//!
//! Recording binds passing entries through this join and the auditor names
//! failing ones through it (FR-032-AC-29), so the two cannot disagree about
//! which criterion a result belongs to.

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;
use quoin_quire_types::{CoverageMatrixRequirement, Obligation};

use crate::types::RunEntry;

/// Today's obligations, indexed by the three things an entry can name.
pub struct ObligationJoin<'a> {
    ids: BTreeSet<&'a str>,
    /// Test-case id → the obligations whose method cell names it.
    ///
    /// A tool reports the id it knows: a unit test carries the criterion's own
    /// id because the tag is written in the test; an agent-eval report and any
    /// other Test-Matrix-keyed tool carries the test case id. Both are stated by
    /// the same criteria row, and quire-rs FR-053-AC-11 carries the join on the
    /// obligation, so this resolves it rather than re-parsing the table
    /// (agent-ix/quoin#144).
    targets: BTreeMap<&'a str, Vec<&'a str>>,
    /// Qualified test name → the file and criterion of each current binder.
    symbols: BTreeMap<&'a str, Vec<(&'a str, &'a str)>>,
}

impl<'a> ObligationJoin<'a> {
    /// Index `obligations` and the coverage matrix's binders.
    #[must_use]
    pub fn new(
        obligations: &'a [Obligation],
        coverage_matrix: &'a [CoverageMatrixRequirement],
    ) -> Self {
        let ids: BTreeSet<&str> = obligations.iter().map(|o| o.id.as_str()).collect();
        let mut targets: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for obligation in obligations {
            for target in obligation.target_ids.iter().flatten() {
                // An id that is ALSO an obligation id stays an obligation id.
                // Otherwise a criterion naming a sibling criterion would silently
                // bind through the indirect route and report a discharge nobody
                // stated directly.
                if !ids.contains(target.as_str()) {
                    targets.entry(target).or_default().push(&obligation.id);
                }
            }
        }
        let mut symbols: BTreeMap<&str, Vec<(&str, &str)>> = BTreeMap::new();
        for criterion in coverage_matrix.iter().flat_map(|entry| &entry.criteria) {
            for binder in &criterion.binders {
                symbols
                    .entry(&binder.qualified_name)
                    .or_default()
                    .push((&binder.path, &criterion.id));
            }
        }
        Self {
            ids,
            targets,
            symbols,
        }
    }

    /// The obligations a trace id names, directly or as a test case.
    #[must_use]
    pub fn by_trace_id(&self, id: &str) -> Vec<&'a str> {
        self.ids.get(id).map_or_else(
            || self.targets.get(id).cloned().unwrap_or_default(),
            |id| vec![*id],
        )
    }

    /// The obligations whose binder is the entry's symbol, or `None` when the
    /// entry has no path and the symbol exists in more than one file.
    pub(crate) fn by_symbol(&self, entry: &RunEntry) -> Option<Vec<&'a str>> {
        let binders = self
            .symbols
            .get(entry.symbol.as_str())
            .map_or(&[][..], Vec::as_slice);
        let files: BTreeSet<&str> = binders.iter().map(|(path, _)| *path).collect();
        if entry.path.is_none() && files.len() > 1 {
            return None;
        }
        Some(
            binders
                .iter()
                .filter(|(path, _)| entry.path.as_deref().is_none_or(|own| own == *path))
                .filter_map(|(_, id)| self.ids.get(id).copied())
                .collect(),
        )
    }

    /// Every obligation the entry speaks to.
    #[implements("FR-032-AC-29")]
    #[must_use]
    pub fn obligations_of(&self, entry: &RunEntry) -> BTreeSet<&'a str> {
        let named = entry.trace_ids.iter().flatten();
        named
            .flat_map(|id| self.by_trace_id(id))
            .chain(self.by_symbol(entry).unwrap_or_default())
            .collect()
    }
}
