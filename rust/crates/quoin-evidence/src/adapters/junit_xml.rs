// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Reading a `JUnit` report as XML, all or nothing (FR-033-AC-18 to AC-21).
//!
//! The XML rules themselves are in [`xml`](super::xml).

use ix_trace_rs::implements;

use super::junit::qualified_name;
use super::xml::{self, Attributes, Refusal, Tag, position, refuse};
use crate::types::Outcome;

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

/// The attribute by which `GoogleTest` says that a case is an instance of a test.
#[derive(Clone, Copy)]
pub(super) enum Parameter {
    /// `value_param`: a `TEST_P`.
    Value,
    /// `type_param`: a `TYPED_TEST` or a `TYPED_TEST_P`.
    Type,
}

/// One `<testcase>` element.
pub(super) struct Case {
    pub(super) parameter: Option<Parameter>,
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
    parameter: Option<Parameter>,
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
        for (name, value) in attributes.iter() {
            if matches!(name, "status" | "result") {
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
        let has = |key: &str| attributes.get(key).is_some();
        let parameter = if has("value_param") {
            Some(Parameter::Value)
        } else {
            has("type_param").then_some(Parameter::Type)
        };
        Self {
            parameter,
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
    /// Any other element.
    Other,
}

/// Text of the report as a message repeats it, shortened.
fn quoted(text: &str) -> String {
    match text.char_indices().nth(MAX_QUOTED) {
        Some((end, _)) => format!("{:?}...", text.get(..end).unwrap_or_default()),
        None => format!("{text:?}"),
    }
}

/// A declared count; absent or empty is no declaration.
fn declared_count(attributes: &Attributes<'_>, key: &str) -> Count {
    match attributes.get(key).map(str::trim) {
        None | Some("") => Count::Absent,
        Some(value) => value
            .parse::<u64>()
            .map_or_else(|_| Count::Unreadable(value.to_owned()), Count::Number),
    }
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

    fn element(&mut self, tag: &Tag<'_>) -> Result<(), Refusal> {
        let offset = tag.offset;
        let attributes = &tag.attributes;
        let frame = match tag.local_name {
            "testcase" => {
                if self.case.is_some() {
                    return refuse(offset, "a <testcase> inside another <testcase>");
                }
                self.case = Some(OpenCase::new(attributes, offset, self.suites));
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
                Frame::Other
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
                    tests: declared_count(attributes, "tests"),
                    failures: declared_count(attributes, "failures"),
                    errors: declared_count(attributes, "errors"),
                    skipped: declared_count(attributes, "skipped"),
                    disabled: declared_count(attributes, "disabled"),
                    warnings: declared_count(attributes, "warnings"),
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
                        .get_or_insert_with(|| format!("<{}>", tag.name));
                }
                Frame::Other
            }
        };
        self.stack.push(frame);
        Ok(())
    }

    fn end(&mut self, raw: &str) -> Result<(), Refusal> {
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
            parameter,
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
            parameter,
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
}

impl xml::Handler for State {
    fn open(&mut self, tag: &Tag<'_>) -> Result<(), Refusal> {
        self.element(tag)
    }

    fn close(&mut self, raw: &str) -> Result<(), Refusal> {
        self.end(raw)
    }

    /// Character data is kept for a property.
    fn text(&mut self, content: &str) {
        if let Some(Frame::Property { text, .. }) = self.stack.last_mut() {
            text.push_str(content);
        }
    }
}

fn walk(raw: &str, symbol_of: SymbolOf) -> Result<State, Refusal> {
    let mut state = State::new(symbol_of);
    xml::walk(raw, "JUnit XML", &mut state)?;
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
