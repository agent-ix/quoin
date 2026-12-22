// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The test functions of one source file, with the modules, classes and groups
//! around them.

use std::collections::BTreeSet;

use ix_trace_rs::implements;
use regex::Regex;

use super::lexer::{Language, Lexed};
use super::title::{Title, holds_function};

/// One test function's span in a source file.
#[derive(Debug, Clone)]
pub(super) struct TestMarker {
    pub(super) at: usize,
    /// Where it ends, when that can be determined.
    pub(super) end: Option<usize>,
    /// The name as the source writes it.
    pub(super) symbol: String,
    pub(super) form: Form,
}

/// What a runner builds a test's name from, by language.
#[derive(Debug, Clone)]
pub(super) enum Form {
    /// `cases` when an attribute makes a module of cases of the function.
    Rust { cases: bool, modules: Vec<String> },
    /// `expanded` when the file uses a library that numbers the copies of a
    /// parameterized test.
    Python {
        expanded: bool,
        classes: Vec<String>,
    },
    /// The title, after those of the groups around it.
    Script { titles: Vec<Title> },
}

/// A pattern that is compiled once. It is a literal, and the tests exercise each.
macro_rules! pattern {
    ($name:ident, $pattern:literal) => {
        static $name: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
            regex::Regex::new($pattern).expect("the pattern is a literal")
        });
    };
}
pub(super) use pattern;

/// Every test function in one file, ordered by position. `aliases` are the
/// names that `extend(…)` gave the test function of the repository's scripts.
pub(super) fn test_markers(
    source: &Lexed<'_>,
    language: Language,
    aliases: &BTreeSet<String>,
) -> Vec<TestMarker> {
    let mut markers = match language {
        Language::Rust => rust_markers(source),
        Language::Python => python_markers(source),
        Language::Script => script_markers(source, aliases),
    };
    markers.sort_by_key(|marker| marker.at);
    markers
}

/// A module, class or group, and where it ends. One without a known end
/// encloses what follows: the lexer saw no end up to where it lost track.
pub(super) struct Scope<T> {
    pub(super) at: usize,
    pub(super) end: Option<usize>,
    pub(super) name: T,
}

/// The names around each of the ascending `offsets`, outermost first.
pub(super) fn enclosing<T: Clone>(
    mut scopes: Vec<Scope<T>>,
    offsets: impl Iterator<Item = usize>,
) -> Vec<Vec<T>> {
    scopes.sort_by_key(|scope| scope.at);
    let mut coming = scopes.iter().peekable();
    let mut open: Vec<&Scope<T>> = Vec::new();
    offsets
        .map(|offset| {
            while let Some(scope) = coming.next_if(|scope| scope.at < offset) {
                open.push(scope);
            }
            open.retain(|scope| scope.end.is_none_or(|end| end >= offset));
            open.iter().map(|scope| scope.name.clone()).collect()
        })
        .collect()
}

pattern!(RUST_ATTRIBUTE, r"#\s*\[\s*((?:\w+\s*::\s*)*\w+)");
pattern!(
    RUST_FUNCTION,
    r#"^(?:pub(?:\([^)]*\))?\s+)?(?:(?:const|async|unsafe|extern(?:\s+"[^"]*")?)\s+)*fn\s+(?:r#)?(\w+)"#
);
pattern!(RUST_MODULE, r"\bmod\s+(?:r#)?(\w+)\s*\{");

/// The inline modules around each of the ascending `offsets`, outermost first.
pub(super) fn rust_modules(
    source: &Lexed<'_>,
    offsets: impl Iterator<Item = usize>,
) -> Vec<Vec<String>> {
    let modules = RUST_MODULE.captures_iter(&source.code);
    let modules = modules.filter_map(|module| {
        let (whole, name) = (module.get(0)?, module.get(1)?);
        Some(Scope {
            at: whole.start(),
            end: source.closing(whole.end() - 1),
            name: name.as_str().to_owned(),
        })
    });
    enclosing(modules.collect(), offsets)
}

/// Rust: a function under an attribute whose path names a test.
fn rust_markers(source: &Lexed<'_>) -> Vec<TestMarker> {
    struct Found {
        at: usize,
        name_at: usize,
        name: String,
        cases: bool,
    }
    let mut found: Vec<Found> = Vec::new();
    for attribute in RUST_ATTRIBUTE.captures_iter(&source.code) {
        let (Some(whole), Some(path)) = (attribute.get(0), attribute.get(1)) else {
            continue;
        };
        let name = path.as_str().rsplit(':').next().unwrap_or("").trim();
        let cases = matches!(name, "rstest" | "test_case" | "test_matrix" | "case");
        if !(cases || matches!(name, "test" | "gtest" | "quickcheck") || name.ends_with("_test")) {
            continue;
        }
        // Past this attribute and every other one, to the item they sit on.
        let mut at = whole.start();
        while source.code_from(at).starts_with('#') {
            let open = source.code_from(at).find('[').map(|offset| at + offset);
            let Some(close) = open.and_then(|open| source.closing(open)) else {
                break;
            };
            at = source.next_code(close + 1);
        }
        let function = RUST_FUNCTION.captures(source.code_from(at));
        let Some(name) = function.and_then(|function| function.get(1)) else {
            continue;
        };
        let name_at = at + name.start();
        match found.last_mut() {
            // A second test attribute on a function already found.
            Some(known) if known.name_at == name_at => known.cases |= cases,
            _ => found.push(Found {
                at: whole.start(),
                name_at,
                name: name.as_str().to_owned(),
                cases,
            }),
        }
    }
    let modules = rust_modules(source, found.iter().map(|found| found.at));
    let found = found.into_iter().zip(modules);
    found
        .map(|(found, modules)| TestMarker {
            at: found.at,
            end: rust_body_end(source, found.name_at + found.name.len()),
            symbol: found.name,
            form: Form::Rust {
                cases: found.cases,
                modules,
            },
        })
        .collect()
}

/// Where the body of a function ends, given the offset after its name. A brace
/// in its parameters opens no body.
#[implements("FR-032-AC-47")]
fn rust_body_end(source: &Lexed<'_>, after_name: usize) -> Option<usize> {
    let mut at = source.next_code(after_name);
    if source.code_from(at).starts_with('<') {
        at = source.next_code(source.type_arguments_end(at)? + 1);
    }
    let parameters = source.closing(at)?;
    let body = source.code_from(parameters).find('{')?;
    source.closing(parameters + body)
}

pattern!(
    PYTHON_TEST,
    r"(?m)^[ \t]*(?:async[ \t]+)?def[ \t]+(test\w*)\s*[(\[]"
);
pattern!(PYTHON_CLASS, r"(?m)^[ \t]*class[ \t]+(\w+)");

/// Python: a function or method whose name starts with `test`.
fn python_markers(source: &Lexed<'_>) -> Vec<TestMarker> {
    let expanded = source.text.contains("parameterized") || source.text.contains("ddt");
    let named = |pattern: &Regex| -> Vec<Scope<String>> {
        pattern
            .captures_iter(&source.code)
            .filter_map(|found| {
                let (whole, name) = (found.get(0)?, found.get(1)?);
                Some(Scope {
                    at: name.start(),
                    end: source.python_body_end(name.start(), whole.end()),
                    name: name.as_str().to_owned(),
                })
            })
            .collect()
    };
    let tests = named(&PYTHON_TEST);
    let classes = enclosing(named(&PYTHON_CLASS), tests.iter().map(|test| test.at));
    let tests = tests.into_iter().zip(classes);
    tests
        .map(|(test, classes)| TestMarker {
            at: decorated_from(source, test.at),
            end: test.end,
            symbol: test.name,
            form: Form::Python { expanded, classes },
        })
        .collect()
}

/// Where the first decorator of the function on the line of `at` starts, or
/// `at` when it has none.
#[implements("FR-032-AC-47")]
fn decorated_from(source: &Lexed<'_>, at: usize) -> usize {
    let mut first = at;
    let above = source.code.get(..at).unwrap_or("");
    let mut above = above.trim_end_matches(|c| c != '\n');
    while let Some(line) = above.trim_end().rsplit('\n').next() {
        let start = above.trim_end().len() - line.len();
        if !line.trim_start().starts_with('@') {
            break;
        }
        first = start;
        above = above.get(..start).unwrap_or("");
    }
    first
}

pattern!(
    SCRIPT_CALL,
    r"([A-Za-z_$][\w$]*)(?:\s*\.\s*[\w$]+)*\s*[(<`]"
);
pattern!(
    SCRIPT_ALIAS,
    r"\b(?:const|let|var)\s+([\w$]+)\s*(?::[^=;]+)?=\s*[\w$.]+\.\s*extend\s*[(<]"
);

/// The names that this file gives a test function made by `extend(…)`.
pub(super) fn aliases(source: &Lexed<'_>) -> impl Iterator<Item = String> {
    SCRIPT_ALIAS
        .captures_iter(&source.code)
        .filter_map(|found| Some(found.get(1)?.as_str().to_owned()))
}

/// JavaScript and TypeScript: a call that registers a test.
fn script_markers(source: &Lexed<'_>, aliases: &BTreeSet<String>) -> Vec<TestMarker> {
    let mut groups: Vec<Scope<Title>> = Vec::new();
    let mut tests: Vec<Scope<(Title, String)>> = Vec::new();
    for found in SCRIPT_CALL.captures_iter(&source.code) {
        let Some(name) = found.get(1) else { continue };
        let Some(call) = Registration::at(source, name.start(), name.as_str(), aliases) else {
            continue;
        };
        let Some(title) = Title::of_call(source, call.open, call.is_table) else {
            continue;
        };
        let (at, end) = (name.start(), source.closing(call.open));
        if call.is_group {
            let name = title.0;
            groups.push(Scope { at, end, name });
        } else {
            // A body that is defined elsewhere was not read.
            let end = end.filter(|end| {
                let arguments = source.code.get(call.open..*end);
                arguments.is_some_and(holds_function)
            });
            tests.push(Scope {
                at,
                end,
                name: title,
            });
        }
    }
    tests.sort_by_key(|test| test.at);
    let groups = enclosing(groups, tests.iter().map(|test| test.at));
    let tests = tests.into_iter().zip(groups);
    tests
        .map(|(test, mut titles)| {
            let (title, symbol) = test.name;
            titles.push(title);
            TestMarker {
                at: test.at,
                end: test.end,
                symbol,
                form: Form::Script { titles },
            }
        })
        .collect()
}

/// A call that registers a test or a group of tests.
struct Registration {
    is_group: bool,
    /// The title has placeholders that a table fills in.
    is_table: bool,
    /// The bracket before the title.
    open: usize,
}

impl Registration {
    /// Read `it.only(`, `test.skipIf(slow).each(rows)(` and their kin.
    #[implements("FR-032-AC-36")]
    fn at(
        source: &Lexed<'_>,
        start: usize,
        name: &str,
        aliases: &BTreeSet<String>,
    ) -> Option<Self> {
        let before = source.code.get(..start)?.trim_end();
        if before.ends_with('.') {
            // A member of something else, such as `pattern.test(value)`.
            return None;
        }
        let mut is_group = matches!(
            name,
            "describe" | "context" | "suite" | "fdescribe" | "xdescribe"
        );
        let mut is_owner = matches!(name, "Deno" | "QUnit" | "t");
        let is_test = matches!(name, "test" | "it" | "specify" | "fit" | "xit" | "xtest");
        if !(is_group || is_owner || is_test || aliases.contains(name)) {
            return None;
        }
        let mut is_table = false;
        let mut at = source.next_code(start + name.len());
        while source.code_from(at).starts_with('.') {
            at = source.next_code(at + 1);
            let rest = source.code_from(at);
            let length = rest.find(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '$')));
            let member = rest.get(..length?)?;
            at = source.next_code(at + member.len());
            match member {
                "test" => is_owner = false,
                "describe" => is_group = true,
                "after" | "afterAll" | "afterEach" | "before" | "beforeAll" | "beforeEach"
                | "configure" | "extend" | "step" | "use" => return None,
                // These return the function that registers the test.
                "each" | "for" | "runIf" | "skipIf" => {
                    is_table |= matches!(member, "each" | "for");
                    at = Self::past_type_arguments(source, at)?;
                    at = source.next_code(source.closing(at)? + 1);
                }
                _ => {}
            }
        }
        let open = Self::past_type_arguments(source, at)?;
        (!is_owner && source.code_from(open).starts_with('(')).then_some(Self {
            is_group,
            is_table,
            open,
        })
    }

    fn past_type_arguments(source: &Lexed<'_>, at: usize) -> Option<usize> {
        if !source.code_from(at).starts_with('<') {
            return Some(at);
        }
        Some(source.next_code(source.type_arguments_end(at)? + 1))
    }
}
