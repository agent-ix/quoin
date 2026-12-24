// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Declared places where a program writes a generated value (FR-302). Each
//! such value becomes a placeholder that keeps which values were equal, so two
//! runs compare equal when only those values differ.

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;
use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::value::RawValue;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use super::value::{self, Members};

/// Starts each placeholder. A text that holds it is compared as written, so no
/// program can write a placeholder itself.
const MARK: char = '\u{1}';

/// The form of a generated value.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Ord, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Shape {
    /// A lower-case hyphenated UUID.
    Uuid,
    /// An RFC 3339 date and time.
    Timestamp,
    /// 64 lower-case hex digits.
    Sha256,
}

impl Shape {
    /// The wire spelling.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Uuid => "uuid",
            Self::Timestamp => "timestamp",
            Self::Sha256 => "sha256",
        }
    }

    /// The bytes of the value of this shape at the start of `text`.
    fn length(self, text: &[u8]) -> Option<usize> {
        match self {
            // A value of zeros only is a constant, not a generated value.
            Self::Uuid => fits(text, b"xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx")
                .filter(|&length| generated(text.get(..length))),
            Self::Sha256 => fits(text, &[b'x'; 64]).filter(|&length| generated(text.get(..length))),
            Self::Timestamp => timestamp(text),
        }
    }
}

fn generated(value: Option<&[u8]>) -> bool {
    value.is_some_and(|value| value.iter().any(|&byte| byte != b'0' && byte != b'-'))
}

/// The length of `pattern` when `text` starts with it: `x` is a lower-case hex
/// digit, `d` a decimal digit, anything else itself.
fn fits(text: &[u8], pattern: &[u8]) -> Option<usize> {
    let head = text.get(..pattern.len())?;
    head.iter()
        .zip(pattern)
        .all(|(&byte, &wanted)| match wanted {
            b'x' => matches!(byte, b'0'..=b'9' | b'a'..=b'f'),
            b'd' => byte.is_ascii_digit(),
            _ => byte == wanted,
        })
        .then_some(pattern.len())
}

fn timestamp(text: &[u8]) -> Option<usize> {
    let mut length = fits(text, b"dddd-dd-ddTdd:dd:dd")?;
    if text.get(length) == Some(&b'.') {
        let digits = text
            .get(length + 1..)?
            .iter()
            .take_while(|byte| byte.is_ascii_digit())
            .count();
        length += 1 + digits;
    }
    length += match text.get(length)? {
        b'Z' => 1,
        b'+' | b'-' => 1 + fits(text.get(length + 1..)?, b"dd:dd")?,
        _ => return None,
    };
    let value = std::str::from_utf8(text.get(..length)?).ok()?;
    OffsetDateTime::parse(value, &Rfc3339).ok().map(|_| length)
}

fn instant(value: &str) -> Option<i128> {
    OffsetDateTime::parse(value, &Rfc3339)
        .ok()
        .map(OffsetDateTime::unix_timestamp_nanos)
}

/// The instant of each timestamp anywhere in `text`, `t` and `z` in either
/// case.
fn instants(text: &str) -> Vec<i128> {
    let text = text.to_ascii_uppercase();
    let bytes = text.as_bytes();
    (0..bytes.len())
        .filter_map(|start| {
            let length = timestamp(bytes.get(start..)?)?;
            instant(text.get(start..start + length)?)
        })
        .collect()
}

/// Where a mask applies: `stdout`, `stderr` or `file:<path>`.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(try_from = "String", into = "String")]
pub struct Place(String);

impl TryFrom<String> for Place {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        let file = text
            .strip_prefix("file:")
            .is_some_and(|path| !path.is_empty());
        if file || text == "stdout" || text == "stderr" {
            return Ok(Self(text));
        }
        Err(format!(
            "a mask is `in` `stdout`, `stderr` or `file:<path>`, not `{text}`"
        ))
    }
}

impl From<Place> for String {
    fn from(place: Place) -> Self {
        place.0
    }
}

impl Place {
    /// Whether `name` is this place; `*` stands for part of one path segment.
    fn holds(&self, name: &str) -> bool {
        let mut wanted = self.0.split('/');
        let mut found = name.split('/');
        loop {
            match (wanted.next(), found.next()) {
                (None, None) => return true,
                (Some(wanted), Some(found)) if segment(wanted, found) => {}
                _ => return false,
            }
        }
    }
}

fn segment(pattern: &str, text: &str) -> bool {
    let mut parts = pattern.split('*');
    let first = parts.next().unwrap_or_default();
    let Some(mut rest) = text.strip_prefix(first) else {
        return false;
    };
    let mut parts = parts.peekable();
    if parts.peek().is_none() {
        return rest.is_empty();
    }
    while let Some(part) = parts.next() {
        if parts.peek().is_none() {
            return rest.ends_with(part);
        }
        let Some(at) = rest.find(part) else {
            return false;
        };
        rest = rest.get(at + part.len()..).unwrap_or_default();
    }
    false
}

/// A path of member names and array indexes into a JSON value.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(try_from = "String", into = "String")]
pub struct Field(String);

impl TryFrom<String> for Field {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        if text.starts_with('/') {
            return Ok(Self(text));
        }
        Err(format!("a mask `field` starts with `/`, not `{text}`"))
    }
}

impl From<Field> for String {
    fn from(field: Field) -> Self {
        field.0
    }
}

/// Literal text before a masked value.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(try_from = "String", into = "String")]
pub struct Prefix(String);

impl TryFrom<String> for Prefix {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        if text.is_empty() {
            return Err("a mask `prefix` is not empty".to_owned());
        }
        Ok(Self(text))
    }
}

impl From<Prefix> for String {
    fn from(prefix: Prefix) -> Self {
        prefix.0
    }
}

/// One declared place of a generated value, as the request states it and the
/// report repeats it.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Mask {
    #[serde(rename = "in")]
    place: Place,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    field: Option<Field>,
    shape: Shape,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    prefix: Option<Prefix>,
    #[serde(default = "kept")]
    identity: bool,
}

const fn kept() -> bool {
    true
}

impl Mask {
    /// The mask as one line of a report.
    #[must_use]
    pub fn line(&self) -> String {
        let mut line = self.place.0.clone();
        if let Some(Field(field)) = &self.field {
            line = format!("{line} {field}");
        }
        line = format!("{line}: {}", self.shape.as_str());
        if let Some(Prefix(prefix)) = &self.prefix {
            line = format!("{line} after `{prefix}`");
        }
        if !self.identity {
            line.push_str(", identity not kept");
        }
        line
    }

    fn prefix(&self) -> &str {
        self.prefix.as_ref().map_or("", |prefix| prefix.0.as_str())
    }

    /// Every value of the shape that stands alone in `text`.
    fn anywhere(&self, text: &str, spans: &mut BTreeMap<usize, (usize, Shape, bool)>) {
        let bytes = text.as_bytes();
        let prefix = self.prefix().as_bytes();
        let joined = |byte: Option<&u8>| byte.is_some_and(u8::is_ascii_alphanumeric);
        for start in 0..bytes.len() {
            let Some(rest) = bytes
                .get(start..)
                .and_then(|rest| rest.strip_prefix(prefix))
            else {
                continue;
            };
            let Some(length) = self.shape.length(rest) else {
                continue;
            };
            let at = start + prefix.len();
            let before = start.checked_sub(1).and_then(|before| bytes.get(before));
            if !joined(before) && !joined(bytes.get(at + length)) {
                spans
                    .entry(at)
                    .or_insert((length, self.shape, self.identity));
            }
        }
    }

    /// The value at the declared field of the JSON value `document`, a slice of
    /// `text`.
    fn at_field(
        &self,
        text: &str,
        document: &str,
        spans: &mut BTreeMap<usize, (usize, Shape, bool)>,
    ) {
        let Some(Field(field)) = &self.field else {
            return;
        };
        let path: Vec<String> = field
            .split('/')
            .skip(1)
            .map(|part| part.replace("~1", "/").replace("~0", "~"))
            .collect();
        let mut found = Vec::new();
        select(document, &path, &mut found);
        for raw in found {
            // A string with an escape is not a value of any shape as written.
            let Some(inner) = raw
                .strip_prefix('"')
                .and_then(|raw| raw.strip_suffix('"'))
                .filter(|inner| !inner.contains('\\'))
            else {
                continue;
            };
            let Some(value) = inner.strip_prefix(self.prefix()) else {
                continue;
            };
            if self.shape.length(value.as_bytes()) == Some(value.len()) {
                let at = value.as_ptr().addr() - text.as_ptr().addr();
                spans
                    .entry(at)
                    .or_insert((value.len(), self.shape, self.identity));
            }
        }
    }
}

/// The values at `path` below the JSON text `raw`.
fn select<'a>(raw: &'a str, path: &[String], found: &mut Vec<&'a str>) {
    let raw = raw.trim();
    let Some((part, rest)) = path.split_first() else {
        found.push(raw);
        return;
    };
    let wanted = |name: &str| part == "*" || part == name;
    if raw.starts_with('{') {
        if let Ok(Members(members)) = serde_json::from_str::<Members<&RawValue>>(raw) {
            for (_, value) in members.iter().filter(|(name, _)| wanted(name)) {
                select(value.get(), rest, found);
            }
        }
    } else if raw.starts_with('[')
        && let Ok(items) = serde_json::from_str::<Vec<&RawValue>>(raw)
    {
        for (index, value) in items.iter().enumerate() {
            if wanted(&index.to_string()) {
                select(value.get(), rest, found);
            }
        }
    }
}

/// The JSON documents of `text`: the whole, or each line of JSON Lines. None
/// when it is neither.
fn documents(text: &str) -> Vec<&str> {
    let parses = |text: &str| serde_json::from_str::<&RawValue>(text).is_ok();
    if parses(text) {
        return vec![text];
    }
    let lines: Vec<&str> = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    if lines.iter().all(|line| parses(line)) {
        lines
    } else {
        Vec::new()
    }
}

/// The masking of the outputs of one side of a case, which numbers the values
/// across all of them in the order they are given.
pub(super) struct Side<'a> {
    masks: &'a [Mask],
    /// What the case gives the program; a value in here is not generated.
    given: &'a str,
    /// The same in lower case, where a UUID or digest given in upper case is
    /// found.
    given_lower: String,
    /// The instants the case gives, in nanoseconds.
    instants: Vec<i128>,
    numbers: BTreeMap<(Shape, String), usize>,
    counts: BTreeMap<Shape, usize>,
    literal: BTreeSet<String>,
}

impl<'a> Side<'a> {
    pub(super) fn new(masks: &'a [Mask], given: &'a str) -> Self {
        Self {
            masks,
            given,
            given_lower: given.to_ascii_lowercase(),
            instants: instants(given),
            numbers: BTreeMap::new(),
            counts: BTreeMap::new(),
            literal: BTreeSet::new(),
        }
    }

    /// `bytes` of the output `name` with each masked value replaced.
    #[implements("FR-302-AC-8", "FR-302-AC-9", "FR-302-AC-10", "FR-302-AC-11")]
    pub(super) fn apply(&mut self, name: &str, bytes: &[u8]) -> Vec<u8> {
        let masks: Vec<&Mask> = self.masks.iter().filter(|m| m.place.holds(name)).collect();
        let text = match std::str::from_utf8(bytes) {
            Ok(text) if !masks.is_empty() && !text.contains(MARK) => text,
            _ => return bytes.to_vec(),
        };
        let documents = if masks.iter().any(|mask| mask.field.is_some()) {
            documents(text)
        } else {
            Vec::new()
        };
        let mut spans = BTreeMap::new();
        for mask in masks {
            if mask.field.is_none() {
                mask.anywhere(text, &mut spans);
            } else {
                for document in &documents {
                    mask.at_field(text, document, &mut spans);
                }
            }
        }
        let mut out = String::with_capacity(text.len());
        let mut copied = 0;
        for (at, (length, shape, identity)) in spans {
            let Some(value) = text.get(at..at + length) else {
                continue;
            };
            if at < copied || self.is_given(shape, value) {
                continue;
            }
            out.push_str(text.get(copied..at).unwrap_or_default());
            out.push_str(&self.placeholder(shape, value, identity));
            copied = at + length;
        }
        out.push_str(text.get(copied..).unwrap_or_default());
        out.into_bytes()
    }

    /// Whether the case gives `value`, in this spelling or another of the same
    /// meaning.
    fn is_given(&mut self, shape: Shape, value: &str) -> bool {
        if self.literal.contains(value) {
            return true;
        }
        if self.numbers.keys().any(|(_, known)| known == value) {
            return false;
        }
        let given = self.given.contains(value)
            || match shape {
                Shape::Uuid | Shape::Sha256 => self.given_lower.contains(value),
                Shape::Timestamp => self.gives_instant(value),
            };
        if given {
            self.literal.insert(value.to_owned());
        }
        given
    }

    /// Whether a given instant, cut to the precision of `value`, is the
    /// instant of `value`: another offset or number of decimals names it too.
    fn gives_instant(&self, value: &str) -> bool {
        let Some(wanted) = instant(value) else {
            return false;
        };
        let decimals = value.split_once('.').map_or(0, |(_, rest)| {
            rest.bytes().take_while(u8::is_ascii_digit).count()
        });
        let step = 10_i128.pow(9_u32.saturating_sub(u32::try_from(decimals).unwrap_or(9)));
        self.instants
            .iter()
            .any(|given| given - given.rem_euclid(step) == wanted)
    }

    fn placeholder(&mut self, shape: Shape, value: &str, identity: bool) -> String {
        let mut name = shape.as_str().to_owned();
        if shape == Shape::Timestamp {
            // The offset stays as written: it is not part of the clock
            // reading.
            let offset = value
                .len()
                .checked_sub(if value.ends_with('Z') { 1 } else { 6 })
                .unwrap_or_default();
            let (reading, offset) = value.split_at_checked(offset).unwrap_or((value, ""));
            let layout: String = reading
                .chars()
                .map(|c| if c.is_ascii_digit() { '0' } else { c })
                .collect();
            name = format!("{name} {layout}{offset}");
        }
        if identity {
            let count = self.counts.entry(shape).or_default();
            let number = *self
                .numbers
                .entry((shape, value.to_owned()))
                .or_insert_with(|| {
                    *count += 1;
                    *count
                });
            name = format!("{name} {number}");
        }
        format!("{MARK}<{name}>")
    }
}

/// The masks of a request, each written as an object.
pub(super) fn objects<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<Mask>, D::Error> {
    Vec::<serde_json::Map<String, serde_json::Value>>::deserialize(deserializer)?
        .into_iter()
        .map(|object| value::typed(object).map_err(D::Error::custom))
        .collect()
}
