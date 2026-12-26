// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The strict XML layer that the `JUnit` and Cobertura readers share.
//!
//! The parser is `quick-xml`, which leaves several well-formedness rules to its
//! caller: the single root, elements left open at the end, names, `<` in an
//! attribute value, `]]>` in text, entity references and the characters XML
//! allows are all checked here. No DTD is read and no entity is expanded beyond
//! the five XML predefines and character references.

use ix_trace_rs::implements;
use quick_xml::XmlVersion;
use quick_xml::escape::resolve_predefined_entity;
use quick_xml::events::{BytesDecl, BytesRef, BytesStart, Event};
use quick_xml::reader::Reader;

/// The largest report that is read.
const MAX_REPORT_BYTES: usize = 64 * 1024 * 1024;
/// The deepest nesting of elements that is read.
const MAX_DEPTH: usize = 64;

/// One start tag.
pub(super) struct Tag<'a> {
    /// The name as the report writes it.
    pub(super) name: &'a str,
    /// The name without its namespace prefix.
    pub(super) local_name: &'a str,
    pub(super) attributes: Attributes<'a>,
    /// The byte offset the tag starts at.
    pub(super) offset: usize,
}

/// What a reader of one format does with the document.
pub(super) trait Handler {
    /// An element starts. An empty element is closed right after.
    fn open(&mut self, tag: &Tag<'_>) -> Result<(), Refusal>;
    /// The element opened last ends.
    fn close(&mut self, raw: &str) -> Result<(), Refusal>;
    /// Character data inside the root element.
    fn text(&mut self, content: &str);
}

/// Why the report is refused, and the byte offset it was found at.
pub(super) struct Refusal {
    pub(super) offset: usize,
    pub(super) reason: String,
}

pub(super) fn refuse<T>(offset: usize, reason: impl Into<String>) -> Result<T, Refusal> {
    Err(Refusal {
        offset,
        reason: reason.into(),
    })
}

/// `line L, column C` of a byte offset, both counted from one.
pub(super) fn position(text: &str, offset: usize) -> String {
    let (mut line, mut column) = (1_u64, 1_u64);
    for (_, c) in text.char_indices().take_while(|(at, _)| *at < offset) {
        if c == '\n' {
            line = line.saturating_add(1);
            column = 1;
        } else {
            column = column.saturating_add(1);
        }
    }
    format!("line {line}, column {column}")
}

/// The XML 1.0 `Char` production.
const fn is_xml_char(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r' | ' '..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'..)
}

fn check_chars(text: &str, offset: usize) -> Result<(), Refusal> {
    let Some((at, c)) = text.char_indices().find(|(_, c)| !is_xml_char(*c)) else {
        return Ok(());
    };
    refuse(
        offset.saturating_add(at),
        format!(
            "U+{:04X} is not a character XML allows. The report holds a raw control character, \
             such as a terminal colour code. For Node's junit reporter, run the tests with \
             NO_COLOR=1 and FORCE_COLOR unset; remove one that a test title or message holds",
            u32::from(c)
        ),
    )
}

fn check_name(name: &str, offset: usize) -> Result<(), Refusal> {
    let start = |c: char| c.is_alphabetic() || c == '_' || c == ':' || !c.is_ascii();
    let rest = |c: char| start(c) || c.is_ascii_digit() || c == '-' || c == '.';
    let mut chars = name.chars();
    if chars.next().is_some_and(start) && chars.all(rest) {
        return Ok(());
    }
    refuse(offset, format!("not well-formed XML: {name:?} is no name"))
}

/// The attributes of one start tag, decoded.
pub(super) struct Attributes<'a>(Vec<(&'a str, String)>);

impl<'a> Attributes<'a> {
    /// Every attribute is checked, whether it is read or not.
    fn read(start: &'a BytesStart<'_>, offset: usize) -> Result<Self, Refusal> {
        let mut out = Vec::new();
        for attribute in start.attributes() {
            let attribute = attribute.or_else(|error| {
                refuse(offset, format!("not well-formed XML: attribute: {error}"))
            })?;
            let key: &'a str = attribute.key.0;
            check_name(key, offset)?;
            if attribute.value.contains('<') {
                return refuse(
                    offset,
                    format!("not well-formed XML: `<` in the value of attribute {key}"),
                );
            }
            let value = attribute
                .normalized_value(XmlVersion::Implicit1_0)
                .or_else(|error| {
                    refuse(
                        offset,
                        format!("not well-formed XML: attribute {key}: {error}"),
                    )
                })?
                .into_owned();
            check_chars(&value, offset)?;
            out.push((key, value));
        }
        Ok(Self(out))
    }

    pub(super) fn get(&self, key: &str) -> Option<&str> {
        self.0
            .iter()
            .find(|(name, _)| *name == key)
            .map(|(_, value)| value.as_str())
    }

    /// Every attribute as `(name, value)`, in the order of the tag.
    pub(super) fn iter(&self) -> impl Iterator<Item = (&'a str, &str)> {
        self.0.iter().map(|(name, value)| (*name, value.as_str()))
    }
}

/// The text a reference in character data stands for.
fn reference(reference: &BytesRef<'_>, offset: usize) -> Result<String, Refusal> {
    let name: &str = reference;
    let character = reference
        .resolve_char_ref()
        .or_else(|error| refuse(offset, format!("not well-formed XML: &{name};: {error}")))?;
    if let Some(c) = character {
        let text = c.to_string();
        check_chars(&text, offset)?;
        return Ok(text);
    }
    match resolve_predefined_entity(name) {
        Some(text) => Ok(text.to_owned()),
        None => refuse(
            offset,
            format!("not well-formed XML: &{name}; names an entity XML does not predefine"),
        ),
    }
}

/// Only an encoding in which the bytes read are the characters written.
fn check_encoding(declaration: &BytesDecl<'_>, raw: &str, offset: usize) -> Result<(), Refusal> {
    let Some(label) = declaration.encoding() else {
        return Ok(());
    };
    let label = label
        .or_else(|error| refuse(offset, format!("not well-formed XML: declaration: {error}")))?;
    let lower = label.to_ascii_lowercase();
    let same_as_ascii = lower == "us-ascii"
        || lower == "ascii"
        || lower.starts_with("iso-8859-")
        || lower.starts_with("windows-125");
    if lower == "utf-8" || lower == "utf8" || (same_as_ascii && raw.is_ascii()) {
        return Ok(());
    }
    refuse(
        offset,
        format!("the encoding {label} cannot be read; write the report as UTF-8"),
    )
}
fn offset_of(position: u64) -> usize {
    usize::try_from(position).unwrap_or(usize::MAX)
}

/// The element whose start tag is at `offset`, as the report names it.
fn element_at(raw: &str, offset: usize) -> &str {
    raw.get(offset.saturating_add(1)..)
        .and_then(|tag| {
            tag.split(|c: char| c.is_whitespace() || "/>".contains(c))
                .next()
        })
        .unwrap_or_default()
}

/// The walk over one document.
struct Walk<'h, H> {
    handler: &'h mut H,
    /// What the report should be, for the message about text outside the root.
    format: &'static str,
    /// The start offset of every open element.
    open: Vec<usize>,
    root_seen: bool,
}

impl<H: Handler> Walk<'_, H> {
    fn start(&mut self, start: &BytesStart<'_>, offset: usize) -> Result<(), Refusal> {
        check_name(start.name().0, offset)?;
        if self.open.is_empty() {
            if self.root_seen {
                return refuse(offset, "not well-formed XML: a second root element");
            }
            self.root_seen = true;
        }
        if self.open.len() >= MAX_DEPTH {
            return refuse(offset, format!("elements nest more than {MAX_DEPTH} deep"));
        }
        let attributes = Attributes::read(start, offset)?;
        self.handler.open(&Tag {
            name: start.name().0,
            local_name: start.local_name().into_inner(),
            attributes,
            offset,
        })?;
        self.open.push(offset);
        Ok(())
    }

    fn end(&mut self, raw: &str) -> Result<(), Refusal> {
        self.open.pop();
        self.handler.close(raw)
    }

    /// Character data: refused outside the root.
    fn text(&mut self, content: &str, offset: usize) -> Result<(), Refusal> {
        if !self.open.is_empty() {
            self.handler.text(content);
        } else if !content
            .chars()
            .all(|c| matches!(c, ' ' | '\t' | '\n' | '\r'))
        {
            return refuse(
                offset,
                format!(
                    "not well-formed XML: text outside the root element (is this {}?)",
                    self.format
                ),
            );
        }
        Ok(())
    }

    /// Take one event. Every kind is named: none is skipped by default.
    fn event(&mut self, event: Event<'_>, raw: &str, offset: usize) -> Result<(), Refusal> {
        let outside_root = self.open.is_empty();
        match event {
            Event::Start(start) => self.start(&start, offset)?,
            Event::Empty(start) => {
                self.start(&start, offset)?;
                self.end(raw)?;
            }
            Event::End(_) => self.end(raw)?,
            Event::Text(text) => {
                if text.contains("]]>") {
                    return refuse(offset, "not well-formed XML: `]]>` in text");
                }
                self.text(&text.xml_content(XmlVersion::Implicit1_0), offset)?;
            }
            Event::CData(data) => {
                if outside_root {
                    return refuse(
                        offset,
                        "not well-formed XML: CDATA outside the root element",
                    );
                }
                self.text(&data.xml_content(XmlVersion::Implicit1_0), offset)?;
            }
            Event::GeneralRef(named) => {
                if outside_root {
                    return refuse(
                        offset,
                        "not well-formed XML: a reference outside the root element",
                    );
                }
                let resolved = reference(&named, offset)?;
                self.text(&resolved, offset)?;
            }
            Event::Decl(declaration) => {
                if offset != 0 {
                    return refuse(
                        offset,
                        "not well-formed XML: an XML declaration that is not at the start",
                    );
                }
                check_encoding(&declaration, raw, offset)?;
            }
            Event::DocType(doctype) => {
                if self.root_seen {
                    return refuse(offset, "not well-formed XML: a DOCTYPE after the root");
                }
                if doctype.contains('[') {
                    return refuse(
                        offset,
                        "a DOCTYPE with an internal subset, which can define entities, is not read",
                    );
                }
            }
            // None carries a case or a result; the caller ends the walk on `Eof`.
            Event::Comment(_) | Event::PI(_) | Event::Eof => {}
        }
        Ok(())
    }
}

/// Hand every element of the document to `handler`, or refuse the document.
/// `format` names what the report should be.
///
/// # Errors
///
/// Where and why the document cannot be read completely.
#[implements("FR-033-AC-18", "FR-033-AC-19", "FR-290-AC-11")]
pub(super) fn walk<H: Handler>(
    raw: &str,
    format: &'static str,
    handler: &mut H,
) -> Result<(), Refusal> {
    if raw.len() > MAX_REPORT_BYTES {
        return refuse(
            0,
            format!(
                "the report is larger than {} MiB",
                MAX_REPORT_BYTES / (1024 * 1024)
            ),
        );
    }
    check_chars(raw, 0)?;
    let mut reader = Reader::from_str(raw);
    let mut walk = Walk {
        handler,
        format,
        open: Vec::new(),
        root_seen: false,
    };
    loop {
        let offset = offset_of(reader.buffer_position());
        let event = reader.read_event().or_else(|error| {
            refuse(
                offset_of(reader.error_position()),
                format!("not well-formed XML: {error}"),
            )
        })?;
        if matches!(event, Event::Eof) {
            break;
        }
        walk.event(event, raw, offset)?;
    }
    if let Some(open) = walk.open.last() {
        return refuse(
            raw.len(),
            format!(
                "not well-formed XML: the report ends before <{}> is closed",
                element_at(raw, *open)
            ),
        );
    }
    Ok(())
}
