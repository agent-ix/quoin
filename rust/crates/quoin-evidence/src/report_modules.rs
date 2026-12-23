// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The files of the results of one recording, as repository paths (FR-033-AC-22).
//!
//! A report can name a module relative to the folder in which the tool ran, and not
//! say which folder that was. Several files can fit one module then. All modules of one
//! run have the same root, so together they often tell which file each one means.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use ix_trace_rs::implements;

use crate::adapters::ReportModule;
use crate::origin::SourceState;
use crate::results::ends_with_path;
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
    fn file(&self, module: &str) -> String {
        match self {
            Self::Below(folder) => format!("{folder}{module}"),
            Self::Above(folder) => module.strip_prefix(folder).unwrap_or(module).to_owned(),
        }
    }
}

/// The part of `path` in front of `end`, when that is a folder.
fn folder_before(path: &str, end: &str) -> Option<String> {
    let folder = path.strip_suffix(end)?;
    (folder.is_empty() || folder.ends_with('/')).then(|| folder.to_owned())
}

impl SourceState {
    /// The roots from which `module` is a file that holds a test of the name.
    fn roots_of(&self, test: &str, module: &str) -> BTreeSet<Root> {
        // An unread file that holds the name can hold the test, too.
        let held = || {
            let held = self.tests.get(test).into_iter().flat_map(BTreeMap::keys);
            let unread = self.unread_with(test).filter(|file| !file.is_empty());
            held.chain(unread)
        };
        let below = held().filter_map(|file| folder_before(file, module));
        let mut roots: BTreeSet<Root> = below.map(Root::Below).collect();
        let is_only = roots.is_empty();
        let is_here = |folder: &String| {
            let name = Path::new(folder.trim_end_matches('/'));
            self.roots.iter().any(|root| root.ends_with(name))
        };
        let above = held().filter_map(|file| folder_before(module, file));
        let above = above.filter(|folder| !folder.is_empty() && (is_only || is_here(folder)));
        roots.extend(above.map(Root::Above));
        roots
    }

    /// `entries` with the repository path of each file that they name. `modules` holds
    /// the module of an entry that names no file, by its index.
    ///
    /// The one root that fits every module of a run decides for all of them. Without
    /// one, a module that several files fit names none of them.
    #[implements("FR-033-AC-22")]
    #[must_use]
    pub fn with_files(
        &self,
        mut entries: Vec<RunEntry>,
        modules: &BTreeMap<usize, ReportModule>,
    ) -> Vec<RunEntry> {
        let mut runs: BTreeMap<usize, BTreeSet<Root>> = BTreeMap::new();
        for (index, module) in modules {
            let Some(entry) = entries.get(*index) else {
                continue;
            };
            let roots = self.roots_of(entry.symbol.as_str(), &module.file);
            if !roots.is_empty() {
                let common = runs.entry(module.run).or_insert_with(|| roots.clone());
                common.retain(|root| roots.contains(root));
            }
        }
        for (index, entry) in entries.iter_mut().enumerate() {
            let test = entry.symbol.as_str();
            if let Some(path) = &entry.path {
                entry.path = Some(self.file_of(test, path).into_owned());
                continue;
            }
            let Some(module) = modules.get(&index) else {
                continue;
            };
            let own = self.roots_of(test, &module.file);
            let common = runs.get(&module.run).filter(|common| common.len() == 1);
            let roots = common.filter(|_| !own.is_empty()).unwrap_or(&own);
            entry.path = match (roots.first(), roots.len()) {
                (Some(root), 1) => Some(root.file(&module.file)),
                (Some(_), _) => None,
                // No file fits. The name of the module keeps the result apart from the
                // tests of the name in other files.
                (None, _) => self.tests.contains_key(test).then(|| module.file.clone()),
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
        (Some(stored), Some(given), _) => {
            let plain = given.strip_prefix("file://").unwrap_or(given);
            let plain = plain.replace('\\', "/");
            let is_far = is_absolute(&plain);
            let plain = normal(&plain).unwrap_or(plain);
            stored == given || *stored == plain || (is_far && ends_with_path(&plain, stored))
        }
        (Some(stored), None, Some(module)) => {
            ends_with_path(stored, &module.file) || ends_with_path(&module.file, stored)
        }
        (None, None, _) => true,
        (Some(_), None, None) | (None, Some(_), _) => false,
    };
    let given = RunEntry {
        path: stored.path.clone(),
        ..given.clone()
    };
    is_same_file && given == *stored
}
