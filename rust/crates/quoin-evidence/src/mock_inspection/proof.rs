// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Which tests of a run the inspection read (FR-032-AC-35..37).

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;

use super::lexer::Language;
use super::markers::{TestMarker, collapse, python_function};
use crate::adapters::reports_tests;
use crate::error::EvidenceError;
use crate::source::{EvidenceSource, is_source};
use crate::types::{MUTATION_SCORE_METRIC, RunEntry, RunRecord, UninspectedReason};

/// Evidence kinds whose results are a person's or an analysis tool's, and name
/// no test function. The verification vocabulary's `no_source_symbol` set.
const KINDS_WITHOUT_TESTS: [&str; 4] = ["Analysis", "Eval", "Inspection", "Manual"];

/// The test functions of the files the inspection read.
pub(super) type FileMarkers = BTreeMap<String, Vec<TestMarker>>;

/// The entries of a run that are results of test functions.
#[implements("FR-032-AC-41")]
pub(super) fn test_entries(run: &RunRecord) -> impl Iterator<Item = &RunEntry> {
    let kind = run.evidence_kind.as_deref().unwrap_or_default();
    let has_tests = !KINDS_WITHOUT_TESTS.contains(&kind) && reports_tests(&run.tool);
    let entries = run.entries.iter().filter(move |_| has_tests);
    entries.filter(|entry| entry.metric.as_deref() != Some(MUTATION_SCORE_METRIC))
}

/// One entry's test functions, before the unread languages are asked.
struct Candidate<'a> {
    entry: &'a RunEntry,
    markers: Vec<(&'a str, &'a TestMarker)>,
    /// The result names the file, so the name alone does not decide.
    has_file: bool,
}

/// What the inspection can say about one entry.
pub(super) struct Verdict<'a> {
    pub(super) entry: &'a RunEntry,
    /// The test functions the entry names, with their files. Empty exactly when
    /// `unread` says why.
    pub(super) markers: Vec<(&'a str, &'a TestMarker)>,
    pub(super) unread: Option<(UninspectedReason, Option<String>)>,
}

/// Decide every test entry of a run.
#[implements("FR-032-AC-35", "FR-032-AC-37")]
pub(super) fn decide<'a, S: EvidenceSource + ?Sized>(
    source: &S,
    run: &'a RunRecord,
    files: &'a FileMarkers,
    unread_files: &[String],
) -> Result<Vec<Verdict<'a>>, EvidenceError> {
    let candidates: Vec<Candidate<'_>> = test_entries(run)
        .map(|entry| candidate(entry, files))
        .collect();
    let mut wanted = Names::default();
    for candidate in candidates.iter().filter(|candidate| !candidate.has_file) {
        for name in names_of(candidate) {
            wanted.add(name);
        }
    }
    let held = wanted.find_in(source, unread_files)?;
    Ok(candidates
        .into_iter()
        .map(|candidate| {
            let not_read = |path: Option<String>| Some((UninspectedReason::LanguageNotRead, path));
            let named = candidate.entry.path.as_deref();
            let named = named.filter(|path| is_source(path) && Language::of(path).is_none());
            let unread = if let Some(named) = named {
                not_read(
                    unread_files
                        .iter()
                        .find(|file| is_same_file(named, file))
                        .cloned(),
                )
            } else if candidate.has_file {
                None
            } else {
                names_of(&candidate)
                    .find_map(|name| held.get(&name).cloned())
                    .and_then(|path| not_read(Some(path)))
            };
            let unread = unread.or_else(|| {
                let is_missing = candidate.markers.is_empty();
                is_missing.then_some((UninspectedReason::NoTestFound, None))
            });
            Verdict {
                entry: candidate.entry,
                markers: if unread.is_some() {
                    Vec::new()
                } else {
                    candidate.markers
                },
                unread,
            }
        })
        .collect())
}

/// Whether the path a runner reports is this repository file. A runner started
/// in a package reports less than the repository path, and an absolute path
/// more.
fn is_same_file(reported: &str, file: &str) -> bool {
    let reported = reported.strip_prefix("./").unwrap_or(reported);
    let ends = |long: &str, short: &str| {
        long.strip_suffix(short)
            .is_some_and(|before| before.is_empty() || before.ends_with('/'))
    };
    ends(file, reported) || ends(reported, file)
}

/// The closest test functions for an entry: of the file it names when that file
/// was read, else of every file.
fn candidate<'a>(entry: &'a RunEntry, files: &'a FileMarkers) -> Candidate<'a> {
    let recorded = collapse(entry.symbol.as_str());
    let mut searched: Vec<(&String, &Vec<TestMarker>)> = files.iter().collect();
    let is_named = |file: &str| {
        let reported = entry.path.as_deref();
        reported.is_some_and(|reported| is_same_file(reported, file))
    };
    let names_file = searched.iter().any(|(path, _)| is_named(path));
    if names_file {
        searched.retain(|(path, _)| is_named(path));
    }
    let mut found: Vec<(bool, &str, &TestMarker)> = Vec::new();
    for (path, markers) in searched {
        let in_file = names_file || is_qualified_by(&recorded, path);
        let matching = markers
            .iter()
            .filter(|marker| marker.is_named_by(&recorded, in_file));
        found.extend(matching.map(|marker| (in_file, path.as_str(), marker)));
    }
    let has_file = found.iter().any(|(in_file, ..)| *in_file);
    found.retain(|(in_file, ..)| *in_file == has_file);
    let closest = found.iter().map(|(.., marker)| marker.known_length()).max();
    found.retain(|(.., marker)| Some(marker.known_length()) == closest);
    Candidate {
        entry,
        markers: found
            .into_iter()
            .map(|(_, path, marker)| (path, marker))
            .collect(),
        has_file: has_file || names_file,
    }
}

/// Whether a symbol starts with a script file's path, as a runner that puts the
/// file in `classname` writes it. The `JUnit` adapter turns its dots into `::`.
fn is_qualified_by(recorded: &str, path: &str) -> bool {
    if Language::of(path) != Some(Language::Script) {
        return false;
    }
    let container = path.replace('.', "::");
    let mut tail = container.as_str();
    loop {
        if recorded
            .strip_prefix(tail)
            .is_some_and(|rest| rest.starts_with("::"))
        {
            return true;
        }
        match tail.split_once('/') {
            Some((_, rest)) => tail = rest,
            None => return false,
        }
    }
}

/// The names an unread language could give the test of an entry.
fn names_of(candidate: &Candidate<'_>) -> impl Iterator<Item = String> + use<> {
    let recorded = collapse(candidate.entry.symbol.as_str());
    let leaf = recorded.rsplit("::").next().unwrap_or_default();
    let mut names = BTreeSet::from([leaf.to_owned()]);
    // `Press.Stops/0` is the GoogleTest name of `Stops`; a title is no such path.
    let is_path = |c: char| c.is_alphanumeric() || matches!(c, '_' | '.' | '/' | '[' | ']' | '-');
    if leaf.chars().all(is_path) {
        let test = python_function(leaf);
        names.insert(test.split('/').next().unwrap_or(test).to_owned());
    }
    for (_, marker) in &candidate.markers {
        names.insert(marker.symbol.clone());
    }
    names.retain(|name| name.contains(char::is_alphanumeric));
    names.into_iter()
}

/// Names to look for as whole words, keyed by their first word.
#[derive(Default)]
struct Names(BTreeMap<String, BTreeSet<String>>);

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .filter(|word| !word.is_empty())
}

impl Names {
    fn add(&mut self, name: String) {
        let first = words(&name).next().map(str::to_owned);
        if let Some(first) = first {
            self.0.entry(first).or_default().insert(name);
        }
    }

    /// The first file that holds each name.
    fn find_in<S: EvidenceSource + ?Sized>(
        &self,
        source: &S,
        files: &[String],
    ) -> Result<BTreeMap<String, String>, EvidenceError> {
        let mut held: BTreeMap<String, String> = BTreeMap::new();
        if self.0.is_empty() {
            return Ok(held);
        }
        for path in files {
            let text = source.source_text_lossy(path)?;
            let found: BTreeSet<&str> = words(&text).collect();
            for name in found.iter().filter_map(|word| self.0.get(*word)).flatten() {
                let is_word = found.contains(name.as_str());
                if !held.contains_key(name) && (is_word || text.contains(name.as_str())) {
                    held.insert(name.clone(), path.clone());
                }
            }
        }
        Ok(held)
    }
}
