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

use super::junit::qualified_name;
use crate::types::Outcome;

/// The largest report that is read.
const MAX_REPORT_BYTES: usize = 64 * 1024 * 1024;
/// The deepest nesting of elements that is read.
const MAX_DEPTH: usize = 64;
/// The most warnings of one kind that are listed one by one.
const MAX_WARNINGS: usize = 10;
/// The most characters of a report's own text that a message repeats.
const MAX_QUOTED: usize = 80;
/// The symbol of a case that names neither `classname` nor `name`.
const UNNAMED_CASE: &str = "(unnamed test case)";
/// Attributes of a case that hold names, so a word such as `error` in one of
/// them is no result.
const NAME_ATTRIBUTES: [&str; 10] = [
    "name",
    "classname",
    "class",
    "file",
    "group",
    "type_param",
    "value_param",
    "displayname",
    "parameters",
    "uniqueid",
];

/// `classname` and `name` of a case → the symbol its entry is stored under.
pub(super) type SymbolOf = fn(&str, &str) -> String;

/// One `<testcase>` element.
pub(super) struct Case {
    /// The name its entry is stored under; never empty.
    pub(super) symbol: String,
    pub(super) classname: String,
    pub(super) name: String,
    pub(super) file: Option<String>,
    /// The number of `<testsuite>` elements that start before the case.
    pub(super) suites: usize,
    pub(super) outcome: Outcome,
    /// `(name, value)` of the case's own `<property>` elements, in order.
    pub(super) properties: Vec<(String, String)>,
}

/// Every case of a report, and what a reader should know about its counts and
/// names.
pub(super) struct Report {
    pub(super) cases: Vec<Case>,
    pub(super) warnings: Vec<String>,
}

/// One count a suite element declares about itself.
enum Count {
    Absent,
    Number(u64),
    /// The value as written, which is not a whole number.
    Unreadable(String),
}

impl Count {
    const fn number(&self) -> Option<u64> {
        match self {
            Self::Number(number) => Some(*number),
            Self::Absent | Self::Unreadable(_) => None,
        }
    }

    /// How the count states a failure, if it does. A value that is no number
    /// may state one.
    fn states_a_failure(&self, attribute: &str, one: &str) -> Option<String> {
        match self {
            Self::Absent | Self::Number(0) => None,
            Self::Number(1) => Some(format!("1 {one}")),
            Self::Number(number) => Some(format!("{number} {attribute}")),
            Self::Unreadable(value) => Some(format!(
                "{attribute}={}, which is not a whole number,",
                quoted(value)
            )),
        }
    }
}

struct Declared {
    tests: Count,
    failures: Count,
    errors: Count,
    skipped: Count,
    disabled: Count,
    /// Where `PHPUnit` counts a case with a `<warning>`.
    warnings: Count,
}

/// What a set of cases shows.
#[derive(Default, Clone, Copy)]
struct Tally {
    cases: u64,
    /// Cases that failed or errored.
    failed: u64,
    /// Failures and errors shown, those of earlier attempts included; at least
    /// one for a failed case.
    failures: u64,
    /// Cases that did not run.
    skipped: u64,
    /// `<skipped>` marks, at least one for a skipped case.
    skips: u64,
}

impl Tally {
    fn add(&mut self, other: Self) {
        self.cases = self.cases.saturating_add(other.cases);
        self.failed = self.failed.saturating_add(other.failed);
        self.failures = self.failures.saturating_add(other.failures);
        self.skipped = self.skipped.saturating_add(other.skipped);
        self.skips = self.skips.saturating_add(other.skips);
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

/// How many elements inside a case state a result.
#[derive(Default, Clone, Copy)]
struct Elements {
    errors: u64,
    failures: u64,
    skips: u64,
    /// Failed attempts of a test that passed in the end.
    flaky: u64,
}

impl Elements {
    const fn decide(self) -> bool {
        self.errors > 0 || self.failures > 0 || self.skips > 0
    }
}

/// What the attributes of a case say.
#[derive(Default)]
struct Words {
    error: bool,
    failure: bool,
    skipped: bool,
    /// The `status` or `result` word that is not in the table of FR-033.
    unknown: Option<(&'static str, String)>,
}

impl Words {
    const fn state(&mut self, outcome: Outcome) {
        match outcome {
            Outcome::Error => self.error = true,
            Outcome::Fail => self.failure = true,
            Outcome::Skip => self.skipped = true,
            Outcome::Pass => {}
        }
    }
}

/// The outcome a `status` or `result` word stands for: the table of FR-033.
#[implements("FR-033-AC-20")]
fn outcome_of_word(word: &str) -> Option<Outcome> {
    Some(match word.trim().to_ascii_lowercase().as_str() {
        "error" | "errored" | "broken" | "cancelled" | "canceled" | "cleanup_error"
        | "hook_error" | "interrupted" | "panicked" | "stopped" => Outcome::Error,
        "fail" | "failed" | "failure" | "0" | "aborted" | "bfail" | "timedout" | "timeout"
        | "xpass" => Outcome::Fail,
        "skip" | "skipped" | "disabled" | "ignored" | "incomplete" | "inconclusive" | "not_run"
        | "notexecuted" | "notrun" | "notrunnable" | "pending" | "suppressed" | "undefined"
        | "untested" | "warning" | "xfail" => Outcome::Skip,
        "" | "run" | "completed" | "pass" | "passed" | "success" | "successful" | "ok" | "1"
        | "bpass" => Outcome::Pass,
        _ => return None,
    })
}

/// What an attribute other than `status` and `result` says of its case.
enum Mark {
    Nothing,
    States(Outcome),
    /// It may state that the case did not pass.
    Unclear,
}

/// Writers put free attributes on a case, so only a name or a value that is a
/// word of the table counts.
#[implements("FR-033-AC-20")]
fn mark(name: &str, value: &str) -> Mark {
    let value = value.trim().to_ascii_lowercase();
    let denied = matches!(value.as_str(), "false" | "no");
    match outcome_of_word(name) {
        _ if NAME_ATTRIBUTES.contains(&name) => Mark::Nothing,
        Some(Outcome::Pass) if denied => Mark::Unclear,
        None if denied && name.eq_ignore_ascii_case("executed") => Mark::Unclear,
        Some(outcome) if value == "true" => Mark::States(outcome),
        _ if denied || value.is_empty() || value.parse::<f64>().is_ok() => Mark::Nothing,
        Some(Outcome::Error | Outcome::Fail | Outcome::Skip) => Mark::Unclear,
        Some(Outcome::Pass) | None => match outcome_of_word(&value) {
            Some(Outcome::Error | Outcome::Fail | Outcome::Skip) => Mark::Unclear,
            Some(Outcome::Pass) | None => Mark::Nothing,
        },
    }
}

struct OpenCase {
    classname: String,
    name: String,
    file: Option<String>,
    suites: usize,
    properties: Vec<(String, String)>,
    offset: usize,
    elements: Elements,
    words: Words,
    /// The first element or attribute that may state a result but is unknown.
    unclear: Option<String>,
}

impl OpenCase {
    /// The case the start tag of a `<testcase>` opens.
    fn new(attributes: &Attributes<'_>, offset: usize, suites: usize) -> Self {
        let mut words = Words::default();
        for attribute in ["status", "result"] {
            let word = attributes.get(attribute).unwrap_or_default();
            match outcome_of_word(word) {
                Some(outcome) => words.state(outcome),
                None => words.unknown = Some((attribute, word.to_owned())),
            }
        }
        let mut unclear = None;
        for (name, value) in &attributes.0 {
            if matches!(*name, "status" | "result") {
                continue;
            }
            match mark(name, value) {
                Mark::Nothing => {}
                Mark::States(outcome) => words.state(outcome),
                Mark::Unclear => {
                    unclear.get_or_insert_with(|| format!("{name}={}", quoted(value)));
                }
            }
        }
        let owned = |key: &str| attributes.get(key).unwrap_or_default().to_owned();
        Self {
            classname: owned("classname"),
            name: owned("name"),
            file: attributes.get("file").map(str::to_owned),
            suites,
            properties: Vec::new(),
            offset,
            elements: Elements::default(),
            words,
            unclear,
        }
    }

    /// The most severe outcome wins, whether an element or a word states it.
    const fn outcome(&self) -> Outcome {
        if self.elements.errors > 0 || self.words.error {
            Outcome::Error
        } else if self.elements.failures > 0 || self.words.failure {
            Outcome::Fail
        } else if self.elements.skips > 0 || self.words.skipped {
            Outcome::Skip
        } else {
            Outcome::Pass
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
    /// Any other element, by the offset of its start tag.
    Other(usize),
}

impl Frame {
    /// The name of the element, as the report writes it if it is none of ours.
    fn element<'a>(&self, raw: &'a str) -> &'a str {
        match self {
            Self::Suite(suite) => suite.element,
            Self::Case => "testcase",
            Self::Properties => "properties",
            Self::Property { .. } => "property",
            Self::Other(offset) => raw
                .get(offset.saturating_add(1)..)
                .and_then(|tag| {
                    tag.split(|c: char| c.is_whitespace() || "/>".contains(c))
                        .next()
                })
                .unwrap_or_default(),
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

/// Text of the report as a message repeats it, shortened.
fn quoted(text: &str) -> String {
    match text.char_indices().nth(MAX_QUOTED) {
        Some((end, _)) => format!("{:?}...", text.get(..end).unwrap_or_default()),
        None => format!("{text:?}"),
    }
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

    fn get(&self, key: &str) -> Option<&str> {
        self.0
            .iter()
            .find(|(name, _)| *name == key)
            .map(|(_, value)| value.as_str())
    }

    /// A declared count; absent or empty is no declaration.
    fn count(&self, key: &str) -> Count {
        match self.get(key).map(str::trim) {
            None | Some("") => Count::Absent,
            Some(value) => value
                .parse::<u64>()
                .map_or_else(|_| Count::Unreadable(value.to_owned()), Count::Number),
        }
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

/// What a warning is about. Each kind has a limit of its own, so that routine
/// notes about counts never hide a pass that may be none.
#[derive(Clone, Copy)]
enum Kind {
    DoubtfulPass,
    Name,
    Count,
}

/// The warnings of one kind.
#[derive(Default)]
struct Warnings {
    listed: Vec<String>,
    unlisted: u64,
}

impl Warnings {
    /// The listed ones, and a line that says how many are left out.
    fn lines(self, kind: Kind) -> impl Iterator<Item = String> {
        let what = match kind {
            Kind::DoubtfulPass => "cases recorded as passed that may not have passed",
            Kind::Name => "cases without a test name",
            Kind::Count => "warnings about counts",
        };
        let rest = (self.unlisted > 0)
            .then(|| format!("junit: further {what}, not listed: {}", self.unlisted));
        self.listed.into_iter().chain(rest)
    }
}

struct State {
    symbol_of: SymbolOf,
    stack: Vec<Frame>,
    case: Option<OpenCase>,
    root_seen: bool,
    suites: usize,
    cases: Vec<Case>,
    doubtful_passes: Warnings,
    names: Warnings,
    counts: Warnings,
}

impl State {
    fn new(symbol_of: SymbolOf) -> Self {
        Self {
            symbol_of,
            stack: Vec::new(),
            case: None,
            root_seen: false,
            suites: 0,
            cases: Vec::new(),
            doubtful_passes: Warnings::default(),
            names: Warnings::default(),
            counts: Warnings::default(),
        }
    }

    /// Note something that refuses nothing. Only the first few of a kind are
    /// listed.
    fn warn(&mut self, kind: Kind, raw: &str, offset: usize, message: &str) {
        let warnings = match kind {
            Kind::DoubtfulPass => &mut self.doubtful_passes,
            Kind::Name => &mut self.names,
            Kind::Count => &mut self.counts,
        };
        if warnings.listed.len() < MAX_WARNINGS {
            warnings
                .listed
                .push(format!("junit: {}: {message}", position(raw, offset)));
        } else {
            warnings.unlisted = warnings.unlisted.saturating_add(1);
        }
    }

    fn open(&mut self, start: &BytesStart<'_>, offset: usize) -> Result<(), Refusal> {
        check_name(start.name().0, offset)?;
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
        let frame = match start.local_name().as_ref() {
            "testcase" => {
                if self.case.is_some() {
                    return refuse(offset, "a <testcase> inside another <testcase>");
                }
                self.case = Some(OpenCase::new(&attributes, offset, self.suites));
                Frame::Case
            }
            element @ ("error" | "failure" | "skipped") if self.case.is_none() => {
                return refuse(
                    offset,
                    format!(
                        "a <{element}> outside every <testcase>: no entry would carry what it \
                         reports"
                    ),
                );
            }
            element @ ("error" | "failure" | "skipped" | "aborted" | "warning" | "flakyFailure"
            | "flakyError" | "rerunFailure" | "rerunError") => {
                if let Some(open) = self.case.as_mut() {
                    let count = match element {
                        // A rerun that failed: the test never passed.
                        "error" | "rerunError" => &mut open.elements.errors,
                        "failure" | "rerunFailure" => &mut open.elements.failures,
                        "flakyFailure" | "flakyError" => &mut open.elements.flaky,
                        _ => &mut open.elements.skips,
                    };
                    *count = count.saturating_add(1);
                }
                Frame::Other(offset)
            }
            element @ ("testsuite" | "testsuites") => Frame::Suite(Box::new(Suite {
                element: if element == "testsuite" {
                    self.suites = self.suites.saturating_add(1);
                    "testsuite"
                } else {
                    "testsuites"
                },
                offset,
                declared: Declared {
                    tests: attributes.count("tests"),
                    failures: attributes.count("failures"),
                    errors: attributes.count("errors"),
                    skipped: attributes.count("skipped"),
                    disabled: attributes.count("disabled"),
                    warnings: attributes.count("warnings"),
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
            element => {
                if let (Some(Frame::Case), Some(open)) = (self.stack.last(), self.case.as_mut())
                    && !matches!(element, "system-out" | "system-err")
                {
                    open.unclear
                        .get_or_insert_with(|| format!("<{}>", start.name().0));
                }
                Frame::Other(offset)
            }
        };
        self.stack.push(frame);
        Ok(())
    }

    fn close(&mut self, raw: &str) -> Result<(), Refusal> {
        match self.stack.pop() {
            Some(Frame::Case) => self.close_case(raw)?,
            Some(Frame::Suite(suite)) => self.close_suite(*suite, raw)?,
            Some(Frame::Property {
                name: Some(name),
                value,
                text,
            }) => {
                if let Some(open) = self.case.as_mut() {
                    open.properties.push((name, value.unwrap_or(text)));
                }
            }
            _ => {}
        }
        Ok(())
    }

    #[implements("FR-033-AC-20")]
    fn close_case(&mut self, raw: &str) -> Result<(), Refusal> {
        let Some(open) = self.case.take() else {
            return Ok(());
        };
        let outcome = open.outcome();
        let failed = matches!(outcome, Outcome::Error | Outcome::Fail);
        let OpenCase {
            classname,
            name,
            file,
            suites,
            properties,
            offset,
            elements,
            words,
            unclear,
        } = open;

        if let (Some((attribute, word)), false) = (&words.unknown, elements.decide()) {
            return refuse(
                offset,
                format!(
                    "the case {} has {attribute}={}, a word that Quoin does not know, and no \
                     <error>, <failure> or <skipped> element: its outcome cannot be told",
                    quoted(&qualified_name(&classname, &name)),
                    quoted(word)
                ),
            );
        }

        let mut symbol = (self.symbol_of)(&classname, &name);
        if symbol.is_empty() {
            symbol = qualified_name(&classname, &name);
            if failed {
                let case = if symbol.is_empty() {
                    "with no classname and no name".to_owned()
                } else {
                    format!("{} without a test name", quoted(&symbol))
                };
                return refuse(
                    offset,
                    format!("a failed <testcase> {case}: no entry could name the failure"),
                );
            }
            if symbol.is_empty() {
                UNNAMED_CASE.clone_into(&mut symbol);
            }
            self.warn(
                Kind::Name,
                raw,
                offset,
                &format!(
                    "a <testcase> without a test name is recorded as {}",
                    quoted(&symbol)
                ),
            );
        }

        if let (Outcome::Pass, Some(unclear)) = (outcome, unclear) {
            self.warn(
                Kind::DoubtfulPass,
                raw,
                offset,
                &format!(
                    "the case {} is recorded as passed, but Quoin does not know what {unclear} in \
                     it means",
                    quoted(&symbol)
                ),
            );
        }

        let shown = elements.errors.saturating_add(elements.failures);
        let skipped = u64::from(elements.skips > 0 || words.skipped);
        let tally = Tally {
            cases: 1,
            failed: u64::from(failed),
            failures: shown.max(u64::from(failed)).saturating_add(elements.flaky),
            skipped,
            skips: elements.skips.max(skipped),
        };
        if let Some(suite) = self.suite() {
            suite.all.add(tally);
            suite.direct.add(tally);
        }
        self.cases.push(Case {
            symbol,
            classname,
            name,
            file,
            suites,
            outcome,
            properties,
        });
        Ok(())
    }

    fn suite(&mut self) -> Option<&mut Suite> {
        self.stack.iter_mut().rev().find_map(|frame| match frame {
            Frame::Suite(suite) => Some(suite.as_mut()),
            _ => None,
        })
    }

    /// Refuse a suite that declares a failure or an error which nothing below
    /// it shows. `true` when only a root declares errors, which is a warning.
    #[implements("FR-033-AC-21")]
    fn failure_without_a_case(&mut self, suite: &Suite, raw: &str) -> Result<bool, Refusal> {
        let Suite {
            element,
            offset,
            declared,
            all,
            direct,
            ..
        } = suite;
        let stated: Vec<String> = [
            declared.failures.states_a_failure("failures", "failure"),
            declared.errors.states_a_failure("errors", "error"),
        ]
        .into_iter()
        .flatten()
        .collect();
        if stated.is_empty() || all.failures > 0 {
            return Ok(false);
        }
        let stated = stated.join(" and ");
        // A suite below that declared a failure has already been refused.
        let only_root_errors = self.stack.is_empty()
            && *element == "testsuites"
            && matches!(declared.failures, Count::Number(0))
            && matches!(declared.errors, Count::Number(_))
            && all.cases > 0
            && direct.cases == 0;
        if !only_root_errors {
            return refuse(
                *offset,
                format!(
                    "<{element}> declares {stated} but no case below it shows a failure or an \
                     error: the test that failed cannot be named"
                ),
            );
        }
        self.warn(
            Kind::Count,
            raw,
            *offset,
            &format!(
                "<{element}> declares {stated} and failures=\"0\", but no suite below it declares \
                 one and no case shows one; gotestsum counts there the lines that `go` writes to \
                 stderr. Every listed case is recorded"
            ),
        );
        Ok(true)
    }

    #[implements("FR-033-AC-21")]
    fn close_suite(&mut self, suite: Suite, raw: &str) -> Result<(), Refusal> {
        let only_root_errors = self.failure_without_a_case(&suite, raw)?;
        let Suite {
            element,
            offset,
            declared,
            all,
            direct,
            empty_suites,
        } = suite;

        // Writers count direct children or everything below; a root counts
        // everything below. Between the two, nothing is worth a warning.
        let listed = if element == "testsuites" { all } else { direct };
        let failures = match (declared.failures.number(), declared.errors.number()) {
            (None, None) => None,
            // Its own warning says it.
            _ if only_root_errors => None,
            (failures, errors) => Some(failures.unwrap_or(0).saturating_add(errors.unwrap_or(0))),
        };
        let disabled = declared.disabled.number();
        // Some writers count a disabled case as skipped too, so only a sum that
        // is too low says anything.
        let skipped = declared.skipped.number();
        let warned = declared.warnings.number().unwrap_or(0);
        let not_run = skipped.map(|skipped| {
            skipped
                .saturating_add(disabled.unwrap_or(0))
                .saturating_add(warned)
        });
        let not_run_name = if warned > 0 {
            "skipped, disabled and warnings"
        } else {
            "skipped and disabled"
        };
        let tests = all.cases.saturating_add(empty_suites);
        for (name, stated, least, most) in [
            ("tests", declared.tests.number(), listed.cases, tests),
            ("failures and errors", failures, listed.failed, all.failures),
            ("skipped", skipped, 0, all.skips),
            ("disabled", disabled, 0, all.skipped),
            (not_run_name, not_run, listed.skipped, u64::MAX),
        ] {
            let Some(stated) = stated else { continue };
            if stated > most {
                self.warn(
                    Kind::Count,
                    raw,
                    offset,
                    &format!(
                        "<{element}> declares {stated} {name} but its cases show {most}; some \
                         tools count subtests, assertions, repeated attempts or tests they do not \
                         list. Every listed case is recorded"
                    ),
                );
            } else if stated < least {
                let doubt = if name == "tests" {
                    ", but one recorded as passed may not have run: Jest lists `test.todo` as a \
                     passing case and does not count it"
                } else {
                    ""
                };
                self.warn(
                    Kind::Count,
                    raw,
                    offset,
                    &format!(
                        "<{element}> declares {stated} {name} but lists {least}; every listed \
                         case is recorded{doubt}"
                    ),
                );
            }
        }
        self.warn_of_unreadable(element, &declared, raw, offset);

        if let Some(parent) = self.suite() {
            parent.all.add(all);
            parent.empty_suites = parent
                .empty_suites
                .saturating_add(empty_suites)
                .saturating_add(u64::from(all.cases == 0));
        }
        Ok(())
    }

    /// Note each count of a suite that is not a whole number.
    fn warn_of_unreadable(&mut self, element: &str, declared: &Declared, raw: &str, offset: usize) {
        for (name, count) in [
            ("tests", &declared.tests),
            ("failures", &declared.failures),
            ("errors", &declared.errors),
            ("skipped", &declared.skipped),
            ("disabled", &declared.disabled),
        ] {
            if let Count::Unreadable(value) = count {
                self.warn(
                    Kind::Count,
                    raw,
                    offset,
                    &format!(
                        "<{element}> declares {name}={}, which is not a whole number; every \
                         listed case is recorded",
                        quoted(value)
                    ),
                );
            }
        }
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
            // None carries a case or a result; the caller ends the walk on `Eof`.
            Event::Comment(_) | Event::PI(_) | Event::Eof => {}
        }
        Ok(())
    }
}

fn offset_of(position: u64) -> usize {
    usize::try_from(position).unwrap_or(usize::MAX)
}

fn walk(raw: &str, symbol_of: SymbolOf) -> Result<State, Refusal> {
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
    let mut state = State::new(symbol_of);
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
                open.element(raw)
            ),
        );
    }
    Ok(state)
}

/// Read every case of the report, or refuse it. `symbol_of` names the cases.
///
/// # Errors
///
/// The line, column and reason the report cannot be read completely.
#[implements("FR-033-AC-18", "FR-033-AC-19", "FR-033-AC-20")]
pub(super) fn read(raw: &str, symbol_of: SymbolOf) -> Result<Report, String> {
    let raw = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    let state = walk(raw, symbol_of).map_err(|refusal| {
        format!(
            "{}: {}; nothing was recorded",
            position(raw, refusal.offset),
            refusal.reason
        )
    })?;
    // A doubtful pass is the only sign of a wrong result, so it comes first.
    let warnings = [
        (state.doubtful_passes, Kind::DoubtfulPass),
        (state.names, Kind::Name),
        (state.counts, Kind::Count),
    ]
    .into_iter()
    .flat_map(|(warnings, kind)| warnings.lines(kind))
    .collect();
    Ok(Report {
        cases: state.cases,
        warnings,
    })
}
