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

use crate::origin::{Files, SourceState};
use crate::source::{is_absolute, normal, path_below};
use crate::types::{Outcome, RunEntry, SymbolOrigin};

/// In the files of a counted binding: a passing or skipped result without a path is
/// not known to be the test's.
pub(crate) const NO_FILE: &str = "";

/// The results of one bound test in one run.
#[derive(Debug, Default)]
pub(crate) struct Own<'r> {
    /// Each result that is or can be the test's, and whether that is open.
    results: Vec<(&'r RunEntry, bool)>,
    /// The files that say where the test is now, or `None` when only the name does.
    pub(crate) files: Option<BTreeSet<String>>,
    /// Whether a result of the name belongs to another test.
    has_other: bool,
    /// Whether no file of the test holds it any more, and its tag did not move.
    pub(crate) is_gone: bool,
}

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

    /// The files that a reader compares the results with, or `None` when those of the
    /// binding, `stored`, already tell which results are the test's.
    pub(crate) fn files_to_read(
        &self,
        stored: Option<&BTreeSet<String>>,
    ) -> Option<BTreeSet<String>> {
        let paths = self.results.iter().map(|(entry, _)| entry.path.as_deref());
        let named: BTreeSet<&str> = paths.flatten().collect();
        let is_left_out = |(entry, is_open): &(&RunEntry, bool)| {
            *is_open && entry.path.is_none() && !is_failure(entry.outcome)
        };
        let is_own_nameless = |(entry, is_open): &(&RunEntry, bool)| {
            !is_open && entry.path.is_none() && !is_failure(entry.outcome)
        };
        let leaves_out =
            self.results.iter().any(is_left_out) && !self.results.iter().any(is_own_nameless);
        let is_told = stored.is_none_or(|stored| named.iter().all(|path| stored.contains(*path)));
        if is_told && !self.has_other && !leaves_out && named.len() < 2 {
            return None;
        }
        let mut files: BTreeSet<String> = named.into_iter().map(str::to_owned).collect();
        if leaves_out {
            files.insert(NO_FILE.to_owned());
        }
        Some(files)
    }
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
        match (fitting.next(), fitting.next()) {
            (Some(only), None) => Cow::Borrowed(only),
            _ => Cow::Borrowed(path),
        }
    }

    /// The file with a test of the name that `module`, a path below a root that the
    /// report does not name, stands for. A module that no file fits stays as it is.
    /// `None` when several fit, or when the source holds no test of the name.
    #[implements("FR-033-AC-22")]
    fn file_of_module(&self, test: &str, module: &str) -> Option<String> {
        let held = self.tests.get(test)?;
        if held.contains_key(module) {
            return Some(module.to_owned());
        }
        let fits = |file: &&String| ends_with_path(file, module) || ends_with_path(module, file);
        let mut fitting = held.keys().filter(fits);
        match (fitting.next(), fitting.next()) {
            (Some(_), Some(_)) => None,
            (only, _) => Some(only.map_or_else(|| module.to_owned(), Clone::clone)),
        }
    }

    /// `entries` with the repository path of each file that they name. `modules` holds
    /// the module file of an entry that names none, by its index.
    #[must_use]
    pub fn with_files(
        &self,
        mut entries: Vec<RunEntry>,
        modules: &BTreeMap<usize, String>,
    ) -> Vec<RunEntry> {
        for (index, entry) in entries.iter_mut().enumerate() {
            let test = entry.symbol.as_str();
            entry.path = match (&entry.path, modules.get(&index)) {
                (Some(path), _) => Some(self.file_of(test, path).into_owned()),
                (None, Some(module)) => self.file_of_module(test, module),
                (None, None) => None,
            };
        }
        entries
    }

    /// The repository path of the file that `entry` names.
    #[must_use]
    pub fn path_of(&self, entry: &RunEntry) -> Option<String> {
        let path = entry.path.as_deref()?;
        Some(self.file_of(entry.symbol.as_str(), path).into_owned())
    }

    /// Whether the result names the criterion or a test case of its row.
    fn states(&self, criterion: &str, entry: &RunEntry) -> bool {
        let cases = self.cases.get(criterion);
        let mut ids = entry.trace_ids.iter().flatten();
        ids.any(|id| id == criterion || cases.is_some_and(|cases| cases.contains(id)))
    }

    /// The unread files that may hold a test of the name.
    fn unread_with<'a>(&'a self, test: &str) -> impl Iterator<Item = &'a String> {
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
        match (held.get(&*file), carriers.get(&*file)) {
            (Some(all), Some(tagged)) if all.len() == tagged.len() => Claim::Own,
            (Some(_), Some(_)) => Claim::Open,
            (None, _) if count > 1 => Claim::Open,
            _ => Claim::None,
        }
    }

    /// The criteria whose tag the test of `entry` may carry, when the result does not
    /// say which test of the name ran.
    pub fn open_criteria<'a>(&'a self, entry: &'a RunEntry) -> impl Iterator<Item = &'a str> {
        let all = self.carriers.keys().map(String::as_str);
        all.filter(|criterion| {
            !self.states(criterion, entry) && self.claim(criterion, entry) == Claim::Open
        })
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
        if named.is_empty() {
            return Own::default();
        }
        let nowhere = Files::new();
        let held = self.tests.get(test).unwrap_or(&nowhere);
        let carriers = self.carriers.get(criterion).and_then(|it| it.get(test));
        let carriers = carriers.unwrap_or(&nowhere);
        let file = |entry: &&'r RunEntry| {
            let path = entry.path.as_deref();
            path.map(|path| self.file_of(test, path).into_owned())
        };
        let named: Vec<(&'r RunEntry, Option<String>, bool)> = named
            .iter()
            .map(|entry| (*entry, file(entry), self.states(criterion, entry)))
            .collect();
        let sight = Sight {
            held,
            carriers,
            stored,
            paths: named
                .iter()
                .filter_map(|(_, file, _)| file.clone())
                .collect(),
            stated: named
                .iter()
                .filter(|(.., states)| *states)
                .filter_map(|(_, file, _)| file.clone())
                .collect(),
            is_stated: named.iter().any(|(.., states)| *states),
        };
        let place = sight.place(origin);
        let is_mixed = held.is_empty() && is_mixed(&named);
        let mut own = Own {
            is_gone: place.is_gone,
            ..Own::default()
        };
        let mut has_nameless = false;
        let mut failing = BTreeSet::new();
        for (entry, file, states) in &named {
            let is_failure = is_failure(entry.outcome);
            let is_open = match file {
                Some(file) => {
                    let is_counted = stored.contains(file) || carriers.contains_key(file);
                    let is_kept = is_failure && is_counted;
                    if !place.files.contains(file) && !is_kept {
                        own.has_other = true;
                        continue;
                    }
                    // The next recording has to know this file as one of the test.
                    if is_kept {
                        failing.insert(file.clone());
                    }
                    !states && !is_kept && (is_mixed || place.is_open || sight.is_shared(file))
                }
                None if *states => false,
                None if held.is_empty() => is_mixed,
                None => {
                    let count: usize = held.values().map(BTreeSet::len).sum();
                    self.is_maybe_elsewhere(test)
                        || (count > 1 && !Self::is_one_file(held, Some(carriers)))
                }
            };
            has_nameless |= file.is_none() && (!is_open || place.files.is_empty());
            own.results.push((entry, is_open));
        }
        let mut files = if place.files.is_empty() {
            place.kept
        } else {
            place.files
        };
        files.extend(failing);
        own.files = (!has_nameless && !files.is_empty()).then_some(files);
        own
    }
}

/// Whether `path` is `end`, or ends with it at a folder boundary.
fn ends_with_path(path: &str, end: &str) -> bool {
    let before = path.strip_suffix(end);
    before.is_some_and(|before| before.is_empty() || before.ends_with('/'))
}

/// Whether the path leaves a folder that it entered, or the one it starts in.
fn climbs(path: &str) -> bool {
    path.split('/').any(|segment| segment == "..")
}

/// Whether some of the results that do not state the criterion passed and some were
/// skipped, and they are not one test in several configurations.
fn is_mixed(named: &[(&RunEntry, Option<String>, bool)]) -> bool {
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
}

/// The files whose results are the bound test's.
#[derive(Default)]
struct Place {
    files: BTreeSet<String>,
    /// Whether a result of these files can be that of another test.
    is_open: bool,
    /// The files that still hold the test when the run has no result of it.
    kept: BTreeSet<String>,
    is_gone: bool,
}

impl Sight<'_> {
    /// Whether the file holds several tests of the name and not each has the tag.
    fn is_shared(&self, file: &str) -> bool {
        let (all, tagged) = (self.held.get(file), self.carriers.get(file));
        all.is_some_and(|all| all.len() > 1 && tagged.is_none_or(|it| it.len() < all.len()))
    }

    fn place(&self, origin: Option<SymbolOrigin>) -> Place {
        let paths = self.paths.iter();
        let tagged = paths.filter(|path| self.carriers.contains_key(*path));
        let files: BTreeSet<String> = tagged.chain(&self.stated).cloned().collect();
        if self.is_stated || !files.is_empty() {
            return Place {
                files,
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
            return Place {
                is_open: self.stored.iter().filter(fits).count() > 1,
                files: again,
                ..Place::default()
            };
        }
        let kept: BTreeSet<String> = self.stored.iter().filter(is_held).cloned().collect();
        let left = gone(&self.paths);
        if !left.is_empty() {
            let count: usize = self.held.values().map(BTreeSet::len).sum();
            let without = self.held.keys().filter(|it| !self.paths.contains(*it));
            // Another way to write the path of a file that holds the name now.
            let is_spelling = |path: &String| {
                let mut held = self.held.keys();
                climbs(path) || held.any(|it| ends_with_path(it, path) || ends_with_path(path, it))
            };
            let is_open = left.len() > 1
                || !kept.is_empty()
                || without.count() > 1
                || left.iter().any(is_spelling);
            return Place {
                files: left,
                is_open: count > 1 && is_open,
                ..Place::default()
            };
        }
        if !kept.is_empty() {
            return Place {
                kept,
                ..Place::default()
            };
        }
        // The files of a test that once carried the tag were read, and none holds it.
        if !self.stored.is_empty()
            && matches!(
                origin,
                Some(SymbolOrigin::Tagged | SymbolOrigin::LostTagged)
            )
        {
            return Place {
                is_gone: self.carriers.is_empty() && !self.paths.is_empty(),
                ..Place::default()
            };
        }
        Place {
            is_open: self.paths.len() > 1,
            files: self.paths.clone(),
            ..Place::default()
        }
    }
}
