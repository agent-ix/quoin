// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! Any text as a `JUnit` report. The cases are counted by a scan that shares
//! nothing with the reader: when the reader accepts the text, it stored every
//! case of it, and none as better than its marks say (FR-033-AC-18 to AC-20).

use quoin_evidence::Outcome;
use quoin_evidence::adapters::parse_junit_for_tool;

use crate::choices::Checked;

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
    /// The outcomes that its elements and words state.
    stated: Vec<Outcome>,
    /// The same without the marks of findings F1 and F2 on PLAT-2548.
    stated_before: Vec<Outcome>,
    has_unknown_word: bool,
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

    fn say(&mut self, outcome: Outcome, is_open: bool) {
        self.stated.push(outcome);
        if !is_open {
            self.stated_before.push(outcome);
        }
    }

    fn new(attributes: &[(&str, String)]) -> Self {
        let mut seen = Self::default();
        for (name, value) in attributes {
            match *name {
                "name" => seen.name.clone_from(value),
                "status" | "result" => match of_word(value) {
                    Some(outcome) => seen.say(outcome, false),
                    None => seen.has_unknown_word = true,
                },
                _ if value.trim().eq_ignore_ascii_case("true") => {
                    if let Some(outcome) = of_word(name) {
                        seen.say(outcome, true);
                    }
                }
                _ => {}
            }
        }
        seen
    }

    fn element(&mut self, name: &str) {
        let (outcome, is_open) = match name {
            "error" => (Outcome::Error, false),
            "failure" => (Outcome::Fail, false),
            "skipped" => (Outcome::Skip, false),
            "rerunError" => (Outcome::Error, true),
            "rerunFailure" => (Outcome::Fail, true),
            "aborted" | "warning" => (Outcome::Skip, true),
            _ => return,
        };
        self.is_decided = true;
        self.say(outcome, is_open);
    }
}

fn worst(stated: &[Outcome]) -> Outcome {
    let worst = stated.iter().copied().max_by_key(|&it| severity(it));
    worst.unwrap_or(Outcome::Pass)
}

/// Every `<testcase>` start tag of a text that is taken to be sound XML.
pub(crate) fn scan(text: &str) -> Vec<Seen> {
    let mut cases: Vec<Seen> = Vec::new();
    let mut is_inside = false;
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
            (true, _) => {}
            (false, "testcase") => {
                cases.push(Seen::new(&read_attributes(attributes)));
                is_inside = !is_empty;
            }
            (false, _) => {
                if let (true, Some(case)) = (is_inside, cases.last_mut()) {
                    case.element(local);
                }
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

type Entries = Vec<(String, Outcome)>;

fn read(text: &str, tool: &str) -> Result<Entries, String> {
    let read = parse_junit_for_tool(text, tool).map_err(|error| error.to_string())?;
    let entries = read.entries.into_iter();
    Ok(entries
        .map(|entry| (entry.symbol.as_str().to_owned(), entry.outcome))
        .collect())
}

/// Hold what is read from `text`, and from its first `cut` bytes, against the
/// scan of the whole.
pub(crate) fn check(text: &str, tool: &str, cut: usize) -> Checked {
    let mut checked = Checked::default();
    let entries = match read(text, tool) {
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
    if seen
        .iter()
        .any(|case| worst(&case.stated) != worst(&case.stated_before))
    {
        checked.ticket("PLAT-2548", "mark of F1 or F2");
    }
    let outcomes: Vec<_> = entries.iter().map(|(_, outcome)| Some(*outcome)).collect();
    let stated: Vec<_> = seen.iter().map(Seen::outcome).collect();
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
    let of_start = read(start, tool);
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
