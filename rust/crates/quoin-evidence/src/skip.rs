// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Which tests the source marks as skipped (FR-030-AC-68).
//!
//! A mark such as `#[ignore]` takes a test out of later runs. A pass recorded
//! before the mark says nothing about the source with it.

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;

/// Every test of a source state, with its mark.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct SkipMarks {
    /// Test name to the files that hold a test of that name, each with whether every
    /// test of the name in it is marked.
    tests: BTreeMap<String, BTreeMap<String, bool>>,
    /// Criterion to the tests that carry it, by name and file.
    carriers: BTreeMap<String, BTreeSet<(String, String)>>,
}

impl SkipMarks {
    /// Name a test, the criterion when it carries one, and whether it is marked.
    pub(crate) fn add(&mut self, criterion: Option<&str>, path: &str, test: &str, is_marked: bool) {
        let files = self.tests.entry(test.to_owned()).or_default();
        let is_every_one = files.entry(path.to_owned()).or_insert(true);
        *is_every_one &= is_marked;
        if let Some(criterion) = criterion {
            let carriers = self.carriers.entry(criterion.to_owned()).or_default();
            carriers.insert((test.to_owned(), path.to_owned()));
        }
    }

    /// Whether the source marks `test`, or `None` when it holds no test of the name.
    ///
    /// The files that the results name decide, then the stored ones, then those of
    /// the tests that carry the criterion, and then every file with the name.
    #[implements("FR-030-AC-68")]
    pub(crate) fn is_marked<'a>(
        &self,
        criterion: &str,
        test: &str,
        named: impl Iterator<Item = &'a str>,
        stored: &BTreeSet<String>,
    ) -> Option<bool> {
        let files = self.tests.get(test)?;
        let mark = |file: &str| files.get(file).copied();
        let carriers = self.carriers.get(criterion).into_iter().flatten();
        let carriers = carriers.filter(|(name, _)| name == test);
        let marks: [Vec<bool>; 3] = [
            named.filter_map(mark).collect(),
            stored.iter().filter_map(|file| mark(file)).collect(),
            carriers.filter_map(|(_, file)| mark(file)).collect(),
        ];
        let own = marks.into_iter().find(|marks| !marks.is_empty());
        let own = own.unwrap_or_else(|| files.values().copied().collect());
        Some(own.into_iter().all(|is_marked| is_marked))
    }
}
