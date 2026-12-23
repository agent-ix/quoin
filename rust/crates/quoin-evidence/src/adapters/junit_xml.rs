// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Reading a `JUnit` report as XML, all or nothing (FR-033-AC-18 to AC-21).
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

use crate::types::Outcome;

/// The largest report that is read.
const MAX_REPORT_BYTES: usize = 64 * 1024 * 1024;
/// The deepest nesting of elements that is read.
const MAX_DEPTH: usize = 64;
/// The most count warnings that are listed one by one.
const MAX_WARNINGS: usize = 10;

/// One `<testcase>` element.
pub(super) struct Case {
    pub(super) classname: String,
    pub(super) name: String,
    pub(super) file: Option<String>,
    pub(super) outcome: Outcome,
    /// `(name, value)` of the case's own `<property>` elements, in order.
    pub(super) properties: Vec<(String, String)>,
}

/// Every case of a report, and what its declared counts got wrong without
/// hiding anything.
pub(super) struct Report {
    pub(super) cases: Vec<Case>,
    pub(super) warnings: Vec<String>,
}

/// The counts a suite element declares about itself.
#[derive(Default)]
struct Declared {
    tests: Option<u64>,
    failures: Option<u64>,
    errors: Option<u64>,
    skipped: Option<u64>,
    disabled: Option<u64>,
}

/// What a set of cases shows.
#[derive(Default, Clone, Copy)]
struct Tally {
    cases: u64,
    /// `<failure>` and `<error>` marks, at least one for a failed case.
    failed: u64,
    skipped: u64,
}

impl Tally {
    fn add(&mut self, other: Self) {
        self.cases = self.cases.saturating_add(other.cases);
        self.failed = self.failed.saturating_add(other.failed);
        self.skipped = self.skipped.saturating_add(other.skipped);
    }
}

struct Suite {
    /// `testsuite` or `testsuites`.
    element: &'static str,
    offset: usize,
    declared: Declared,
    /// Every case below the element.
    all: Tally,
    /// The cases that are not in a suite below it.
    direct: Tally,
    /// Suites below it that hold no case.
    empty_suites: u64,
}

/// What one source, the child elements or the attributes, says of a case.
#[derive(Default, Clone, Copy)]
struct Marks {
    error: bool,
    failure: bool,
    skipped: bool,
}

struct OpenCase {
    case: Case,
    offset: usize,
    /// What the `<error>`, `<failure>` and `<skipped>` elements say.
    elements: Marks,
    /// What the `status` and `result` attributes say.
    attributes: Marks,
}

impl OpenCase {
    /// The case the start tag of a `<testcase>` opens.
    fn new(attributes: &Attributes<'_>, offset: usize) -> Self {
        let lower = |key: &str| attributes.get(key).unwrap_or_default().to_ascii_lowercase();
        let mut marks = Marks::default();
        match lower("status").as_str() {
            "error" | "errored" => marks.error = true,
            "fail" | "failed" | "failure" => marks.failure = true,
            "notrun" | "skipped" | "disabled" | "ignored" | "suppressed" => marks.skipped = true,
            _ => {}
        }
        marks.skipped |= matches!(lower("result").as_str(), "skipped" | "suppressed");
        let owned = |key: &str| attributes.get(key).unwrap_or_default().to_owned();
        Self {
            case: Case {
                classname: owned("classname"),
                name: owned("name"),
                file: attributes.get("file").map(str::to_owned),
                outcome: Outcome::Pass,
                properties: Vec::new(),
            },
            offset,
            elements: Marks::default(),
            attributes: marks,
        }
    }
}

enum Frame {
    Suite(Box<Suite>),
    Case,
    Properties,
    Property {
        name: Option<String>,
        value: Option<String>,
        text: String,
    },
    Other,
}

impl Frame {
    const fn element(&self) -> &'static str {
        match self {
            Self::Suite(suite) => suite.element,
            Self::Case => "testcase",
            Self::Properties => "properties",
            Self::Property { .. } => "property",
            Self::Other => "an element",
        }
    }
}

/// Why the report is refused, and the byte offset it was found at.
struct Refusal {
    offset: usize,
    reason: String,
}

fn refuse<T>(offset: usize, reason: impl Into<String>) -> Result<T, Refusal> {
    Err(Refusal {
        offset,
        reason: reason.into(),
    })
}

/// `line L, column C` of a byte offset, both counted from one.
fn position(text: &str, offset: usize) -> String {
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
struct Attributes<'a>(Vec<(&'a str, String)>);

impl<'a> Attributes<'a> {
    /// Every attribute is checked, whether it is read or not.
    fn read(start: &'a BytesStart<'_>, offset: usize) -> Result<Self, Refusal> {
        let mut out = Vec::new();
        for attribute in start.attributes() {
            let attribute = attribute.or_else(|error| {
                refuse(offset, format!("not well-formed XML: attribute: {error}"))
            })?;
            let key: &'a str = attribute.key.into_inner();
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

    fn get(&self, key: &str) -> Option<&str> {
        self.0
            .iter()
            .find(|(name, _)| *name == key)
            .map(|(_, value)| value.as_str())
    }

    /// A declared count; absent or empty is no declaration.
    fn count(&self, key: &str, offset: usize) -> Result<Option<u64>, Refusal> {
        let Some(value) = self.get(key).map(str::trim).filter(|v| !v.is_empty()) else {
            return Ok(None);
        };
        value
            .parse()
            .map(Some)
            .or_else(|_| refuse(offset, format!("the count {key}={value:?} is not a number")))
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

#[derive(Default)]
struct State {
    stack: Vec<Frame>,
    case: Option<OpenCase>,
    root_seen: bool,
    cases: Vec<Case>,
    warnings: Vec<String>,
    unlisted_warnings: u64,
}

impl State {
    fn open(&mut self, start: &BytesStart<'_>, offset: usize) -> Result<(), Refusal> {
        check_name(start.name().into_inner(), offset)?;
        if self.stack.is_empty() {
            if self.root_seen {
                return refuse(offset, "not well-formed XML: a second root element");
            }
            self.root_seen = true;
        }
        if self.stack.len() >= MAX_DEPTH {
            return refuse(offset, format!("elements nest more than {MAX_DEPTH} deep"));
        }
        let attributes = Attributes::read(start, offset)?;
        let frame = match start.local_name().into_inner() {
            "testcase" => {
                if self.case.is_some() {
                    return refuse(offset, "a <testcase> inside another <testcase>");
                }
                self.case = Some(OpenCase::new(&attributes, offset));
                Frame::Case
            }
            element @ ("error" | "failure" | "skipped") => {
                let Some(open) = self.case.as_mut() else {
                    return refuse(
                        offset,
                        format!(
                            "a <{element}> outside every <testcase>: no entry would carry what it \
                             reports"
                        ),
                    );
                };
                match element {
                    "error" => open.elements.error = true,
                    "failure" => open.elements.failure = true,
                    _ => open.elements.skipped = true,
                }
                Frame::Other
            }
            element @ ("testsuite" | "testsuites") => Frame::Suite(Box::new(Suite {
                element: if element == "testsuite" {
                    "testsuite"
                } else {
                    "testsuites"
                },
                offset,
                declared: Declared {
                    tests: attributes.count("tests", offset)?,
                    failures: attributes.count("failures", offset)?,
                    errors: attributes.count("errors", offset)?,
                    skipped: attributes.count("skipped", offset)?,
                    disabled: attributes.count("disabled", offset)?,
                },
                all: Tally::default(),
                direct: Tally::default(),
                empty_suites: 0,
            })),
            "properties" if matches!(self.stack.last(), Some(Frame::Case)) => Frame::Properties,
            "property" if matches!(self.stack.last(), Some(Frame::Case | Frame::Properties)) => {
                Frame::Property {
                    name: attributes.get("name").map(str::to_owned),
                    value: attributes.get("value").map(str::to_owned),
                    text: String::new(),
                }
            }
            _ => Frame::Other,
        };
        self.stack.push(frame);
        Ok(())
    }

    fn close(&mut self, raw: &str) -> Result<(), Refusal> {
        match self.stack.pop() {
            Some(Frame::Case) => self.close_case()?,
            Some(Frame::Suite(suite)) => self.close_suite(*suite, raw)?,
            Some(Frame::Property {
                name: Some(name),
                value,
                text,
            }) => {
                if let Some(open) = self.case.as_mut() {
                    open.case.properties.push((name, value.unwrap_or(text)));
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn close_case(&mut self) -> Result<(), Refusal> {
        let Some(OpenCase {
            mut case,
            offset,
            elements,
            attributes,
        }) = self.case.take()
        else {
            return Ok(());
        };
        // The most severe word wins, whichever says it.
        case.outcome = if elements.error || attributes.error {
            Outcome::Error
        } else if elements.failure || attributes.failure {
            Outcome::Fail
        } else if elements.skipped || attributes.skipped {
            Outcome::Skip
        } else {
            Outcome::Pass
        };
        let failed = matches!(case.outcome, Outcome::Error | Outcome::Fail);
        if failed && case.classname.trim().is_empty() && case.name.trim().is_empty() {
            return refuse(
                offset,
                "a failed <testcase> with no classname and no name: no entry would carry the \
                 failure",
            );
        }
        let marks = u64::from(elements.error) + u64::from(elements.failure);
        let tally = Tally {
            cases: 1,
            failed: marks.max(u64::from(failed)),
            skipped: u64::from(elements.skipped || attributes.skipped),
        };
        if let Some(suite) = self.suite() {
            suite.all.add(tally);
            suite.direct.add(tally);
        }
        self.cases.push(case);
        Ok(())
    }

    fn suite(&mut self) -> Option<&mut Suite> {
        self.stack.iter_mut().rev().find_map(|frame| match frame {
            Frame::Suite(suite) => Some(suite.as_mut()),
            _ => None,
        })
    }

    #[implements("FR-033-AC-21")]
    fn close_suite(&mut self, suite: Suite, raw: &str) -> Result<(), Refusal> {
        let Suite {
            element,
            offset,
            declared,
            all,
            direct,
            empty_suites,
        } = suite;
        let failures = declared
            .failures
            .unwrap_or(0)
            .saturating_add(declared.errors.unwrap_or(0));
        let skipped = declared.skipped.unwrap_or(0);
        let disabled = declared.disabled.unwrap_or(0);
        let higher = [
            (
                "tests",
                declared.tests.unwrap_or(0),
                all.cases.saturating_add(empty_suites),
            ),
            ("failures and errors", failures, all.failed),
            ("skipped", skipped, all.skipped),
            ("disabled", disabled, all.skipped),
        ];
        if let Some((name, stated, shown)) =
            higher.into_iter().find(|(_, stated, shown)| stated > shown)
        {
            return refuse(
                offset,
                format!(
                    "<{element}> declares {stated} {name} but its cases show {shown}: the report \
                     is missing cases or failures"
                ),
            );
        }

        // Writers count direct children or everything below; a root counts
        // everything below. Less than either cannot hide a case.
        let listed = if element == "testsuites" { all } else { direct };
        let lower = [
            ("tests", declared.tests, listed.cases),
            (
                "failures and errors",
                declared.failures.or(declared.errors).map(|_| failures),
                listed.failed,
            ),
            (
                "skipped",
                declared.skipped.map(|_| skipped.saturating_add(disabled)),
                listed.skipped,
            ),
        ];
        for (name, stated, shown) in lower {
            let Some(stated) = stated.filter(|stated| *stated < shown) else {
                continue;
            };
            if self.warnings.len() < MAX_WARNINGS {
                self.warnings.push(format!(
                    "junit: {}: <{element}> declares {stated} {name} but lists {shown}; every \
                     listed case is recorded",
                    position(raw, offset)
                ));
            } else {
                self.unlisted_warnings = self.unlisted_warnings.saturating_add(1);
            }
        }

        if let Some(parent) = self.suite() {
            parent.all.add(all);
            parent.empty_suites = parent
                .empty_suites
                .saturating_add(empty_suites)
                .saturating_add(u64::from(all.cases == 0));
        }
        Ok(())
    }

    /// Character data: kept for a property, refused outside the root.
    fn text(&mut self, content: &str, offset: usize) -> Result<(), Refusal> {
        match self.stack.last_mut() {
            Some(Frame::Property { text, .. }) => text.push_str(content),
            Some(_) => {}
            None if content
                .chars()
                .all(|c| matches!(c, ' ' | '\t' | '\n' | '\r')) => {}
            None => {
                return refuse(
                    offset,
                    "not well-formed XML: text outside the root element (is this JUnit XML?)",
                );
            }
        }
        Ok(())
    }

    /// Take one event. Every kind is named: none is skipped by default.
    fn event(&mut self, event: Event<'_>, raw: &str, offset: usize) -> Result<(), Refusal> {
        let outside_root = self.stack.is_empty();
        match event {
            Event::Start(start) => self.open(&start, offset)?,
            Event::Empty(start) => {
                self.open(&start, offset)?;
                self.close(raw)?;
            }
            Event::End(_) => self.close(raw)?,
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
            // Neither carries a case or a result.
            Event::Comment(_) | Event::PI(_) => {}
            // The caller ends the walk on it.
            Event::Eof => {}
        }
        Ok(())
    }
}

fn offset_of(position: u64) -> usize {
    usize::try_from(position).unwrap_or(usize::MAX)
}

fn walk(raw: &str) -> Result<State, Refusal> {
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
    let mut state = State::default();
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
        state.event(event, raw, offset)?;
    }
    if let Some(open) = state.stack.last() {
        return refuse(
            raw.len(),
            format!(
                "not well-formed XML: the report ends before <{}> is closed",
                open.element()
            ),
        );
    }
    Ok(state)
}

/// Read every case of the report, or refuse it.
///
/// # Errors
///
/// The line, column and reason the report cannot be read completely.
#[implements("FR-033-AC-18", "FR-033-AC-19", "FR-033-AC-20")]
pub(super) fn read(raw: &str) -> Result<Report, String> {
    let raw = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    let state = walk(raw).map_err(|refusal| {
        format!(
            "{}: {}; nothing was recorded",
            position(raw, refusal.offset),
            refusal.reason
        )
    })?;
    let mut warnings = state.warnings;
    if state.unlisted_warnings > 0 {
        warnings.push(format!(
            "junit: {} more declared counts are lower than the cases listed",
            state.unlisted_warnings
        ));
    }
    Ok(Report {
        cases: state.cases,
        warnings,
    })
}
