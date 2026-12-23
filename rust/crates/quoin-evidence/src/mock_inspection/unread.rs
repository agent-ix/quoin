// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Whether a file in a language that the inspection does not read could define
//! a test of a given name.

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;

use crate::error::EvidenceError;
use crate::source::EvidenceSource;

/// Names to look for, keyed by their first word.
#[derive(Default)]
pub(super) struct Names(BTreeMap<String, BTreeSet<String>>);

fn is_word(character: char) -> bool {
    character.is_alphanumeric() || character == '_'
}

fn words(text: &str) -> impl DoubleEndedIterator<Item = &str> {
    text.split(|c: char| !is_word(c))
        .filter(|word| !word.is_empty())
}

impl Names {
    pub(super) fn add(&mut self, name: String) {
        let first = words(&name).next().map(str::to_owned);
        if let Some(first) = first {
            self.0.entry(first).or_default().insert(name);
        }
    }

    /// The first file that could define each name.
    pub(super) fn find_in<S: EvidenceSource + ?Sized>(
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
            let mut code = None;
            for name in found.iter().filter_map(|word| self.0.get(*word)).flatten() {
                if held.contains_key(name) || !text.contains(name.as_str()) {
                    continue;
                }
                let code = code.get_or_insert_with(|| without_comments(&text, path));
                if could_define(code, name, path) {
                    held.insert(name.clone(), path.clone());
                }
            }
        }
        Ok(held)
    }
}

fn extension(path: &str) -> &str {
    path.rsplit_once('.').map_or("", |(_, extension)| extension)
}

/// What starts a comment that ends with its line.
fn line_comment(path: &str) -> &'static str {
    match extension(path) {
        "rb" | "pl" | "t" | "r" | "jl" | "ex" | "exs" | "bats" | "cmake" | "txt" | "build"
        | "robot" | "feature" => "#",
        "lua" | "hs" | "adb" | "ads" | "vhd" | "lean" => "--",
        "erl" => "%",
        "clj" => ";",
        _ => "//",
    }
}

/// `text` without its comments. A quote ends at the latest with its line.
fn without_comments(text: &str, path: &str) -> String {
    let line = line_comment(path);
    let mut out = String::with_capacity(text.len());
    let mut quote: Option<char> = None;
    let mut rest = text;
    while let Some(character) = rest.chars().next() {
        if quote.is_none() && rest.starts_with(line) {
            rest = rest
                .find('\n')
                .and_then(|end| rest.get(end..))
                .unwrap_or("");
            continue;
        }
        if quote.is_none() && line == "//" && rest.starts_with("/*") {
            rest = rest
                .find("*/")
                .and_then(|end| rest.get(end + 2..))
                .unwrap_or("");
            out.push(' ');
            continue;
        }
        let mut length = character.len_utf8();
        match character {
            '\n' => quote = None,
            '\\' if quote.is_some() => {
                let escaped = rest.get(length..).and_then(|rest| rest.chars().next());
                length += escaped.map_or(0, char::len_utf8);
            }
            '"' | '\'' if quote.is_none() => quote = Some(character),
            _ if quote == Some(character) => quote = None,
            _ => {}
        }
        out.push_str(rest.get(..length).unwrap_or(""));
        rest = rest.get(length..).unwrap_or("");
    }
    out
}

/// Whether `code` holds `name` where a test's name can stand: as the name of a
/// function, as an argument of a macro, or as a quoted title.
#[implements("FR-032-AC-37")]
fn could_define(code: &str, name: &str, path: &str) -> bool {
    const KEYWORDS: [&str; 10] = [
        "NAME", "def", "fn", "fun", "func", "function", "it", "proc", "sub", "test",
    ];
    if matches!(extension(path), "robot" | "feature") {
        let mut lines = code.lines().map(str::trim);
        return lines.any(|line| line == name || line.ends_with(&format!(": {name}")));
    }
    code.match_indices(name).any(|(at, _)| {
        let before = code.get(..at).unwrap_or("");
        let after = code.get(at + name.len()..).unwrap_or("");
        let quote = before.chars().next_back();
        if quote.is_some_and(|quote| matches!(quote, '"' | '\'' | '`') && after.starts_with(quote))
        {
            return true;
        }
        if before.ends_with(is_word) || after.starts_with(is_word) {
            return false;
        }
        let (before, after) = (before.trim_end(), after.trim_start());
        let is_argument = before.ends_with(['(', ',']) && after.starts_with([',', ')']);
        let keyword = before.rsplit(|c: char| !is_word(c)).next().unwrap_or("");
        after.starts_with('(') || is_argument || KEYWORDS.contains(&keyword)
    })
}

#[cfg(test)]
mod tests {
    use super::{could_define, without_comments};

    #[test]
    fn a_name_counts_only_where_it_can_name_a_test() {
        for (path, text, is_defined) in [
            ("a.c", "void stops(void) {}", true),
            ("a.cpp", "TEST_F(Press, stops) {}", true),
            ("a.cpp", "TEST_CASE( \"stops\" ) {}", true),
            ("a.rb", "def stops\nend", true),
            ("a.bats", "@test \"stops\" {", true),
            ("CMakeLists.txt", "add_test(NAME stops COMMAND a)", true),
            ("meson.build", "test('stops', exe)", true),
            ("a.feature", "  Scenario: stops", true),
            ("a.c", "// stops(\n/* stops() */ int a;", false),
            ("a.rb", "# def stops\n", false),
            ("a.c", "char *url = \"http://a\"; int stops = 1;", false),
            ("a.c", "char *text = \"the press stops at once\";", false),
            (
                "a.c",
                "void unstops(void) {} void stops_now(void) {}",
                false,
            ),
        ] {
            let code = without_comments(text, path);
            assert_eq!(
                could_define(&code, "stops", path),
                is_defined,
                "{path}: {text}"
            );
        }
        let code = without_comments("a = \"//\"; void stops(void) {}", "a.c");
        assert!(could_define(&code, "stops", "a.c"));
    }
}
