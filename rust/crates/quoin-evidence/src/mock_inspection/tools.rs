// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! What the tool of a run says about its results: whether they are results of
//! test functions, and in which languages those can be.

use ix_trace_rs::implements;

use super::lexer::Language;
use crate::adapters::reports_tests;
use crate::types::{MUTATION_SCORE_METRIC, RunEntry, RunRecord};

/// What a known tool runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Runs {
    /// Test functions in these languages, and nothing else.
    Tests(&'static [Language]),
    /// Proof harnesses.
    Proofs,
}

const RUST: &[Language] = &[Language::Rust];
const PYTHON: &[Language] = &[Language::Python];
const SCRIPT: &[Language] = &[Language::Script];
const NOT_READ: &[Language] = &[];

/// Node's own test runner.
const NODE: &str = "node";

/// The tools this knows, by name in lower case with a space for `-` and `_`. A
/// longer name stands before one that it starts with.
#[implements("FR-032-AC-37")]
const TOOLS: &[(&str, Runs)] = &[
    ("cargo nextest", Runs::Tests(RUST)),
    ("nextest", Runs::Tests(RUST)),
    ("cargo test", Runs::Tests(RUST)),
    ("cargo kani", Runs::Proofs),
    ("kani", Runs::Proofs),
    ("cargo verus", Runs::Proofs),
    ("verus", Runs::Proofs),
    ("cargo creusot", Runs::Proofs),
    ("cargo prusti", Runs::Proofs),
    ("pytest", Runs::Tests(PYTHON)),
    ("py.test", Runs::Tests(PYTHON)),
    ("unittest", Runs::Tests(PYTHON)),
    ("jest", Runs::Tests(SCRIPT)),
    ("vitest", Runs::Tests(SCRIPT)),
    ("mocha", Runs::Tests(SCRIPT)),
    (NODE, Runs::Tests(SCRIPT)),
    ("playwright", Runs::Tests(SCRIPT)),
    ("@playwright/test", Runs::Tests(SCRIPT)),
    ("ctest", Runs::Tests(NOT_READ)),
    ("googletest", Runs::Tests(NOT_READ)),
    ("google test", Runs::Tests(NOT_READ)),
    ("gtest", Runs::Tests(NOT_READ)),
    ("unity", Runs::Tests(NOT_READ)),
    ("cpputest", Runs::Tests(NOT_READ)),
    ("catch2", Runs::Tests(NOT_READ)),
    ("gotestsum", Runs::Tests(NOT_READ)),
    ("go test", Runs::Tests(NOT_READ)),
];

/// Commands that only start the tool named after them.
const LAUNCHERS: [&str; 14] = [
    "-m", "bunx", "dlx", "env", "exec", "npm", "npx", "pipenv", "pnpm", "poetry", "py", "run",
    "uv", "yarn",
];

/// Evidence kinds whose results are a person's, a compiler's or an analysis
/// tool's, and name no test function.
const KINDS_WITHOUT_TESTS: [&str; 6] = [
    "Analysis",
    "Compile",
    "Eval",
    "Inspection",
    "Manual",
    "Static",
];

/// The table's row for a tool as a run records it: a name, with or without a
/// folder, a launcher and a version.
fn known(tool: &str) -> Option<(&'static str, Runs)> {
    let tool = tool.to_lowercase();
    let words = tool.split_whitespace().map(|word| {
        // `@playwright/test` is a package name and no path.
        let name = word.rsplit(['/', '\\']).next().unwrap_or(word);
        let name = if word.starts_with('@') { word } else { name };
        name.strip_suffix(".exe").unwrap_or(name)
    });
    let words = words
        .skip_while(|word| LAUNCHERS.contains(word) || word.starts_with("python"))
        .filter(|word| !word.starts_with('+'));
    let name = words.collect::<Vec<_>>().join(" ").replace(['-', '_'], " ");
    let is_named = |known: &str| {
        let rest = name.strip_prefix(known);
        rest.is_some_and(|rest| rest.is_empty() || rest.starts_with([' ', '@']))
    };
    let mut rows = TOOLS.iter();
    rows.find(|(known, _)| is_named(known)).copied()
}

/// Whether the table names `tool` as a runner of test functions.
#[implements("FR-300-AC-3")]
#[must_use]
pub fn is_test_runner(tool: &str) -> bool {
    matches!(known(tool), Some((_, Runs::Tests(_))))
}

/// The languages a run's tests can be in, or `None` when its tool does not say.
pub(super) fn languages(run: &RunRecord) -> Option<&'static [Language]> {
    match known(&run.tool)?.1 {
        Runs::Tests(languages) => Some(languages),
        Runs::Proofs => Some(RUST),
    }
}

/// The name of a result without what is no part of it: Node's report gives
/// every test the class `test`.
#[implements("FR-032-AC-37")]
pub(super) fn own_name<'n>(run: &RunRecord, symbol: &'n str) -> &'n str {
    let is_node = known(&run.tool).is_some_and(|(name, _)| name == NODE);
    let own = symbol.strip_prefix("test::").filter(|_| is_node);
    own.unwrap_or(symbol)
}

/// The entries of a run that can be results of test functions.
#[implements("FR-032-AC-41", "FR-280-AC-31")]
pub(super) fn test_entries(run: &RunRecord) -> impl Iterator<Item = &RunEntry> {
    let entries = run.entries.iter().filter(|_| reports_tests(&run.tool));
    entries.filter(|entry| entry.metric.as_deref() != Some(MUTATION_SCORE_METRIC))
}

/// Whether the run says, by its tool or its kind, that a result which leads to
/// no test function is none of one.
#[implements("FR-032-AC-41")]
pub(super) fn has_exempt_results(run: &RunRecord) -> bool {
    match known(&run.tool) {
        Some((_, Runs::Tests(_))) => false,
        Some((_, Runs::Proofs)) => true,
        None => {
            let kind = run.evidence_kind.as_deref();
            kind.is_some_and(|kind| KINDS_WITHOUT_TESTS.contains(&kind))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{NOT_READ, PYTHON, RUST, Runs, SCRIPT, known};

    #[test]
    fn a_tool_is_known_under_each_of_its_spellings() {
        for (tool, runs) in [
            ("cargo-nextest 0.9.100", Some(Runs::Tests(RUST))),
            ("cargo nextest 0.9.100", Some(Runs::Tests(RUST))),
            ("cargo +nightly test 1.93.0", Some(Runs::Tests(RUST))),
            ("cargo-test", Some(Runs::Tests(RUST))),
            ("cargo 1.93.0", None),
            ("cargo-kani 0.55.0", Some(Runs::Proofs)),
            ("/opt/venv/bin/pytest 8.3.2", Some(Runs::Tests(PYTHON))),
            ("python3.12 -m unittest 3.12.1", Some(Runs::Tests(PYTHON))),
            ("uv run pytest 8.3.2", Some(Runs::Tests(PYTHON))),
            ("PyTest@8.3.2", Some(Runs::Tests(PYTHON))),
            ("npx vitest 3.2.4", Some(Runs::Tests(SCRIPT))),
            ("@playwright/test 1.49.0", Some(Runs::Tests(SCRIPT))),
            ("C:\\tools\\ctest.exe 3.28.1", Some(Runs::Tests(NOT_READ))),
            ("CppUTest 4.0", Some(Runs::Tests(NOT_READ))),
            ("node 22.22.1", Some(Runs::Tests(SCRIPT))),
            ("cargonaut 1.0.0", None),
            ("jester 1.0.0", None),
            ("my pytest 1.0.0", None),
            ("", None),
        ] {
            assert_eq!(known(tool).map(|row| row.1), runs, "{tool}");
        }
    }
}
