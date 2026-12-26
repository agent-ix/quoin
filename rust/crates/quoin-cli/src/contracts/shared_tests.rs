// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The tests that run changed shared test code: a fixture class, a suite or a hook
//! (FR-272-AC-17). Such code carries no mark of its own, so a change of a fixture
//! once left a report complete that named none of the requirements it tests.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use ix_trace_rs::implements;
use quoin_quire::contract_impact::{
    FileChange, ImpactFinding, ImpactInput, ImpactReason, ImpactReport, RevisionSide,
    SourceSnapshot, Symbol, SymbolKind, TraceabilityModel, analyze, extract_file, language_of,
};

use super::git;
use super::written::code_path;

/// How many files a gap names.
const NAMED_FILES: usize = 5;
const GTEST_FIXTURE_MACROS: [&str; 4] = ["TEST_F", "TEST_P", "TYPED_TEST", "TYPED_TEST_P"];
const MAX_FIXTURE_ARGUMENT_CHARS: usize = 256;

/// Path and qualified name of a symbol.
type TestSite = (String, String);
pub(super) type Runs = BTreeMap<(RevisionSide, String, String), BTreeSet<TestSite>>;

/// The fixture users on the revisions where the fixture changes, with any failed reads.
pub(super) fn runs(
    report: &ImpactReport,
    [base, head]: [&SourceSnapshot; 2],
    changes: &[FileChange],
    model: &TraceabilityModel,
    spec_ids: &BTreeSet<String>,
) -> (Runs, Vec<(RevisionSide, String)>) {
    let mut runs = Runs::new();
    let mut gaps = Vec::new();
    if has_shared_code(report) {
        for (side, snapshot, other) in [
            (RevisionSide::Base, base, head),
            (RevisionSide::Head, head, base),
        ] {
            match revision_runs(side, snapshot, other, changes, model, spec_ids) {
                Ok(found) => runs.extend(found),
                Err(error) => gaps.push((side, error)),
            }
        }
    }
    (runs, gaps)
}

/// The runner-oriented two-revision report unions base and head fixture users and
/// drops deleted tests. Ask Quire only about the changed lines in this revision.
#[implements("FR-272-AC-17")]
fn revision_runs(
    side: RevisionSide,
    snapshot: &SourceSnapshot,
    other: &SourceSnapshot,
    changes: &[FileChange],
    model: &TraceabilityModel,
    spec_ids: &BTreeSet<String>,
) -> Result<Runs, String> {
    let changes: Vec<_> = changes
        .iter()
        .filter_map(|change| {
            let lines = match side {
                RevisionSide::Base => change.base,
                RevisionSide::Head => change.head,
            }?;
            Some(FileChange {
                path: change.path.clone(),
                base: None,
                head: Some(lines),
            })
        })
        .collect();
    let empty = SourceSnapshot {
        revision: other.revision.clone(),
        files: BTreeMap::new(),
    };
    let report = analyze(ImpactInput {
        base: Some(&empty),
        head: Some(snapshot),
        changes: &changes,
        traceability: model,
        available_spec_ids: spec_ids,
        unavailable_spec_ids: &BTreeSet::new(),
        caller_search_depth: None,
    })
    .map_err(|error| error.to_string())?;
    let mut runs = Runs::new();
    for test in &report.selected_tests {
        for reason in &test.reasons {
            if let ImpactReason::SharedTestCode {
                changed_path,
                shared_symbol,
                ..
            } = reason
            {
                runs.entry((side, changed_path.clone(), shared_symbol.clone()))
                    .or_default()
                    .insert((test.path.clone(), test.name.clone()));
            }
        }
    }
    Ok(runs)
}

/// Whether the two-side report shows shared code that needs a side-specific read.
fn has_shared_code(report: &ImpactReport) -> bool {
    report
        .findings
        .iter()
        .any(|finding| matches!(finding, ImpactFinding::SharedTestCodeChanged { .. }))
        || report.selected_tests.iter().any(|test| {
            test.reasons
                .iter()
                .any(|reason| matches!(reason, ImpactReason::SharedTestCode { .. }))
        })
}

/// The changed shared code with tests that the report cannot name: the side, the
/// path and the reason. Quire reports each piece of shared code for which it cannot
/// prove that it found every test. For a class that is always so, because another
/// file can extend it, and here the other files of the revision are known.
#[implements("FR-272-AC-17")]
pub(super) fn gaps(
    repo: &Path,
    report: &ImpactReport,
    sides: [(&SourceSnapshot, &git::Tree); 2],
    runs: &Runs,
    is_outside: &mut impl FnMut(RevisionSide, &str) -> bool,
) -> BTreeSet<(RevisionSide, String, String)> {
    let [base, head] = sides;
    let mut gaps = BTreeSet::new();
    let mut base_fixtures = None;
    let mut head_fixtures = None;
    let keys: BTreeSet<_> = report
        .findings
        .iter()
        .filter_map(|finding| match finding {
            ImpactFinding::SharedTestCodeChanged { path, symbol, .. } => {
                Some((path.as_str(), symbol.as_str()))
            }
            _ => None,
        })
        .chain(
            runs.keys()
                .map(|(_, path, symbol)| (path.as_str(), symbol.as_str())),
        )
        .collect();
    let changed: BTreeSet<_> = report
        .changed_symbols
        .iter()
        .map(|item| {
            (
                item.side,
                item.path.as_str(),
                item.name.as_str(),
                item.kind.as_str(),
                item.lines.start,
            )
        })
        .collect();
    for (side, path, symbol, kind, line) in changed {
        // The marks of a changed test are read, also when other classes inherit it.
        if kind == "test_function" {
            continue;
        }
        let ((snapshot, tree), fixtures) = match side {
            RevisionSide::Base => (base, &mut base_fixtures),
            RevisionSide::Head => (head, &mut head_fixtures),
        };
        let class = symbol.rsplit('.').next().unwrap_or(symbol);
        let container = kind == "container";
        let mut reasons = Vec::new();
        if !keys.contains(&(path, symbol)) {
            if !(container && cpp(path)) {
                continue;
            }
            match fixtures
                .get_or_insert_with(|| gtest_fixtures(repo, tree, |file| is_outside(side, file)))
            {
                Ok(fixtures)
                    if fixtures.contains(class) || declares_gtest_base(snapshot, path, line) => {}
                Ok(_) => continue,
                Err(error) => {
                    reasons.push(format!("GoogleTest fixture users are unknown: {error}"));
                }
            }
        }
        if !runs.contains_key(&(side, path.to_owned(), symbol.to_owned())) {
            reasons.push("no test that runs it is in the changed files".to_owned());
        }
        if container {
            if is_script(path) {
                reasons.push("it can hold tests that Quire does not read".to_owned());
            } else {
                reasons.extend(unread_users(repo, snapshot, tree, class, |file| {
                    is_outside(side, file)
                }));
            }
        }
        if !reasons.is_empty() {
            let why = reasons.join("; ");
            let detail = format!(
                "changed shared test code {symbol}: {why}, so the report can miss requirements \
                 that its tests verify"
            );
            gaps.insert((side, path.to_owned(), detail));
        }
    }
    gaps
}

fn cpp(path: &str) -> bool {
    language_of(Path::new(path)).is_some_and(|language| language.as_str() == "cpp")
}

/// A direct `GoogleTest` fixture declaration is shared code even with no known users.
fn declares_gtest_base(snapshot: &SourceSnapshot, path: &str, line: usize) -> bool {
    snapshot.files.get(path).is_some_and(|source| {
        let head: String = source
            .lines()
            .skip(line.saturating_sub(1))
            .flat_map(|line| line.chars().chain(['\n']))
            .take_while(|c| !matches!(c, '{' | ';'))
            .filter(|c| !c.is_whitespace())
            .collect();
        head.contains("testing::Test")
    })
}

/// `GoogleTest` fixture users with no definition of their fixture in the same
/// file. Quire's test symbols identify users of an aliased or indirect fixture.
fn gtest_fixtures(
    repo: &Path,
    tree: &git::Tree,
    mut is_outside: impl FnMut(&str) -> bool,
) -> Result<BTreeSet<String>, git::ReadError> {
    let entries = tree.entries.as_ref().map_err(|error| *error)?;
    let mut fixtures = BTreeSet::new();
    let mut budget = git::MAX_INPUT_BYTES;
    for path in git::files_with_words(repo, &tree.revision, &GTEST_FIXTURE_MACROS)? {
        let Some(language) = language_of(Path::new(&path)).filter(|lang| lang.as_str() == "cpp")
        else {
            continue;
        };
        if is_outside(&path) {
            continue;
        }
        let entry = entries.get(&path).ok_or(git::ReadError::Object)?;
        let source = git::blob(repo, entry, &mut budget)?;
        let extraction = extract_file(&path, language, &source);
        let definitions: BTreeSet<_> = extraction
            .symbols
            .iter()
            .filter(|symbol| symbol.kind == SymbolKind::Container)
            .map(Symbol::bare_name)
            .collect();
        let lines: Vec<_> = source.lines().collect();
        let extracted = extraction
            .symbols
            .iter()
            .filter(|symbol| symbol.kind == SymbolKind::TestFunction)
            .filter_map(|test| {
                let line = lines.get(test.line.saturating_sub(1))?;
                gtest_arguments(line)?;
                test.qualified_name
                    .split_once('.')
                    .map(|(name, _)| name.to_owned())
            });
        // Quire has no macro fact without a direct GoogleTest include. A fixture
        // macro can still come through a header: use the spelling to report the
        // possible user, without using it to seed any test marks.
        let possible = lines.iter().enumerate().filter_map(|(at, line)| {
            possible_gtest_fixture(line, lines.get(at + 1..).unwrap_or_default())
        });
        for fixture in extracted.chain(possible) {
            if !definitions.contains(fixture.as_str()) {
                fixtures.insert(fixture);
            }
        }
    }
    Ok(fixtures)
}

fn gtest_arguments(line: &str) -> Option<&str> {
    let (name, arguments) = line.trim_start().split_once('(')?;
    GTEST_FIXTURE_MACROS
        .contains(&name.trim_end())
        .then_some(arguments)
}

fn possible_gtest_fixture(line: &str, following: &[&str]) -> Option<String> {
    let first = gtest_arguments(line)?;
    let arguments: String = std::iter::once(first)
        .chain(following.iter().copied())
        .flat_map(|part| part.chars().chain(['\n']))
        .take(MAX_FIXTURE_ARGUMENT_CHARS)
        .collect();
    let (fixture, _) = arguments.split_once(',')?;
    let fixture = fixture.trim();
    (!fixture.is_empty()
        && fixture
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_'))
    .then(|| fixture.to_owned())
}

fn is_script(path: &str) -> bool {
    [".ts", ".tsx", ".js"].iter().any(|end| path.ends_with(end))
}

/// Which source files outside the change name the class, as part of a gap.
fn unread_users(
    repo: &Path,
    snapshot: &SourceSnapshot,
    tree: &git::Tree,
    class: &str,
    mut is_outside: impl FnMut(&str) -> bool,
) -> Option<String> {
    let files = match git::files_with_word(repo, &snapshot.revision, class) {
        Ok(found) => found,
        Err(error) => return Some(format!("the other files that name it are unknown: {error}")),
    };
    let mut budget = git::MAX_INPUT_BYTES;
    let users: Vec<String> = files
        .into_iter()
        .filter(|file| {
            code_path(file)
                && !snapshot.files.contains_key(file)
                && !is_outside(file.as_str())
                && !defines_class(repo, tree, file, class, &mut budget)
        })
        .collect();
    let named = users.get(..NAMED_FILES).unwrap_or(&users).join(", ");
    match users.len() {
        0 => None,
        count if count > NAMED_FILES => Some(format!(
            "{count} files outside the change name it, such as {named}"
        )),
        _ => Some(format!("these files outside the change name it: {named}")),
    }
}

/// An independent definition in the candidate file owns its tests. A forward
/// declaration has no body and Quire's C++ adapter emits no container for it.
fn defines_class(
    repo: &Path,
    tree: &git::Tree,
    path: &str,
    class: &str,
    budget: &mut usize,
) -> bool {
    let entry = tree
        .entries
        .as_ref()
        .ok()
        .and_then(|entries| entries.get(path));
    let Some((entry, language)) = entry.zip(language_of(Path::new(path))) else {
        return false;
    };
    git::blob(repo, entry, budget).is_ok_and(|text| {
        extract_file(path, language, &text)
            .symbols
            .iter()
            .any(|symbol| symbol.kind == SymbolKind::Container && symbol.bare_name() == class)
    })
}
