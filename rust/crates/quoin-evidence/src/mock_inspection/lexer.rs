// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The lexing a test function's extent needs: strings, comments and brackets.
//!
//! It parses nothing else. Where it loses track, such as at a string that never
//! closes, it says so: a guessed end would hide the stand-ins behind it.

use std::collections::HashMap;

use ix_trace_rs::implements;

/// A language whose test functions the inspection reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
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

/// One source file with its strings and comments out of the way.
pub(super) struct Lexed<'a> {
    pub(super) text: &'a str,
    /// `text` with the inside of every string and comment blanked, offset for
    /// offset. In Python a line break inside a string or a bracket is blanked
    /// too, so one line is one logical line.
    pub(super) code: String,
    /// The offset that closes each bracket and string, by the one that opens it.
    pairs: HashMap<usize, usize>,
    /// Up to here the lexer kept track.
    read_to: usize,
}

impl<'a> Lexed<'a> {
    pub(super) fn new(text: &'a str, path: &str, language: Language) -> Self {
        let has_jsx = language == Language::Script
            && ![".ts", ".mts", ".cts"]
                .iter()
                .any(|end| path.ends_with(end));
        let mut lexer = Lexer {
            text,
            language,
            has_jsx,
            code: text.as_bytes().to_vec(),
            pairs: HashMap::new(),
            frames: Vec::new(),
            previous: Previous::Operator,
            at: 0,
        };
        let is_read = lexer.run().is_some();
        let opened = lexer.frames.first().map(|frame| frame.open);
        let read_to = match (is_read, opened) {
            (true, None) => text.len(),
            (true, Some(open)) => open,
            (false, open) => open.unwrap_or(lexer.at).min(lexer.at),
        };
        if !is_read {
            // What was not understood stays visible, so a test there is found
            // and reported as one whose end is not known.
            let text_frame = lexer.frames.iter().find(|frame| frame.kind != Kind::Code);
            let from = text_frame.map_or(lexer.at, |frame| frame.open);
            for (code, byte) in lexer.code.iter_mut().zip(text.bytes()).skip(from) {
                *code = byte;
            }
        }
        Self {
            text,
            code: String::from_utf8(lexer.code).unwrap_or_else(|_| text.to_owned()),
            pairs: lexer.pairs,
            read_to,
        }
    }

    /// The offset that closes the bracket or string at `open`, when it is known.
    pub(super) fn closing(&self, open: usize) -> Option<usize> {
        self.pairs.get(&open).copied()
    }

    /// The first offset at or after `from` that is neither space nor comment.
    pub(super) fn next_code(&self, from: usize) -> usize {
        let rest = self.code.get(from..).unwrap_or("");
        from + (rest.len() - rest.trim_start().len())
    }

    /// The code from `at` on.
    pub(super) fn code_from(&self, at: usize) -> &str {
        self.code.get(at..).unwrap_or("")
    }

    /// Where the type arguments that open at `open` close.
    pub(super) fn type_arguments_end(&self, open: usize) -> Option<usize> {
        let mut depth = 0_u32;
        let mut at = open;
        while at < self.code.len() {
            match byte(&self.code, at) {
                b'<' => depth += 1,
                b'>' if byte(&self.code, at.wrapping_sub(1)) != b'=' => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return Some(at);
                    }
                }
                b'(' | b'[' | b'{' => at = self.closing(at)?,
                b';' | b')' | b']' | b'}' => return None,
                _ => {}
            }
            at += 1;
        }
        None
    }

    /// Where a Python body ends, given an offset on the line of its `def` or
    /// `class` and the offset after its signature: the first later line that is
    /// indented no further.
    pub(super) fn python_body_end(&self, on_line: usize, after_signature: usize) -> Option<usize> {
        let line_start = self
            .code
            .get(..on_line)
            .and_then(|before| before.rfind('\n'))
            .map_or(0, |newline| newline + 1);
        let indentation = indentation_of(self.code_from(line_start));
        let mut end = self.code.len();
        let mut at = after_signature;
        while let Some(newline) = self.code_from(at).find('\n').map(|found| at + found) {
            let line = self.code_from(newline + 1);
            let content = line.trim_start_matches([' ', '\t']);
            let is_blank = content.is_empty() || content.starts_with(['\n', '\r']);
            if !is_blank && indentation_of(line) <= indentation {
                end = newline;
                break;
            }
            at = newline + 1;
        }
        (end <= self.read_to).then_some(end)
    }
}

fn indentation_of(line: &str) -> usize {
    line.len() - line.trim_start_matches([' ', '\t']).len()
}

fn byte(text: &str, at: usize) -> u8 {
    text.as_bytes().get(at).copied().unwrap_or(0)
}

const fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'$' | 0x80..)
}

/// What the lexer is inside of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// A bracket.
    Code,
    /// A JavaScript template string.
    Template,
    /// A Python f-string, with the length of its quotes.
    Format { quote: u8, quotes: usize },
    /// The `:>8` part of a hole in an f-string.
    Spec,
    /// `<Button kind="x"`, up to its `>`.
    Tag,
    /// What stands between two tags.
    TagText,
}

#[derive(Debug, Clone, Copy)]
struct Frame {
    kind: Kind,
    open: usize,
    /// The byte that closes a bracket.
    close: u8,
    /// After it a `/` starts a regular expression: `if (…) /x/.test(y)`.
    is_condition: bool,
}

/// What the last token was, which decides what a `/` or a `<` in JavaScript is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Previous {
    Operator,
    Condition,
    Value,
    /// A `}`: the end of a block or of a value.
    Brace,
}

struct Lexer<'a> {
    text: &'a str,
    language: Language,
    has_jsx: bool,
    code: Vec<u8>,
    pairs: HashMap<usize, usize>,
    frames: Vec<Frame>,
    previous: Previous,
    at: usize,
}

/// `None` from a step says that the lexer lost track at `at`.
#[implements("FR-032-AC-47")]
impl Lexer<'_> {
    fn run(&mut self) -> Option<()> {
        if self.language == Language::Script && self.text.starts_with("#!") {
            self.skip_line();
        }
        while self.at < self.text.len() {
            match self.frames.last().map_or(Kind::Code, |frame| frame.kind) {
                Kind::Code => self.token()?,
                Kind::Template => self.template(),
                Kind::Format { quote, quotes } => self.format_text(quote, quotes)?,
                Kind::Spec => self.format_spec(),
                Kind::Tag => self.tag()?,
                Kind::TagText => self.tag_text()?,
            }
        }
        let is_text = |frame: &Frame| frame.kind != Kind::Code;
        (!self.frames.iter().any(is_text)).then_some(())
    }

    fn byte(&self, offset: usize) -> u8 {
        byte(self.text, self.at + offset)
    }

    fn rest(&self) -> &str {
        self.text.get(self.at..).unwrap_or("")
    }

    fn blank(&mut self, from: usize, to: usize) {
        for code in self.code.iter_mut().take(to).skip(from) {
            *code = b' ';
        }
    }

    /// Step over `count` bytes of text, blanked.
    fn skip(&mut self, count: usize) {
        self.blank(self.at, self.at + count);
        self.at += count;
    }

    fn skip_line(&mut self) {
        let length = self.rest().find('\n').unwrap_or(self.rest().len());
        self.skip(length);
    }

    fn push(&mut self, kind: Kind, close: u8) {
        self.frames.push(Frame {
            kind,
            open: self.at,
            close,
            is_condition: false,
        });
    }

    /// Close the innermost frame at `end`.
    fn pop(&mut self, end: usize) -> Option<Frame> {
        let frame = self.frames.pop()?;
        self.pairs.insert(frame.open, end);
        Some(frame)
    }

    /// The string from `open` to `close`, both quotes included.
    fn string(&mut self, open: usize, close: usize) {
        self.blank(open + 1, close);
        self.pairs.insert(open, close);
        self.at = close + 1;
        self.previous = Previous::Value;
    }

    fn token(&mut self) -> Option<()> {
        let found = self.byte(0);
        if found == b'\n' {
            if self.language == Language::Python && !self.frames.is_empty() {
                self.blank(self.at, self.at + 1);
            }
            self.at += 1;
            return Some(());
        }
        if found.is_ascii_whitespace() {
            self.at += 1;
            return Some(());
        }
        if self.comment()? {
            return Some(());
        }
        if is_word(found) {
            return self.word();
        }
        match found {
            b'(' | b'[' | b'{' => {
                self.open_bracket(found);
                Some(())
            }
            b')' | b']' | b'}' => self.close_bracket(found),
            b'"' | b'\'' => self.quoted(self.at, ""),
            _ if self.language == Language::Script => self.script_operator(found),
            b':' if self.is_format_hole() => {
                self.push(Kind::Spec, 0);
                self.at += 1;
                Some(())
            }
            b'\\' if self.language == Language::Python => {
                let is_wide = self.rest().starts_with("\\\r\n");
                self.skip(if is_wide { 3 } else { 2 });
                Some(())
            }
            _ => {
                self.at += 1;
                Some(())
            }
        }
    }

    /// Step over a comment, if one opens here.
    fn comment(&mut self) -> Option<bool> {
        let rest = self.rest();
        let is_python = self.language == Language::Python;
        if rest.starts_with(if is_python { "#" } else { "//" }) {
            self.skip_line();
            return Some(true);
        }
        if is_python || !rest.starts_with("/*") {
            return Some(false);
        }
        // Rust nests its block comments; JavaScript ends at the first `*/`.
        let mut depth = 1_u32;
        let mut length = 2;
        while depth > 0 {
            let left = rest.get(length..)?;
            let end = left.find("*/")?;
            let inner = left.get(..end)?.find("/*");
            if let Some(inner) = inner.filter(|_| self.language == Language::Rust) {
                depth += 1;
                length += inner + 2;
            } else {
                depth -= 1;
                length += end + 2;
            }
        }
        self.skip(length);
        Some(true)
    }

    fn word(&mut self) -> Option<()> {
        let start = self.at;
        let is_number = self.byte(0).is_ascii_digit();
        let is_script = self.language == Language::Script;
        while is_word(self.byte(0)) || (is_number && is_script && self.byte(0) == b'.') {
            self.at += 1;
        }
        let word = self.text.get(start..self.at)?;
        let is_member = byte(self.text, start.wrapping_sub(1)) == b'.';
        self.previous = if is_script && !is_member && OPERATOR_WORDS.contains(&word) {
            Previous::Operator
        } else {
            Previous::Value
        };
        match self.language {
            Language::Rust => self.after_rust_word(word),
            Language::Python if matches!(self.byte(0), b'"' | b'\'') => {
                let is_prefix = word.len() < 3 && word.bytes().all(|b| b"rbuftRBUFT".contains(&b));
                self.quoted(self.at, if is_prefix { word } else { "" })
            }
            _ => Some(()),
        }
    }

    /// `r#"…"#`, `b"…"`, `b'…'` and their kin, whose prefix was just read.
    fn after_rust_word(&mut self, word: &str) -> Option<()> {
        if !matches!(word, "r" | "br" | "cr") {
            return Some(());
        }
        let rest = self.rest();
        let hashes = rest.len() - rest.trim_start_matches('#').len();
        if byte(rest, hashes) != b'"' {
            // `r#type`, a raw identifier.
            return Some(());
        }
        let close = format!("\"{}", "#".repeat(hashes));
        let open = self.at + hashes;
        let length = self.text.get(open + 1..)?.find(&close)?;
        self.string(open, open + 1 + length);
        self.at += hashes;
        Some(())
    }

    /// A string whose quote stands at `open`.
    fn quoted(&mut self, open: usize, prefix: &str) -> Option<()> {
        let quote = byte(self.text, open);
        let body = self.text.get(open + 1..)?;
        if self.language == Language::Rust && quote == b'\'' {
            // A lifetime opens no string.
            let mut characters = body.chars();
            if characters.next() != Some('\\') && characters.next() != Some('\'') {
                self.at = open + 1;
                return Some(());
            }
        }
        let mut quotes = 1;
        if self.language == Language::Python {
            let repeated = body.len() - body.trim_start_matches(char::from(quote)).len();
            if repeated >= 2 {
                quotes = 3;
            }
            if prefix.contains(['f', 'F', 't', 'T']) {
                self.push(Kind::Format { quote, quotes }, quote);
                self.at = open + quotes;
                return Some(());
            }
        }
        let is_one_line = quotes == 1 && self.language != Language::Rust;
        let mut at = open + quotes;
        while at < self.text.len() {
            match byte(self.text, at) {
                b'\\' if self.text.get(at..)?.starts_with("\\\r\n") => at += 2,
                b'\\' => at += 1,
                b'\n' if is_one_line => return None,
                found if found == quote && is_run(self.text, at, quote, quotes) => {
                    self.string(open, at + quotes - 1);
                    return Some(());
                }
                _ => {}
            }
            at += 1;
        }
        None
    }

    fn open_bracket(&mut self, found: u8) {
        let close = match found {
            b'(' => b')',
            b'[' => b']',
            _ => b'}',
        };
        let is_condition = found == b'(' && self.follows_condition_word();
        self.push(Kind::Code, close);
        if let Some(frame) = self.frames.last_mut() {
            frame.is_condition = is_condition;
        }
        self.previous = Previous::Operator;
        self.at += 1;
    }

    fn follows_condition_word(&self) -> bool {
        let before = self.text.get(..self.at).unwrap_or("").trim_end();
        ["if", "while", "for", "with"].iter().any(|word| {
            let before = before.strip_suffix(word);
            before
                .is_some_and(|before| !before.ends_with(|c: char| c == '.' || c.is_alphanumeric()))
        })
    }

    fn close_bracket(&mut self, found: u8) -> Option<()> {
        let frame = self.frames.last()?;
        if frame.close != found {
            return None;
        }
        let end = self.at;
        let frame = self.pop(end)?;
        self.previous = match found {
            b'}' => Previous::Brace,
            _ if frame.is_condition => Previous::Condition,
            _ => Previous::Value,
        };
        self.at += 1;
        Some(())
    }

    fn script_operator(&mut self, found: u8) -> Option<()> {
        let next = self.byte(1);
        match found {
            b'`' => {
                self.push(Kind::Template, b'`');
                self.at += 1;
                return Some(());
            }
            b'/' => match self.previous {
                Previous::Operator | Previous::Condition => return self.regular_expression(),
                // A block may end here, or a value.
                Previous::Brace => return None,
                Previous::Value => {}
            },
            b'<' if self.previous != Previous::Value && self.opens_tag() => {
                self.push(Kind::Tag, b'>');
                self.at += 1;
                return Some(());
            }
            // `count++ / 2`, and TypeScript's `count! / 2`.
            b'+' | b'-' if next == found => {
                self.previous = Previous::Value;
                self.at += 2;
                return Some(());
            }
            b'!' if self.previous == Previous::Value && next != b'=' => {
                self.at += 1;
                return Some(());
            }
            _ => {}
        }
        self.previous = Previous::Operator;
        self.at += 1;
        Some(())
    }

    fn regular_expression(&mut self) -> Option<()> {
        let mut is_class = false;
        let mut at = self.at + 1;
        loop {
            match byte(self.text, at) {
                0 | b'\n' => return None,
                b'\\' => at += 1,
                b'[' => is_class = true,
                b']' => is_class = false,
                b'/' if !is_class => break,
                _ => {}
            }
            at += 1;
        }
        self.string(self.at, at);
        Some(())
    }

    fn template(&mut self) {
        match self.byte(0) {
            b'`' => {
                self.pop(self.at);
                self.previous = Previous::Value;
                self.at += 1;
            }
            b'$' if self.byte(1) == b'{' => {
                self.skip(1);
                self.open_bracket(b'{');
            }
            b'\\' => self.skip(2),
            _ => self.skip(1),
        }
    }

    /// Whether the innermost bracket is a hole of an f-string.
    fn is_format_hole(&self) -> bool {
        let mut frames = self.frames.iter().rev();
        frames.next().is_some_and(|frame| frame.close == b'}')
            && matches!(
                frames.next().map(|frame| frame.kind),
                Some(Kind::Format { .. } | Kind::Spec)
            )
    }

    fn format_text(&mut self, quote: u8, quotes: usize) -> Option<()> {
        match self.byte(0) {
            b'\n' if quotes == 1 => return None,
            b'\\' if matches!(self.byte(1), b'\\' | b'\n' | b'"' | b'\'') => self.skip(2),
            b'{' if self.byte(1) == b'{' => self.skip(2),
            b'{' => self.open_bracket(b'{'),
            found if found == quote && is_run(self.text, self.at, quote, quotes) => {
                self.pop(self.at + quotes - 1)?;
                self.at += quotes;
            }
            _ => self.skip(1),
        }
        Some(())
    }

    fn format_spec(&mut self) {
        match self.byte(0) {
            b'{' => self.open_bracket(b'{'),
            b'}' => {
                self.frames.pop();
            }
            _ => self.skip(1),
        }
    }

    /// Whether the `<` here opens a JSX tag and not a type parameter list.
    fn opens_tag(&self) -> bool {
        let rest = self.rest().get(1..).unwrap_or("");
        let length = rest
            .bytes()
            .take_while(|b| is_word(*b) || matches!(b, b'.' | b'-' | b':'));
        let length = length.count();
        let (name, after) = rest.split_at_checked(length).unwrap_or((rest, ""));
        if !self.has_jsx || name.starts_with(|c: char| c.is_ascii_digit()) {
            return false;
        }
        match byte(after, 0) {
            b'>' if name.is_empty() => true,
            // `<T>(value: T) => …` has no closing tag.
            b'>' => after.contains(&format!("</{name}")),
            b'/' => true,
            found => {
                !name.is_empty()
                    && found.is_ascii_whitespace()
                    && !after.trim_start().starts_with("extends ")
            }
        }
    }

    fn tag(&mut self) -> Option<()> {
        match self.byte(0) {
            b'/' if self.byte(1) == b'>' => {
                self.at += 1;
                self.close_tag()?;
            }
            b'>' => {
                self.at += 1;
                self.frames.last_mut()?.kind = Kind::TagText;
            }
            b'{' => self.open_bracket(b'{'),
            quote @ (b'"' | b'\'') => {
                let body = self.rest().get(1..)?;
                let length = body.find(char::from(quote))?;
                self.string(self.at, self.at + 1 + length);
            }
            // Type arguments: `<Table<Row> rows={rows}>`.
            b'<' => self.at += self.rest().find('>')? + 1,
            _ => self.at += 1,
        }
        Some(())
    }

    /// Close a tag at the `>` that stands here.
    fn close_tag(&mut self) -> Option<()> {
        self.pop(self.at)?;
        self.previous = Previous::Value;
        self.at += 1;
        Some(())
    }

    fn tag_text(&mut self) -> Option<()> {
        match self.byte(0) {
            b'<' if self.byte(1) == b'/' => {
                let length = self.rest().find('>')?;
                self.skip(length);
                self.close_tag()?;
            }
            b'<' => {
                self.push(Kind::Tag, b'>');
                self.at += 1;
            }
            b'{' => self.open_bracket(b'{'),
            _ => self.skip(1),
        }
        Some(())
    }
}

/// Words after which a `/` starts a regular expression and a `<` a tag.
const OPERATOR_WORDS: [&str; 15] = [
    "await",
    "case",
    "default",
    "delete",
    "do",
    "else",
    "in",
    "instanceof",
    "new",
    "of",
    "return",
    "throw",
    "typeof",
    "void",
    "yield",
];

/// Whether `count` quotes stand at `at`.
fn is_run(text: &str, at: usize, quote: u8, count: usize) -> bool {
    (at..at + count).all(|at| byte(text, at) == quote)
}
