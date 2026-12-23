// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Architecture-conformance audit scripts → findings (FR-036).
//!
//! **Why this is the format worth reading for architecture conformance.**
//! Specs and ADRs declare boundaries — "engine/surfaces split", "no solver dep
//! in core", "thin CLI" — that rot silently unless something enforces them. The
//! audit-script pattern is the worked prior art (`quire-rs/scripts/audits/`, a
//! README mapping each script to the criteria it audits), and this reads its
//! output without asking anyone to change it.
//!
//! **The join is literal here, which it is not for most scanners.** An audit
//! script already prints the criterion in its failure line, so the obligation it
//! discharges is stated by the tool rather than mapped after the fact.
//!
//! **A script reporting `OK` is a rule that ran and passed**, which is why
//! `rulesEvaluated` counts every such line of either kind. A file with no recognised
//! line means no audit ran, and that is vacuous (FR-034).
//!
//! **No line is left out.** A line that states a failure in one of the forms
//! below is a finding. A failure word alone is none: `Error count: 0` holds one.
//! Every other line is named in a note of the record, because nobody can say
//! that it states no failure.

use std::sync::LazyLock;

use ix_trace_rs::implements;
use regex::Regex;

use super::{FindingResult, UNCLASSIFIED};
use crate::error::EvidenceError;
use crate::types::Finding;

/// Compile a pattern that is a source literal. See `junit::literal_regex`.
#[allow(
    clippy::expect_used,
    reason = "patterns are module literals covered by this module's tests and the golden corpus; a failure here is a typo caught by the suite, not a runtime condition"
)]
fn literal_regex(pattern: &'static str) -> Regex {
    Regex::new(pattern).expect("adapter pattern literal must compile")
}

/// A terminal control sequence, such as a colour.
static CONTROL: LazyLock<Regex> = LazyLock::new(|| literal_regex(r"\x1b\[[0-9;?]*[ -/]*[@-~]"));

/// `<name>: <verdict>`, then an optional reason. The convention is that of
/// `quire-rs/scripts/audits/README.md`: *"All scripts SHALL exit 0 on success
/// and non-zero on violation, with descriptive stderr output."* A failure in
/// lower case counts only where the word ends the line or punctuation follows,
/// so that `a: failed hosts are listed` is no verdict. In `error.rs`,
/// `error-log` and `error::Kind` the word is a part of a name.
static LINE: LazyLock<Regex> = LazyLock::new(|| {
    literal_regex(concat!(
        // `core::error` is a path and no verdict.
        r"^(.*?[^:]):\s*(?:(OK)\b|(?i:not\s+ok)\b",
        r"|(?:FAIL|FAILED|FAILURE|ERROR|BROKEN)(?:$|[^\w.,]|[.,]+(?:\s|$))",
        r"|(?i:fail|failed|failure|error|broken)",
        r"(?:$|\s*:(?:[^:]|$)|\s*[\x{2013}\x{2014}(]|\s+-|-(?:\s|$)|[.,]+(?:\s|$)))",
    ))
});

/// What stands between a verdict and its reason.
static SEPARATOR: LazyLock<Regex> =
    LazyLock::new(|| literal_regex(r"^\s*(?:[:\-\x{2013}\x{2014}]\s*)?"));

/// The verdicts of a rule that failed.
const FAILED: [&str; 5] = ["FAIL", "FAILED", "FAILURE", "ERROR", "BROKEN"];

/// The forms in which common tools state a failure without a named rule: TAP,
/// compilers and test runners, dependency-cruiser, `make`, the reports that
/// Python and Rust programs print when they stop, and those of a shell or of
/// the system about a program that could not start or was stopped.
static FAILURE_LINE: LazyLock<Regex> = LazyLock::new(|| {
    literal_regex(concat!(
        r"^(?i:not ok)\b",
        r"|^(?i:error)(?:\[\w+\])?:\s*[^\s0]",
        r"|^(?:FAIL|FAILED|FAILURE|ERROR|BROKEN)[:\s]\s*[^\s\d]",
        r"|^error\s+[\w@/.-]+:\s+[^\s\d]",
        r"|^[\x{2717}\x{2718}\x{2716}\x{274C}]|[\x{2717}\x{2718}\x{2716}\x{274C}]$",
        r"|^\S*make(?:\[\d+\])?: \*\*\* ",
        r"|^Traceback \(most recent call last\):",
        r"|^thread '.*'.* panicked at",
        r"|^(?i:fatal)(?: error)?: ",
        r"|: (?:No such file or directory|Permission denied|command not found|Exec format error)$",
        r"|^\S*sh: .*: (?:not found|cannot execute\b.*|syntax error\b.*)$",
        r"|^(?:Segmentation fault|Aborted|Killed|Terminated)\b",
    ))
});

/// `<name>: failed ...`: a failure word directly after a name, with the text
/// after it. As in [`LINE`], the word is not a part of a name such as
/// `error.rs`.
static NAMED_FAILURE: LazyLock<Regex> = LazyLock::new(|| {
    literal_regex(concat!(
        r"(?i)[^:]:\s*",
        r"(?:fail(?:s|ed|ing|ure)?|error|broken|violated|violation)",
        r"((?:[^\w.,:/\\\-].*|[.,/\\\-]+(?:\s.*)?|:(?:[^:].*)?)?)$",
    ))
});

/// A count of zero after a failure word.
static ZERO: LazyLock<Regex> =
    LazyLock::new(|| literal_regex(r"(?i)^\s*(?:count|total)?\s*[:=]?\s*0\b"));

/// `2 violations`, `3 new boundary violations`, `1 rule failed` or `0 of 12
/// failed`: the count, up to three words before the word for a failure, this
/// word and the one after it.
static COUNT_BEFORE: LazyLock<Regex> = LazyLock::new(|| {
    literal_regex(concat!(
        r"(?i)(?:^|[^\w.\-])(\d[\d,]*)",
        r"(?:(?:\s*/\s*|\s+(?:out\s+)?of\s+(?:the\s+)?)\d[\d,]*)?",
        r"\s+((?:[^\W\d][\w'\-]*\s+){0,3}?)",
        r"(violations|failures|errors|fail(?:s|ed|ing)?|broken|violated|not\s+ok)\b",
        r"(?:\s+\(?([^\W\d]\w*))?",
    ))
});

/// The same for one failure. `12 error handlers` counts handlers.
static COUNT_ONE: LazyLock<Regex> = LazyLock::new(|| {
    literal_regex(concat!(
        r"(?i)(?:^|[^\w.\-])(1)\s+((?:[^\W\d][\w'\-]*\s+){0,3}?)",
        r"(violation|failure|error)\b(?:\s+\(?([^\W\d]\w*))?",
    ))
});

/// The number behind a word such as `expected` in `3 violations (expected 0)`.
static LIMIT: LazyLock<Regex> = LazyLock::new(|| {
    literal_regex(concat!(
        r"(?i)^(?:\s*(?:[:=\x{2264}]|<=?)\s*|\s+)",
        r"(?:(?:allowed|at\s+most|exactly|is|of)\s+){0,2}(\d[\d,]*)",
    ))
});

/// `violations: 2` or `Error count: 2`, with the word before it.
static COUNT_AFTER: LazyLock<Regex> = LazyLock::new(|| {
    literal_regex(concat!(
        r"(?i)(?:\b(\w+)\s+)?",
        r"\b(?:violations?|failures?|errors?|fail(?:s|ed|ing)?|broken|violated)",
        r"(?:\s+(?:count|total|found))?\s*[:=]\s*(\d[\d,]*)\b",
    ))
});

/// Words that say that a count of violations is no failure of this run.
const ACCEPTED: [&str; 18] = [
    "accepted",
    "allowed",
    "excluded",
    "exempt",
    "exempted",
    "expected",
    "fixed",
    "ignored",
    "known",
    "max",
    "maximum",
    "permitted",
    "resolved",
    "sanctioned",
    "suppressed",
    "tolerated",
    "waived",
    "whitelisted",
];

/// Words that turn `4 rules violated` into its opposite, as in `4 rules not
/// violated`.
const NEGATED: [&str; 4] = ["never", "none", "not", "nothing"];

/// Words after which a noun is not what the number counts, as in `12 files
/// without errors` and `12 files for violations`.
const UNCOUNTED: [&str; 4] = ["for", "no", "without", "zero"];

/// `<text> <verdict>` at the end of a line, as import-linter writes it, with the
/// word before the verdict and the verdict. In lower case only `failed` and `not
/// ok` count, because a line such as `stops on error` states no result.
static FAILURE_END: LazyLock<Regex> = LazyLock::new(|| {
    literal_regex(concat!(
        r"(?:^|(?:^|\s)(\S+)\s+)",
        r"(FAIL|FAILURE|ERROR|BROKEN|(?i:failed|not\s+ok))[.!]?$",
    ))
});

/// A second result after the first one of a line.
static LATER_FAILURE: LazyLock<Regex> =
    LazyLock::new(|| literal_regex(r":\s*(?:FAIL|FAILED|FAILURE|ERROR|BROKEN|(?i:not\s+ok))\b"));

/// A word for a failure, in any case. A line with one is shown, never counted.
static FAILURE_WORD: LazyLock<Regex> = LazyLock::new(|| {
    literal_regex(concat!(
        r"(?i)\b(?:fail(?:s|ed|ing|ures?)?|errors?|broken|violat(?:es|ed|ions?)|fatal",
        r"|panic(?:s|ked)?|abort(?:s|ed)?|killed|crash(?:es|ed)?|denied|cannot|exceptions?",
        r"|time(?:d )?out)\b",
    ))
});

/// What can follow `OK`: nothing, or a mark and a reason.
static REASON: LazyLock<Regex> =
    LazyLock::new(|| literal_regex(r"^\s*(?:$|[.,;:(\[\x{2013}\x{2014}]|-\s)"));

/// How many characters of a line a note shows.
const SHOWN_CHARACTERS: usize = 200;

/// How many lines without a word for a failure the notes show one by one.
const SHOWN_LINES: usize = 20;

/// Acceptance-criterion ids named in a trailing parenthetical.
///
/// Trailing punctuation is allowed after the closing paren because the real
/// scripts write one: `check_no_schemars: FAIL — 'schemars' present in
/// Cargo.lock (quire-rs FR-003-AC-4).` An anchor demanding end-of-line found
/// nothing, and the finding lost the very criterion that makes it a discharge
/// rather than a complaint.
static TRACE_IDS: LazyLock<Regex> = LazyLock::new(|| literal_regex(r"\(([^)]*)\)[.\s]*$"));

static AC_ID: LazyLock<Regex> =
    LazyLock::new(|| literal_regex(r"\b((?:FR|NFR|StR|US)-\d+-AC-\d+|TC-\d+)\b"));

fn trace_ids_of(message: &str) -> Option<Vec<String>> {
    let tail = TRACE_IDS.captures(message)?;
    let inner = tail.get(1)?.as_str();
    let ids: Vec<String> = AC_ID
        .captures_iter(inner)
        .filter_map(|capture| capture.get(1).map(|m| m.as_str().to_owned()))
        .collect();
    (!ids.is_empty()).then_some(ids)
}

/// `no` or `none` before a verdict of the same clause: only words and numbers
/// stand between, at most three of them words.
static DENIAL: LazyLock<Regex> = LazyLock::new(|| {
    literal_regex(concat!(
        r"(?i)(?:^|[^\w.\-])(?:no|none)(?:\s+\d+(?:,\d{3})*)*",
        r"(?:\s+[^\W\d][\w'\-]*(?:\s+\d+(?:,\d{3})*)*){0,3}\s+$",
    ))
});

/// A word that ends a clause, as a comma does.
static CLAUSE_END: LazyLock<Regex> =
    LazyLock::new(|| literal_regex(r"(?i)(?:^|\s)(?:and|but|so|because|then|while|yet)(?:\s|$)"));

/// `none of` directly before a number, the only denial of a count above zero.
static NONE_OF: LazyLock<Regex> = LazyLock::new(|| {
    literal_regex(r"(?i)(?:^|[^\w.\-])none\s+(?:out\s+)?of\s+(?:the\s+)?$")
});

/// Whether the clause of the verdict that starts at `start` denies it.
fn is_denied(line: &str, start: usize) -> bool {
    line.get(..start).is_some_and(|before| {
        let clause = CLAUSE_END
            .find_iter(before)
            .last()
            .and_then(|end| before.get(end.end()..))
            .unwrap_or(before);
        DENIAL.is_match(clause)
    })
}

/// Whether a line is or ends with the verdict of a rule that failed. `3 FAILED`
/// and `0 rules failed` are totals, and `no rules failed` states none.
fn ends_in_failure(line: &str) -> bool {
    let Some(end) = FAILURE_END.captures(line) else {
        return false;
    };
    let start = end.get(2).map(|verdict| verdict.start());
    let negated = end.get(1).is_some_and(|before| {
        let before = before.as_str();
        before.eq_ignore_ascii_case("no")
            || is_one_of(&NEGATED, before)
            || before.chars().all(|c| c.is_ascii_digit())
    });
    let denied = start.is_some_and(|start| is_denied(line, start));
    let counted = COUNT_BEFORE
        .captures_iter(line)
        .any(|count| count.get(3).map(|word| word.start()) == start);
    !negated && !denied && !counted
}

fn is_one_of(words: &[&str], word: &str) -> bool {
    words.iter().any(|listed| listed.eq_ignore_ascii_case(word))
}

fn number(digits: &str) -> Option<u64> {
    digits.replace(',', "").parse().ok()
}

/// Whether a count that [`COUNT_BEFORE`] or [`COUNT_ONE`] found in `line` is one
/// of failures that the line does not call accepted.
fn is_failure_count(line: &str, count: &regex::Captures<'_>) -> bool {
    let part = |index: usize| count.get(index).map_or("", |part| part.as_str());
    let words: Vec<&str> = part(2).split_whitespace().collect();
    let has = |list: &[&str]| words.iter().any(|word| is_one_of(list, word));
    let word = part(3).to_ascii_lowercase();
    let noun = ["violation", "failure", "error"]
        .iter()
        .any(|noun| word.starts_with(noun));
    let denied = !noun
        && !CLAUSE_END.is_match(part(2))
        && count
            .get(1)
            .and_then(|number| line.get(..number.start()))
            .is_some_and(|before| NONE_OF.is_match(before));
    let counted = !has(if noun { &UNCOUNTED } else { &NEGATED }) && !denied;
    if !counted || is_zero(part(1)) {
        return false;
    }
    if is_one_of(&ACCEPTED, part(4)) {
        // `3 violations (expected 0)` are more than the line accepts.
        let limit = count
            .get(4)
            .and_then(|word| line.get(word.end()..))
            .and_then(|rest| LIMIT.captures(rest))
            .and_then(|limit| limit.get(1));
        return limit
            .and_then(|limit| number(limit.as_str()))
            .is_some_and(|limit| number(part(1)).is_none_or(|count| count > limit));
    }
    if noun {
        // `2 not allowed violations` are failures.
        has(&NEGATED) || !has(&ACCEPTED)
    } else {
        // In `3 allowed imports broken` the imports are allowed.
        let last = words.last().copied().unwrap_or_default();
        !is_one_of(&ACCEPTED, last)
    }
}

fn is_zero(count: &str) -> bool {
    count.chars().all(|digit| matches!(digit, '0' | ','))
}

/// Whether a line gives a count above zero of violations, failures or errors
/// that it does not call accepted.
fn counts_failures(line: &str) -> bool {
    let after = |count: &regex::Captures<'_>| {
        let accepted = count
            .get(1)
            .is_some_and(|word| is_one_of(&ACCEPTED, word.as_str()));
        !accepted && count.get(2).is_some_and(|number| !is_zero(number.as_str()))
    };
    [&COUNT_BEFORE, &COUNT_ONE].iter().any(|form| {
        form.captures_iter(line)
            .any(|count| is_failure_count(line, &count))
    }) || COUNT_AFTER.captures_iter(line).any(|count| after(&count))
}

/// Whether a line that is no result of a rule states a failure.
fn states_failure(line: &str) -> bool {
    FAILURE_LINE.is_match(line)
        || ends_in_failure(line)
        || counts_failures(line)
        || NAMED_FAILURE
            .captures(line)
            .and_then(|failure| failure.get(1))
            .is_some_and(|rest| !ZERO.is_match(rest.as_str()))
}

/// Whether the text breaks off between `<name>:` and the end of a verdict.
fn breaks_off(line: &str) -> bool {
    line.rsplit_once(':').is_some_and(|(name, rest)| {
        let rest = rest.trim();
        // `NO` alone can be the whole line.
        !name.is_empty()
            && (matches!(rest, "NOT" | "NOT O")
                || std::iter::once("OK")
                    .chain(FAILED)
                    .any(|verdict| verdict != rest && verdict.starts_with(rest)))
    })
}

/// The lines that are not read as a result or not read whole, as notes: the
/// first ones and each with a word for a failure with its text, the others with
/// their number.
#[derive(Default)]
struct Named {
    notes: Vec<String>,
    more: usize,
    more_from: usize,
}

impl Named {
    fn push(&mut self, number: usize, says: &str, line: &str) {
        if self.notes.len() < SHOWN_LINES || FAILURE_WORD.is_match(line) {
            let mut shown: String = line.chars().take(SHOWN_CHARACTERS).collect();
            let end = shown.len();
            if end < line.len() {
                shown.push('\u{2026}');
                let word = FAILURE_WORD.find_iter(line).find(|word| word.end() > end);
                let later = word.and_then(|word| line.get(word.start()..));
                shown.extend(later.unwrap_or_default().chars().take(SHOWN_CHARACTERS));
            }
            self.notes.push(format!("line {number} {says}: {shown:?}"));
            return;
        }
        if self.more == 0 {
            self.more_from = number;
        }
        self.more = self.more.saturating_add(1);
    }

    fn into_notes(mut self) -> Vec<String> {
        if self.more > 0 {
            self.notes.push(format!(
                "further lines that are not read as a result, from line {}: {}",
                self.more_from, self.more
            ));
        }
        self.notes
    }
}

fn violation(rule_id: &str, message: &str) -> Finding {
    let mut finding = Finding::new(rule_id);
    finding.severity = Some("violation".to_owned());
    finding.message = (!message.is_empty()).then(|| message.to_owned());
    finding.trace_ids = trace_ids_of(message);
    finding
}

/// Parse audit-script stdout.
///
/// # Errors
///
/// Refuses input with no `<name>: <verdict>` line, and input whose last line
/// breaks off inside its verdict.
#[implements("FR-036-AC-2", "FR-036-AC-10", "FR-036-AC-11", "FR-036-AC-12")]
pub fn parse_audit_script(raw: &str) -> Result<FindingResult, EvidenceError> {
    let mut findings: Vec<Finding> = Vec::new();
    let mut evaluated: u64 = 0;
    let mut named = Named::default();
    // The last line, where it is no result.
    let mut open = None;
    // A lone carriage return ends a line too: it writes the next text over it.
    let lines = raw
        .split('\n')
        .enumerate()
        .flat_map(|(index, line)| line.split('\r').map(move |part| (index, part)));
    for (index, line) in lines {
        let number = index.saturating_add(1);
        let line = CONTROL.replace_all(line, "");
        let line = line.trim();
        let line = ["* ", "- ", "\u{2022} "]
            .iter()
            .find_map(|mark| line.strip_prefix(mark))
            .map_or(line, str::trim_start);
        open = None;
        if let Some(captures) = LINE.captures(line)
            && let Some(name) = captures.get(1)
        {
            evaluated = evaluated.saturating_add(1);
            let Some(passed) = captures.get(2) else {
                findings.push(violation(name.as_str(), reason_of(line, name.end())));
                continue;
            };
            let rest = line.get(passed.end()..).unwrap_or_default();
            // The name states nothing: `error handling: OK` is a pass.
            let said = line.get(passed.start()..).unwrap_or_default();
            let reason = rest
                .trim_start_matches([' ', ',', '.', ';', ':', '(', '-', '\u{2013}', '\u{2014}']);
            if LATER_FAILURE.is_match(said) || states_failure(said) || states_failure(reason) {
                findings.push(violation(UNCLASSIFIED, line));
            } else if !REASON.is_match(rest) || FAILURE_WORD.is_match(line) {
                named.push(number, "says more than that a rule passed", line);
            }
        } else if states_failure(line) {
            findings.push(violation(UNCLASSIFIED, line));
        } else {
            if line.chars().any(char::is_alphanumeric) {
                named.push(number, "states no result", line);
            }
            open = Some((number, line.to_owned()));
        }
    }
    // Text after the last line break is a line that the output did not end.
    if let Some((number, line)) = open.filter(|(_, line)| breaks_off(line)) {
        return Err(EvidenceError::adapter(
            "audit-script",
            format!("line {number} breaks off inside its verdict ({line:?}) — the output was cut"),
        ));
    }
    if evaluated == 0 {
        return Err(EvidenceError::adapter(
            "audit-script",
            "no `<name>: OK` or `<name>: FAIL` line found — is this audit-script output?",
        ));
    }
    // An audit script's output never names the tool that produced it, so the
    // adapter claims no identity: stating one would fabricate a producer and
    // make `--tool audit-static` or `--tool import-linter` refuse as a mismatch.
    Ok(FindingResult {
        findings,
        tool: None,
        evaluated: None,
        ruleset: None,
        rules_evaluated: Some(evaluated),
        unrepresented: None,
        notes: named.into_notes(),
        security_test: None,
    })
}

fn after_word(text: &str) -> &str {
    text.trim_start_matches(|character: char| character.is_ascii_alphabetic())
}

/// The text after the verdict that follows the name ending at `name_end`.
fn reason_of(line: &str, name_end: usize) -> &str {
    let verdict = line
        .get(name_end..)
        .unwrap_or_default()
        .trim_start_matches(':')
        .trim_start();
    let rest = after_word(verdict);
    let first = verdict.get(..verdict.len().saturating_sub(rest.len()));
    let rest = if first.is_some_and(|word| word.eq_ignore_ascii_case("not")) {
        // `not ok` is a verdict of two words.
        after_word(rest.trim_start())
    } else {
        rest
    };
    SEPARATOR
        .find(rest)
        .and_then(|separator| rest.get(separator.end()..))
        .unwrap_or(rest)
        .trim()
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]
mod tests {
    use super::parse_audit_script;
    use ix_trace_rs::trace;

    /// A FAIL line becomes a finding carrying the criterion the script itself
    /// printed, and OK lines count as rules evaluated — so a fully passing run
    /// is a result rather than a vacuous one.
    ///
    /// Provenance: quoin#458
    #[trace("FR-036-AC-2", "FR-036-AC-3")]
    #[test]
    fn tc_458_210_counts_ok_lines_as_rules_that_ran_and_passed() {
        let result = parse_audit_script(
            "check_a: OK\ncheck_b: FAIL — boundary crossed (quire-rs FR-003-AC-4).\nnoise\n",
        )
        .unwrap();
        assert_eq!(result.rules_evaluated, Some(2));
        assert_eq!(result.findings.len(), 1);
        assert_eq!(result.findings[0].rule_id, "check_b");
        assert_eq!(result.findings[0].severity.as_deref(), Some("violation"));
        assert_eq!(
            result.findings[0].trace_ids.as_deref(),
            Some(["FR-003-AC-4".to_owned()].as_slice())
        );
    }

    /// Provenance: quoin#458
    #[trace("FR-036-AC-2")]
    #[test]
    fn tc_458_211_reads_a_criterion_through_trailing_punctuation() {
        // The incident: an end-of-line anchor found nothing, and the finding
        // lost the criterion that makes it a discharge rather than a complaint.
        for tail in ["(TC-9)", "(TC-9).", "(TC-9). ", "(TC-9)  "] {
            let result = parse_audit_script(&format!("c: FAIL — bad {tail}")).unwrap();
            assert_eq!(
                result.findings[0].trace_ids.as_deref(),
                Some(["TC-9".to_owned()].as_slice()),
                "{tail}"
            );
        }
    }

    #[test]
    fn a_failure_with_no_reason_carries_no_message() {
        let result = parse_audit_script("c: FAIL").unwrap();
        assert_eq!(result.findings[0].message, None);
        assert_eq!(result.findings[0].trace_ids, None);
    }

    /// No recognised line means no audit ran; recording it would manufacture
    /// conformance evidence from a file that proves nothing.
    ///
    /// Provenance: quoin#458
    #[trace("FR-036-AC-4")]
    #[test]
    fn tc_458_212_refuses_output_with_no_recognised_line() {
        assert_eq!(
            parse_audit_script("all good\n").unwrap_err().to_string(),
            "audit-script: no `<name>: OK` or `<name>: FAIL` line found — is this audit-script output?"
        );
        assert!(
            parse_audit_script("Compiling quire-rs v0.33.0\nFinished")
                .unwrap_err()
                .to_string()
                .contains("audit-script output")
        );
    }
}
