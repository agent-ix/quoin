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

use crate::origin::SourceState;
use crate::results::Claim;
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
    /// Qualified test name → the criteria whose own tag a test of that name carries.
    symbols: BTreeMap<&'a str, BTreeSet<&'a str>>,
    /// The criterion, the name and the file of each test that carries the criterion's own
    /// tag.
    tagged: BTreeSet<(&'a str, &'a str, &'a str)>,
    /// Qualified test name → the criterion and the file of each test of that name that
    /// carries the id of a test case in the criterion's row.
    cases: BTreeMap<&'a str, BTreeSet<(&'a str, &'a str)>>,
    /// Every test of the source, tagged or not.
    source: SourceState,
}

/// The obligations that an entry speaks to by its test's name and file.
#[derive(Debug, Default)]
pub(crate) struct Named<'a> {
    /// Those whose tag the test carries.
    pub(crate) own: Vec<&'a str>,
    /// Those for which the entry does not say which test of the name ran.
    pub(crate) open: Vec<&'a str>,
}

impl<'a> ObligationJoin<'a> {
    /// Index `obligations` and the coverage matrix's binders. `source` holds the tests
    /// that the same coverage run found.
    #[must_use]
    pub fn new(
        obligations: &'a [Obligation],
        coverage_matrix: &'a [CoverageMatrixRequirement],
        source: &SourceState,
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
        let mut source = source.clone();
        let mut symbols: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
        let mut cases: BTreeMap<&str, BTreeSet<(&str, &str)>> = BTreeMap::new();
        let mut tagged = BTreeSet::new();
        for criterion in coverage_matrix.iter().flat_map(|entry| &entry.criteria) {
            for binder in &criterion.binders {
                let at = (binder.line, binder.column);
                source.know_carrier(&criterion.id, &binder.path, &binder.qualified_name, at);
                let named = symbols.entry(&binder.qualified_name).or_default();
                named.insert(&criterion.id);
                let name = binder.qualified_name.as_str();
                tagged.insert((criterion.id.as_str(), name, binder.path.as_str()));
            }
            for binder in criterion.test_case_binders.iter().flatten() {
                let named = cases.entry(&binder.qualified_name).or_default();
                named.insert((&criterion.id, &binder.path));
            }
        }
        Self {
            ids,
            targets,
            symbols,
            tagged,
            cases,
            source,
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

    pub(crate) fn stated(&self, entry: &RunEntry) -> BTreeSet<&'a str> {
        let named = entry.trace_ids.iter().flatten();
        named.flat_map(|id| self.by_trace_id(id)).collect()
    }

    /// The obligations whose tag the entry's test carries, by its name and its file.
    #[implements("FR-030-AC-18")]
    pub(crate) fn by_symbol(&self, entry: &RunEntry) -> Named<'a> {
        let mut named = Named::default();
        let Some(criteria) = self.symbols.get(entry.symbol.as_str()) else {
            return named;
        };
        let stated = self.stated(entry);
        let file = self.source.path_of(entry);
        for id in criteria.iter().filter_map(|id| self.ids.get(id).copied()) {
            match self.source.claim(id, entry) {
                // Another test of the name can carry only the id of a test case of the row.
                Claim::Own if self.has_tag(id, entry.symbol.as_str(), file.as_deref()) => {
                    named.own.push(id);
                }
                Claim::Open if !stated.contains(id) => named.open.push(id),
                Claim::Own | Claim::Open | Claim::None => {}
            }
        }
        named
    }

    /// Whether the test of `name` in `file`, or some test of the name when the file is
    /// unknown, carries the tag of `id`, a criterion that a test of the name carries.
    fn has_tag(&self, id: &str, name: &str, file: Option<&str>) -> bool {
        file.is_none_or(|file| self.tagged.contains(&(id, name, file)))
    }

    /// The obligations of which the entry's test carries only the id of a test case,
    /// when the entry states no id. Such an entry binds nothing.
    #[implements("FR-030-AC-60")]
    #[must_use]
    pub fn by_case_tag(&self, entry: &RunEntry) -> Vec<&'a str> {
        if entry.trace_ids.iter().flatten().next().is_some() {
            return Vec::new();
        }
        let test = entry.symbol.as_str();
        // A path that fits no file of the test leaves the file unknown.
        let held = self.source.tests.get(test);
        let file = self.source.path_of(entry);
        let file = file
            .as_deref()
            .filter(|file| held.is_some_and(|held| held.contains_key(*file)));
        let own = self.symbols.get(test);
        let is_own =
            |id: &str| own.is_some_and(|own| own.contains(id)) && self.has_tag(id, test, file);
        let cases = self.cases.get(test).into_iter().flatten();
        let here = cases.filter(|(_, path)| file.is_none_or(|file| file == *path));
        let found: BTreeSet<&str> = here.map(|(id, _)| *id).filter(|id| !is_own(id)).collect();
        let ids = found.into_iter();
        ids.filter_map(|id| self.ids.get(id).copied()).collect()
    }

    /// Every obligation the entry speaks to.
    #[implements("FR-032-AC-29")]
    #[must_use]
    pub fn obligations_of(&self, entry: &RunEntry) -> BTreeSet<&'a str> {
        let mut named = self.stated(entry);
        named.extend(self.by_symbol(entry).own);
        named
    }
}
