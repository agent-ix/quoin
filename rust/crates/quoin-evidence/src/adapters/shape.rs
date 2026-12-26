// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Reads the members of a report with a check of their type (FR-033, FR-034).
//!
//! A reader that asks for "a list, if there is one" takes a text in its place
//! for an empty list, and a report that it cannot read becomes a clean scan.
//! Here a member is stated, absent or refused: an absent member and `null` are
//! `None`, and a member of another type is refused with its name and value.

use ix_trace_rs::implements;
use serde_json::Value;

use crate::error::EvidenceError;

/// How many characters of an unreadable value a refusal shows.
const SHOWN_CHARACTERS: usize = 120;

/// The start of `value` as the report writes it.
fn shown(value: &Value) -> String {
    let value = value.to_string();
    let mut shown: String = value.chars().take(SHOWN_CHARACTERS).collect();
    if shown.len() < value.len() {
        shown.push('\u{2026}');
    }
    shown
}

/// The first member name that an object of `raw` has twice, at any depth.
/// Text that is not JSON has none: the reader's own parse refuses it.
fn repeated_member(raw: &str) -> Result<Option<String>, serde_json::Error> {
    use serde::de::Error as _;
    use std::collections::HashSet;

    #[derive(Clone, Copy)]
    enum ArrayState {
        FirstOrEnd,
        Value,
        CommaOrEnd,
    }

    #[derive(Clone, Copy)]
    enum ObjectState {
        KeyOrEnd,
        Key,
        Colon,
        Value,
        CommaOrEnd,
    }

    enum Frame {
        Array(ArrayState),
        Object {
            state: ObjectState,
            seen: HashSet<Vec<u16>>,
        },
    }

    enum ScanError {
        Malformed,
        DepthLimit,
    }

    struct Scanner<'a> {
        bytes: &'a [u8],
        text: &'a str,
        offset: usize,
        stack: Vec<Frame>,
    }

    impl Scanner<'_> {
        fn space(&mut self) {
            while matches!(
                self.bytes.get(self.offset),
                Some(b' ' | b'\t' | b'\r' | b'\n')
            ) {
                self.offset += 1;
            }
        }

        fn string(&mut self) -> Result<(Vec<u16>, String), ScanError> {
            let start = self.offset;
            if self.bytes.get(self.offset) != Some(&b'"') {
                return Err(ScanError::Malformed);
            }
            self.offset += 1;
            loop {
                match self.bytes.get(self.offset).copied() {
                    Some(b'"') => {
                        self.offset += 1;
                        let token = &self.text[start..self.offset];
                        let mut units = Vec::new();
                        let mut chars = token[1..token.len() - 1].chars();
                        while let Some(character) = chars.next() {
                            if character != '\\' {
                                let mut encoded = [0_u16; 2];
                                units.extend_from_slice(character.encode_utf16(&mut encoded));
                                continue;
                            }
                            let escaped = chars.next().ok_or(ScanError::Malformed)?;
                            match escaped {
                                '"' | '\\' | '/' => units.push(escaped as u16),
                                'b' => units.push(0x08),
                                'f' => units.push(0x0c),
                                'n' => units.push(0x0a),
                                'r' => units.push(0x0d),
                                't' => units.push(0x09),
                                'u' => {
                                    let mut unit = 0_u16;
                                    for _ in 0..4 {
                                        let digit = chars
                                            .next()
                                            .and_then(|digit| digit.to_digit(16))
                                            .ok_or(ScanError::Malformed)?;
                                        unit = (unit << 4) | digit as u16;
                                    }
                                    units.push(unit);
                                }
                                _ => return Err(ScanError::Malformed),
                            }
                        }
                        let shown = String::from_utf16(&units).unwrap_or_else(|_| token.to_owned());
                        return Ok((units, shown));
                    }
                    Some(b'\\') => {
                        let Some(escape) = self.bytes.get(self.offset + 1).copied() else {
                            return Err(ScanError::Malformed);
                        };
                        match escape {
                            b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't' => {
                                self.offset += 2;
                            }
                            b'u' => {
                                let end = self.offset.checked_add(6).ok_or(ScanError::Malformed)?;
                                let Some(digits) = self.bytes.get(self.offset + 2..end) else {
                                    return Err(ScanError::Malformed);
                                };
                                if !digits.iter().all(u8::is_ascii_hexdigit) {
                                    return Err(ScanError::Malformed);
                                }
                                self.offset = end;
                            }
                            _ => return Err(ScanError::Malformed),
                        }
                    }
                    Some(byte) if byte < 0x20 => return Err(ScanError::Malformed),
                    Some(_) => self.offset += 1,
                    None => return Err(ScanError::Malformed),
                }
            }
        }

        fn value(&mut self) -> Result<(), ScanError> {
            self.space();
            match self.bytes.get(self.offset).copied() {
                Some(b'{') => {
                    if self.stack.len() >= quoin_store::json::MAX_NESTING_DEPTH {
                        return Err(ScanError::DepthLimit);
                    }
                    self.offset += 1;
                    self.stack.push(Frame::Object {
                        state: ObjectState::KeyOrEnd,
                        seen: HashSet::new(),
                    });
                }
                Some(b'[') => {
                    if self.stack.len() >= quoin_store::json::MAX_NESTING_DEPTH {
                        return Err(ScanError::DepthLimit);
                    }
                    self.offset += 1;
                    self.stack.push(Frame::Array(ArrayState::FirstOrEnd));
                }
                Some(b'"') => {
                    self.string()?;
                }
                Some(b't') if self.literal(b"true") => self.offset += 4,
                Some(b'f') if self.literal(b"false") => self.offset += 5,
                Some(b'n') if self.literal(b"null") => self.offset += 4,
                Some(b'-' | b'0'..=b'9') => {
                    let start = self.offset;
                    while !matches!(
                        self.bytes.get(self.offset),
                        None | Some(b',' | b']' | b'}' | b' ' | b'\t' | b'\r' | b'\n')
                    ) {
                        self.offset += 1;
                    }
                    serde_json::from_str::<serde_json::Value>(&self.text[start..self.offset])
                        .map_err(|_| ScanError::Malformed)?;
                }
                _ => return Err(ScanError::Malformed),
            }
            Ok(())
        }

        fn literal(&self, expected: &[u8]) -> bool {
            self.bytes
                .get(self.offset..self.offset.saturating_add(expected.len()))
                == Some(expected)
        }

        fn run(mut self) -> Result<Option<String>, ScanError> {
            self.value()?;
            let mut found = None;
            while let Some(frame) = self.stack.pop() {
                self.space();
                match frame {
                    Frame::Array(state) => match state {
                        ArrayState::FirstOrEnd if self.bytes.get(self.offset) == Some(&b']') => {
                            self.offset += 1;
                        }
                        ArrayState::FirstOrEnd | ArrayState::Value => {
                            self.stack.push(Frame::Array(ArrayState::CommaOrEnd));
                            self.value()?;
                        }
                        ArrayState::CommaOrEnd => match self.bytes.get(self.offset) {
                            Some(b',') => {
                                self.offset += 1;
                                self.stack.push(Frame::Array(ArrayState::Value));
                            }
                            Some(b']') => {
                                self.offset += 1;
                            }
                            _ => return Err(ScanError::Malformed),
                        },
                    },
                    Frame::Object { state, mut seen } => match state {
                        ObjectState::KeyOrEnd if self.bytes.get(self.offset) == Some(&b'}') => {
                            self.offset += 1;
                        }
                        ObjectState::KeyOrEnd | ObjectState::Key => {
                            let (units, name) = self.string()?;
                            if !seen.insert(units) && found.is_none() {
                                found = Some(name);
                            }
                            self.stack.push(Frame::Object {
                                state: ObjectState::Colon,
                                seen,
                            });
                        }
                        ObjectState::Colon => {
                            if self.bytes.get(self.offset) != Some(&b':') {
                                return Err(ScanError::Malformed);
                            }
                            self.offset += 1;
                            self.stack.push(Frame::Object {
                                state: ObjectState::Value,
                                seen,
                            });
                        }
                        ObjectState::Value => {
                            self.stack.push(Frame::Object {
                                state: ObjectState::CommaOrEnd,
                                seen,
                            });
                            self.value()?;
                        }
                        ObjectState::CommaOrEnd => match self.bytes.get(self.offset) {
                            Some(b',') => {
                                self.offset += 1;
                                self.stack.push(Frame::Object {
                                    state: ObjectState::Key,
                                    seen,
                                });
                            }
                            Some(b'}') => {
                                self.offset += 1;
                            }
                            _ => return Err(ScanError::Malformed),
                        },
                    },
                }
            }
            self.space();
            if self.offset == self.bytes.len() {
                Ok(found)
            } else {
                Err(ScanError::Malformed)
            }
        }
    }

    let scanner = Scanner {
        bytes: raw.as_bytes(),
        text: raw,
        offset: 0,
        stack: Vec::new(),
    };
    match scanner.run() {
        Ok(found) => Ok(found),
        Err(ScanError::Malformed) => Ok(None),
        Err(ScanError::DepthLimit) => Err(serde_json::Error::custom(
            "JSON nesting exceeds the adapter limit",
        )),
    }
}

/// Refuses `raw` with `refuse` when an object of it has a member name twice.
/// A reader that keeps the last of two members can turn a failure into a pass.
///
/// # Errors
///
/// The refusal, which names the repeated member.
#[implements("FR-033-AC-45")]
pub(super) fn no_repeated_member(
    raw: &str,
    refuse: impl FnOnce(String) -> EvidenceError,
) -> Result<(), EvidenceError> {
    match repeated_member(raw) {
        Ok(Some(name)) => Err(refuse(format!(
            "member `{name}` is repeated in one object, so the report has no one reading"
        ))),
        Ok(None) => Ok(()),
        Err(error) => Err(refuse(format!(
            "JSON member scan could not complete: {error}"
        ))),
    }
}

/// The reader of one adapter, at one place of its report.
#[derive(Debug, Clone, Copy)]
pub(super) struct Members<'p> {
    adapter: &'static str,
    place: &'p str,
}

impl Members<'_> {
    /// The reader of `adapter` at the top of a report.
    pub(super) const fn of(adapter: &'static str) -> Self {
        Self { adapter, place: "" }
    }

    /// The same reader at `place`, such as `run 1, result 2`, which a refusal
    /// names.
    pub(super) const fn at(self, place: &str) -> Members<'_> {
        Members {
            adapter: self.adapter,
            place,
        }
    }

    /// A refusal at this place.
    pub(super) fn refuse(self, message: &str) -> EvidenceError {
        let message = if self.place.is_empty() {
            message.to_owned()
        } else {
            format!("{}: {message}", self.place)
        };
        EvidenceError::adapter(self.adapter, message)
    }

    /// The refusal of `value`, which is not `kind`. `path` names the value.
    #[implements("FR-034-AC-39")]
    pub(super) fn wrong(self, path: &str, kind: &str, value: &Value) -> EvidenceError {
        self.refuse(&format!("`{path}` is not {kind}: {}", shown(value)))
    }

    /// The member that `path` ends with, where `object` states it. The rest of
    /// the path only names the place in a refusal.
    pub(super) fn stated<'a>(
        self,
        object: &'a Value,
        path: &str,
    ) -> Result<Option<&'a Value>, EvidenceError> {
        let (parent, name) = path.rsplit_once('.').unwrap_or(("", path));
        let members = object.as_object().ok_or_else(|| {
            if parent.is_empty() {
                self.refuse(&format!("not an object: {}", shown(object)))
            } else {
                self.wrong(parent, "an object", object)
            }
        })?;
        Ok(members.get(name).filter(|value| !value.is_null()))
    }

    fn read<'a, T>(
        self,
        object: &'a Value,
        path: &str,
        kind: &str,
        typed: impl FnOnce(&'a Value) -> Option<T>,
    ) -> Result<Option<T>, EvidenceError> {
        self.stated(object, path)?
            .map(|value| typed(value).ok_or_else(|| self.wrong(path, kind, value)))
            .transpose()
    }

    /// An object.
    pub(super) fn object<'a>(
        self,
        object: &'a Value,
        path: &str,
    ) -> Result<Option<&'a Value>, EvidenceError> {
        self.read(object, path, "an object", |value| {
            value.is_object().then_some(value)
        })
    }

    /// A list of any values.
    pub(super) fn list<'a>(
        self,
        object: &'a Value,
        path: &str,
    ) -> Result<Option<&'a [Value]>, EvidenceError> {
        self.read(object, path, "a list", |value| {
            value.as_array().map(Vec::as_slice)
        })
    }

    /// A list of objects.
    pub(super) fn objects<'a>(
        self,
        object: &'a Value,
        path: &str,
    ) -> Result<Option<&'a [Value]>, EvidenceError> {
        self.stated(object, path)?
            .map(|value| self.each_object(value, path))
            .transpose()
    }

    /// `value` as a list of objects.
    pub(super) fn each_object<'a>(
        self,
        value: &'a Value,
        path: &str,
    ) -> Result<&'a [Value], EvidenceError> {
        let entries = value
            .as_array()
            .ok_or_else(|| self.wrong(path, "a list", value))?;
        for (index, entry) in entries.iter().enumerate() {
            if !entry.is_object() {
                return Err(self.wrong(&format!("{path}[{index}]"), "an object", entry));
            }
        }
        Ok(entries)
    }

    /// A list of texts.
    pub(super) fn texts<'a>(
        self,
        object: &'a Value,
        path: &str,
    ) -> Result<Vec<&'a str>, EvidenceError> {
        self.list(object, path)?
            .unwrap_or_default()
            .iter()
            .enumerate()
            .map(|(index, entry)| {
                entry
                    .as_str()
                    .ok_or_else(|| self.wrong(&format!("{path}[{index}]"), "a text", entry))
            })
            .collect()
    }

    /// A text, which can be empty.
    pub(super) fn text<'a>(
        self,
        object: &'a Value,
        path: &str,
    ) -> Result<Option<&'a str>, EvidenceError> {
        self.read(object, path, "a text", Value::as_str)
    }

    /// A text that names something. An empty text names nothing.
    pub(super) fn name<'a>(
        self,
        object: &'a Value,
        path: &str,
    ) -> Result<Option<&'a str>, EvidenceError> {
        Ok(self.text(object, path)?.filter(|text| !text.is_empty()))
    }

    /// A whole number that is not negative.
    pub(super) fn count(self, object: &Value, path: &str) -> Result<Option<u64>, EvidenceError> {
        self.read(object, path, "a count", Value::as_u64)
    }

    /// A whole number.
    pub(super) fn integer(self, object: &Value, path: &str) -> Result<Option<i64>, EvidenceError> {
        self.read(object, path, "a whole number", Value::as_i64)
    }

    /// `true` or `false`.
    pub(super) fn flag(self, object: &Value, path: &str) -> Result<Option<bool>, EvidenceError> {
        self.read(object, path, "true or false", Value::as_bool)
    }
}
