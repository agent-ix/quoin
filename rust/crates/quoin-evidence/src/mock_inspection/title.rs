// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The titles of JavaScript and TypeScript tests, and whether a runner's name
//! is made of them.

use ix_trace_rs::implements;

use super::lexer::Lexed;
use super::markers::pattern;

/// The title of a test or of a group: the parts that the source shows, in
/// order. Between two parts stands text that only a run knows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Title(pub(super) Vec<String>);

pattern!(PLACEHOLDER, r"%[A-Za-z#$%]|\$[\w.#]+");

/// The separators that Vitest and Playwright put between two titles.
const SEPARATORS: [&str; 2] = [" > ", " \u{203a} "];

/// One space for every run of white space, as an XML attribute reads.
fn squeeze(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for character in text.chars() {
        if !character.is_whitespace() {
            out.push(character);
        } else if !out.ends_with(' ') {
            out.push(' ');
        }
    }
    out
}

/// A name as it is compared. The `JUnit` adapter writes `::` for a dot, so the
/// two are one here.
pub(super) fn comparable(name: &str) -> String {
    squeeze(name).trim().replace("::", ".")
}

impl Title {
    /// The title of the call that opens at `open`, and how the source writes
    /// it. `None` when the call has none, and registers no test of a name.
    pub(super) fn of_call(
        source: &Lexed<'_>,
        open: usize,
        is_table: bool,
    ) -> Option<(Self, String)> {
        let at = source.next_code(open + 1);
        let quote = source.code_from(at).chars().next()?;
        if !matches!(quote, '"' | '\'' | '`') {
            // Only a call that also passes a function registers a test;
            // `test(value)` is an ordinary call.
            let arguments = source.code.get(at..source.closing(open)?)?;
            let first = arguments.split(',').next()?.trim();
            let is_titled = !holds_function(first) && holds_function(arguments);
            let shown = source.text.get(at..at + first.len())?;
            return is_titled.then(|| (Self(vec![String::new(); 2]), squeeze(shown)));
        }
        let close = source.closing(at)?;
        let mut parts: Vec<String> = Vec::new();
        for written in between_holes(source, at + 1, close, quote == '`')? {
            let part = squeeze(&unescape(written)).replace("::", ".");
            if is_table {
                parts.extend(PLACEHOLDER.split(&part).map(str::to_owned));
            } else {
                parts.push(part);
            }
        }
        let after = source.next_code(close + 1);
        if !source.code_from(after).starts_with([',', ')']) {
            // `'handles ' + kind`
            parts.push(String::new());
        }
        if let Some(first) = parts.first_mut() {
            *first = first.trim_start().to_owned();
        }
        if let Some(last) = parts.last_mut() {
            *last = last.trim_end().to_owned();
        }
        let shown = squeeze(&unescape(source.text.get(at + 1..close)?));
        let is_empty = parts.len() == 1 && parts.iter().all(String::is_empty);
        (!is_empty).then(|| (Self(parts), shown.trim().to_owned()))
    }

    /// The whole title, when the source shows it.
    pub(super) fn known(&self) -> Option<&str> {
        match self.0.as_slice() {
            [title] => Some(title),
            _ => None,
        }
    }

    /// The text before this title, for each way in which `text` ends with it.
    fn before<'t>(&self, text: &'t str) -> Vec<&'t str> {
        let starts_word = |title: &str| title.starts_with(char::is_alphanumeric);
        let is_start = |at: usize, title: &str| {
            let before = text.get(..at).unwrap_or("");
            !(starts_word(title) && before.ends_with(char::is_alphanumeric))
        };
        let (Some(first), Some(last)) = (self.0.first(), self.0.last()) else {
            return Vec::new();
        };
        let Some(end) = text.strip_suffix(last.as_str()).map(str::len) else {
            return Vec::new();
        };
        if self.0.len() == 1 {
            let before = text.get(..end).filter(|_| is_start(end, last));
            return before.into_iter().collect();
        }
        let separators = |text: &str| -> usize {
            let count = |separator: &&str| text.matches(*separator).count();
            SEPARATORS.iter().map(count).sum()
        };
        let own: usize = self.0.iter().map(|part| separators(part)).sum();
        let is_filled = |at: usize| {
            let mut left = text.get(at + first.len()..end)?;
            for part in self.0.get(1..self.0.len() - 1)? {
                left = left.get(left.find(part.as_str())? + part.len()..)?;
            }
            (separators(text.get(at..)?) == own).then_some(())
        };
        // A hole at the start begins with the first letter of a word.
        let starts = text.char_indices().map(|(at, _)| at).filter(|at| {
            let rest = text.get(*at..).unwrap_or("");
            rest.starts_with(first.as_str()) && is_start(*at, rest)
        });
        starts
            .filter(|at| is_filled(*at).is_some())
            .filter_map(|at| text.get(..at))
            .collect()
    }
}

/// Whether arguments, with their strings blanked, hold a function literal.
pub(super) fn holds_function(arguments: &str) -> bool {
    arguments.contains("=>") || arguments.contains("function")
}

/// The text of a string between its `${…}` holes.
fn between_holes<'a>(
    source: &Lexed<'a>,
    from: usize,
    close: usize,
    has_holes: bool,
) -> Option<Vec<&'a str>> {
    let mut parts = Vec::new();
    let (mut start, mut at) = (from, from);
    while has_holes && at < close {
        let rest = source.text.get(at..close)?;
        if rest.starts_with("${") {
            parts.push(source.text.get(start..at)?);
            at = source.closing(at + 1)? + 1;
            start = at;
        } else {
            let mut characters = rest.chars();
            let first = characters.next()?;
            at += first.len_utf8();
            if first == '\\' {
                at += characters.next().map_or(0, char::len_utf8);
            }
        }
    }
    parts.push(source.text.get(start..close)?);
    Some(parts)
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

/// Whether `name` is made of the last of `titles`, after any number of the ones
/// before it, innermost first. A report may hold some of them a second time, as
/// the class name: `press stops.press stops`.
#[implements("FR-032-AC-45")]
pub(super) fn is_made_of(name: &str, titles: &[Title]) -> bool {
    is_ending(name, titles, name)
}

/// Whether `text`, the start of `name`, ends with the last of `left`.
fn is_ending(text: &str, left: &[Title], name: &str) -> bool {
    let Some((inner, outer)) = left.split_last() else {
        return false;
    };
    inner.before(text).into_iter().any(|before| {
        let spaced = before.trim_end();
        let joined = spaced.trim_end_matches(['>', '\u{203a}', '.', '/', ':']);
        [spaced, joined.trim_end()].into_iter().any(|before| {
            before.is_empty() || is_ending(before, outer, name) || is_repeated(before, name)
        })
    })
}

/// Whether `name` holds `before`, which it starts with, once more at the start
/// or at the end of the rest.
fn is_repeated(before: &str, name: &str) -> bool {
    let rest = name.get(before.len()..).unwrap_or("");
    let rest = rest.trim_start_matches(|c: char| !c.is_alphanumeric());
    let is_letter = char::is_alphanumeric;
    let after = rest.strip_prefix(before);
    let ahead = rest.strip_suffix(before);
    after.is_some_and(|after| !after.starts_with(is_letter))
        || ahead.is_some_and(|ahead| !ahead.ends_with(is_letter))
}

#[cfg(test)]
mod tests {
    use super::{Title, is_made_of};

    fn titles(titles: &[&str]) -> Vec<Title> {
        let parts = |title: &&str| Title(title.split('*').map(str::to_owned).collect());
        titles.iter().map(parts).collect()
    }

    #[test]
    fn a_name_is_made_of_its_titles_and_nothing_else() {
        let nested = titles(&["the press", "guard (open)", "stops at *"]);
        for name in [
            "stops at once",
            "guard (open) stops at once",
            "the press guard (open) stops at 1.5 s",
            "the press > guard (open) > stops at once",
            "the press \u{203a} guard (open) \u{203a} stops at once",
            "the press guard (open) stops at once.the press guard (open) stops at once",
            "the press guard (open).stops at once",
            "stops at once.the press guard (open) stops at once",
            "the press.the press guard (open) stops at once",
        ] {
            assert!(is_made_of(name, &nested), "{name}");
        }
        for name in [
            "stops",
            "it stops at once",
            "the press stops at once",
            "guard (open) the press stops at once",
            "the belt guard (open) stops at once",
            "unstops at once",
            "the belt.the press guard (open) stops at once",
            "the press > guard (open) > stops at > once",
        ] {
            assert!(!is_made_of(name, &nested), "{name}");
        }
        assert!(is_made_of("guard 1", &titles(&["*1"])));
        assert!(is_made_of("anything", &titles(&["*"])));
        assert!(!is_made_of("a > b", &titles(&["*"])));
    }
}
