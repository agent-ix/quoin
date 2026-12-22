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
//! counts as inspected only when its test function was found; see [`proof`].

mod lexer;
mod markers;
mod proof;

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;
use regex::Regex;

use self::lexer::Language;
use self::markers::{TestMarker, test_markers};
use self::proof::{FileMarkers, Verdict, decide, test_entries};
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

/// Inspect the repository's test source for explicit stand-in constructors, and
/// say which tests of the suite's newest run were inspected.
///
/// # Errors
///
/// [`EvidenceError::StoreIo`] when the walk or a read fails.
#[implements("FR-032-AC-16", "FR-032-AC-43")]
pub fn inspect_mocks<S: EvidenceSource + ?Sized>(
    source: &S,
    suite: &SuiteId,
) -> Result<MockInspection, EvidenceError> {
    let (read, unread): (Vec<String>, Vec<String>) = source
        .source_files()?
        .into_iter()
        .partition(|path| Language::of(path).is_some());
    let mut files = FileMarkers::new();
    // Each stand-in with the start of the test function that holds it.
    let mut found: Vec<(usize, MockInjection)> = Vec::new();
    for path in read {
        let Some(language) = Language::of(&path) else {
            continue;
        };
        let text = source.source_text(&path)?;
        let markers = test_markers(&text, language);
        found.extend(stand_ins(&text, &path, &markers, suite));
        files.insert(path, markers);
    }

    let run = latest_run(source, suite, &mut Vec::new())?;
    let verdicts = match &run {
        Some(run) => decide(source, run, &files, &unread)?,
        None => Vec::new(),
    };
    // A stand-in under a name the auditor's exact join does not reach is also
    // recorded under the name the run gave the test.
    let mut renamed: Vec<MockInjection> = Vec::new();
    for verdict in &verdicts {
        let recorded = verdict.entry.symbol.as_str();
        for (path, marker) in &verdict.markers {
            if same_test_symbol(recorded, &marker.symbol) {
                continue;
            }
            let held = found.iter().filter(|(at, injection)| {
                *at == marker.at && injection.path.as_deref() == Some(*path)
            });
            renamed.extend(held.map(|(_, injection)| MockInjection {
                symbol: verdict.entry.symbol.clone(),
                ..injection.clone()
            }));
        }
    }
    let injections = found.into_iter().map(|(_, injection)| injection);
    Ok(MockInspection {
        injections: merged(injections.chain(renamed)),
        tests: stated(run.as_ref(), &verdicts),
    })
}

/// The statement a record carries. A symbol with several results is inspected
/// only when each of them is.
#[implements("FR-032-AC-35")]
fn stated(run: Option<&RunRecord>, verdicts: &[Verdict<'_>]) -> InspectedTests {
    let mut not_inspected: BTreeMap<&SymbolId, UninspectedTest> = BTreeMap::new();
    for verdict in verdicts {
        if let Some((reason, path)) = &verdict.unread {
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

/// The explicit stand-ins inside one file's test functions.
fn stand_ins(
    text: &str,
    path: &str,
    markers: &[TestMarker],
    suite: &SuiteId,
) -> Vec<(usize, MockInjection)> {
    if markers.is_empty() {
        return Vec::new();
    }
    call_regex()
        .captures_iter(text)
        .filter_map(|capture| {
            let (whole, identifier) = (capture.get(0)?, capture.get(1)?);
            if !looks_like_stand_in(identifier.as_str()) {
                return None;
            }
            let marker = nearest_marker(markers, whole.start())?;
            let injection = MockInjection {
                suite: suite.clone(),
                symbol: SymbolId::new(marker.symbol.clone()),
                injects: vec![identifier.as_str().to_owned()],
                path: Some(path.to_owned()),
                line: Some(line_of(text, whole.start())),
            };
            Some((marker.at, injection))
        })
        .collect()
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

/// A qualified call: a capitalized type, one or more `::`/`.` segments, `(`.
fn call_regex() -> Regex {
    #[expect(
        clippy::expect_used,
        reason = "a literal pattern that fails to compile is a build-time defect, not a runtime condition, and the test below exercises it"
    )]
    Regex::new(r"\b([A-Z][A-Za-z0-9_]*(?:(?:::|\.)[A-Za-z_][A-Za-z0-9_]*)+)\s*\(")
        .expect("the call pattern is a literal")
}

/// The 1-based line an offset falls on.
fn line_of(text: &str, at: usize) -> u64 {
    let prefix = text.get(..at).unwrap_or(text);
    u64::try_from(prefix.matches('\n').count() + 1).unwrap_or(u64::MAX)
}

/// The innermost test span containing an offset, or `None` outside every test.
fn nearest_marker(markers: &[TestMarker], at: usize) -> Option<&TestMarker> {
    let mut found = None;
    for marker in markers {
        if marker.at > at {
            break;
        }
        if at <= marker.end {
            found = Some(marker);
        }
    }
    found
}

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
