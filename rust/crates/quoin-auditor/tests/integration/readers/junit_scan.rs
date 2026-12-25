// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! Any text as a `JUnit` report. The cases are counted by a scan that shares
//! nothing with the reader: when the reader accepts the text, it stored every
//! case of it, and none as better than its marks say (FR-033-AC-18 to AC-20).

use quoin_evidence::Outcome;
use quoin_evidence::adapters::parse_junit_for_tool;

use super::choices::Checked;

/// The words of the table in FR-033, by the outcome that they stand for.
const WORDS: [(Outcome, &[&str]); 4] = [
    (
        Outcome::Error,
        &[
            "error",
            "errored",
            "broken",
            "cancelled",
            "canceled",
            "cleanup_error",
            "hook_error",
            "interrupted",
            "panicked",
            "stopped",
        ],
    ),
    (
        Outcome::Fail,
        &[
            "fail", "failed", "failure", "0", "aborted", "bfail", "timedout", "timeout", "xpass",
        ],
    ),
    (
        Outcome::Skip,
        &[
            "skip",
            "skipped",
            "disabled",
            "ignored",
            "incomplete",
            "inconclusive",
            "not_run",
            "notexecuted",
            "notrun",
            "notrunnable",
            "pending",
            "suppressed",
            "undefined",
            "untested",
            "warning",
            "xfail",
        ],
    ),
    (
        Outcome::Pass,
        &[
            "",
            "run",
            "completed",
            "pass",
            "passed",
            "success",
            "successful",
            "ok",
            "1",
            "bpass",
        ],
    ),
];

const fn severity(outcome: Outcome) -> u8 {
    match outcome {
        Outcome::Pass => 0,
        Outcome::Skip => 1,
        Outcome::Fail => 2,
        Outcome::Error => 3,
    }
}

fn of_word(word: &str) -> Option<Outcome> {
    let word = word.trim().to_ascii_lowercase();
    let row = WORDS.iter().find(|(_, row)| row.contains(&word.as_str()));
    row.map(|(outcome, _)| *outcome)
}

/// What a `<testcase>` in the text says about itself.
#[derive(Debug, Default)]
pub(crate) struct Seen {
    pub(crate) name: String,
    classname: String,
    file: Option<String>,
    /// The attribute by which `GoogleTest` marks an instance of a test.
    parameter: Option<&'static str>,
    /// The outcomes that its elements and words state.
    stated: Vec<Outcome>,
    has_unknown_word: bool,
    /// A mark that this version does not know and that may state another result.
    has_strange_mark: bool,
    is_decided: bool,
}

impl Seen {
    /// `None` when the report has to be refused for it.
    pub(crate) fn outcome(&self) -> Option<Outcome> {
        if self.has_unknown_word && !self.is_decided {
            return None;
        }
        Some(worst(&self.stated))
    }

    fn new(attributes: &[(&str, String)]) -> Self {
        let mut seen = Self::default();
        let of = |key: &str| attributes.iter().find(|(name, _)| *name == key);
        seen.classname = of("classname").map_or_else(String::new, |(_, value)| value.clone());
        seen.file = of("file").map(|(_, value)| value.clone());
        let parameters = ["value_param", "type_param"];
        seen.parameter = parameters.into_iter().find(|key| of(key).is_some());
        for (name, value) in attributes {
            match *name {
                "name" => seen.name.clone_from(value),
                "status" | "result" => match of_word(value) {
                    Some(outcome) => seen.stated.push(outcome),
                    None => seen.has_unknown_word = true,
                },
                _ if value.trim().eq_ignore_ascii_case("true") => {
                    if let Some(outcome) = of_word(name) {
                        seen.stated.push(outcome);
                    }
                }
                _ => seen.has_strange_mark |= is_strange(name, value.trim()),
            }
        }
        seen
    }

    /// An element in the case; `is_child` when no other element is around it.
    fn element(&mut self, name: &str, is_child: bool) {
        let outcome = match name {
            "error" | "rerunError" => Outcome::Error,
            "failure" | "rerunFailure" => Outcome::Fail,
            "skipped" | "aborted" | "warning" => Outcome::Skip,
            "flakyFailure" | "flakyError" | "system-out" | "system-err" | "properties"
            | "property" => return,
            _ => {
                self.has_strange_mark |= is_child;
                return;
            }
        };
        self.is_decided = true;
        self.stated.push(outcome);
    }
}

/// "A mark that Quoin does not know does not pass in silence": an attribute that
/// may state another result.
fn is_strange(name: &str, value: &str) -> bool {
    const NAMES: [&str; 10] = [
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
    let name = name.to_ascii_lowercase();
    let value = value.to_ascii_lowercase();
    let is_number = value.parse::<f64>().is_ok();
    let is_no = matches!(value.as_str(), "false" | "no");
    match of_word(&name) {
        Some(Outcome::Pass) => is_no,
        Some(_) => !is_no && !value.is_empty() && !is_number,
        None if name == "executed" => is_no,
        None => {
            !NAMES.contains(&name.as_str())
                && !is_number
                && of_word(&value).is_some_and(|outcome| outcome != Outcome::Pass)
        }
    }
}

fn worst(stated: &[Outcome]) -> Outcome {
    let worst = stated.iter().copied().max_by_key(|&it| severity(it));
    worst.unwrap_or(Outcome::Pass)
}

/// The file, class and name of the test of which this is a case, by the table in FR-033;
/// `None` for a case without a name.
fn test_of(case: &Seen, tool: &str) -> Option<(Option<String>, String, String)> {
    let (classname, name) = (case.classname.trim(), case.name.trim());
    let classes: Vec<&str> = classname.split('/').collect();
    let instance = match (case.parameter, classes.as_slice()) {
        (Some("value_param"), [suite] | [_, suite]) => name
            .split_once('/')
            .filter(|(_, instance)| !instance.is_empty())
            .map(|(test, _)| (*suite, test)),
        (Some("type_param"), [suite, _] | [_, suite, _]) => Some((*suite, name)),
        _ => None,
    };
    let instance = instance
        .filter(|(suite, test)| !suite.is_empty() && !test.is_empty() && !test.contains('/'));
    let tool = tool.to_ascii_lowercase();
    let (classname, name) = if let Some((suite, test)) = instance {
        ("", format!("{suite}.{test}"))
    } else if tool.contains("pytest") {
        let open = name.strip_suffix(']').and_then(|head| head.split_once('['));
        (
            classname,
            open.map_or(name, |(function, _)| function).to_owned(),
        )
    } else if tool.contains("gotestsum") {
        (
            classname,
            name.split('/').next().unwrap_or(name).to_owned(),
        )
    } else {
        let member = name.find('(').map_or(name, |at| name[..at].trim_end());
        let container = classname.replace(['+', '$'], ".");
        if container.is_empty() || member.is_empty() {
            let member = if member.is_empty() { name } else { member };
            (classname, member.to_owned())
        } else if member == container || member.starts_with(&format!("{container}.")) {
            ("", member.to_owned())
        } else if container.ends_with(&format!(".{member}")) {
            ("", container)
        } else {
            ("", format!("{container}.{member}"))
        }
    };
    (!name.is_empty()).then(|| (case.file.clone(), classname.to_owned(), name))
}

/// The outcome that each case is recorded with: a pass of a test with a case that did not
/// pass is no pass (FR-033-AC-43).
fn recorded(cases: &[Seen], tool: &str) -> Vec<Option<Outcome>> {
    let not_passed: Vec<_> = cases
        .iter()
        .filter(|case| case.outcome() != Some(Outcome::Pass))
        .filter_map(|case| test_of(case, tool))
        .collect();
    let outcome = |case: &Seen| match case.outcome() {
        Some(Outcome::Pass)
            if test_of(case, tool).is_some_and(|test| not_passed.contains(&test)) =>
        {
            Some(Outcome::Skip)
        }
        stated => stated,
    };
    cases.iter().map(outcome).collect()
}

/// Every `<testcase>` start tag of a text that is taken to be sound XML.
pub(crate) fn scan(text: &str) -> Vec<Seen> {
    let mut cases: Vec<Seen> = Vec::new();
    let mut is_inside = false;
    // The elements that are open inside the case.
    let mut depth = 0_usize;
    let mut rest = text;
    while let Some(at) = rest.find('<') {
        rest = &rest[at + 1..];
        let skipped = [("!--", "-->"), ("![CDATA[", "]]>"), ("?", "?>")];
        if let Some((start, end)) = skipped.iter().find(|(start, _)| rest.starts_with(start)) {
            let body = &rest[start.len()..];
            rest = body.find(end).map_or("", |at| &body[at + end.len()..]);
            continue;
        }
        let end = end_of_tag(rest);
        let tag = &rest[..end];
        rest = rest.get(end + 1..).unwrap_or("");
        let is_empty = tag.ends_with('/');
        let tag = tag.strip_suffix('/').unwrap_or(tag);
        let name = tag.split(char::is_whitespace).next().unwrap_or("");
        let attributes = &tag[name.len()..];
        let (is_end, name) = match name.strip_prefix('/') {
            Some(name) => (true, name),
            None => (false, name),
        };
        let local = name.split_once(':').map_or(name, |(_, local)| local);
        match (is_end, local) {
            (true, "testcase") => is_inside = false,
            (true, _) => depth = depth.saturating_sub(1),
            (false, "testcase") => {
                cases.push(Seen::new(&read_attributes(attributes)));
                is_inside = !is_empty;
                depth = 0;
            }
            (false, _) => {
                if let (true, Some(case)) = (is_inside, cases.last_mut()) {
                    case.element(local, depth == 0);
                }
                depth += usize::from(!is_empty);
            }
        }
    }
    cases
}

/// The place of the `>` that ends a tag; one in quotes does not.
fn end_of_tag(text: &str) -> usize {
    let mut quote = None;
    for (at, letter) in text.char_indices() {
        match (quote, letter) {
            (None, '>') => return at,
            (None, '"' | '\'') => quote = Some(letter),
            (Some(open), _) if open == letter => quote = None,
            _ => {}
        }
    }
    text.len()
}

fn read_attributes(mut text: &str) -> Vec<(&str, String)> {
    let mut found = Vec::new();
    while let Some((name, rest)) = text.split_once('=') {
        let rest = rest.trim_start();
        let Some(quote) = rest.chars().next().filter(|it| "\"'".contains(*it)) else {
            break;
        };
        let Some((value, rest)) = rest[1..].split_once(quote) else {
            break;
        };
        found.push((name.trim(), decode(value)));
        text = rest;
    }
    found
}

/// The five entities of XML and character references.
fn decode(text: &str) -> String {
    let mut parts = text.split('&');
    let mut decoded = parts.next().unwrap_or("").to_owned();
    for part in parts {
        let (name, rest) = part.split_once(';').unwrap_or((part, ""));
        let number = match (name.strip_prefix("#x"), name.strip_prefix('#')) {
            (Some(digits), _) => u32::from_str_radix(digits, 16).ok(),
            (None, Some(digits)) => digits.parse().ok(),
            (None, None) => None,
        };
        let letter = match name {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => number.and_then(char::from_u32),
        };
        decoded.extend(letter);
        decoded += rest;
    }
    decoded
}

/// The entries, and whether something was said about the report.
type Entries = (Vec<(String, Outcome)>, bool);

fn read(text: &str, tool: &str) -> Result<Entries, String> {
    let read = parse_junit_for_tool(text, tool).map_err(|error| error.to_string())?;
    let has_warning = !read.warnings.is_empty();
    let entries = read.entries.into_iter();
    let entries = entries.map(|entry| (entry.symbol.as_str().to_owned(), entry.outcome));
    Ok((entries.collect(), has_warning))
}

/// Hold what is read from `text`, and from its first `cut` bytes, against the
/// scan of the whole.
pub(crate) fn check(text: &str, tool: &str, cut: usize) -> Checked {
    let mut checked = Checked::default();
    let (entries, has_warning) = match read(text, tool) {
        Ok(entries) => entries,
        Err(reason) => {
            checked.has("refused");
            // "The refusal names … the line, the column and the reason."
            let has_place = reason.contains("line ") && reason.contains("column ");
            if !has_place && !reason.contains("no <testcase>") {
                checked.broken = Some(format!("no place in {reason:?} for {text}"));
            }
            return checked;
        }
    };
    checked.has("accepted");
    let seen = scan(text);
    let outcomes: Vec<_> = entries.iter().map(|(_, outcome)| Some(*outcome)).collect();
    let stated = recorded(&seen, tool);
    let is_word =
        |name: &str| !name.is_empty() && name.chars().all(|it| it.is_ascii_alphanumeric());
    let misnamed = entries
        .iter()
        .zip(&seen)
        .find(|((symbol, _), case)| is_word(&case.name) && !symbol.ends_with(&case.name));
    // A report that is cut off is refused, or lacks only what holds no case.
    let end = (0..=cut.min(text.len()))
        .rev()
        .find(|&at| text.is_char_boundary(at));
    let start = &text[..end.unwrap_or(0)];
    let of_start = read(start, tool).map(|(entries, _)| entries);
    let passes_strangely =
        |case: &Seen| case.has_strange_mark && case.outcome() == Some(Outcome::Pass);
    if !has_warning && outcomes == stated && seen.iter().any(passes_strangely) {
        checked.broken = Some(format!("a strange mark passes in silence in {text}"));
        return checked;
    }
    checked.broken = if outcomes != stated {
        Some(format!("stored {outcomes:?}\nstated {stated:?}\nin {text}"))
    } else if let Some(((symbol, _), case)) = misnamed {
        Some(format!(
            "{:?} is stored as {symbol:?}, of {text}",
            case.name
        ))
    } else if of_start.as_ref().is_ok_and(|of_start| *of_start != entries) {
        Some(format!("cut to {start}\nstored {of_start:?}\nof {text}"))
    } else {
        None
    };
    checked
}
