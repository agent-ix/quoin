// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Which result of a run belongs to a bound test (FR-030-AC-57).
//!
//! A test is its name and its file. Two tests can have one name, so a result is
//! compared with the files that hold the name now and with those stored for the
//! test. A result that does not say which test ran never makes a criterion healthy.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;
use quoin_finding_types::first_files;

use crate::marks::{id_mark, is_open_mark, open_mark};
use crate::origin::{Files, SourceState};
use crate::source::{is_absolute, normal, path_below};
use crate::types::{Outcome, RunEntry, SymbolOrigin};

/// The results of one bound test in one run.
#[derive(Debug, Default)]
pub(crate) struct Own<'r> {
    /// Each result that is or can be the test's, and whether that is open.
    results: Vec<(&'r RunEntry, bool)>,
    /// The files whose results are the test's.
    files: BTreeSet<String>,
    /// The stored files that still hold the test when the run has no result of it.
    kept: BTreeSet<String>,
    /// The files of the test in which it failed.
    failing: BTreeSet<String>,
    /// Whether a result that is clearly the test's names no file.
    has_nameless: bool,
    /// For a reader, the paths whose passes and skips are the test's only when they state
    /// the criterion, and the ids that do so.
    marks: BTreeSet<String>,
    /// Whether a result of the name belongs to another test.
    has_other: bool,
    /// The files that the results name and that were read and hold no test of the name,
    /// although another file does.
    pub(crate) without: BTreeSet<String>,
    /// Whether no file of the test holds it any more, and it did not move.
    pub(crate) is_gone: bool,
}

/// In front of a path: the folder of the file is not known (FR-033-AC-22).
pub(crate) const ANY_FOLDER: &str = "**/";

/// Whether the text of `path` can name files of several folders: a module whose folder
/// the report does not tell, or an absolute path that resolved to no file.
#[implements("FR-032-AC-25")]
#[must_use]
pub fn is_unclear_path(path: &str) -> bool {
    path.starts_with(ANY_FOLDER) || is_absolute(path)
}

/// A result, the file that it names, unless that is unclear, and whether it states the
/// criterion.
type Named<'r> = (&'r RunEntry, Option<String>, bool);

/// Whether a result without a trace id is that of a test with the criterion's tag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Claim {
    Own,
    /// Several tests of the name can have given it.
    Open,
    None,
}

const fn is_failure(outcome: Outcome) -> bool {
    matches!(outcome, Outcome::Fail | Outcome::Error)
}

impl Own<'_> {
    /// The files that say where the test is now, or `None` when only the name does.
    pub(crate) fn named_files(&self) -> Option<&BTreeSet<String>> {
        let files = if self.files.is_empty() {
            &self.kept
        } else {
            &self.files
        };
        (!self.has_nameless && !files.is_empty()).then_some(files)
    }

    /// Those of the files in `held`, which hold a test of the name now, to store for the
    /// test. `carriers` are those in which it carries the criterion.
    ///
    /// A result that names no file is one of a test with the tag, when there is one.
    #[implements("FR-030-AC-47")]
    pub(crate) fn files_to_store(
        &self,
        held: BTreeSet<String>,
        carriers: Option<&Files>,
    ) -> BTreeSet<String> {
        let named = self.files.union(&self.failing);
        let mut files: BTreeSet<String> = named.filter(|it| held.contains(*it)).cloned().collect();
        if files.is_empty() || self.has_nameless {
            let is_tagged = |file: &&String| carriers.is_some_and(|it| it.contains_key(*file));
            let tagged: BTreeSet<String> = held.iter().filter(is_tagged).cloned().collect();
            files.extend(if tagged.is_empty() { held } else { tagged });
        }
        files
    }

    fn has(&self, is_wanted: impl Fn(Outcome, bool) -> bool) -> bool {
        let mut results = self.results.iter();
        results.any(|(entry, is_open)| is_wanted(entry.outcome, *is_open))
    }

    pub(crate) fn has_failed(&self) -> bool {
        self.has(|outcome, _| is_failure(outcome))
    }

    pub(crate) fn is_skipped(&self) -> bool {
        !self.results.is_empty() && !self.has(|outcome, _| outcome != Outcome::Skip)
    }

    /// Whether only results that are open decide what became of the test.
    pub(crate) fn is_open(&self) -> bool {
        if self.has_failed() {
            return !self.has(|outcome, is_open| is_failure(outcome) && !is_open);
        }
        let passed = |wanted| self.has(|outcome, open| outcome == Outcome::Pass && open == wanted);
        passed(true) && !passed(false)
    }

    /// The marks to store for the passes and skips that are open.
    pub(crate) fn open_marks(&self) -> impl Iterator<Item = String> {
        let open = self.results.iter().filter(|(_, is_open)| *is_open);
        let open = open.filter(|(entry, _)| !is_failure(entry.outcome));
        open.map(|(entry, _)| open_mark(entry.path.as_deref()))
    }

    /// The files that a reader compares the results with, or `None` when those of the
    /// binding, `stored`, already tell which results are the test's.
    pub(crate) fn files_to_read(
        &self,
        stored: Option<&BTreeSet<String>>,
    ) -> Option<BTreeSet<String>> {
        let paths = self.results.iter().map(|(entry, _)| entry.path.as_deref());
        let named: BTreeSet<Option<&str>> = paths.collect();
        let mut files = named.iter().flatten();
        let is_told = stored.is_none_or(|stored| files.all(|path| stored.contains(*path)));
        if is_told && !self.has_other && self.marks.is_empty() && named.len() < 2 {
            return None;
        }
        let files = named.into_iter().flatten().map(str::to_owned);
        Some(files.chain(self.marks.iter().cloned()).collect())
    }
}

/// Where the test of a recorded failure is now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailedTest {
    /// Still where the result named it, or nobody can tell.
    Held,
    /// Not in the file that the result named; a test of the name is in another one.
    Left,
    /// No file holds a test of the name.
    Gone,
}

impl SourceState {
    /// The file of the repository that a result of `test` means by `path`, or `path`.
    #[implements("FR-030-AC-59", "FR-030-AC-65")]
    pub(crate) fn file_of<'a>(&'a self, test: &str, path: &'a str) -> Cow<'a, str> {
        let held = self.tests.get(test);
        if held.is_some_and(|held| held.contains_key(path)) {
            return Cow::Borrowed(path);
        }
        let written = path.strip_prefix("file://").unwrap_or(path);
        let written = written.replace('\\', "/");
        let Some(plain) = normal(&written) else {
            return Cow::Borrowed(path);
        };
        if !is_absolute(&written) {
            let is_sure = !climbs(&written) || held.is_some_and(|it| it.contains_key(&plain));
            return if is_sure {
                Cow::Owned(plain)
            } else {
                Cow::Borrowed(path)
            };
        }
        let written = if written.starts_with('/') {
            format!("/{plain}")
        } else {
            plain
        };
        if let Some(inside) = path_below(self.roots.iter(), &written) {
            return Cow::Owned(inside);
        }
        let held = held.into_iter().flat_map(BTreeMap::keys);
        let mut fitting = held.filter(|file| ends_with_path(&written, file));
        match (fitting.next(), fitting.next(), self.longest_file(&written)) {
            // A longer path of the repository fits as well.
            (Some(only), None, Some(file)) if file.len() > only.len() => Cow::Borrowed(path),
            (Some(only), None, _) => Cow::Borrowed(only),
            (None, _, Some(file)) => Cow::Owned(file),
            _ => Cow::Borrowed(path),
        }
    }

    /// Whether the repository has this file.
    pub(crate) fn has_file(&self, file: &str) -> bool {
        let root = self.roots.first().filter(|_| !is_absolute(file));
        !climbs(file) && root.is_some_and(|root| root.join(file).is_file())
    }

    /// The longest path of a file of the repository that the absolute `path` ends with.
    fn longest_file(&self, path: &str) -> Option<String> {
        let ends = path.match_indices('/').map(|(at, _)| at + 1);
        let mut ends = ends.filter_map(|at| path.get(at..));
        ends.find(|end| !end.is_empty() && self.has_file(end))
            .map(str::to_owned)
    }

    /// Whether `file` was read and holds no test of the name, although others do: a
    /// result that names it is that of a test which Quire does not list.
    #[implements("FR-030-AC-66")]
    fn is_of_another(&self, test: &str, file: &str) -> bool {
        let held = self.tests.get(test);
        held.is_some_and(|held| !held.contains_key(file))
            && !self.unread.contains(file)
            && self.has_file(file)
    }

    /// Whether several files fit `file`, which stands for a path of a result.
    fn is_unclear(&self, file: &str) -> bool {
        file.starts_with(ANY_FOLDER) || (is_absolute(file) && self.longest_file(file).is_some())
    }

    /// The repository path of the file that `entry` names.
    #[must_use]
    pub fn path_of(&self, entry: &RunEntry) -> Option<String> {
        let path = entry.path.as_deref()?;
        Some(self.file_of(entry.symbol.as_str(), path).into_owned())
    }

    /// State on each result whose test this source holds, in the file that it names,
    /// the criteria whose tag the test carries. An unclear path names no file.
    #[implements("FR-030-AC-68")]
    pub(crate) fn mark_found(&self, entries: &mut [RunEntry]) {
        for entry in entries {
            let test = entry.symbol.as_str();
            let path = self.path_of(entry).filter(|path| !self.is_unclear(path));
            let holds = |files: &Files| {
                path.as_ref()
                    .is_none_or(|path| files.contains_key(path.as_str()))
            };
            if !self.is_walked || !self.tests.get(test).is_some_and(holds) {
                continue;
            }
            let tagged = self
                .carriers
                .iter()
                .filter(|(_, carriers)| carriers.get(test).is_some_and(holds));
            entry.found_in_source = Some(tagged.map(|(id, _)| id.clone()).collect());
        }
    }

    /// Where the test of a failure is now, `path` being its file in the repository.
    /// While a file cannot be read, the test counts as held. An unclear path names no
    /// file, so no test has left it.
    #[implements("FR-032-AC-61")]
    #[must_use]
    pub fn failed_test(&self, test: &str, path: Option<&str>) -> FailedTest {
        if !self.unread.is_empty() {
            return FailedTest::Held;
        }
        let files = self.tests.get(test);
        match path.filter(|path| !self.is_unclear(path)) {
            _ if files.is_none() => FailedTest::Gone,
            Some(path) if !files.is_some_and(|files| files.contains_key(path)) => FailedTest::Left,
            _ => FailedTest::Held,
        }
    }

    /// Whether the result names the criterion or a test case of its row.
    fn states(&self, criterion: &str, entry: &RunEntry) -> bool {
        let cases = self.cases.get(criterion);
        let mut ids = entry.trace_ids.iter().flatten();
        ids.any(|id| id == criterion || cases.is_some_and(|cases| cases.contains(id)))
    }

    /// The marks to store for the passes and skips in `results` that do not state the
    /// criterion.
    #[implements("FR-030-AC-57")]
    pub(crate) fn silent_marks(
        &self,
        criterion: &str,
        results: &[&RunEntry],
    ) -> impl Iterator<Item = String> {
        let silent = results.iter().filter(|it| !self.states(criterion, it));
        let silent = silent.filter(|it| !is_failure(it.outcome));
        silent.map(|it| open_mark(it.path.as_deref()))
    }

    /// The unread files that may hold a test of the name.
    pub(crate) fn unread_with<'a>(&'a self, test: &str) -> impl Iterator<Item = &'a String> {
        let named = self.unread_names.get(test).into_iter().flatten();
        named.chain(&self.opaque)
    }

    fn is_maybe_elsewhere(&self, test: &str) -> bool {
        self.unread_with(test).next().is_some()
    }

    /// Whether every test of the name is in one file and carries the criterion.
    fn is_one_file(held: &Files, carriers: Option<&Files>) -> bool {
        held.len() == 1 && carriers == Some(held)
    }

    /// The files that hold, or may hold, a test of the name, for a reader.
    #[must_use]
    pub fn candidates(&self, test: &str) -> String {
        let held = self.tests.get(test).into_iter().flat_map(BTreeMap::keys);
        let unread = self.unread_with(test).filter(|file| !file.is_empty());
        let unread = unread.map(|file| format!("{file} (unread)"));
        let all: BTreeSet<String> = held.cloned().chain(unread).collect();
        first_files(all.iter().map(String::as_str))
    }

    /// Whether `entry`, which states no criterion, is a result of a test with the tag of
    /// `criterion`.
    #[implements("FR-030-AC-18", "FR-030-AC-62")]
    pub(crate) fn claim(&self, criterion: &str, entry: &RunEntry) -> Claim {
        let test = entry.symbol.as_str();
        let carriers = self.carriers.get(criterion).and_then(|it| it.get(test));
        let (Some(carriers), Some(held)) = (carriers, self.tests.get(test)) else {
            return Claim::None;
        };
        let count: usize = held.values().map(BTreeSet::len).sum();
        let Some(path) = entry.path.as_deref() else {
            let is_known = self.is_walked && !self.is_maybe_elsewhere(test);
            let is_only = count == 1 || Self::is_one_file(held, Some(carriers));
            return if is_known && is_only {
                Claim::Own
            } else {
                Claim::Open
            };
        };
        let file = self.file_of(test, path);
        if self.is_unclear(&file) {
            return Claim::Open;
        }
        match (held.get(&*file), carriers.get(&*file)) {
            (Some(all), Some(tagged)) if all.len() == tagged.len() => Claim::Own,
            (Some(_), Some(_)) => Claim::Open,
            (None, _) if self.is_of_another(test, &file) => Claim::None,
            (None, _) if count > 1 => Claim::Open,
            _ => Claim::None,
        }
    }

    /// The criteria whose tag the test of `entry` may carry, when the result does not
    /// say which test of the name ran.
    pub fn open_criteria<'a>(&'a self, entry: &'a RunEntry) -> impl Iterator<Item = &'a str> {
        let carried = self.criteria.get(entry.symbol.as_str());
        let all = carried.into_iter().flatten().map(String::as_str);
        all.filter(|criterion| {
            !self.states(criterion, entry) && self.claim(criterion, entry) == Claim::Open
        })
    }

    /// What the files and the results of `test` tell. The three sets are those of
    /// [`Sight`].
    fn sight<'a>(
        &'a self,
        test: &str,
        (held, carriers, stored): (&'a Files, &'a Files, &'a BTreeSet<String>),
        named: &[Named<'_>],
    ) -> Sight<'a> {
        let files = |is_wanted: &dyn Fn(&String, bool) -> bool| -> BTreeSet<String> {
            let named = named.iter();
            let files = named.filter_map(|(_, file, states)| Some((file.as_ref()?, *states)));
            files
                .filter(|(file, states)| is_wanted(file, *states))
                .map(|(file, _)| file.clone())
                .collect()
        };
        let paths = files(&|_, _| true);
        Sight {
            held,
            carriers,
            stored,
            stated: files(&|_, states| states),
            is_stated: named.iter().any(|(.., states)| *states),
            of_another: files(&|file, _| self.is_of_another(test, file)),
            paths,
        }
    }

    /// Whether a result of `test` without a path can be that of another test.
    fn is_nameless_shared(&self, test: &str, held: &Files, carriers: &Files) -> bool {
        let count: usize = held.values().map(BTreeSet::len).sum();
        !held.is_empty()
            && (self.is_maybe_elsewhere(test)
                || (count > 1 && !Self::is_one_file(held, Some(carriers))))
    }

    /// The results in `named`, all of the test's name, that belong to the bound test.
    ///
    /// `stored` and `origin` are what the store holds for the test.
    #[implements("FR-030-AC-57", "FR-030-AC-61", "FR-030-AC-63")]
    pub(crate) fn own<'r>(
        &self,
        criterion: &str,
        test: &str,
        named: &[&'r RunEntry],
        stored: &BTreeSet<String>,
        origin: Option<SymbolOrigin>,
    ) -> Own<'r> {
        let nowhere = Files::new();
        let held = self.tests.get(test).unwrap_or(&nowhere);
        let carriers = self.carriers.get(criterion).and_then(|it| it.get(test));
        let carriers = carriers.unwrap_or(&nowhere);
        let (marks, stored): (BTreeSet<String>, BTreeSet<String>) =
            stored.iter().cloned().partition(|file| is_open_mark(file));
        let stored = &stored;
        let file = |entry: &&'r RunEntry| {
            let file = self.file_of(test, entry.path.as_deref()?);
            (!self.is_unclear(&file)).then(|| file.into_owned())
        };
        let named: Vec<Named<'r>> = named
            .iter()
            .map(|entry| (*entry, file(entry), self.states(criterion, entry)))
            .collect();
        let sight = self.sight(test, (held, carriers, stored), &named);
        let place = sight.place(origin);
        let is_unlisted = held.is_empty() && (sight.is_stated || is_mixed(&named));
        let is_unread = !stored.is_disjoint(&self.unread);
        let mut own = Own {
            is_gone: !is_unread && sight.is_gone(&named),
            without: sight.of_another.clone(),
            ..Own::default()
        };
        for (entry, file, states) in &named {
            let is_failure = is_failure(entry.outcome);
            let is_stored = file.as_ref().is_some_and(|file| stored.contains(file));
            if own.is_gone && !states && !is_stored {
                own.has_other = true;
                continue;
            }
            // Whether a result here that states nothing can be another test's.
            let mark = open_mark(entry.path.as_deref());
            let mut is_shared = is_unlisted || marks.contains(&mark);
            let is_open = if let Some(file) = file {
                let is_counted = stored.contains(file) || carriers.contains_key(file);
                let is_kept = is_failure && is_counted;
                let is_place = place.files.contains(file);
                if !is_place && !is_kept {
                    own.has_other = true;
                    continue;
                }
                // The next recording has to know this file as one of the test.
                if is_kept {
                    own.failing.insert(file.clone());
                }
                is_shared |= !is_place || place.is_open || sight.is_shared(file);
                // Only another result brought this path in.
                is_shared |= !held.contains_key(file) && !is_stored && place.is_stated;
                !states && !is_kept && is_shared
            } else {
                is_shared |= entry.path.is_some();
                is_shared |= self.is_nameless_shared(test, held, carriers);
                !states && is_shared
            };
            if is_shared && !states {
                own.marks.insert(mark);
            }
            own.has_nameless |= file.is_none() && !is_open;
            own.results.push((entry, is_open));
        }
        own.files = place.files;
        own.kept = place.kept;
        if own.is_gone {
            own.files.retain(|file| stored.contains(file));
        }
        if !own.marks.is_empty() {
            let cases = self.cases.get(criterion).into_iter().flatten();
            own.marks.extend(cases.map(|case| id_mark(case)));
        }
        own
    }
}

/// Whether `path` is `end`, or ends with it at a folder boundary.
pub(crate) fn ends_with_path(path: &str, end: &str) -> bool {
    let before = path.strip_suffix(end);
    before.is_some_and(|before| before.is_empty() || before.ends_with('/'))
}

/// Whether the path leaves a folder that it entered, or the one it starts in.
pub(crate) fn climbs(path: &str) -> bool {
    path.split('/').any(|segment| segment == "..")
}

/// Whether some of the results that do not state the criterion passed and some were
/// skipped, and they are not one test in several configurations.
fn is_mixed(named: &[Named<'_>]) -> bool {
    let unstated: Vec<&RunEntry> = named
        .iter()
        .filter(|(.., states)| !states)
        .map(|(entry, ..)| *entry)
        .collect();
    let has = |outcome| unstated.iter().any(|entry| entry.outcome == outcome);
    let configs = unstated.iter().map(|entry| entry.config.as_ref());
    let configs: Option<BTreeSet<_>> = configs.collect();
    let is_one_test = configs.is_some_and(|configs| configs.len() == unstated.len());
    has(Outcome::Pass) && has(Outcome::Skip) && !is_one_test
}

/// What is known about the files of a test and of its results.
struct Sight<'a> {
    /// The files that hold the name now, and those in which it carries the criterion.
    held: &'a Files,
    carriers: &'a Files,
    stored: &'a BTreeSet<String>,
    /// The files that the results name, and those of the results that state the
    /// criterion.
    paths: BTreeSet<String>,
    stated: BTreeSet<String>,
    is_stated: bool,
    /// The files that the results name and that are another test's.
    of_another: BTreeSet<String>,
}

/// The files whose results are the bound test's.
#[derive(Default)]
struct Place {
    files: BTreeSet<String>,
    /// Whether a result of these files can be that of another test.
    is_open: bool,
    /// Whether these are files that the results name, in which the test carries the tag
    /// or a result states the criterion.
    is_stated: bool,
    /// The files that still hold the test when the run has no result of it.
    kept: BTreeSet<String>,
}

impl Sight<'_> {
    /// Whether the file holds several tests of the name and not each has the tag.
    fn is_shared(&self, file: &str) -> bool {
        let (all, tagged) = (self.held.get(file), self.carriers.get(file));
        all.is_some_and(|all| all.len() > 1 && tagged.is_none_or(|it| it.len() < all.len()))
    }

    /// How many tests have the name now.
    fn count(&self) -> usize {
        self.held.values().map(BTreeSet::len).sum()
    }

    /// Whether no test of the name was read in one of `files`, unread ones included, so
    /// that it can be the old file of each of several tests, also of two in one file.
    #[implements("FR-030-AC-57")]
    fn is_old_file_of_several(&self, files: &BTreeSet<String>) -> bool {
        let is_old = |file: &String| !self.held.contains_key(file);
        self.count() > 1 && files.iter().any(is_old)
    }

    /// Whether no stored file holds the test any more and it did not move: no result is
    /// known to be its own, or each file that holds the name now has a result of its own
    /// test beside it. A name that no file holds has no other test.
    #[implements("FR-030-AC-64")]
    fn is_gone(&self, named: &[Named<'_>]) -> bool {
        let is_left = self.stored.iter().any(|file| self.held.contains_key(file));
        if self.stored.is_empty() || is_left || self.held.is_empty() || !self.carriers.is_empty() {
            return false;
        }
        let is_stored = |file: Option<&String>| file.is_some_and(|it| self.stored.contains(it));
        let is_own = |(_, file, states): &Named<'_>| *states || is_stored(file.as_ref());
        let others = named.iter().filter(|it| !is_own(it));
        let others: BTreeSet<&String> = others.filter_map(|(_, file, _)| file.as_ref()).collect();
        !named.iter().any(is_own) || self.held.keys().all(|file| others.contains(file))
    }

    fn place(&self, origin: Option<SymbolOrigin>) -> Place {
        let paths = self.paths.iter();
        let tagged = paths.filter(|path| self.carriers.contains_key(*path));
        let files: BTreeSet<String> = tagged.chain(&self.stated).cloned().collect();
        if !files.is_empty() {
            return Place {
                files,
                is_stated: true,
                ..Place::default()
            };
        }
        let is_held = |path: &&String| self.held.contains_key(*path);
        let gone = |files: &BTreeSet<String>| -> BTreeSet<String> {
            files.iter().filter(|it| !is_held(it)).cloned().collect()
        };
        let has_tagged_home = self.stored.iter().any(|it| self.carriers.contains_key(it));
        let again: BTreeSet<String> = self.paths.intersection(self.stored).cloned().collect();
        if !has_tagged_home && !again.is_empty() {
            let left = gone(&again);
            let is_moved = !self.carriers.is_empty()
                && !left.is_empty()
                && origin != Some(SymbolOrigin::Untagged);
            if is_moved {
                return Place {
                    is_open: left.len() > 1,
                    files: left,
                    ..Place::default()
                };
            }
            let fits = |file: &&String| is_held(file) || self.paths.contains(*file);
            // A test that carries the criterion now is the one that moved.
            let is_old = self.carriers.is_empty() && self.is_old_file_of_several(&again);
            return Place {
                is_open: is_old || self.stored.iter().filter(fits).count() > 1,
                files: again,
                ..Place::default()
            };
        }
        let mut left = gone(&self.paths);
        if !self.stored.is_empty() {
            left.retain(|file| !self.of_another.contains(file));
        }
        if !left.is_empty() {
            // A test that carries the criterion now is the one that moved, unless two
            // files that hold the name have no result, or one such file holds several
            // tests of the name and not each has the tag.
            let without = self.held.keys().filter(|it| !self.paths.contains(*it));
            let without: Vec<_> = without.collect();
            let is_old = if self.carriers.is_empty() {
                self.is_old_file_of_several(&left)
            } else {
                without.len() > 1 || without.iter().any(|file| self.is_shared(file))
            };
            // Another way to write the path of a file that holds the name now.
            let is_spelling = |path: &String| {
                let mut held = self.held.keys();
                climbs(path) || held.any(|it| ends_with_path(it, path) || ends_with_path(path, it))
            };
            let is_open = is_old || left.iter().any(is_spelling);
            // The store has the file of each result that a recording found.
            let is_unsure = !self.stored.is_empty() || !left.is_disjoint(&self.of_another);
            return Place {
                is_open: is_unsure || left.len() > 1 || (self.count() > 1 && is_open),
                files: left,
                ..Place::default()
            };
        }
        let kept: BTreeSet<String> = self.stored.iter().filter(is_held).cloned().collect();
        if !kept.is_empty() {
            return Place {
                kept,
                ..Place::default()
            };
        }
        // The files hold the name, so the results are another test's when the store has the
        // files of the bound test, or when one that states the criterion is beside them.
        if !self.stored.is_empty() || self.is_stated {
            return Place::default();
        }
        Place {
            is_open: self.paths.len() > 1,
            files: self.paths.clone(),
            ..Place::default()
        }
    }
}
