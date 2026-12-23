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
use quoin_finding_types::{UnbackedReason, UnbackedTest, first_files};
use quoin_quire_types::{CoverageMatrixBinder, CoverageMatrixRequirement, UnreadableSource};

use crate::ids::{SuiteId, SymbolId};
use crate::monitoring::{is_bound_by_session, is_session_run};
use crate::skip::SkipMarks;
use crate::types::{Binding, Outcome, RunEntry, RunRecord, SymbolOrigin};

/// Test name to the files that hold a test of that name.
type Places = BTreeMap<String, BTreeSet<String>>;

fn add(places: &mut Places, path: &str, test: &str) {
    let files = places.entry(test.to_owned()).or_default();
    files.insert(path.to_owned());
}

/// Stands for every criterion in [`SourceState::partial`].
const EVERY: &str = "";

/// What a source tree says about its tests.
///
/// The default knows nothing: no test, no tag, and no complete scan.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SourceState {
    carriers: BTreeMap<String, Places>,
    tests: Places,
    /// Whether somebody walked the source: a test that is not named may still be
    /// there otherwise.
    is_walked: bool,
    /// The criteria whose list of carriers may be incomplete, each with the unread
    /// files that may hold its tag. [`EVERY`] stands for all of them.
    partial: BTreeMap<String, BTreeSet<String>>,
    /// Every unread file.
    unread: BTreeSet<String>,
    marks: SkipMarks,
}

/// What the store holds about one test of a criterion.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StoredTest {
    /// What the source said about the test when its result was recorded.
    pub origin: Option<SymbolOrigin>,
    /// The files in which the last recording found the test.
    pub files: BTreeSet<String>,
}

/// Where a named test is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Now {
    Tagged,
    Untagged,
    Gone,
    /// Not found, and a file of the test is unread.
    Hidden,
    /// Nothing carries the tag, and the source state lists no untagged test.
    NotTagged,
}

impl SourceState {
    /// The state of a coverage run: its matrix, every test it found, and the
    /// source files that it could not read.
    #[must_use]
    pub fn scanned(
        coverage_matrix: &[CoverageMatrixRequirement],
        tests: &[CoverageMatrixBinder],
        unread: &[UnreadableSource],
    ) -> Self {
        let mut state = Self::default();
        for criterion in coverage_matrix.iter().flat_map(|entry| &entry.criteria) {
            let named = criterion.test_case_binders.iter().flatten();
            for binder in criterion.binders.iter().chain(named) {
                state.add_carrier(&criterion.id, &binder.path, &binder.qualified_name);
                let (path, name) = (&binder.path, &binder.qualified_name);
                state.set_skip_mark(Some(&criterion.id), path, name, binder.ignored);
            }
        }
        for test in tests {
            state.add_test(&test.path, &test.qualified_name);
            state.set_skip_mark(None, &test.path, &test.qualified_name, test.ignored);
        }
        state.set_scanned(unread);
        state
    }

    /// Name a test that carries a criterion's tag.
    pub fn add_carrier(&mut self, criterion: &str, path: &str, test: &str) {
        let carriers = self.carriers.entry(criterion.to_owned()).or_default();
        add(carriers, path, test);
        self.add_test(path, test);
    }

    /// State whether the source marks a test as skipped, and the criterion that the
    /// test carries. A test without this statement is not marked.
    pub(crate) fn set_skip_mark(
        &mut self,
        criterion: Option<&str>,
        path: &str,
        test: &str,
        is_marked: bool,
    ) {
        self.marks.add(criterion, path, test, is_marked);
    }

    /// State that more tests may carry a criterion than the ones named.
    pub fn set_partial(&mut self, criterion: &str) {
        self.partial.entry(criterion.to_owned()).or_default();
    }

    /// Name a test, whatever it carries.
    pub fn add_test(&mut self, path: &str, test: &str) {
        add(&mut self.tests, path, test);
    }

    /// State that every source file but those in `unread` was walked, so a test that
    /// is not named is gone, unless one of them may hold the criterion's tag.
    pub fn set_scanned(&mut self, unread: &[UnreadableSource]) {
        self.is_walked = true;
        for file in unread {
            self.unread.insert(file.path.clone());
            let every = || BTreeSet::from([EVERY.to_owned()]);
            for criterion in file.criteria.clone().unwrap_or_else(every) {
                let files = self.partial.entry(criterion).or_default();
                files.insert(file.path.clone());
            }
        }
    }

    /// Whether every file that may hold the criterion's tag was read, so a test
    /// that is not named is gone.
    pub(crate) fn is_complete(&self, criterion: &str) -> bool {
        let is_partial = |criterion| self.partial.contains_key(criterion);
        self.is_walked && !is_partial(criterion) && !is_partial(EVERY)
    }

    /// The unread files that may hold the criterion's tag, or the test whose files
    /// are `own`, for a reader.
    fn unread_files<'a>(&'a self, criterion: &str, own: impl Iterator<Item = &'a str>) -> String {
        let tags = [criterion, EVERY].map(|key| self.partial.get(key));
        let tags = tags.into_iter().flatten().flatten().map(String::as_str);
        let own = own.filter(|file| self.unread.contains(*file));
        let all: BTreeSet<&str> = tags.chain(own).collect();
        first_files(all.into_iter())
    }

    /// Where `test` is now, given the files its results name and those the store
    /// holds for it.
    ///
    /// The file decides only while it still holds the test or is unread. Otherwise
    /// the name does, so a test that moved with its name and tag is the same test.
    #[implements("FR-030-AC-46")]
    fn locate(
        &self,
        criterion: &str,
        test: &str,
        paths: Option<&BTreeSet<&str>>,
        stored: &BTreeSet<String>,
    ) -> Now {
        let named = |places: &Places, exact: bool| {
            places.get(test).is_some_and(|files| {
                !exact || paths.is_some_and(|paths| paths.iter().any(|path| files.contains(*path)))
            })
        };
        let exact = named(&self.tests, true);
        let is_stored_unread = !stored.is_disjoint(&self.unread);
        let is_hidden = if let Some(paths) = paths {
            !exact && paths.iter().any(|path| self.unread.contains(*path))
        } else {
            let held = self.tests.get(test);
            is_stored_unread && held.is_none_or(|held| held.is_disjoint(stored))
        };
        if is_hidden {
            return Now::Hidden;
        }
        let carriers = self.carriers.get(criterion);
        if carriers.is_some_and(|carriers| named(carriers, exact)) {
            Now::Tagged
        } else if !self.is_walked {
            Now::NotTagged
        } else if named(&self.tests, exact) {
            Now::Untagged
        } else if is_stored_unread {
            Now::Hidden
        } else {
            Now::Gone
        }
    }

    /// What to store for a test bound at this recording.
    ///
    /// `entries` are the results being recorded, `before` is what the store holds,
    /// and `is_replay` says that the store already held this run. A test that is
    /// found gets the files that hold it; one whose origin stays keeps its files.
    #[implements("FR-030-AC-47", "FR-030-AC-48", "FR-030-AC-49")]
    #[must_use]
    pub fn at_recording(
        &self,
        criterion: &str,
        test: &SymbolId,
        entries: &[RunEntry],
        before: StoredTest,
        is_replay: bool,
    ) -> StoredTest {
        use SymbolOrigin::{Absent, AbsentCriterionTagged, Lost, LostTagged, Tagged, Untagged};
        let results = entries.iter().filter(|entry| entry.symbol == *test);
        let paths = paths_of(results);
        let StoredTest { origin, files } = before;
        let now = self.locate(criterion, test.as_str(), paths.as_ref(), &files);
        if is_replay {
            let origin = origin.or((now == Now::Tagged).then_some(Tagged));
            return StoredTest { origin, files };
        }
        let origin = match (now, origin) {
            (Now::Tagged, _) | (Now::Untagged, Some(Tagged | LostTagged)) => Some(Tagged),
            (Now::Untagged, _) => Some(Untagged),
            (Now::NotTagged, _) | (Now::Hidden, Some(Tagged | Untagged)) => origin,
            _ if !self.is_complete(criterion) => origin,
            (_, Some(Tagged | LostTagged)) => Some(LostTagged),
            (_, Some(Untagged | Lost)) => Some(Lost),
            _ if self.carriers.contains_key(criterion) => Some(AbsentCriterionTagged),
            _ => Some(Absent),
        };
        let mut held = self.tests.get(test.as_str()).cloned().unwrap_or_default();
        if now == Now::Hidden {
            held.clear();
        }
        let is_named = |file: &String| paths.iter().any(|it| it.contains(file.as_str()));
        if held.iter().any(is_named) {
            held.retain(is_named);
        }
        let files = match origin {
            Some(Tagged | Untagged) if held.is_empty() => files,
            _ => held,
        };
        StoredTest { origin, files }
    }

    /// Whether the source marks a test bound at this recording as skipped, or `None`
    /// when the test is not found. `files` are the stored files of the test.
    #[implements("FR-030-AC-68")]
    pub(crate) fn skip_mark(
        &self,
        criterion: &str,
        test: &SymbolId,
        entries: &[RunEntry],
        files: &BTreeSet<String>,
    ) -> Option<bool> {
        let results = entries.iter().filter(|entry| entry.symbol == *test);
        let paths = paths_of(results);
        let now = self.locate(criterion, test.as_str(), paths.as_ref(), files);
        if now == Now::Hidden {
            return None;
        }
        let paths = paths.iter().flatten().copied();
        let marks = &self.marks;
        marks.is_marked(criterion, test.as_str(), paths, files)
    }

    /// What `stored` holds for `test` before `run` is recorded: the strictest origin
    /// when several suites hold one, and the files of all of them.
    ///
    /// `newest` are the newest runs of the suites in `stored`. The origin of another
    /// suite is left out when it says that the test was never in the source, or when
    /// it is that of another test of the same name: the source holds both side by
    /// side, and an unread file may hold what a result names there. A stored test whose results name no file is one that carries the
    /// criterion.
    #[implements("FR-030-AC-47")]
    pub(crate) fn stored_test(
        &self,
        criterion: &str,
        test: &SymbolId,
        run: &RunRecord,
        stored: &[Binding],
        newest: &[RunRecord],
    ) -> StoredTest {
        let files = |places: &Places| places.get(test.as_str()).cloned().unwrap_or_default();
        let mut held = files(&self.tests);
        held.extend(self.unread.iter().cloned());
        let here = paths_in(&run.entries, test).unwrap_or_default();
        let is_another_test = |suite: &SuiteId| {
            let other = newest.iter().find(|run| run.suite == *suite);
            let there = other.and_then(|run| paths_in(&run.entries, test));
            let carriers = self.carriers.get(criterion);
            let there = there.or_else(|| carriers.map(files)).unwrap_or_default();
            !here.is_disjoint(&held) && !there.is_disjoint(&held) && here.is_disjoint(&there)
        };
        let is_named = |it: &&Binding| it.obligation.as_str() == criterion;
        let mut before = StoredTest::default();
        for binding in stored.iter().filter(is_named) {
            let origin = binding.origins.get(test).copied();
            let is_known =
                origin >= Some(SymbolOrigin::Untagged) && !is_another_test(&binding.suite);
            if binding.suite == run.suite || is_known {
                before.origin = before.origin.max(origin);
                let files = binding.files.get(test).into_iter().flatten().cloned();
                before.files.extend(files);
            }
        }
        before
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
            (Some(Tagged), Now::NotTagged) if self.partial.contains_key(criterion) => {
                Some(UnbackedReason::SourceUnreadable)
            }
            (Some(Tagged), Now::Untagged | Now::NotTagged) => Some(UnbackedReason::TagRemoved),
            (Some(AbsentCriterionTagged), _) if self.carriers.contains_key(criterion) => None,
            (None, Now::Untagged) => Some(UnbackedReason::OriginNotRecorded),
            (Some(Tagged | Untagged), Now::Hidden) => Some(UnbackedReason::SourceUnreadable),
            (_, Now::Untagged | Now::Gone | Now::Hidden)
                if self.is_walked && !self.is_complete(criterion) =>
            {
                Some(UnbackedReason::SourceUnreadable)
            }
            (Some(Tagged | Untagged), Now::Gone) => Some(UnbackedReason::TestRemoved),
            (Some(AbsentCriterionTagged), _) => Some(UnbackedReason::CriterionUntagged),
            (Some(Untagged) | None, _) => Some(UnbackedReason::OriginNotRecorded),
        }
    }
}

/// The files that `entries` name for `test`, or `None` when one names none.
fn paths_in(entries: &[RunEntry], test: &SymbolId) -> Option<BTreeSet<String>> {
    let paths = paths_of(entries.iter().filter(|entry| entry.symbol == *test))?;
    Some(paths.into_iter().map(str::to_owned).collect())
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
/// reports both. A binding that names no test always counts. So does one to a
/// suite of monitoring sessions and one that a session made, also when an ordinary
/// run took the place of the sessions: no source test backs a session, and
/// [`crate::monitoring::judge_sessions`] decides what it is worth.
#[implements("FR-030-AC-46", "FR-030-AC-52", "FR-032-AC-34")]
#[must_use]
pub fn count(bindings: Vec<Binding>, runs: &[RunRecord], source: &SourceState) -> Counted {
    count_keeping(bindings, runs, source, |_| false)
}

/// [`count`], but a listed test for which `is_kept` holds also stays in its binding.
pub(crate) fn count_keeping(
    bindings: Vec<Binding>,
    runs: &[RunRecord],
    source: &SourceState,
    is_kept: impl Fn(&UnbackedTest) -> bool,
) -> Counted {
    let mut suites: BTreeMap<&SuiteId, BTreeMap<&SymbolId, Vec<&RunEntry>>> = BTreeMap::new();
    for run in runs.iter().filter(|run| !is_session_run(run)) {
        let results = suites.entry(&run.suite).or_default();
        for entry in &run.entries {
            results.entry(&entry.symbol).or_default().push(entry);
        }
    }
    let mut counted = Counted::default();
    for mut binding in bindings {
        let Some(results) = suites
            .get(&binding.suite)
            .filter(|_| !binding.symbols.is_empty() && !is_bound_by_session(&binding))
        else {
            counted.bindings.push(binding);
            continue;
        };
        let (criterion, suite) = (binding.obligation.as_str(), binding.suite.as_str());
        let (origins, files) = (&binding.origins, &binding.files);
        let skip_marked = &binding.skip_marked;
        let no_file = BTreeSet::new();
        binding.symbols.retain(|symbol| {
            let results = results.get(symbol).map_or(&[][..], Vec::as_slice);
            let paths = paths_of(results.iter().copied());
            let files = files.get(symbol).unwrap_or(&no_file);
            let now = source.locate(criterion, symbol.as_str(), paths.as_ref(), files);
            let origin = origins.get(symbol).copied();
            let reason = source.unbacked(criterion, origin, now).or_else(|| {
                let paths = paths.iter().flatten().copied();
                let marks = &source.marks;
                let mark = marks.is_marked(criterion, symbol.as_str(), paths, files);
                let is_new = mark == Some(true) && !skip_marked.contains(symbol);
                is_new.then_some(match origin {
                    Some(_) => UnbackedReason::TestSkipped,
                    None => UnbackedReason::SkipNotRecorded,
                })
            });
            let Some(reason) = reason else {
                return true;
            };
            let outcomes: Vec<Outcome> = results.iter().map(|entry| entry.outcome).collect();
            let failed = outcomes.contains(&Outcome::Fail) || outcomes.contains(&Outcome::Error);
            let is_unread = reason == UnbackedReason::SourceUnreadable;
            let own = files.iter().map(String::as_str);
            let own = own.chain(paths.iter().flatten().copied());
            let unread = is_unread.then(|| source.unread_files(criterion, own));
            let unread = unread.unwrap_or_default();
            let test = UnbackedTest {
                obligation: criterion.to_owned(),
                suite: suite.to_owned(),
                symbol: symbol.as_str().to_owned(),
                reason,
                failed,
                skipped: !outcomes.is_empty() && outcomes.iter().all(|it| *it == Outcome::Skip),
                unread,
            };
            let stays = failed || is_kept(&test);
            counted.unbacked.push(test);
            stays
        });
        let left = &binding.symbols;
        binding.origins.retain(|symbol, _| left.contains(symbol));
        binding.files.retain(|symbol, _| left.contains(symbol));
        binding.skip_marked.retain(|symbol| left.contains(symbol));
        if !binding.symbols.is_empty() {
            counted.bindings.push(binding);
        }
    }
    counted.unbacked.sort();
    counted
}
