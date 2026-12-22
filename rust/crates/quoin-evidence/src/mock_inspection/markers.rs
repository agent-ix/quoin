// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The test functions of one source file, and the names a runner gives them.

use ix_trace_rs::implements;
use regex::Regex;

use super::lexer::{Language, closing, python_body_end, skip_trivia, string_end};

/// One test function's span in a source file.
#[derive(Debug, Clone)]
pub(super) struct TestMarker {
    pub(super) at: usize,
    pub(super) end: usize,
    /// The name as the source writes it.
    pub(super) symbol: String,
    naming: Naming,
}

/// How a runner's name relates to the name in the source.
#[derive(Debug, Clone)]
enum Naming {
    /// A Rust function; `cases` when its attribute makes a module of cases.
    Rust { cases: bool },
    /// A Python function; `expanded` when the file uses a library that numbers
    /// the copies of a parameterized test.
    Python { expanded: bool },
    /// A title written out in full.
    Title,
    /// A title with parts that only a run knows.
    Template(Regex),
    /// A title of which the source shows nothing.
    Unknown,
}

fn literal(pattern: &str) -> Regex {
    #[expect(
        clippy::expect_used,
        reason = "a literal pattern that fails to compile is a build-time defect, and the tests below exercise each one"
    )]
    Regex::new(pattern).expect("the pattern is a literal")
}

/// One space for every run of white space, as an XML attribute reads.
pub(super) fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether `recorded` is `title`, or ends with it after a separator.
fn ends_with_title(recorded: &str, title: &str) -> bool {
    !title.is_empty()
        && recorded
            .strip_suffix(title)
            .is_some_and(|before| !before.ends_with(char::is_alphanumeric))
}

impl TestMarker {
    /// Whether a result recorded under `recorded` is a result of this test.
    ///
    /// `in_file` says that the result names this marker's file, which is the
    /// only proof there is for a title that the source does not show.
    #[implements("FR-032-AC-36")]
    pub(super) fn is_named_by(&self, recorded: &str, in_file: bool) -> bool {
        match &self.naming {
            Naming::Rust { cases } => {
                let mut segments = recorded.rsplit("::");
                segments.next() == Some(&self.symbol)
                    || (*cases && segments.any(|segment| segment == self.symbol))
            }
            Naming::Python { expanded } => {
                let function = python_function(recorded);
                function == self.symbol
                    || (*expanded
                        && function
                            .strip_prefix(self.symbol.as_str())
                            .and_then(|rest| rest.strip_prefix('_'))
                            .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit())))
            }
            Naming::Title => ends_with_title(recorded, &self.symbol),
            Naming::Template(pattern) => pattern.is_match(recorded),
            Naming::Unknown => in_file,
        }
    }

    /// How much of the name the source shows, to prefer the closest match.
    pub(super) fn known_length(&self) -> usize {
        match self.naming {
            Naming::Unknown => 0,
            Naming::Template(_) => 1,
            _ => self.symbol.len() + 1,
        }
    }
}

/// The function part of a pytest or unittest name: no parameter id, no module
/// and no class.
pub(super) fn python_function(recorded: &str) -> &str {
    let head = match recorded.split_once('[') {
        Some((head, _)) if recorded.ends_with(']') => head,
        _ => recorded,
    };
    head.rsplit([':', '.']).next().unwrap_or(head)
}

/// Every test function in one file, ordered by position.
pub(super) fn test_markers(text: &str, language: Language) -> Vec<TestMarker> {
    let mut markers = match language {
        Language::Rust => rust_markers(text),
        Language::Python => python_markers(text),
        Language::Script => script_markers(text),
    };
    markers.sort_by_key(|marker| marker.at);
    markers
}

/// Rust: a function under an attribute whose path names a test.
fn rust_markers(text: &str) -> Vec<TestMarker> {
    let attribute = literal(r"#\s*\[\s*((?:\w+\s*::\s*)*\w+)");
    let function = literal(
        r#"^(?:pub(?:\([^)]*\))?\s+)?(?:(?:const|async|unsafe|extern(?:\s+"[^"]*")?)\s+)*fn\s+(?:r#)?(\w+)"#,
    );
    let mut markers: Vec<TestMarker> = Vec::new();
    for found in attribute.captures_iter(text) {
        let (Some(whole), Some(path)) = (found.get(0), found.get(1)) else {
            continue;
        };
        let name = path.as_str().rsplit(':').next().unwrap_or("").trim();
        let cases = matches!(name, "rstest" | "test_case" | "test_matrix" | "case");
        if !(cases || matches!(name, "test" | "gtest" | "quickcheck") || name.ends_with("_test")) {
            continue;
        }
        // Past this attribute and every other one, to the item they sit on.
        let mut at = whole.start();
        while text.get(at..).is_some_and(|rest| rest.starts_with('#')) {
            let open = text.get(at..).and_then(|rest| rest.find('['));
            let Some(open) = open.map(|offset| at + offset) else {
                break;
            };
            at = skip_trivia(
                text,
                closing(text, open, Language::Rust) + 1,
                Language::Rust,
            );
        }
        let item = text.get(at..).unwrap_or("");
        let Some(name) = function.captures(item).and_then(|found| found.get(1)) else {
            continue;
        };
        let after = at + name.end();
        if let Some(known) = markers
            .iter_mut()
            .rev()
            .find(|marker| marker.at <= at && at < marker.end)
        {
            // A second test attribute on a function already found.
            if known.symbol == name.as_str()
                && let Naming::Rust { cases: known } = &mut known.naming
            {
                *known |= cases;
                continue;
            }
        }
        let open = text.get(after..).and_then(|rest| rest.find('{'));
        markers.push(TestMarker {
            at: whole.start(),
            end: open.map_or(after, |open| closing(text, after + open, Language::Rust)),
            symbol: name.as_str().to_owned(),
            naming: Naming::Rust { cases },
        });
    }
    markers
}

/// Python: a function or method whose name starts with `test`.
fn python_markers(text: &str) -> Vec<TestMarker> {
    let expanded = text.contains("parameterized") || text.contains("ddt");
    literal(r"(?m)^[ \t]*(?:async[ \t]+)?def[ \t]+(test\w*)\s*[(\[]")
        .captures_iter(text)
        .filter_map(|found| {
            let (whole, name) = (found.get(0)?, found.get(1)?);
            let signature = closing(text, whole.end() - 1, Language::Python);
            Some(TestMarker {
                at: name.start(),
                end: python_body_end(text, name.start(), signature + 1),
                symbol: name.as_str().to_owned(),
                naming: Naming::Python { expanded },
            })
        })
        .collect()
}

/// JavaScript and TypeScript: a call that registers a test, or a function whose
/// name starts with `test`.
fn script_markers(text: &str) -> Vec<TestMarker> {
    const SCRIPT: Language = Language::Script;
    let call = literal(r"\b(?:test|it|specify|fit|xit|xtest)((?:\s*\.\s*\w+)*)\s*[(<`]");
    let mut markers: Vec<TestMarker> = call
        .captures_iter(text)
        .filter_map(|found| {
            let (whole, chain) = (found.get(0)?, found.get(1)?.as_str());
            if is_foreign_member(text.get(..whole.start())?) {
                return None;
            }
            let member = chain.rsplit('.').next().unwrap_or("").trim();
            if matches!(
                member,
                "describe"
                    | "step"
                    | "use"
                    | "extend"
                    | "beforeEach"
                    | "afterEach"
                    | "beforeAll"
                    | "afterAll"
            ) {
                return None;
            }
            let mut open = whole.end() - 1;
            if text.get(open..)?.starts_with('<') {
                open = skip_trivia(text, closing(text, open, SCRIPT) + 1, SCRIPT);
            }
            // `each(table)`, `each` with a tagged table, and `skipIf(condition)`
            // return the function that registers the test.
            let is_table = matches!(member, "each" | "for");
            if is_table || matches!(member, "skipIf" | "runIf") {
                let end = if text.get(open..)?.starts_with('`') {
                    string_end(text, open, SCRIPT)
                } else {
                    closing(text, open, SCRIPT)
                };
                open = skip_trivia(text, end + 1, SCRIPT);
            }
            if !text.get(open..)?.starts_with('(') {
                return None;
            }
            let end = closing(text, open, SCRIPT);
            let title = skip_trivia(text, open + 1, SCRIPT);
            let (symbol, naming) = title_at(text, title, end, is_table)?;
            Some(TestMarker {
                at: whole.start(),
                end,
                symbol,
                naming,
            })
        })
        .collect();
    let function = literal(r"\bfunction\s+(test\w*)\s*\(");
    markers.extend(function.captures_iter(text).filter_map(|found| {
        let (whole, name) = (found.get(0)?, found.get(1)?);
        let body = text.get(whole.end()..)?.find('{')? + whole.end();
        Some(TestMarker {
            at: whole.start(),
            end: closing(text, body, SCRIPT),
            symbol: name.as_str().to_owned(),
            naming: Naming::Title,
        })
    }));
    markers
}

/// Whether the text before a name makes it a member of something that registers
/// no test, such as `pattern.test(value)`.
fn is_foreign_member(before: &str) -> bool {
    before.trim_end().strip_suffix('.').is_some_and(|owner| {
        !["Deno", "t", "test", "it"].iter().any(|known| {
            owner
                .trim_end()
                .strip_suffix(known)
                .is_some_and(|rest| !rest.ends_with(|c: char| c.is_alphanumeric() || c == '_'))
        })
    })
}

/// The title that starts at `at`, inside a call that ends at `end`.
fn title_at(text: &str, at: usize, end: usize, is_table: bool) -> Option<(String, Naming)> {
    let quote = text.get(at..)?.chars().next()?;
    if !matches!(quote, '"' | '\'' | '`') {
        // Not a literal. Only a call that also passes a function registers a
        // test; `test(value)` is an ordinary call.
        let arguments = text.get(at..end)?;
        let title = arguments.split(',').next()?.trim();
        let registers = arguments.contains("=>") || arguments.contains("function");
        return registers.then(|| (collapse(title), Naming::Unknown));
    }
    let close = string_end(text, at, Language::Script);
    let written = text.get(at + 1..close)?;
    let after = skip_trivia(text, close + 1, Language::Script);
    let is_joined = !matches!(text.get(after..)?.chars().next(), Some(',' | ')'));
    let title = collapse(&unescape(written));
    if title.is_empty() {
        return None;
    }
    let mut holes = String::from(r"\$\{[^}]*\}");
    if quote != '`' {
        holes.clear();
    }
    if is_table {
        if !holes.is_empty() {
            holes.push('|');
        }
        holes.push_str(r"%[A-Za-z#$%]|\$[\w.#]+");
    }
    let mut known: Vec<&str> = if holes.is_empty() {
        vec![title.as_str()]
    } else {
        literal(&holes).split(&title).collect()
    };
    if is_joined {
        known.push("");
    }
    let naming = if known.len() == 1 {
        Naming::Title
    } else if known
        .iter()
        .any(|part| part.contains(char::is_alphanumeric))
    {
        let parts: Vec<String> = known.into_iter().map(regex::escape).collect();
        let pattern = format!(r"(?s)(?:^|[^\p{{L}}\p{{N}}]){}$", parts.join(".*"));
        Naming::Template(Regex::new(&pattern).ok()?)
    } else {
        Naming::Unknown
    };
    Some((title, naming))
}

/// A string literal's text, with its escapes resolved as far as a title needs.
fn unescape(written: &str) -> String {
    let mut out = String::new();
    let mut characters = written.chars();
    while let Some(character) = characters.next() {
        if character != '\\' {
            out.push(character);
            continue;
        }
        match characters.next() {
            Some('n' | 't' | 'r') => out.push(' '),
            Some(escaped) => out.push(escaped),
            None => {}
        }
    }
    out
}
