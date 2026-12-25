// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The files of the results of one recording, as repository paths (FR-033-AC-22).
//!
//! A `JUnit` report can name each file relative to the folder in which the tool ran, and
//! does not say which folder that was. All files of one run have the same root, so together
//! they often tell which file each one means.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use ix_trace_rs::implements;

use crate::adapters::{DottedName, ReportModule};
use crate::ids::SymbolId;
use crate::origin::SourceState;
use crate::results::{ANY_FOLDER, ends_with_path};
use crate::source::{is_absolute, normal};
use crate::types::RunEntry;

/// Where a tool ran, seen from the repository.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Root {
    /// In this folder of the repository: empty, or a path that ends with `/`.
    Below(String),
    /// Above the repository: each module path starts with this part.
    Above(String),
}

impl Root {
    /// The file of the repository that `module` is from here.
    fn file(&self, module: &str) -> Option<String> {
        match self {
            Self::Below(folder) => Some(format!("{folder}{module}")),
            Self::Above(folder) => module.strip_prefix(folder).map(str::to_owned),
        }
    }
}

/// Each part of `path` that ends with a `/`, the shortest first.
fn folders(path: &str) -> impl Iterator<Item = &str> {
    let ends = path.match_indices('/');
    ends.filter_map(|(at, slash)| path.get(..at + slash.len()))
}

/// The roots of one run, and the module files that some root holds.
#[derive(Default)]
struct Run<'a> {
    modules: BTreeSet<&'a str>,
    held: BTreeSet<&'a str>,
    roots: Vec<Root>,
}

/// The file name endings of C++, whose tests are named `container.member`.
const CPP_SOURCES: [&str; 7] = [".cpp", ".cc", ".cxx", ".hpp", ".hh", ".hxx", ".h"];
/// Those of the other languages that name a test so.
const OTHER_DOTTED_SOURCES: [&str; 2] = [".cs", ".java"];

impl SourceState {
    /// `entries`, each under its name in `dotted` where the source holds that name in a
    /// C#, Java or C++ file, a C++ file alone for a C++ case, and holds no test of the
    /// entry's own name.
    #[implements("FR-033-AC-38")]
    #[must_use]
    pub fn with_dotted_names(
        &self,
        mut entries: Vec<RunEntry>,
        dotted: &BTreeMap<usize, DottedName>,
    ) -> Vec<RunEntry> {
        let ends_in = |file: &String, ends: &[&str]| ends.iter().any(|it| file.ends_with(it));
        for (index, dotted) in dotted {
            let Some(entry) = entries.get_mut(*index) else {
                continue;
            };
            let is_dotted_source = |file: &String| {
                ends_in(file, &CPP_SOURCES)
                    || (!dotted.is_cpp && ends_in(file, &OTHER_DOTTED_SOURCES))
            };
            let files = self.tests.get(dotted.name.as_str());
            if !self.tests.contains_key(entry.symbol.as_str())
                && files.is_some_and(|files| files.keys().any(is_dotted_source))
            {
                entry.symbol = SymbolId::new(dotted.name.as_str());
            }
        }
        entries
    }

    /// Every source file that is known, whether or not it was read.
    fn known_files(&self) -> BTreeSet<&str> {
        let tests = self.tests.values().flat_map(BTreeMap::keys);
        tests.chain(&self.unread).map(String::as_str).collect()
    }

    /// Find the root directories that hold every module file of the run that one holds.
    #[implements("FR-033-AC-22")]
    fn find_roots(&self, run: &mut Run<'_>, known: &BTreeSet<&str>) {
        let below: BTreeSet<&str> = known.iter().flat_map(|file| folders(file)).collect();
        let below = below.into_iter().chain([""]);
        let below = below.map(|folder| Root::Below(folder.to_owned()));
        let above: BTreeSet<&str> = run.modules.iter().flat_map(|file| folders(file)).collect();
        let held_by = |root: Root| {
            let is_held = |module: &&&str| {
                let file = root.file(module);
                file.is_some_and(|file| known.contains(file.as_str()) || self.has_file(&file))
            };
            let held: BTreeSet<&str> = run.modules.iter().filter(is_held).copied().collect();
            (root, held)
        };
        let mut found: Vec<_> = below.map(held_by).filter(|it| !it.1.is_empty()).collect();
        let is_only = found.is_empty();
        let is_here = |folder: &&str| {
            let name = Path::new(folder.trim_end_matches('/'));
            is_only || self.roots.iter().any(|root| root.ends_with(name))
        };
        let above = above.into_iter().filter(is_here);
        let above = above.map(|folder| held_by(Root::Above(folder.to_owned())));
        found.extend(above.filter(|it| !it.1.is_empty()));
        let all: BTreeSet<&str> = found.iter().flat_map(|it| &it.1).copied().collect();
        found.retain(|it| it.1 == all);
        run.held = all;
        run.roots = found.into_iter().map(|it| it.0).collect();
    }

    /// The path of a result for the file `module` of the report. The file is the one of
    /// the only root that fits, whether or not Quire lists the test in it.
    fn path_in(run: &Run<'_>, module: &str) -> String {
        if !run.held.contains(module) {
            return module.to_owned();
        }
        match run.roots.as_slice() {
            [root] => root.file(module).unwrap_or_else(|| module.to_owned()),
            _ => format!("{ANY_FOLDER}{module}"),
        }
    }

    /// `entries` with the repository path of each file that they name. `modules` holds
    /// the file of each entry of a `JUnit` report that is relative to the folder of the run,
    /// by the index of the entry.
    #[implements("FR-030-AC-59", "FR-033-AC-22")]
    #[must_use]
    pub fn with_files(
        &self,
        mut entries: Vec<RunEntry>,
        modules: &BTreeMap<usize, ReportModule>,
    ) -> Vec<RunEntry> {
        let mut runs: BTreeMap<usize, Run<'_>> = BTreeMap::new();
        for module in modules.values() {
            let run = runs.entry(module.run).or_default();
            run.modules.insert(&module.file);
        }
        if !runs.is_empty() {
            let known = self.known_files();
            for run in runs.values_mut() {
                self.find_roots(run, &known);
            }
        }
        for (index, entry) in entries.iter_mut().enumerate() {
            let test = entry.symbol.as_str();
            let module = modules
                .get(&index)
                .filter(|_| self.tests.contains_key(test));
            let run = module.and_then(|module| Some((runs.get(&module.run)?, module)));
            entry.path = match (run, &entry.path) {
                (Some((run, module)), _) => Some(Self::path_in(run, &module.file)),
                (None, Some(path)) => Some(self.file_of(test, path).into_owned()),
                (None, None) => None,
            };
        }
        entries
    }
}

/// Whether `given` says what `stored` says, whose path was found on the source of its
/// time.
#[implements("FR-030-AC-67")]
pub(crate) fn is_same_result(
    stored: &RunEntry,
    given: &RunEntry,
    module: Option<&ReportModule>,
) -> bool {
    let is_same_file = match (&stored.path, &given.path, module) {
        (Some(stored), _, Some(module)) => {
            ends_with_path(stored, &module.file) || ends_with_path(&module.file, stored)
        }
        (Some(stored), Some(given), None) => {
            let plain = given.strip_prefix("file://").unwrap_or(given);
            let plain = plain.replace('\\', "/");
            let is_far = is_absolute(&plain);
            let plain = normal(&plain).unwrap_or(plain);
            stored == given || *stored == plain || (is_far && ends_with_path(&plain, stored))
        }
        (None, None, _) => true,
        (Some(_), None, None) | (None, Some(_), _) => false,
    };
    let given = RunEntry {
        path: stored.path.clone(),
        found_in_source: stored.found_in_source.clone(),
        ..given.clone()
    };
    is_same_file && given == *stored
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use ix_trace_rs::trace;

    use crate::adapters::DottedName;
    use crate::origin::SourceState;
    use crate::types::{Outcome, RunEntry};

    #[trace("FR-033-AC-38")]
    #[test]
    fn takes_the_dotted_name_only_where_a_csharp_java_or_cpp_file_holds_it() {
        let mut state = SourceState::default();
        state.add_test("tests/T.cs", "Ns.T.Stops");
        state.add_test("tests/t.cpp", "Suite.Stops");
        state.add_test("tests/T.java", "plant.T.stops");
        state.add_test("tests/test_a.py", "TestPump.stops");
        state.add_test("tests/Both.cs", "Ns.Both.Stops");
        state.add_test("tests/both.rs", "Ns::Both::Stops");
        let cases = [
            ("Ns::T::Stops", "Ns.T.Stops", "Ns.T.Stops"),
            ("Suite::Stops", "Suite.Stops", "Suite.Stops"),
            ("plant::T::stops", "plant.T.stops", "plant.T.stops"),
            ("TestPump::stops", "TestPump.stops", "TestPump::stops"),
            ("Ns::Both::Stops", "Ns.Both.Stops", "Ns::Both::Stops"),
            ("Ns::Gone::Stops", "Ns.Gone.Stops", "Ns::Gone::Stops"),
        ];
        for (joined, dotted, expected) in cases {
            let entries = vec![RunEntry::new(joined, Outcome::Pass)];
            let dotted = DottedName {
                name: dotted.into(),
                is_cpp: false,
            };
            let named = state.with_dotted_names(entries, &BTreeMap::from([(0, dotted)]));
            let found: Vec<&str> = named.iter().map(|entry| entry.symbol.as_str()).collect();
            assert_eq!(found, [expected]);
        }
    }

    /// A case that only C++ writes takes no name from a file of another language.
    #[trace("FR-033-AC-38")]
    #[test]
    fn gives_a_cpp_case_the_name_of_a_cpp_file_alone() {
        let mut state = SourceState::default();
        state.add_test("tests/Lamp.java", "Lamp.isOn");
        state.add_test("tests/lamp.h", "Lamp.IsDim");
        for (name, expected) in [("Lamp.isOn", "joined"), ("Lamp.IsDim", "Lamp.IsDim")] {
            let dotted = DottedName {
                name: name.into(),
                is_cpp: true,
            };
            let entries = vec![RunEntry::new("joined", Outcome::Pass)];
            let named = state.with_dotted_names(entries, &BTreeMap::from([(0, dotted)]));
            let found: Vec<&str> = named.iter().map(|entry| entry.symbol.as_str()).collect();
            assert_eq!(found, [expected]);
        }
    }
}
