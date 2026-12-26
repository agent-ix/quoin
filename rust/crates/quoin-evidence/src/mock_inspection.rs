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
mod python_mocks;
mod rust_path;
mod title;
mod tools;
mod unread;

use std::collections::{BTreeMap, BTreeSet, HashSet};

use ix_trace_rs::implements;

use self::files::Files;
use self::lexer::{Language, Lexed};
use self::markers::{Scope, TestMarker, aliases, enclosing, pattern, test_markers};
use self::proof::{Index, State, Verdict, decide};
use self::rust_path::RustPaths;
pub use self::tools::is_test_runner;
use self::tools::{has_exempt_results, test_entries};
use crate::error::EvidenceError;
use crate::ids::{SuiteId, SymbolId};
use crate::source::EvidenceSource;
use crate::store::{latest_mock_inspection, latest_run, list_recorded_suites};
use crate::types::{
    Binding, InspectedTests, MockInjection, RunEntry, RunRecord, SuiteUninspected,
    UninspectedReason, UninspectedTest,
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

/// Whether a symbol's results are of a built image that requires no inspection
/// of a source test. A current inspection that found a test of the name takes
/// precedence over the exemption.
#[implements("FR-300-AC-3", "FR-032-AC-41")]
#[must_use]
pub fn is_exempt_image(
    run: &RunRecord,
    symbol: &SymbolId,
    uninspected: Option<UninspectedReason>,
) -> bool {
    let mut results = run.entries.iter().filter(|entry| entry.symbol == *symbol);
    let answered = uninspected
        .is_some_and(|reason| !reason.is_outdated() && reason != UninspectedReason::NoTestFound);
    !answered
        && !is_test_runner(&run.tool)
        && results.next().is_some_and(RunEntry::is_image_result)
        && results.all(RunEntry::is_image_result)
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
    let outdated = |symbol| UninspectedTest::new(symbol, UninspectedReason::Outdated, None);
    if stated.run.as_ref() != Some(&run.timestamp) {
        return symbols.into_iter().map(outdated).collect();
    }
    let inspected: BTreeSet<&SymbolId> = stated.inspected.iter().collect();
    let named: BTreeMap<&SymbolId, &UninspectedTest> = stated
        .not_inspected
        .iter()
        .map(|test| (&test.symbol, test))
        .collect();
    symbols
        .into_iter()
        .filter(|symbol| !inspected.contains(symbol))
        .filter_map(|symbol| match named.get(symbol) {
            Some(test) => Some((*test).clone()),
            // The inspection of this run found that it is no test's result.
            None if has_exempt_results(run) => None,
            None => Some(outdated(symbol)),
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

/// What the files that are read hold.
#[derive(Default)]
struct Sources {
    tests: Vec<Test>,
    paths: RustPaths,
    /// By file, where its code uses a stand-in, in order.
    uses: BTreeMap<String, Vec<Use>>,
}

impl Sources {
    /// By file, the line of the first stand-in that is in none of the test
    /// functions that `ran`. The source alone does not say that a function is a
    /// test: a pytest fixture can be named like one.
    #[implements("FR-032-AC-50")]
    fn unplaced(&self, ran: &HashSet<usize>) -> BTreeMap<&str, u64> {
        let is_placed = |one: &Use| one.around.iter().any(|test| ran.contains(test));
        let files = self.uses.iter();
        let unplaced = files.filter_map(|(path, uses)| {
            let first = uses.iter().find(|one| !is_placed(one))?;
            Some((path.as_str(), first.line))
        });
        unplaced.collect()
    }
}

/// One use of a stand-in in code.
struct Use {
    line: u64,
    /// The test functions around it, as indices of [`Sources::tests`].
    around: Vec<usize>,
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
#[implements("FR-032-AC-16", "FR-032-AC-67")]
pub fn inspect_mocks<S: EvidenceSource + ?Sized>(
    source: &S,
    suite: &SuiteId,
) -> Result<MockInspection, EvidenceError> {
    if crate::external::suites(source)?.contains_key(suite.as_str()) {
        let run = latest_run(source, suite, &mut Vec::new())?;
        let symbols: BTreeSet<_> = run
            .iter()
            .flat_map(test_entries)
            .map(|entry| &entry.symbol)
            .collect();
        return Ok(MockInspection {
            injections: Vec::new(),
            tests: InspectedTests {
                run: run.as_ref().map(|run| run.timestamp.clone()),
                inspected: Vec::new(),
                not_inspected: symbols
                    .into_iter()
                    .map(|symbol| {
                        UninspectedTest::new(symbol, UninspectedReason::ExternalSource, None)
                    })
                    .collect(),
            },
        });
    }
    let (read, unread): (Vec<String>, Vec<String>) = source
        .source_files()?
        .into_iter()
        .partition(|path| Language::of(path).is_some());
    let mut files = Files::new(source, read.iter().cloned().collect())?;
    let sources = sources_of(source, &read, &mut files)?;
    let run = latest_run(source, suite, &mut Vec::new())?;
    let verdicts = match &run {
        Some(run) => {
            let index = Index::new(&sources);
            decide(source, run, &index, &mut files, &unread)?
        }
        None => Vec::new(),
    };
    Ok(MockInspection {
        injections: injections(suite, &sources.tests, run.as_ref(), &verdicts),
        tests: stated(run.as_ref(), &verdicts),
    })
}

/// Read every file whose language is known.
fn sources_of<S: EvidenceSource + ?Sized>(
    source: &S,
    read: &[String],
    files: &mut Files<'_, S>,
) -> Result<Sources, EvidenceError> {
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
    let mut uses = BTreeMap::new();
    for ((path, language, _), lexed) in sources.iter().zip(&lexed) {
        let markers = test_markers(lexed, *language, &known);
        let (held, in_code) = stand_ins(lexed, *language, &markers, tests.len());
        uses.insert((*path).clone(), in_code);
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
    Ok(Sources { tests, paths, uses })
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
    let mut recorded: HashSet<(&str, u64, &str)> = HashSet::new();
    for verdict in verdicts {
        if let State::Inspected(stand_ins) | State::Unplaced(_, _, stand_ins) = &verdict.state {
            let symbol = verdict.entry.symbol.as_str();
            for (path, stand_in) in stand_ins {
                recorded.insert((path, stand_in.line, &stand_in.name));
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
        let path = test.path.as_str();
        let is_joined = symbol.rsplit("::").any(|end| joined.contains(end));
        for held in &test.stand_ins {
            if !recorded.contains(&(path, held.line, held.name.as_str())) {
                // A name that joins no result: this test is not that one.
                let placed = format!("{symbol} ({path}:{})", held.line);
                let symbol = if is_joined { &placed } else { symbol };
                found.push(injection(symbol, path, held));
            }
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
        let symbol = &verdict.entry.symbol;
        let test = match &verdict.state {
            State::NotInspected(reason, path) => {
                UninspectedTest::new(symbol, *reason, path.clone())
            }
            State::Unplaced(path, line, _) => UninspectedTest {
                line: Some(*line),
                ..UninspectedTest::new(
                    symbol,
                    UninspectedReason::UnplacedStandIn,
                    Some(path.clone()),
                )
            },
            State::Inspected(_) | State::Exempt => continue,
        };
        not_inspected.entry(symbol).or_insert(test);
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

/// The stand-ins inside each of one file's test functions, and each use of one
/// in the file's code: a comment or a string uses nothing. `first` is the index
/// of the file's first test among those of the repository.
#[implements("FR-032-AC-50")]
fn stand_ins(
    source: &Lexed<'_>,
    language: Language,
    markers: &[TestMarker],
    first: usize,
) -> (Vec<Vec<StandIn>>, Vec<Use>) {
    let mut held = vec![Vec::new(); markers.len()];
    let mut uses = Vec::new();
    // Each with its offset, its name and whether it is in code.
    let mut names: Vec<(usize, String, bool)> = stand_in_names(source.text)
        .map(|(at, name)| {
            let is_code = source.code_from(at).starts_with(name);
            (at, name.to_owned(), is_code)
        })
        .collect();
    if language == Language::Python {
        let found = python_mocks::stand_ins(source).into_iter();
        names.extend(found.map(|(at, name)| (at, name, true)));
        names.sort();
    }
    let numbered = markers.iter().enumerate();
    let spans = numbered.filter(|(_, marker)| marker.end.is_some());
    let spans = spans.map(|(name, marker)| Scope {
        at: marker.at,
        end: marker.end,
        name,
    });
    let around = enclosing(spans.collect(), names.iter().map(|(at, ..)| *at));
    let mut line = 1;
    let mut counted = 0;
    for ((at, name, is_code), around) in names.into_iter().zip(around) {
        let between = source.text.get(counted..at).unwrap_or("");
        line += between
            .bytes()
            .map(|byte| u64::from(byte == b'\n'))
            .sum::<u64>();
        counted = at;
        let stand_in = StandIn { name, line };
        for test in &around {
            if let Some(held) = held.get_mut(*test) {
                held.push(stand_in.clone());
            }
        }
        if is_code {
            let around = around.into_iter().map(|test| first + test).collect();
            uses.push(Use { line, around });
        }
    }
    (held, uses)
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
