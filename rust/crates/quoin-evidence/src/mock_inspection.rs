// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Source-level inspection for explicit stand-in substitutions (FR-032).
//!
//! Deliberately narrow. It recognizes names that declare their intent —
//! `Mock*`, `Fake*`, `Stub*`, `Spy*` — and explicit permissive factories such as
//! `Confirmation::allow()`. It does not decide whether that identifier overlaps
//! the behaviour an obligation claims to verify; the auditor does, from the
//! record this writes.
//!
//! # What it read is part of the record
//!
//! A suite in a language this does not read has no stand-in to find, and that
//! is no answer. So the inspection compares the tests of the suite's newest run
//! with the test functions it found, and says which tests it inspected. A test
//! counts as inspected only when its own test function was found; see [`proof`].

mod examples;
mod files;
mod lexer;
mod markers;
mod proof;
mod rust_path;
mod title;
mod tools;
mod unread;

use std::collections::{BTreeMap, BTreeSet, HashSet};

use ix_trace_rs::implements;

use self::files::Files;
use self::lexer::{Language, Lexed};
use self::markers::{TestMarker, aliases, pattern, test_markers};
use self::proof::{Index, State, Verdict, decide};
use self::rust_path::RustPaths;
use self::tools::test_entries;
use crate::error::EvidenceError;
use crate::ids::{SuiteId, SymbolId};
use crate::source::EvidenceSource;
use crate::store::{latest_mock_inspection, latest_run, list_recorded_suites};
use crate::types::{
    Binding, InspectedTests, MockInjection, RunRecord, SuiteUninspected, UninspectedReason,
    UninspectedTest,
};

/// What the newest mock inspections say, for the pure auditor.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MockInspectionInput {
    /// The suites with an inspection that leaves none of their bound or
    /// trace-tagged tests out.
    pub suites: Vec<SuiteId>,
    /// Every stand-in those inspections and the partial ones found.
    pub injections: Vec<MockInjection>,
    /// The tests of the newest runs that the newest inspections did not inspect.
    pub uninspected: Vec<SuiteUninspected>,
}

/// Join source inspection to the test result that established the binding.
///
/// Cargo-style result adapters commonly qualify a test as
/// `module::test_name`, while source inspection can only see `test_name`.
/// Accept that exact terminal qualification, but never substring or suite-only
/// matches: a stand-in in one test must not accuse every obligation discharged
/// by a large workspace suite.
#[must_use]
pub fn same_test_symbol(recorded: &str, inspected: &str) -> bool {
    recorded == inspected
        || recorded.ends_with(&format!("::{inspected}"))
        || inspected.ends_with(&format!("::{recorded}"))
}

/// Inspection input for the pure auditor: the newest record of each suite,
/// against the newest `runs`.
///
/// # Errors
///
/// [`EvidenceError::StoreIo`] or [`EvidenceError::StoreRead`] from the store.
#[implements("FR-032-AC-40", "FR-032-AC-42")]
pub fn mock_inspection_input<S: EvidenceSource + ?Sized>(
    source: &S,
    runs: &[RunRecord],
    bindings: &[Binding],
) -> Result<MockInspectionInput, EvidenceError> {
    let mut skipped = Vec::new();
    let mut input = MockInspectionInput::default();
    for suite in list_recorded_suites(source)? {
        let Some(record) = latest_mock_inspection(source, &suite, &mut skipped)? else {
            continue;
        };
        input.injections.extend(record.injections);
        let run = runs.iter().find(|run| run.suite == suite);
        let tests = run.map_or_else(Vec::new, |run| uninspected(run, record.tests.as_ref()));
        let is_bound = |symbol: &SymbolId| {
            let mut of_suite = bindings.iter().filter(|binding| binding.suite == suite);
            of_suite.any(|binding| binding.symbols.contains(symbol))
        };
        let traced: BTreeSet<&SymbolId> = run
            .iter()
            .flat_map(|run| &run.entries)
            .filter(|entry| entry.trace_ids.is_some())
            .map(|entry| &entry.symbol)
            .collect();
        if !tests
            .iter()
            .any(|test| traced.contains(&test.symbol) || is_bound(&test.symbol))
        {
            input.suites.push(suite.clone());
        }
        if !tests.is_empty() {
            input.uninspected.push(SuiteUninspected { suite, tests });
        }
    }
    input.suites.sort();
    input.injections.sort_by(|a, b| {
        a.suite
            .as_str()
            .cmp(b.suite.as_str())
            .then_with(|| {
                a.path
                    .as_deref()
                    .unwrap_or("")
                    .cmp(b.path.as_deref().unwrap_or(""))
            })
            .then_with(|| a.line.unwrap_or(0).cmp(&b.line.unwrap_or(0)))
    });
    Ok(input)
}

/// The tests of `run` for which an inspection's statement gives no "inspected".
fn uninspected(run: &RunRecord, stated: Option<&InspectedTests>) -> Vec<UninspectedTest> {
    let symbols: BTreeSet<&SymbolId> = test_entries(run).map(|entry| &entry.symbol).collect();
    let Some(stated) = stated else {
        let unstated = symbols.into_iter();
        return unstated
            .map(|symbol| UninspectedTest::new(symbol, UninspectedReason::NotStated, None))
            .collect();
    };
    let inspected: BTreeSet<&SymbolId> = stated.inspected.iter().collect();
    let named: BTreeMap<&SymbolId, &UninspectedTest> = stated
        .not_inspected
        .iter()
        .map(|test| (&test.symbol, test))
        .collect();
    symbols
        .into_iter()
        .filter(|symbol| !inspected.contains(symbol))
        .map(|symbol| {
            named.get(symbol).map_or_else(
                || UninspectedTest::new(symbol, UninspectedReason::NotNamed, None),
                |test| (*test).clone(),
            )
        })
        .collect()
}

/// What one inspection found, and which tests it can answer for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MockInspection {
    /// One entry per substituting symbol, sorted.
    pub injections: Vec<MockInjection>,
    /// The tests of the suite's newest run, inspected or not.
    pub tests: InspectedTests,
}

/// One test function of the repository.
struct Test {
    path: String,
    marker: TestMarker,
    stand_ins: Vec<StandIn>,
}

/// One explicit stand-in in a test.
#[derive(Debug, Clone)]
struct StandIn {
    name: String,
    line: u64,
}

/// Inspect the repository's test source for explicit stand-in constructors, and
/// say which tests of the suite's newest run were inspected.
///
/// # Errors
///
/// [`EvidenceError::StoreIo`] when the walk or a read fails.
#[implements("FR-032-AC-16")]
pub fn inspect_mocks<S: EvidenceSource + ?Sized>(
    source: &S,
    suite: &SuiteId,
) -> Result<MockInspection, EvidenceError> {
    let (read, unread): (Vec<String>, Vec<String>) = source
        .source_files()?
        .into_iter()
        .partition(|path| Language::of(path).is_some());
    let mut files = Files::new(source, read.iter().cloned().collect())?;
    let (tests, paths) = tests_of(source, &read, &mut files)?;
    let run = latest_run(source, suite, &mut Vec::new())?;
    let verdicts = match &run {
        Some(run) => {
            let index = Index::new(&tests, &paths);
            decide(source, run, &index, &mut files, &unread)?
        }
        None => Vec::new(),
    };
    Ok(MockInspection {
        injections: injections(suite, &tests, run.as_ref(), &verdicts),
        tests: stated(run.as_ref(), &verdicts),
    })
}

/// Every test function of the files that are read, and the module paths of the
/// Rust files.
fn tests_of<S: EvidenceSource + ?Sized>(
    source: &S,
    read: &[String],
    files: &mut Files<'_, S>,
) -> Result<(Vec<Test>, RustPaths), EvidenceError> {
    let mut sources: Vec<(&String, Language, String)> = Vec::new();
    for path in read {
        if let Some(language) = Language::of(path) {
            sources.push((path, language, source.source_text(path)?));
        }
    }
    let lexed: Vec<Lexed<'_>> = sources
        .iter()
        .map(|(path, language, text)| Lexed::new(text, path, *language))
        .collect();
    let mut known = BTreeSet::new();
    for ((path, language, _), lexed) in sources.iter().zip(&lexed) {
        if *language == Language::Script {
            known.extend(aliases(lexed));
            files.add_config(path, lexed);
        }
    }
    let mut tests = Vec::new();
    for ((path, language, text), lexed) in sources.iter().zip(&lexed) {
        let markers = test_markers(lexed, *language, &known);
        let held = stand_ins(text, &markers);
        tests.extend(
            markers
                .into_iter()
                .zip(held)
                .map(|(marker, stand_ins)| Test {
                    path: (*path).clone(),
                    marker,
                    stand_ins,
                }),
        );
    }
    let rust = sources.iter().zip(&lexed);
    let rust = rust.filter(|((_, language, _), _)| *language == Language::Rust);
    let rust = rust.map(|((path, ..), lexed)| (path.as_str(), lexed));
    let paths = RustPaths::new(rust, &files.packages()?);
    Ok((tests, paths))
}

/// The stand-ins to record: of each inspected test under the name the run gave
/// it, and of a test that no result can be of under the name in the source.
#[implements("FR-032-AC-43")]
fn injections(
    suite: &SuiteId,
    tests: &[Test],
    run: Option<&RunRecord>,
    verdicts: &[Verdict<'_>],
) -> Vec<MockInjection> {
    let injection = |symbol: &str, path: &str, stand_in: &StandIn| MockInjection {
        suite: suite.clone(),
        symbol: SymbolId::new(symbol),
        injects: vec![stand_in.name.clone()],
        path: Some(path.to_owned()),
        line: Some(stand_in.line),
    };
    let mut found: Vec<MockInjection> = Vec::new();
    let mut recorded: HashSet<(&str, u64)> = HashSet::new();
    for verdict in verdicts {
        if let State::Inspected(stand_ins) = &verdict.state {
            let symbol = verdict.entry.symbol.as_str();
            for (path, stand_in) in stand_ins {
                recorded.insert((path, stand_in.line));
                found.push(injection(symbol, path, stand_in));
            }
        }
    }
    // Every name that `same_test_symbol` can join with a result of the run.
    let mut joined: HashSet<&str> = HashSet::new();
    for entry in run.iter().flat_map(|run| &run.entries) {
        let symbol = entry.symbol.as_str();
        joined.insert(symbol);
        let ends = symbol.match_indices("::");
        joined.extend(ends.filter_map(|(at, _)| symbol.get(at + 2..)));
    }
    for test in tests {
        let symbol = test.marker.symbol.as_str();
        let mut ends = symbol.rsplit("::");
        if !joined.contains(symbol) && !ends.any(|end| joined.contains(end)) {
            let held = test.stand_ins.iter();
            let held = held.filter(|held| !recorded.contains(&(test.path.as_str(), held.line)));
            found.extend(held.map(|stand_in| injection(symbol, &test.path, stand_in)));
        }
    }
    merged(found.into_iter())
}

/// The statement a record carries. A symbol with several results is inspected
/// only when each of them is.
#[implements("FR-032-AC-35")]
fn stated(run: Option<&RunRecord>, verdicts: &[Verdict<'_>]) -> InspectedTests {
    let mut not_inspected: BTreeMap<&SymbolId, UninspectedTest> = BTreeMap::new();
    for verdict in verdicts {
        if let State::NotInspected(reason, path) = &verdict.state {
            let symbol = &verdict.entry.symbol;
            not_inspected
                .entry(symbol)
                .or_insert_with(|| UninspectedTest::new(symbol, *reason, path.clone()));
        }
    }
    let inspected: BTreeSet<&SymbolId> = verdicts
        .iter()
        .map(|verdict| &verdict.entry.symbol)
        .filter(|symbol| !not_inspected.contains_key(symbol))
        .collect();
    InspectedTests {
        run: run.map(|run| run.timestamp.clone()),
        inspected: inspected.into_iter().cloned().collect(),
        not_inspected: not_inspected.into_values().collect(),
    }
}

/// The stand-ins inside each of one file's test functions.
fn stand_ins(text: &str, markers: &[TestMarker]) -> Vec<Vec<StandIn>> {
    let mut held = vec![Vec::new(); markers.len()];
    if markers.is_empty() {
        return held;
    }
    let mut line = 1;
    let mut counted = 0;
    for (at, name) in stand_in_names(text) {
        let between = text.get(counted..at).unwrap_or("");
        line += between
            .bytes()
            .map(|byte| u64::from(byte == b'\n'))
            .sum::<u64>();
        counted = at;
        // The innermost test that holds it.
        let before = markers.partition_point(|marker| marker.at <= at);
        let mut around = markers.iter().zip(&mut held).take(before).rev();
        let around = around.find(|(marker, _)| marker.end.is_some_and(|end| at <= end));
        if let Some((_, held)) = around {
            held.push(StandIn {
                name: name.to_owned(),
                line,
            });
        }
    }
    held
}

/// Each call of an explicit stand-in in `text`, with its offset.
fn stand_in_names(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let calls = CALL.captures_iter(text);
    let calls =
        calls.filter_map(|capture| Some((capture.get(0)?.start(), capture.get(1)?.as_str())));
    calls.filter(|(_, identifier)| looks_like_stand_in(identifier))
}

/// Merge the stand-ins of one line and symbol, and sort them.
fn merged(found: impl Iterator<Item = MockInjection>) -> Vec<MockInjection> {
    // Merged on `path:line:symbol`: one call site naming two stand-ins is one
    // injection carrying both, not two injections a reader has to reassemble.
    let mut merged: BTreeMap<String, MockInjection> = BTreeMap::new();
    for item in found {
        let key = format!(
            "{}:{}:{}",
            item.path.as_deref().unwrap_or(""),
            item.line.unwrap_or(0),
            item.symbol
        );
        merged
            .entry(key)
            .and_modify(|prior| {
                prior.injects.extend(item.injects.iter().cloned());
                prior.injects.sort();
                prior.injects.dedup();
            })
            .or_insert_with(|| {
                let mut fresh = item;
                fresh.injects.sort();
                fresh.injects.dedup();
                fresh
            });
    }
    let mut out: Vec<MockInjection> = merged.into_values().collect();
    out.sort_by(|a, b| {
        a.path
            .as_deref()
            .unwrap_or("")
            .cmp(b.path.as_deref().unwrap_or(""))
            .then_with(|| a.line.unwrap_or(0).cmp(&b.line.unwrap_or(0)))
            .then_with(|| a.symbol.as_str().cmp(b.symbol.as_str()))
    });
    out
}

// A qualified call: a capitalized type, one or more `::`/`.` segments, `(`.
pattern!(
    CALL,
    r"\b([A-Z][A-Za-z0-9_]*(?:(?:::|\.)[A-Za-z_][A-Za-z0-9_]*)+)\s*\("
);

/// Whether an identifier declares itself a stand-in.
///
/// Two independent rules: the *type* announces it (`MockClock`), or the *method*
/// is an explicit permissive factory (`Confirmation::allow`). Either is enough;
/// neither is a judgement about whether the substitution matters.
fn looks_like_stand_in(identifier: &str) -> bool {
    let parts: Vec<&str> = identifier
        .split("::")
        .flat_map(|part| part.split('.'))
        .collect();
    let type_name = parts.first().copied().unwrap_or("");
    let method = parts.last().copied().unwrap_or("");
    let lowered_type = type_name.to_ascii_lowercase();
    let lowered_method = method.to_ascii_lowercase();
    ["mock", "fake", "stub", "spy"]
        .iter()
        .any(|prefix| lowered_type.starts_with(prefix))
        || matches!(
            lowered_method.as_str(),
            "allow"
                | "approve"
                | "approved"
                | "bypass"
                | "fake"
                | "mock"
                | "stub"
                | "succeed"
                | "success"
        )
}
