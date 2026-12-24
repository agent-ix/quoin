// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Mocked confirmation: the behaviour the criterion verifies, substituted by
//! the test that verifies it (agent-ix/quoin#204).
//!
//! Pass 2's case: FR-017-AC-7's trusted-UI confirmation had NO implementation,
//! and its test passed by injecting `Confirmation::allow()`. Green test, green
//! AC, absent behaviour.

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;
use quoin_combinatorial::js;
use quoin_evidence::SymbolId;
use quoin_evidence::mock_inspection::is_test_runner;
pub use quoin_evidence::mock_inspection::same_test_symbol;
use quoin_evidence::types::{
    Binding, MockInjection, RunEntry, RunRecord, SuiteUninspected, UninspectedReason,
    UninspectedTest,
};
use quoin_finding_types::UnevaluatedCheck;
use quoin_quire_types::Obligation;

use super::Indexed;

/// How much of an injected identifier must overlap the statement's own words
/// before the injection is read as standing in for the verified behaviour.
///
/// Deliberately high. A test legitimately mocks a clock, a filesystem, a
/// network — all of which share nothing with the statement. What this is
/// looking for is the narrow case where the mock's NAME is the statement's
/// subject, which is what `Confirmation::allow` against a trusted-UI
/// confirmation criterion looks like.
pub const MOCK_SUBJECT_FLOOR: f64 = 0.5;

/// The words every sentence shares, and which therefore say nothing.
const NOISE: [&str; 21] = [
    "the", "a", "an", "and", "or", "of", "to", "for", "in", "is", "be", "shall", "with", "that",
    "it", "its", "on", "by", "as", "not", "new",
];

/// Lowercased word-ish tokens, minus the words every sentence shares.
///
/// `text.split(/[^A-Za-z0-9]+/)`: the separator class is ASCII, so a non-ASCII
/// letter is a separator here and not a word character. Retained behaviour,
/// and the reason this splits on `!char::is_ascii_alphanumeric` rather than on
/// `char::is_alphanumeric`.
#[must_use]
pub fn words(text: &str) -> BTreeSet<String> {
    telling(runs(text))
}

fn runs(text: &str) -> impl Iterator<Item = &str> {
    text.split(|character: char| !character.is_ascii_alphanumeric())
}

fn telling<'a>(words: impl Iterator<Item = &'a str>) -> BTreeSet<String> {
    words
        .map(str::to_lowercase)
        .filter(|token| token.chars().count() > 2 && !NOISE.contains(&token.as_str()))
        .collect()
}

/// The words inside the names of a text: `HTTPClientMock2` gives `http`,
/// `client` and `mock`.
#[implements("FR-032-AC-57")]
fn name_words(text: &str) -> BTreeSet<String> {
    telling(runs(text).flat_map(|run| {
        let bytes = run.as_bytes();
        let mut start = 0;
        let ends: Vec<usize> = (1..=bytes.len())
            .filter(|&at| at == bytes.len() || starts_word(bytes, at))
            .collect();
        ends.into_iter().filter_map(move |end| {
            let word = run.get(start..end);
            start = end;
            word
        })
    }))
}

/// Whether a new word of an ASCII name starts at `at`.
fn starts_word(name: &[u8], at: usize) -> bool {
    let (Some(before), Some(here)) = (at.checked_sub(1).and_then(|at| name.get(at)), name.get(at))
    else {
        return false;
    };
    before.is_ascii_digit() != here.is_ascii_digit()
        || here.is_ascii_uppercase()
            && (before.is_ascii_lowercase() || name.get(at + 1).is_some_and(u8::is_ascii_lowercase))
}

/// The uninspected tests of each suite, by symbol.
pub(super) fn by_symbol(
    suites: &[SuiteUninspected],
) -> BTreeMap<&str, BTreeMap<&str, &UninspectedTest>> {
    let mut out: BTreeMap<&str, BTreeMap<&str, &UninspectedTest>> = BTreeMap::new();
    for suite in suites {
        let tests = suite.tests.iter();
        out.entry(suite.suite.as_str())
            .or_default()
            .extend(tests.map(|test| (test.symbol.as_str(), test)));
    }
    out
}

/// The most tests one reason names; the rest are counted.
const MAX_NAMED_TESTS: usize = 5;

/// Whether every result of `symbol` in `run` is an image result for which no
/// inspection is asked: the run's tool is no test runner, and an inspection of
/// the run, when there is one, found no test of the name.
#[implements("FR-300-AC-3", "FR-032-AC-41")]
fn is_exempt_image(
    run: &RunRecord,
    symbol: &SymbolId,
    uninspected: Option<&BTreeMap<&str, &UninspectedTest>>,
) -> bool {
    let mut results = run
        .entries
        .iter()
        .filter(|entry| entry.symbol == *symbol)
        .peekable();
    let is_image = results.peek().is_some() && results.all(RunEntry::is_image_result);
    // An outdated or unstated inspection is none of this run.
    let is_answered = uninspected
        .and_then(|tests| tests.get(symbol.as_str()))
        .is_some_and(|test| {
            !test.reason.is_outdated() && test.reason != UninspectedReason::NoTestFound
        });
    is_image && !is_answered && !is_test_runner(&run.tool)
}

/// The mocked-confirmation check of an obligation that no inspection answers.
///
/// A suite without an inspection means "nobody looked", and a bound test that
/// its suite's inspection did not read means "could not look". Neither is
/// "nothing was mocked", so the result is recorded under `unevaluated` rather
/// than granting a clean bill (#204).
#[implements("FR-032-AC-39", "FR-032-AC-40", "FR-300-AC-3")]
pub(super) fn uninspected(
    indexed: &Indexed<'_>,
    obligation: &Obligation,
    bindings: &[&Binding],
) -> Option<UnevaluatedCheck> {
    let mut suites: BTreeSet<&str> = BTreeSet::new();
    let mut without_record: BTreeSet<&str> = BTreeSet::new();
    let mut tests: BTreeMap<&str, BTreeMap<&str, &UninspectedTest>> = BTreeMap::new();
    // Finding-shaped scans do not execute test source and therefore cannot
    // inject the behavior under verification.
    let run_backed = bindings
        .iter()
        .filter(|binding| indexed.runs_by_suite.contains_key(binding.suite.as_str()));
    for binding in run_backed {
        let suite = binding.suite.as_str();
        let known = indexed.uninspected.get(suite);
        // An image result is of no test in the source, so none can be read.
        let run = indexed.runs_by_suite.get(suite);
        let needs_inspection =
            |symbol: &&SymbolId| run.is_none_or(|run| !is_exempt_image(run, symbol, known));
        let symbols: Vec<&SymbolId> = binding.symbols.iter().filter(needs_inspection).collect();
        if symbols.is_empty() && !binding.symbols.is_empty() {
            continue;
        }
        let is_inspected = indexed.inspected_suites.iter().any(|seen| seen == suite);
        if known.is_none() && !is_inspected {
            suites.insert(suite);
            without_record.insert(suite);
        }
        for symbol in symbols {
            if let Some(test) = known.and_then(|known| known.get(symbol.as_str())) {
                suites.insert(suite);
                tests
                    .entry(suite)
                    .or_default()
                    .insert(symbol.as_str(), *test);
            }
        }
    }
    if suites.is_empty() {
        return None;
    }
    let sorted = |names: BTreeSet<&str>| {
        let mut names: Vec<String> = names.into_iter().map(str::to_owned).collect();
        names.sort_by(|left, right| js::compare(left, right));
        names
    };
    let mut reasons: Vec<String> = Vec::new();
    if !without_record.is_empty() {
        reasons.push(format!(
            "no current mock inspection exists for {suites}. Run quoin evidence \
             inspect-mocks for each suite.",
            suites = sorted(without_record).join(", ")
        ));
    }
    for (suite, tests) in &tests {
        let named: Vec<String> = tests
            .values()
            .take(MAX_NAMED_TESTS)
            .map(ToString::to_string)
            .collect();
        let more = match tests.len().saturating_sub(named.len()) {
            0 => String::new(),
            more => format!("; and {more} more"),
        };
        let advice = if tests.values().any(|test| test.reason.is_outdated()) {
            format!(" Run quoin evidence inspect-mocks --suite {suite} again.")
        } else {
            String::new()
        };
        reasons.push(format!(
            "tests of {suite} were not inspected for mocks: {}{more}.{advice}",
            named.join("; ")
        ));
    }
    Some(UnevaluatedCheck {
        check: UnevaluatedCheck::MOCKED_CONFIRMATION.to_owned(),
        obligation: obligation.id.clone(),
        suites: sorted(suites),
        reason: reasons.join(" "),
        // The auditor writes exactly the four members it declares; the map is
        // `quoin-finding-types`' passthrough for a member added upstream.
        other: quoin_finding_types::OtherMembers::new(),
    })
}

/// The words that announce a stand-in in the name of a type.
const STAND_IN: [&str; 4] = ["mock", "fake", "stub", "spy"];

/// Does this injected identifier name the statement's own subject?
///
/// The identifier counts with its names as they are written, and with the words
/// inside them. Of a type that announces itself, as `MockBrake::default` does,
/// the name alone is enough: the method says how the mock is made, not what it
/// stands for. The announcing word says nothing of the subject either, so each
/// form also counts without it.
#[implements("FR-032-AC-57")]
fn injects_the_subject(identifier: &str, subject: &BTreeSet<String>) -> bool {
    let type_name = identifier
        .split(['.', ':'])
        .next()
        .map(name_words)
        .filter(|words| STAND_IN.iter().any(|marker| words.contains(*marker)));
    [words(identifier), name_words(identifier)]
        .into_iter()
        .chain(type_name)
        .any(|tokens| {
            let unmarked = tokens
                .iter()
                .filter(|token| !STAND_IN.contains(&token.as_str()))
                .cloned()
                .collect();
            shares_half(&tokens, subject) || shares_half(&unmarked, subject)
        })
}

fn shares_half(tokens: &BTreeSet<String>, subject: &BTreeSet<String>) -> bool {
    if tokens.is_empty() {
        return false;
    }
    let shared = tokens
        .iter()
        .filter(|token| subject.contains(*token))
        .count();
    // Both counts are small, and the ratio is what the retained code compares.
    #[allow(
        clippy::cast_precision_loss,
        reason = "token counts are bounded by an identifier's length; f64 is exact \
                  far past any value either side can take"
    )]
    let ratio = shared as f64 / tokens.len() as f64;
    ratio >= MOCK_SUBJECT_FLOOR
}

/// Bindings whose suite injects a stand-in for this obligation's subject.
///
/// One entry per binding that has one, in binding order — the retained
/// `for…of` over the sorted bindings, keeping the FIRST injection that
/// qualifies for each. An injection under the name of one result of the suite's
/// run in `runs` is that result's alone.
#[implements("FR-032-AC-43")]
#[must_use]
pub fn mocked_bindings<'a>(
    obligation: &Obligation,
    bindings: &[&Binding],
    injections: &'a [MockInjection],
    runs: &BTreeMap<&str, &RunRecord>,
) -> Vec<&'a MockInjection> {
    if injections.is_empty() {
        return Vec::new();
    }
    let mut subject = words(&obligation.statement);
    subject.extend(name_words(&obligation.statement));
    if subject.is_empty() {
        return Vec::new();
    }

    let is_of = |binding: &Binding, symbol: &SymbolId, injection: &MockInjection| {
        let run = runs.get(injection.suite.as_str());
        let results = || {
            let results = run.iter().flat_map(|run| &run.entries);
            results.filter(|entry| entry.symbol == injection.symbol)
        };
        let is_result = || results().next().is_some();
        // A stand-in in the file of a result that is another test's is that test's.
        let path = injection.path.as_deref();
        let mut in_file = results().filter(|it| path.is_some() && it.path.as_deref() == path);
        let is_held = |it: &RunEntry| {
            let ids = it.trace_ids.as_deref();
            binding.holds(symbol.as_str(), path, it.outcome, ids)
        };
        let is_other = in_file.clone().next().is_some() && !in_file.any(is_held);
        (*symbol == injection.symbol && !is_other)
            || (same_test_symbol(symbol.as_str(), injection.symbol.as_str()) && !is_result())
    };
    let mut found = Vec::new();
    for binding in bindings {
        let hit = injections
            .iter()
            .filter(|injection| {
                injection.suite.as_str() == binding.suite.as_str()
                    && binding
                        .symbols
                        .iter()
                        .any(|symbol| is_of(binding, symbol, injection))
            })
            .find(|injection| {
                injection
                    .injects
                    .iter()
                    .any(|identifier| injects_the_subject(identifier, &subject))
            });
        if let Some(hit) = hit {
            found.push(hit);
        }
    }
    found
}

/// The `mocked-confirmation` finding, once every binding is mocked.
///
/// Reported only when EVERY binding is mocked. One suite standing in a
/// dependency while another exercises the real path is ordinary test design,
/// and flagging it would fire on most of the corpus for a reason that has
/// nothing to do with this defect.
///
/// `medium`, not `high`: this is a heuristic over identifiers, and a
/// legitimate mock can share a noun with the statement it appears under.
#[must_use]
pub fn mocked_finding(
    obligation: &Obligation,
    mocked: &[&MockInjection],
) -> Option<quoin_finding_types::Finding> {
    use quoin_finding_types::{Finding, FindingKind, Severity};

    let mut ordered: Vec<&&MockInjection> = mocked.iter().collect();
    ordered.sort_by(|left, right| {
        js::compare(
            left.path.as_deref().unwrap_or_default(),
            right.path.as_deref().unwrap_or_default(),
        )
        .then_with(|| left.line.unwrap_or(0).cmp(&right.line.unwrap_or(0)))
        .then_with(|| js::compare(left.symbol.as_str(), right.symbol.as_str()))
    });
    let located = *ordered.first()?;

    // `located.path ? … : {}` and `located.line ? … : {}` — the empty string
    // and zero are falsy, so neither is written as a key.
    let path = located.path.as_deref().filter(|path| !path.is_empty());
    let line = located.line.filter(|line| *line != 0);
    let symbol = located.symbol.as_str();
    let change_target = match (path, line) {
        (Some(path), Some(line)) => format!("{path}:{line} in {symbol}"),
        (Some(path), None) => format!("{path} in {symbol}"),
        (None, _) => symbol.to_owned(),
    };

    let mut injects: Vec<String> = mocked
        .iter()
        .map(|injection| {
            let locus = match (
                injection.path.as_deref().filter(|path| !path.is_empty()),
                injection.line.filter(|line| *line != 0),
            ) {
                (Some(path), Some(line)) => format!("{path}:{line} "),
                (Some(path), None) => format!("{path} "),
                (None, _) => String::new(),
            };
            format!(
                "{locus}{symbol} injects {what}",
                symbol = injection.symbol,
                what = injection.injects.join(", ")
            )
        })
        .collect();
    injects.sort_by(|left, right| js::compare(left, right));

    let mut finding = Finding::new(
        FindingKind::MOCKED_CONFIRMATION,
        &obligation.id,
        Severity::medium(),
        format!(
            "{id} is discharged only by tests that inject a stand-in for the behaviour it \
             verifies: {injects}. A test that substitutes the behaviour under verification \
             passes whether or not that behaviour exists.",
            id = obligation.id,
            injects = injects.join("; ")
        ),
    );
    finding.path = path.map(ToOwned::to_owned);
    finding.line = line;
    finding.symbol = Some(symbol.to_owned());
    finding.subject = Some(format!("{} evidence", obligation.id));
    finding.change_target = Some(change_target);
    finding.next_diagnostic_step = Some(format!(
        "inspect whether the real behaviour for {id} exists; add or bind an independent test \
         that exercises it without substituting the behaviour under verification",
        id = obligation.id
    ));
    Some(finding)
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]
mod tests {
    use ix_trace_rs::trace;

    use super::{name_words, same_test_symbol, words};

    #[trace("FR-032-AC-57")]
    #[test]
    fn a_name_is_split_at_case_changes_digits_and_separators() {
        for (name, expected) in [
            ("MockBrake", vec!["brake", "mock"]),
            ("mockBrake", vec!["brake", "mock"]),
            ("mock_brake", vec!["brake", "mock"]),
            ("MOCK_BRAKE", vec!["brake", "mock"]),
            ("HTTPClientMock", vec!["client", "http", "mock"]),
            ("ClientHTTP", vec!["client", "http"]),
            ("Brake2Press", vec!["brake", "press"]),
            ("MockBrake::new", vec!["brake", "mock"]),
            ("T7", vec![]),
            ("", vec![]),
        ] {
            let found: Vec<String> = name_words(name).into_iter().collect();
            assert_eq!(found, expected, "{name}");
        }
    }

    #[test]
    fn short_words_and_noise_words_are_dropped() {
        let found = words("The user shall be shown a Confirmation dialog");
        assert!(found.contains("confirmation"));
        assert!(found.contains("user"));
        assert!(found.contains("dialog"));
        assert!(!found.contains("the"), "noise word");
        assert!(!found.contains("be"), "two letters");
        assert!(!found.contains("shall"), "noise word");
    }

    #[test]
    fn a_non_ascii_letter_separates_words_as_the_retained_split_does() {
        // `/[^A-Za-z0-9]+/` is an ASCII class: `caf\u{e9}bar` splits in two.
        let found = words("caf\u{e9}bar");
        assert!(found.contains("caf"));
        assert!(found.contains("bar"));
    }

    #[test]
    fn a_terminal_qualification_joins_and_a_substring_does_not() {
        assert!(same_test_symbol("module::test_name", "test_name"));
        assert!(same_test_symbol("test_name", "module::test_name"));
        assert!(same_test_symbol("test_name", "test_name"));
        assert!(
            !same_test_symbol("module::test_name_longer", "test_name"),
            "a substring must not accuse a whole suite"
        );
        assert!(!same_test_symbol("a::b", "c::d"));
    }
}
