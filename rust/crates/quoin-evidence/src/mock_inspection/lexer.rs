// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The little lexing a test function's extent needs: strings, comments and
//! brackets. It parses nothing else, and an unterminated form runs to the end
//! of the text, so a span is too long rather than too short.

/// A language whose test functions the inspection reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Language {
    Rust,
    Python,
    /// JavaScript and TypeScript, which name tests the same way.
    Script,
}

impl Language {
    /// The language of a path, or `None` when the inspection does not read it.
    pub(super) fn of(path: &str) -> Option<Self> {
        let (_, extension) = path.rsplit_once('.')?;
        match extension {
            "rs" => Some(Self::Rust),
            "py" => Some(Self::Python),
            "ts" | "tsx" | "mts" | "cts" | "js" | "jsx" | "mjs" | "cjs" => Some(Self::Script),
            _ => None,
        }
    }
}

fn byte(text: &str, at: usize) -> u8 {
    text.as_bytes().get(at).copied().unwrap_or(0)
}

/// The first offset at or after `from` where `needle` starts, or the text's end.
fn find_from(text: &str, from: usize, needle: &str) -> usize {
    text.get(from..)
        .and_then(|rest| rest.find(needle))
        .map_or(text.len(), |found| from + found)
}

/// The last byte of the string that opens at `at`, or `at` itself when the
/// quote there opens no string: a Rust lifetime, an apostrophe in JSX text.
pub(super) fn string_end(text: &str, at: usize, language: Language) -> usize {
    let quote = byte(text, at);
    let rest = text.get(at + 1..).unwrap_or("");
    if language == Language::Rust && quote == b'\'' {
        let mut characters = rest.chars();
        let is_character = characters.next() == Some('\\') || characters.next() == Some('\'');
        if !is_character {
            return at;
        }
    }
    if language == Language::Rust && quote == b'"' {
        let before = text.get(..at).unwrap_or("");
        let hashes = before.len() - before.trim_end_matches('#').len();
        if before.trim_end_matches('#').ends_with('r') {
            let close = format!("\"{}", "#".repeat(hashes));
            return find_from(text, at + 1, &close) + hashes;
        }
    }
    let triple = match quote {
        b'"' => "\"\"\"",
        _ => "'''",
    };
    if language == Language::Python && text.get(at..).is_some_and(|rest| rest.starts_with(triple)) {
        return find_from(text, at + 3, triple) + 2;
    }
    let one_line = language != Language::Rust && quote != b'`';
    let mut index = at + 1;
    while index < text.len() {
        match byte(text, index) {
            b'\\' => index += 1,
            b'\n' if one_line => return at,
            found if found == quote => return index,
            _ => {}
        }
        index += 1;
    }
    text.len()
}

/// The last byte of the comment that opens at `at`, if one does.
fn comment_end(text: &str, at: usize, language: Language) -> Option<usize> {
    let rest = text.get(at..)?;
    let line = if language == Language::Python {
        "#"
    } else {
        "//"
    };
    if rest.starts_with(line) {
        // The newline itself is not part of the comment.
        return Some(find_from(text, at, "\n").saturating_sub(1).max(at));
    }
    (language != Language::Python && rest.starts_with("/*"))
        .then(|| find_from(text, at + 2, "*/") + 1)
}

/// The last byte of the string or comment at `at`, or `None` when neither opens
/// there.
pub(super) fn skipped(text: &str, at: usize, language: Language) -> Option<usize> {
    let is_quote = match byte(text, at) {
        b'"' | b'\'' => true,
        b'`' => language == Language::Script,
        _ => false,
    };
    if is_quote {
        return Some(string_end(text, at, language));
    }
    comment_end(text, at, language)
}

/// The bracket that closes the one at `open`, or the text's end.
pub(super) fn closing(text: &str, open: usize, language: Language) -> usize {
    let opens = byte(text, open);
    let closes = match opens {
        b'(' => b')',
        b'[' => b']',
        b'<' => b'>',
        _ => b'}',
    };
    let mut depth = 0_u32;
    let mut index = open;
    while index < text.len() {
        if let Some(end) = skipped(text, index, language) {
            index = end + 1;
            continue;
        }
        let found = byte(text, index);
        if found == opens {
            depth += 1;
        } else if found == closes {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                return index;
            }
        }
        index += 1;
    }
    text.len()
}

/// The first offset at or after `from` that is neither space nor comment.
pub(super) fn skip_trivia(text: &str, from: usize, language: Language) -> usize {
    let mut index = from;
    while index < text.len() {
        if byte(text, index).is_ascii_whitespace() {
            index += 1;
        } else if let Some(end) = comment_end(text, index, language) {
            index = end + 1;
        } else {
            break;
        }
    }
    index
}

/// Where a Python body ends, given an offset on the line of its `def` and the
/// offset after its signature: the first later line indented no further.
pub(super) fn python_body_end(text: &str, on_def: usize, after_signature: usize) -> usize {
    let line_start = text
        .get(..on_def)
        .and_then(|before| before.rfind('\n'))
        .map_or(0, |newline| newline + 1);
    let indentation = indentation_at(text, line_start);
    let mut index = after_signature;
    while index < text.len() {
        let found = byte(text, index);
        if found == b'\n' {
            let line = text.get(index + 1..).unwrap_or("");
            let content = line.trim_start_matches([' ', '\t']);
            let is_blank = content.is_empty() || content.starts_with(['\n', '\r', '#']);
            if !is_blank && line.len() - content.len() <= indentation {
                return index;
            }
        } else if let Some(end) = skipped(text, index, Language::Python) {
            index = end;
        } else if matches!(found, b'(' | b'[' | b'{') {
            index = closing(text, index, Language::Python);
        }
        index += 1;
    }
    text.len()
}

fn indentation_at(text: &str, line_start: usize) -> usize {
    let line = text.get(line_start..).unwrap_or("");
    line.len() - line.trim_start_matches([' ', '\t']).len()
}
