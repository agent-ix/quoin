// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Which recorded tests still count (FR-030-AC-46).
//!
//! The one rule every reader of the stored bindings applies. It compares what
//! the source said about a test when its result was recorded with what the
//! source says now, so evidence never becomes better because a test, a tag or a
//! file is gone.

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;
use quoin_finding_types::{UnbackedReason, UnbackedTest};
use quoin_quire_types::{CoverageMatrixBinder, CoverageMatrixRequirement};

use crate::ids::{SuiteId, SymbolId};
use crate::types::{Binding, Outcome, RunEntry, RunRecord, SymbolOrigin};

/// Test name to the files that hold a test of that name.
type Places = BTreeMap<String, BTreeSet<String>>;

fn add(places: &mut Places, path: &str, test: &str) {
    let files = places.entry(test.to_owned()).or_default();
    files.insert(path.to_owned());
}

/// What a source tree says about its tests.
///
/// The default knows nothing: no test, no tag, and no complete scan.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SourceState {
    carriers: BTreeMap<String, Places>,
    tests: Places,
    /// The criteria whose list of carriers may be incomplete.
    partial: BTreeSet<String>,
    /// Whether every source file was read, or `None` when nobody walked them: a
    /// test that is not named may still be there then.
    all_read: Option<bool>,
}

/// Where a named test is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Now {
    Tagged,
    Untagged,
    Gone,
    /// Nothing carries the tag, and the source state lists no untagged test.
    NotTagged,
}

impl SourceState {
    /// The state of a coverage run: its matrix, every test it found, and whether
    /// it failed to read a source file.
    #[must_use]
    pub fn scanned(
        coverage_matrix: &[CoverageMatrixRequirement],
        tests: &[CoverageMatrixBinder],
        has_unreadable: bool,
    ) -> Self {
        let mut state = Self::default();
        for criterion in coverage_matrix.iter().flat_map(|entry| &entry.criteria) {
            let named = criterion.test_case_binders.iter().flatten();
            for binder in criterion.binders.iter().chain(named) {
                state.add_carrier(&criterion.id, &binder.path, &binder.qualified_name);
            }
        }
        for test in tests {
            state.add_test(&test.path, &test.qualified_name);
        }
        state.set_scanned(has_unreadable);
        state
    }

    /// Name a test that carries a criterion's tag.
    pub fn add_carrier(&mut self, criterion: &str, path: &str, test: &str) {
        let carriers = self.carriers.entry(criterion.to_owned()).or_default();
        add(carriers, path, test);
        self.add_test(path, test);
    }

    /// State that more tests may carry a criterion than the ones named.
    pub fn set_partial(&mut self, criterion: &str) {
        self.partial.insert(criterion.to_owned());
    }

    /// Name a test, whatever it carries.
    pub fn add_test(&mut self, path: &str, test: &str) {
        add(&mut self.tests, path, test);
    }

    /// State that every readable source file was walked, so an unnamed test is
    /// gone unless a file could not be read.
    pub const fn set_scanned(&mut self, has_unreadable: bool) {
        self.all_read = Some(!has_unreadable);
    }

    /// Whether every source file was read, so a test that is not named is gone.
    pub(crate) fn is_complete(&self) -> bool {
        self.all_read == Some(true)
    }

    /// Where `test` is now, given the files its results name.
    ///
    /// The file decides only while it still holds the test. Otherwise the name
    /// does, so a test that moved with its name and tag is the same test.
    fn locate(&self, criterion: &str, test: &str, paths: Option<&BTreeSet<&str>>) -> Now {
        let named = |places: &Places, exact: bool| {
            places.get(test).is_some_and(|files| {
                !exact || paths.is_some_and(|paths| paths.iter().any(|path| files.contains(*path)))
            })
        };
        let exact = named(&self.tests, true);
        let carriers = self.carriers.get(criterion);
        if carriers.is_some_and(|carriers| named(carriers, exact)) {
            Now::Tagged
        } else if self.all_read.is_none() {
            Now::NotTagged
        } else if named(&self.tests, exact) {
            Now::Untagged
        } else {
            Now::Gone
        }
    }

    /// The origin to store for a test bound at this recording.
    ///
    /// `entries` are the results being recorded, `before` is the stored origin,
    /// and `is_replay` says that the store already held this run.
    #[implements("FR-030-AC-47", "FR-030-AC-48", "FR-030-AC-49")]
    #[must_use]
    pub fn origin_at_recording(
        &self,
        criterion: &str,
        test: &SymbolId,
        entries: &[RunEntry],
        before: Option<SymbolOrigin>,
        is_replay: bool,
    ) -> Option<SymbolOrigin> {
        use SymbolOrigin::{Absent, AbsentCriterionTagged, Lost, LostTagged, Tagged, Untagged};
        let results = entries.iter().filter(|entry| entry.symbol == *test);
        let now = self.locate(criterion, test.as_str(), paths_of(results).as_ref());
        if is_replay {
            return before.or((now == Now::Tagged).then_some(Tagged));
        }
        match (now, before) {
            (Now::Tagged, _) | (Now::Untagged, Some(Tagged | LostTagged)) => Some(Tagged),
            (Now::Untagged, _) => Some(Untagged),
            (Now::NotTagged, _) => before,
            (Now::Gone, _) if !self.is_complete() => before,
            (Now::Gone, Some(Tagged | LostTagged)) => Some(LostTagged),
            (Now::Gone, Some(Untagged | Lost)) => Some(Lost),
            (Now::Gone, _) if self.carriers.contains_key(criterion) => Some(AbsentCriterionTagged),
            (Now::Gone, _) => Some(Absent),
        }
    }

    /// Why a test does not count, or `None` when it does.
    #[implements("FR-030-AC-46")]
    fn unbacked(
        &self,
        criterion: &str,
        origin: Option<SymbolOrigin>,
        now: Now,
    ) -> Option<UnbackedReason> {
        use SymbolOrigin::{Absent, AbsentCriterionTagged, Lost, LostTagged, Tagged, Untagged};
        match (origin, now) {
            (Some(Lost | LostTagged), _) => Some(UnbackedReason::AbsentWhenRecorded),
            (Some(Absent), _) | (_, Now::Tagged) | (Some(Untagged), Now::Untagged) => None,
            (Some(Tagged), Now::NotTagged) if self.partial.contains(criterion) => {
                Some(UnbackedReason::SourceUnreadable)
            }
            (Some(Tagged), Now::Untagged | Now::NotTagged) => Some(UnbackedReason::TagRemoved),
            (Some(AbsentCriterionTagged), _) if self.carriers.contains_key(criterion) => None,
            (None, Now::Untagged) => Some(UnbackedReason::OriginNotRecorded),
            (_, Now::Untagged | Now::Gone) if self.all_read == Some(false) => {
                Some(UnbackedReason::SourceUnreadable)
            }
            (Some(Tagged | Untagged), Now::Gone) => Some(UnbackedReason::TestRemoved),
            (Some(AbsentCriterionTagged), _) => Some(UnbackedReason::CriterionUntagged),
            (Some(Untagged) | None, _) => Some(UnbackedReason::OriginNotRecorded),
        }
    }
}

/// The files the results of one test name, or `None` when one names none.
fn paths_of<'a>(results: impl Iterator<Item = &'a RunEntry>) -> Option<BTreeSet<&'a str>> {
    let paths = results.map(|entry| entry.path.as_deref());
    let paths: BTreeSet<&str> = paths.collect::<Option<_>>()?;
    (!paths.is_empty()).then_some(paths)
}

/// The bindings a reader may count, and what they leave out.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Counted {
    /// The bindings with the tests that count or failed. A binding none of whose
    /// tests is left is not among them.
    pub bindings: Vec<Binding>,
    /// Every test that the source no longer backs, sorted. One that failed is
    /// also still in `bindings`.
    pub unbacked: Vec<UnbackedTest>,
}

/// Apply the rule to `bindings`, with the newest run of each suite in `runs`.
///
/// Only passing evidence is taken away: a test that failed in the newest run
/// stays, and so does every test of a suite without a run, because the audit
/// reports both. A binding that names no test always counts.
#[implements("FR-030-AC-46", "FR-032-AC-34")]
#[must_use]
pub fn count(bindings: Vec<Binding>, runs: &[RunRecord], source: &SourceState) -> Counted {
    let mut suites: BTreeMap<&SuiteId, BTreeMap<&SymbolId, Vec<&RunEntry>>> = BTreeMap::new();
    for run in runs {
        let results = suites.entry(&run.suite).or_default();
        for entry in &run.entries {
            results.entry(&entry.symbol).or_default().push(entry);
        }
    }
    let mut counted = Counted::default();
    for mut binding in bindings {
        let Some(results) = suites
            .get(&binding.suite)
            .filter(|_| !binding.symbols.is_empty())
        else {
            counted.bindings.push(binding);
            continue;
        };
        let (criterion, suite) = (binding.obligation.as_str(), binding.suite.as_str());
        let origins = &binding.origins;
        binding.symbols.retain(|symbol| {
            let results = results.get(symbol).map_or(&[][..], Vec::as_slice);
            let paths = paths_of(results.iter().copied());
            let now = source.locate(criterion, symbol.as_str(), paths.as_ref());
            let origin = origins.get(symbol).copied();
            let Some(reason) = source.unbacked(criterion, origin, now) else {
                return true;
            };
            let failed = results
                .iter()
                .any(|entry| matches!(entry.outcome, Outcome::Fail | Outcome::Error));
            counted.unbacked.push(UnbackedTest {
                obligation: criterion.to_owned(),
                suite: suite.to_owned(),
                symbol: symbol.as_str().to_owned(),
                reason,
                failed,
            });
            failed
        });
        let left = &binding.symbols;
        binding.origins.retain(|symbol, _| left.contains(symbol));
        if !binding.symbols.is_empty() {
            counted.bindings.push(binding);
        }
    }
    counted.unbacked.sort();
    counted
}
