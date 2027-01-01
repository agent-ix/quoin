// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Which recorded tests still count (FR-030-AC-46).
//!
//! The one rule every reader of the stored bindings applies. It compares what
//! the source said about a test when its result was recorded with what the
//! source says now, so evidence never becomes better because a test, a tag or a
//! file is gone.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use ix_trace_rs::implements;
use quoin_finding_types::{UnbackedReason, UnbackedTest, first_files};
use quoin_quire_types::{CoverageMatrixBinder, CoverageMatrixRequirement, UnreadableSource};

use crate::ids::{SuiteId, SymbolId};
use crate::marks::is_open_mark;
use crate::monitoring::{is_bound_by_session, is_session_run};
pub use crate::results::FailedTest;
use crate::results::Own;
use crate::skip::SkipMarks;
use crate::types::{Binding, Outcome, RunEntry, RunRecord, SymbolOrigin};

/// The files that hold a test of one name, each with the line and column of every test
/// of that name in it.
pub(crate) type Files = BTreeMap<String, BTreeSet<(u64, u64)>>;

/// Test name to the files that hold a test of that name.
type Places = BTreeMap<String, Files>;

fn add(places: &mut Places, path: &str, test: &str, at: (u64, u64)) {
    let files = places.entry(test.to_owned()).or_default();
    files.entry(path.to_owned()).or_default().insert(at);
}

/// Stands for every criterion in [`SourceState::partial`].
const EVERY: &str = "";

/// What a source tree says about its tests.
///
/// The default knows nothing: no test, no tag, and no complete scan.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SourceState {
    pub(crate) carriers: BTreeMap<String, Places>,
    /// Test name to the criteria that a test of the name carries.
    pub(crate) criteria: BTreeMap<String, BTreeSet<String>>,
    pub(crate) tests: Places,
    /// Criterion to the ids of the test cases in its row.
    pub(crate) cases: BTreeMap<String, BTreeSet<String>>,
    /// The repository root, as given and resolved.
    pub(crate) roots: Vec<PathBuf>,
    /// Test name to the unread files whose bytes contain it.
    pub(crate) unread_names: BTreeMap<String, BTreeSet<String>>,
    /// The unread files that may hold a test of any name.
    pub(crate) opaque: BTreeSet<String>,
    /// Whether somebody walked the source: a test that is not named may still be
    /// there otherwise.
    pub(crate) is_walked: bool,
    /// The criteria whose list of carriers may be incomplete, each with the unread
    /// files that may hold its tag. [`EVERY`] stands for all of them.
    partial: BTreeMap<String, BTreeSet<String>>,
    /// Every unread file.
    pub(crate) unread: BTreeSet<String>,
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
    /// Not found, or not known to be the test that ran, and a file of the test is unread.
    Hidden,
    /// The same, but a stored file holds the test without the tag.
    HiddenUntagged,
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
                let at = (binder.line, binder.column);
                let (path, name) = (&binder.path, &binder.qualified_name);
                state.carry(&criterion.id, path, name, at);
                state.set_skip_mark(Some(&criterion.id), path, name, binder.ignored);
            }
        }
        for test in tests {
            let at = (test.line, test.column);
            add(&mut state.tests, &test.path, &test.qualified_name, at);
            state.set_skip_mark(None, &test.path, &test.qualified_name, test.ignored);
        }
        state.set_scanned(unread);
        state
    }

    /// Name a test that carries a criterion's tag.
    pub fn add_carrier(&mut self, criterion: &str, path: &str, test: &str) {
        self.carry(criterion, path, test, (0, 0));
    }

    pub(crate) fn carry(&mut self, criterion: &str, path: &str, test: &str, at: (u64, u64)) {
        let carriers = self.carriers.entry(criterion.to_owned()).or_default();
        add(carriers, path, test, at);
        add(&mut self.tests, path, test, at);
        let criteria = self.criteria.entry(test.to_owned()).or_default();
        criteria.insert(criterion.to_owned());
    }

    /// Name a carrier that a coverage matrix lists. Its place is known when the tests
    /// of the source are.
    pub(crate) fn know_carrier(&mut self, criterion: &str, path: &str, test: &str, at: (u64, u64)) {
        let carriers = self.carriers.get(criterion).and_then(|it| it.get(test));
        if carriers.is_some_and(|carriers| carriers.contains_key(path)) {
            return;
        }
        let known = self.tests.get(test).and_then(|files| files.get(path));
        for at in known.cloned().unwrap_or_else(|| BTreeSet::from([at])) {
            self.carry(criterion, path, test, at);
        }
    }

    /// Name a test case of the criterion's row.
    pub fn add_case(&mut self, criterion: &str, case: &str) {
        let cases = self.cases.entry(criterion.to_owned()).or_default();
        cases.insert(case.to_owned());
    }

    /// Name the repository root, below which an absolute path of a result can lie.
    pub fn set_root(&mut self, repo: &Path) {
        self.roots = crate::source::roots(repo);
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
        add(&mut self.tests, path, test, (0, 0));
    }

    /// State that every source file but those in `unread` was walked, so a test that
    /// is not named is gone, unless one of them may hold the criterion's tag.
    pub fn set_scanned(&mut self, unread: &[UnreadableSource]) {
        self.is_walked = true;
        for file in unread {
            self.unread.insert(file.path.clone());
            if file.criteria.is_none() {
                self.opaque.insert(file.path.clone());
            }
            for name in &file.names {
                let files = self.unread_names.entry(name.clone()).or_default();
                files.insert(file.path.clone());
            }
            let every = || BTreeSet::from([EVERY.to_owned()]);
            for criterion in file.criteria.clone().unwrap_or_else(every) {
                let files = self.partial.entry(criterion).or_default();
                files.insert(file.path.clone());
            }
        }
    }

    /// The files of a test: the one that its result names if the test is there,
    /// else each file that holds a test of its name.
    #[implements("FR-296-AC-1")]
    pub(crate) fn test_files<'a>(
        &'a self,
        test: &SymbolId,
        named: Option<&str>,
    ) -> impl Iterator<Item = &'a str> {
        let files = self.tests.get(test.as_str());
        let named = named.map(|path| self.file_of(test.as_str(), path));
        let own = files.and_then(|files| files.get_key_value(named?.as_ref()));
        let own = own.map(|(file, _)| file);
        let others = files.filter(|_| own.is_none());
        let others = others.into_iter().flat_map(BTreeMap::keys);
        own.into_iter().chain(others).map(String::as_str)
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
    /// While a stored file is unread, the other stored files decide instead of the name.
    #[implements("FR-030-AC-46", "FR-030-AC-58", "FR-030-AC-64")]
    fn locate(&self, criterion: &str, test: &str, own: &Own<'_>, stored: &BTreeSet<String>) -> Now {
        let paths = own.named_files();
        let holds = |places: &Places, wanted: Option<&BTreeSet<String>>| {
            places.get(test).is_some_and(|files| {
                wanted.is_none_or(|wanted| wanted.iter().any(|it| files.contains_key(it)))
            })
        };
        let carriers = self.carriers.get(criterion);
        let is_stored_unread = !stored.is_disjoint(&self.unread);
        // The files that decide, or `None` when the name does.
        let mut deciding = paths.filter(|_| holds(&self.tests, paths));
        if deciding.is_none() {
            let unread = paths.map(|paths| paths.intersection(&self.unread));
            let mut unread = unread.into_iter().flatten().peekable();
            let is_named_unread = unread.peek().is_some();
            let is_left = is_stored_unread && !holds(&self.tests, Some(stored));
            if is_left || !unread.all(|file| stored.contains(file)) {
                return Now::Hidden;
            }
            if is_named_unread || (is_stored_unread && !own.without.is_empty()) {
                let is_tagged = carriers.is_some_and(|it| holds(it, Some(stored)));
                return if is_tagged {
                    Now::Hidden
                } else {
                    Now::HiddenUntagged
                };
            }
            deciding = is_stored_unread.then_some(stored);
        }
        if carriers.is_some_and(|carriers| holds(carriers, deciding)) {
            Now::Tagged
        } else if !self.is_walked {
            Now::NotTagged
        } else if holds(&self.tests, deciding) && !own.is_gone {
            Now::Untagged
        } else if is_stored_unread {
            Now::Hidden
        } else {
            Now::Gone
        }
    }

    /// The files that hold a test of the name.
    fn files_with(&self, test: &str) -> impl Iterator<Item = &String> {
        self.tests.get(test).into_iter().flat_map(BTreeMap::keys)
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
        let results: Vec<_> = entries.iter().filter(|it| it.symbol == *test).collect();
        let StoredTest { origin, files } = before;
        let own = self.own(criterion, test.as_str(), &results, &files, origin);
        let now = self.locate(criterion, test.as_str(), &own, &files);
        if is_replay {
            let origin = origin.or((now == Now::Tagged).then_some(Tagged));
            return StoredTest { origin, files };
        }
        let origin = match (now, origin) {
            (Now::Tagged, _) | (Now::Untagged, Some(Tagged | LostTagged)) => Some(Tagged),
            (Now::Untagged, _) => Some(Untagged),
            (Now::NotTagged, _) | (Now::Hidden | Now::HiddenUntagged, Some(Tagged | Untagged)) => {
                origin
            }
            _ if !self.is_complete(criterion) => origin,
            (_, Some(Tagged | LostTagged)) => Some(LostTagged),
            (_, Some(Untagged | Lost)) => Some(Lost),
            _ if self.carriers.contains_key(criterion) => Some(AbsentCriterionTagged),
            _ => Some(Absent),
        };
        let mut held: BTreeSet<String> = self.files_with(test.as_str()).cloned().collect();
        if matches!(now, Now::Hidden | Now::HiddenUntagged) || own.is_gone {
            held.clear();
        }
        let carriers = self.carriers.get(criterion);
        let carriers = carriers.and_then(|it| it.get(test.as_str()));
        held = own.files_to_store(held, carriers);
        let files = match origin {
            Some(Tagged | Untagged) if held.is_empty() => files,
            _ => {
                held.extend(files.into_iter().filter(|file| is_open_mark(file)));
                held
            }
        };
        StoredTest { origin, files }
    }

    /// Whether the source marks a test bound at this recording as skipped, or `None`
    /// when the test is not found. `was` is what the store holds for the test.
    #[implements("FR-030-AC-71")]
    pub(crate) fn skip_mark(
        &self,
        criterion: &str,
        test: &SymbolId,
        entries: &[RunEntry],
        was: &StoredTest,
    ) -> Option<bool> {
        let results: Vec<_> = entries.iter().filter(|it| it.symbol == *test).collect();
        let own = self.own(criterion, test.as_str(), &results, &was.files, was.origin);
        let now = self.locate(criterion, test.as_str(), &own, &was.files);
        if matches!(now, Now::Hidden | Now::HiddenUntagged) {
            return None;
        }
        let paths = own.named_files().into_iter().flatten().map(String::as_str);
        let marks = &self.marks;
        marks.is_marked(criterion, test.as_str(), paths, &was.files)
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
        let files = |places: &Places| -> BTreeSet<String> {
            let files = places.get(test.as_str()).into_iter();
            files.flat_map(BTreeMap::keys).cloned().collect()
        };
        let mut held = files(&self.tests);
        held.extend(self.unread.iter().cloned());
        let named = |run: &RunRecord, stored: &BTreeSet<String>, origin| {
            let results = run.entries.iter().filter(|it| it.symbol == *test);
            let results: Vec<_> = results.collect();
            let own = self.own(criterion, test.as_str(), &results, stored, origin);
            own.named_files().cloned()
        };
        let here = named(run, &BTreeSet::new(), None).unwrap_or_default();
        let is_another_test = |binding: &Binding| {
            let other = newest.iter().find(|run| run.suite == binding.suite);
            let there = other.and_then(|run| {
                let files = binding.files.get(test).cloned().unwrap_or_default();
                let origin = binding.origins.get(test).copied();
                named(run, &files, origin)
            });
            let carriers = self.carriers.get(criterion);
            let there = there.or_else(|| carriers.map(files)).unwrap_or_default();
            !here.is_disjoint(&held) && !there.is_disjoint(&held) && here.is_disjoint(&there)
        };
        let is_named = |it: &&Binding| it.obligation.as_str() == criterion;
        let mut before = StoredTest::default();
        for binding in stored.iter().filter(is_named) {
            let origin = binding.origins.get(test).copied();
            let is_known = origin >= Some(SymbolOrigin::Untagged) && !is_another_test(binding);
            if binding.suite == run.suite || is_known {
                before.origin = before.origin.max(origin);
                let files = binding.files.get(test).into_iter().flatten();
                let is_kept = |file: &&String| binding.suite == run.suite || !is_open_mark(file);
                before.files.extend(files.filter(is_kept).cloned());
            }
        }
        before
    }

    /// Why a test does not count, or `None` when it does.
    #[implements("FR-030-AC-46", "FR-030-AC-58")]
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
            (Some(Tagged), Now::Untagged | Now::NotTagged | Now::HiddenUntagged) => {
                Some(UnbackedReason::TagRemoved)
            }
            (Some(AbsentCriterionTagged), _) if self.carriers.contains_key(criterion) => None,
            (None, Now::Untagged) => Some(UnbackedReason::OriginNotRecorded),
            (Some(Tagged), Now::Hidden) | (Some(Untagged), Now::Hidden | Now::HiddenUntagged) => {
                Some(UnbackedReason::SourceUnreadable)
            }
            (_, Now::Untagged | Now::Gone | Now::Hidden | Now::HiddenUntagged)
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

/// A criterion whose results all come from tests that do not carry its tag, while the
/// tests that do carry it have no result.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct OtherTests {
    /// The criterion.
    pub criterion: String,
    /// The tests whose results name the criterion.
    pub counted: BTreeSet<String>,
    /// The tests that carry its tag and are in no newest run.
    pub not_run: BTreeSet<String>,
    /// The tests that carry its tag and were only skipped in the newest runs.
    pub skipped: BTreeSet<String>,
}

/// The criteria of `counted` that only the results of other tests back, because
/// the tests that carry the tag have no result, or only the one that they were
/// skipped.
///
/// A result may name its criterion itself, so the binding counts. A test that the
/// source does not hold is left out: its name there can be another one.
#[implements("FR-032-AC-69", "FR-032-AC-70")]
#[must_use]
pub fn backed_by_other_tests(
    counted: &[Binding],
    runs: &[RunRecord],
    source: &SourceState,
) -> Vec<OtherTests> {
    let entries = || runs.iter().flat_map(|run| &run.entries);
    let has_result: BTreeSet<&str> = entries().map(|entry| entry.symbol.as_str()).collect();
    let ran: BTreeSet<&str> = entries()
        .filter(|entry| entry.outcome != Outcome::Skip)
        .map(|entry| entry.symbol.as_str())
        .collect();
    let mut tests: BTreeMap<&str, BTreeMap<&str, Option<SymbolOrigin>>> = BTreeMap::new();
    for binding in counted {
        let of_criterion = tests.entry(binding.obligation.as_str()).or_default();
        for symbol in &binding.symbols {
            // A skip is no result that could back anything.
            if ran.contains(symbol.as_str()) || !has_result.contains(symbol.as_str()) {
                of_criterion.insert(symbol.as_str(), binding.origins.get(symbol).copied());
            }
        }
    }
    tests
        .into_iter()
        .filter_map(|(criterion, tests)| {
            let carriers = source.carriers.get(criterion)?;
            let is_other = |origin: &Option<SymbolOrigin>| *origin == Some(SymbolOrigin::Untagged);
            let is_backed_by_others = !carriers.is_empty()
                && !tests.is_empty()
                && tests.values().all(is_other)
                && !carriers.keys().any(|test| ran.contains(test.as_str()));
            is_backed_by_others.then(|| {
                let (skipped, not_run) = (carriers.keys().cloned())
                    .partition(|test: &String| has_result.contains(test.as_str()));
                OtherTests {
                    criterion: criterion.to_owned(),
                    counted: tests.into_keys().map(str::to_owned).collect(),
                    not_run,
                    skipped,
                }
            })
        })
        .collect()
}

/// A criterion with a result of one test that carries its tag, while another test
/// with the tag was only skipped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkippedBeside {
    /// The criterion.
    pub criterion: String,
    /// The tests with the tag and a result.
    pub ran: BTreeSet<String>,
    /// The tests with the tag that were only skipped in the newest runs.
    pub skipped: BTreeSet<String>,
}

/// The criteria of `counted` for which one tagged test has a result and another
/// one was only skipped, so that the audit rests on a part of the tests.
#[implements("FR-032-AC-71")]
#[must_use]
pub fn skipped_beside_a_result(
    counted: &[Binding],
    runs: &[RunRecord],
    source: &SourceState,
) -> Vec<SkippedBeside> {
    let mut has_run: BTreeMap<&str, bool> = BTreeMap::new();
    for entry in runs.iter().flat_map(|run| &run.entries) {
        *has_run.entry(entry.symbol.as_str()).or_default() |= entry.outcome != Outcome::Skip;
    }
    let criteria: BTreeSet<&str> = counted
        .iter()
        .map(|binding| binding.obligation.as_str())
        .collect();
    criteria
        .into_iter()
        .filter_map(|criterion| {
            let carriers = source.carriers.get(criterion)?;
            let with = |state: bool| -> BTreeSet<String> {
                let tests = carriers
                    .keys()
                    .filter(|test| has_run.get(test.as_str()) == Some(&state));
                tests.cloned().collect()
            };
            let (ran, skipped) = (with(true), with(false));
            (!ran.is_empty() && !skipped.is_empty()).then(|| SkippedBeside {
                criterion: criterion.to_owned(),
                ran,
                skipped,
            })
        })
        .collect()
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
    judge(bindings, runs, source, |_| false, true)
}

/// The bindings to store: those of [`count`], where a listed test for which `is_kept`
/// holds also stays, with the files as they are stored.
pub(crate) fn count_keeping(
    bindings: Vec<Binding>,
    runs: &[RunRecord],
    source: &SourceState,
    is_kept: impl Fn(&UnbackedTest) -> bool,
) -> Vec<Binding> {
    judge(bindings, runs, source, is_kept, false).bindings
}

/// `is_for_reader` says that the files of each counted test become those by which
/// [`Binding::holds`] knows its results, where the stored ones do not tell.
fn judge(
    bindings: Vec<Binding>,
    runs: &[RunRecord],
    source: &SourceState,
    is_kept: impl Fn(&UnbackedTest) -> bool,
    is_for_reader: bool,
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
        let mut read = BTreeMap::new();
        binding.symbols.retain(|symbol| {
            let results = results.get(symbol).map_or(&[][..], Vec::as_slice);
            let stored = files.get(symbol);
            let files = stored.unwrap_or(&no_file);
            let origin = origins.get(symbol).copied();
            let own = source.own(criterion, symbol.as_str(), results, files, origin);
            if let Some(files) = own.files_to_read(stored).filter(|_| is_for_reader) {
                read.insert(symbol.clone(), files);
            }
            let now = source.locate(criterion, symbol.as_str(), &own, files);
            let reason = source.unbacked(criterion, origin, now);
            let reason = reason.or(own.is_open().then_some(UnbackedReason::SeveralTests));
            let reason = reason.or_else(|| {
                let paths = own.named_files().into_iter().flatten().map(String::as_str);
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
            let failed = own.has_failed();
            let is_unread = reason == UnbackedReason::SourceUnreadable;
            let named = files.iter().chain(own.named_files().into_iter().flatten());
            let named = named.map(String::as_str);
            let unread = is_unread.then(|| source.unread_files(criterion, named));
            let unread = unread.unwrap_or_default();
            let test = UnbackedTest {
                obligation: criterion.to_owned(),
                suite: suite.to_owned(),
                symbol: symbol.as_str().to_owned(),
                reason,
                failed,
                skipped: own.is_skipped(),
                unread,
                candidates: if reason == UnbackedReason::SeveralTests {
                    source.candidates(symbol.as_str())
                } else {
                    String::new()
                },
            };
            let stays = failed || is_kept(&test);
            counted.unbacked.push(test);
            stays
        });
        binding.files.extend(read);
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

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]
mod tests {
    use super::{Files, OtherTests, Places, SourceState, backed_by_other_tests};
    use crate::types::{Binding, RunRecord};

    /// A tagged test that ran has a result, also where the count took it away.
    #[test]
    #[ix_trace_rs::trace("FR-032-AC-69")]
    fn a_tagged_test_with_a_result_is_not_called_one_without() {
        let binding: Binding = serde_json::from_str(
            r#"{"obligation":"FR-001-AC-1","suite":"SUITE-1","symbols":["other"],"origins":{"other":"untagged"}}"#,
        )
        .unwrap();
        let mut source = SourceState::default();
        let works = Places::from([("works".to_owned(), Files::default())]);
        source.carriers.insert("FR-001-AC-1".to_owned(), works);
        let run = |tests: &[&str]| -> RunRecord {
            let entries: Vec<_> = (tests.iter())
                .map(|test| serde_json::json!({"symbol": test, "outcome": "pass", "traceIds": []}))
                .collect();
            serde_json::from_value(serde_json::json!({"schemaVersion": 1, "suite": "SUITE-1",
                "tool": "runner 1", "timestamp": "2026-08-17T00:00:00Z", "entries": entries}))
            .unwrap()
        };
        let ask =
            |tests| backed_by_other_tests(std::slice::from_ref(&binding), &[run(tests)], &source);
        let named = OtherTests {
            criterion: "FR-001-AC-1".to_owned(),
            counted: ["other".to_owned()].into(),
            not_run: ["works".to_owned()].into(),
            skipped: [].into(),
        };
        assert_eq!(ask(&["other"]), [named]);
        assert_eq!(ask(&["other", "works"]), []);
    }
}
