// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The files that the runs `gc` deleted named for each test (FR-030-AC-79).
//!
//! Whether a pass or a failure without a path ends another result depends on how many
//! files the runs of the suite name for the test (FR-032-AC-25). A run that `gc`
//! deletes takes its files with it, so `gc` writes down, per test, at most two of the
//! files that those runs named. Two are enough: past one file a pass or a failure
//! without a path matches no other result, however many more there are.

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;
use serde::{Deserialize, Serialize};

use crate::error::EvidenceError;
use crate::ids::{SuiteId, SymbolId};
use crate::paths::test_files_path;
use crate::source::{EvidenceSource, is_absolute, normal};
use crate::store::codec::{canonical_bytes_of, decode};
use crate::types::{Outcome, RunRecord, STORE_SCHEMA_VERSION};

/// How many files `gc` keeps of one test.
const KEPT_FILES: usize = 2;

/// The files that `gc` kept of the tests of one suite, by test.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TestFiles {
    tests: BTreeMap<SymbolId, BTreeSet<String>>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Document {
    schema_version: u32,
    suite: SuiteId,
    tests: Vec<Test>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Test {
    symbol: SymbolId,
    files: Vec<String>,
}

impl TestFiles {
    /// The files kept of `symbol`.
    pub(crate) fn of<'a>(&'a self, symbol: &SymbolId) -> impl Iterator<Item = &'a str> {
        self.tests
            .get(symbol)
            .into_iter()
            .flatten()
            .map(String::as_str)
    }

    /// The tests with kept files, and those files.
    pub(crate) fn iter(&self) -> impl Iterator<Item = (&SymbolId, &BTreeSet<String>)> {
        self.tests.iter()
    }

    /// These files with those that `deleted` name, at most two of each test.
    #[implements("FR-030-AC-79")]
    #[must_use]
    pub(crate) fn with<'a>(&self, deleted: impl Iterator<Item = &'a RunRecord>) -> Self {
        let mut tests = self.tests.clone();
        for run in deleted {
            let named = run.entries.iter().filter(|it| it.outcome != Outcome::Skip);
            for entry in named {
                if let Some(path) = &entry.path {
                    let files = tests.entry(entry.symbol.clone()).or_default();
                    files.insert(path.clone());
                }
            }
        }
        for files in tests.values_mut() {
            *files = two_of(files);
        }
        Self { tests }
    }
}

/// Two of `files`: the two that their names show least likely to be one file.
fn two_of(files: &BTreeSet<String>) -> BTreeSet<String> {
    if files.len() <= KEPT_FILES {
        return files.clone();
    }
    let all: Vec<&String> = files.iter().collect();
    let pairs = all.iter().enumerate().flat_map(|(at, first)| {
        let later = all.get(at + 1..).unwrap_or_default().iter();
        later.map(move |second| (*first, *second))
    });
    pairs
        .min_by_key(|(first, second)| likeness(first, second))
        .map_or_else(BTreeSet::new, |(first, second)| {
            BTreeSet::from([first.clone(), second.clone()])
        })
}

/// How much two paths of results look like one file: 0 when they are two files
/// however the audit resolves them, else the number of trailing parts they share.
///
/// Two relative paths that differ once `.` and `..` are resolved are two files, and
/// so are two paths with different file names.
fn likeness(first: &str, second: &str) -> usize {
    let ((is_first_relative, first), (is_second_relative, second)) = (read(first), read(second));
    if is_first_relative && is_second_relative && first != second {
        return 0;
    }
    let parts = first.rsplit('/').zip(second.rsplit('/'));
    parts.take_while(|(one, other)| one == other).count()
}

/// The path of a result as the audit reads it, and whether it is a relative path
/// that stays in the repository.
fn read(path: &str) -> (bool, String) {
    let written = path
        .strip_prefix("file://")
        .unwrap_or(path)
        .replace('\\', "/");
    match normal(&written) {
        Some(plain) => (!is_absolute(&written), plain),
        None => (false, written),
    }
}

/// The files that `gc` kept of the tests of `suite`: none when it kept none.
///
/// # Errors
///
/// [`EvidenceError::StoreRead`] when the file cannot be read or is not one that `gc`
/// writes: of another suite or version, with a member this version does not know, a
/// test named twice, a test without files or with more than two, or a file named
/// twice or empty. Nobody can then say which files the deleted runs named.
#[implements("FR-030-AC-79")]
pub(crate) fn read_test_files<S: EvidenceSource + ?Sized>(
    source: &S,
    suite: &SuiteId,
) -> Result<TestFiles, EvidenceError> {
    let path = test_files_path(suite);
    let Some(text) = source.read(&path)? else {
        return Ok(TestFiles::default());
    };
    let document: Document = decode(&path, &text)?;
    let refused = |detail: &str| EvidenceError::StoreRead {
        path: path.clone(),
        detail: detail.to_owned(),
    };
    if document.schema_version != STORE_SCHEMA_VERSION || document.suite != *suite {
        return Err(refused("the file is of another version or suite"));
    }
    let mut tests = BTreeMap::new();
    for Test { symbol, files } in document.tests {
        let count = files.len();
        let files: BTreeSet<String> = files.into_iter().collect();
        if count == 0
            || count > KEPT_FILES
            || files.len() != count
            || files.iter().any(String::is_empty)
        {
            return Err(refused("a test has no files, more than two, or one twice"));
        }
        if tests.insert(symbol, files).is_some() {
            return Err(refused("a test is named twice"));
        }
    }
    Ok(TestFiles { tests })
}

/// Write the files that `gc` kept of the tests of `suite`.
///
/// # Errors
///
/// [`EvidenceError::Canonicalization`] or [`EvidenceError::StoreIo`].
pub(crate) fn write_test_files<S: EvidenceSource + ?Sized>(
    source: &mut S,
    suite: &SuiteId,
    files: &TestFiles,
) -> Result<(), EvidenceError> {
    let tests = files.tests.iter().map(|(symbol, files)| Test {
        symbol: symbol.clone(),
        files: files.iter().cloned().collect(),
    });
    let document = Document {
        schema_version: STORE_SCHEMA_VERSION,
        suite: suite.clone(),
        tests: tests.collect(),
    };
    let bytes = canonical_bytes_of("test files", &document)?;
    source.write(&test_files_path(suite), &bytes)
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]
mod tests {
    use std::collections::BTreeSet;

    use ix_trace_rs::trace;

    use super::two_of;

    fn set(files: &[&str]) -> BTreeSet<String> {
        files.iter().map(|it| (*it).to_owned()).collect()
    }

    #[trace("FR-030-AC-79")]
    #[test]
    fn two_files_that_end_differently_are_kept_before_two_spellings_of_one() {
        let files = set(&["./tests/a.rs", "tests/a.rs", "tests/c.rs"]);
        assert_eq!(two_of(&files), set(&["./tests/a.rs", "tests/c.rs"]));
    }

    #[trace("FR-030-AC-79")]
    #[test]
    fn a_backslash_or_a_scheme_does_not_make_another_file_name() {
        let files = set(&["file:///w/tests/a.rs", "tests\\a.rs", "z/a.rs"]);
        assert_eq!(two_of(&files), set(&["tests\\a.rs", "z/a.rs"]));
    }

    #[trace("FR-030-AC-79")]
    #[test]
    fn two_relative_paths_that_differ_are_kept_before_two_spellings_of_one() {
        let files = set(&["./t/a/mod.rs", "t/a/mod.rs", "t/b/mod.rs"]);
        assert_eq!(two_of(&files), set(&["./t/a/mod.rs", "t/b/mod.rs"]));
        let climbing = set(&["t/a/mod.rs", "t/x/../a/mod.rs", "u/a/mod.rs"]);
        assert_eq!(two_of(&climbing), set(&["t/a/mod.rs", "u/a/mod.rs"]));
    }

    #[trace("FR-030-AC-79")]
    #[test]
    fn of_absolute_paths_the_two_that_share_the_fewest_trailing_parts_are_kept() {
        let files = set(&["/1/t/a/mod.rs", "/2/t/a/mod.rs", "/3/t/b/mod.rs"]);
        assert_eq!(two_of(&files), set(&["/1/t/a/mod.rs", "/3/t/b/mod.rs"]));
    }

    #[trace("FR-030-AC-79")]
    #[test]
    fn two_files_or_fewer_are_kept_as_they_are() {
        assert_eq!(two_of(&set(&["a.rs", "b.rs"])), set(&["a.rs", "b.rs"]));
        assert_eq!(two_of(&set(&[])), set(&[]));
    }
}
