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
//! **No line is left out.** A line that states a failure in another form is a
//! finding too, and every other line is counted and named to the user.

use std::sync::LazyLock;

use ix_trace_rs::implements;
use regex::Regex;

use super::{FindingResult, UNCLASSIFIED, UnrepresentedResult};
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
/// so that `a: failed hosts are listed` is no verdict.
static LINE: LazyLock<Regex> = LazyLock::new(|| {
    literal_regex(concat!(
        r"^(.+?):\s*(?:(OK)\b|(?:FAIL|FAILED|FAILURE|ERROR|BROKEN)\b",
        r"|(?i:fail|failed|failure|error|broken)(?:\s*[:\-\x{2013}\x{2014}(]|[.,]|$))",
    ))
});

/// What stands between a verdict and its reason.
static SEPARATOR: LazyLock<Regex> =
    LazyLock::new(|| literal_regex(r"^\s*(?:[:\-\x{2013}\x{2014}]\s*)?"));

/// A word that states a failure anywhere in a line, with the number before it.
static FAILURE: LazyLock<Regex> = LazyLock::new(|| {
    literal_regex(concat!(
        r"(?:\b(\d+|(?i:no))\s+)?",
        r"\b(?:FAIL|FAILED|FAILURES?|ERRORS?|BROKEN|VIOLATIONS?)\b",
        r"(?:\s*[:=]\s*(\d+)\b)?",
    ))
});

/// A line that states a failure by its form.
static FAILURE_LINE: LazyLock<Regex> = LazyLock::new(|| {
    literal_regex(concat!(
        r"^(?i:not ok)\b|^(?i:error)[:\s]\s*[^\s0]",
        r"|[\x{2717}\x{2718}\x{2716}\x{274C}]",
        r"|^\S*make(?:\[\d+\])?: \*\*\* ",
    ))
});

/// How many characters of a line that states no result are shown.
const SHOWN_CHARACTERS: usize = 200;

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

/// Whether a line that is no `<name>: <verdict>` states a failure. A count of
/// zero states none, nor does a total that is no higher than the `read`
/// failures.
fn states_failure(line: &str, read: usize) -> bool {
    FAILURE_LINE.is_match(line)
        || FAILURE.captures_iter(line).any(|word| {
            word.get(1).or_else(|| word.get(2)).is_none_or(|count| {
                let count = count.as_str();
                !count.eq_ignore_ascii_case("no")
                    && count.parse::<usize>().map_or(true, |count| count > read)
            })
        })
}

/// Whether the text breaks off between `<name>:` and the end of a verdict.
fn breaks_off(line: &str) -> bool {
    line.rsplit_once(':').is_some_and(|(name, rest)| {
        let rest = rest.trim();
        !name.is_empty()
            && ["OK", "FAIL", "ERROR", "BROKEN"]
                .iter()
                .any(|verdict| *verdict != rest && verdict.starts_with(rest))
    })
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
#[implements("FR-036-AC-2", "FR-036-AC-10", "FR-036-AC-11")]
pub fn parse_audit_script(raw: &str) -> Result<FindingResult, EvidenceError> {
    let mut findings: Vec<Finding> = Vec::new();
    let mut evaluated: u64 = 0;
    let mut other: usize = 0;
    let mut first_other: Option<(usize, String)> = None;
    let mut last = (0, String::new());
    for (index, line) in raw.split('\n').enumerate() {
        let number = index.saturating_add(1);
        let line = CONTROL.replace_all(line, "");
        let line = line.trim();
        let line = ["* ", "- ", "\u{2022} "]
            .iter()
            .find_map(|mark| line.strip_prefix(mark))
            .map_or(line, str::trim_start);
        last = (number, line.to_owned());
        if let Some(captures) = LINE.captures(line)
            && let Some(name) = captures.get(1)
        {
            evaluated = evaluated.saturating_add(1);
            if captures.get(2).is_none() {
                findings.push(violation(name.as_str(), reason_of(line, name.end())));
            }
        } else if states_failure(line, findings.len()) {
            findings.push(violation(UNCLASSIFIED, line));
        } else if line.chars().any(char::is_alphanumeric) {
            other = other.saturating_add(1);
            first_other
                .get_or_insert_with(|| (number, line.chars().take(SHOWN_CHARACTERS).collect()));
        }
    }
    // Text after the last line break is a line that the output did not end.
    let (number, line) = &last;
    if breaks_off(line) {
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
        unrepresented: first_other.map(|(number, line)| {
            vec![UnrepresentedResult {
                symbol: "audit-script".to_owned(),
                state: "text".to_owned(),
                reason: if other == 1 {
                    format!("1 line states no result: line {number}: {line:?}")
                } else {
                    format!("{other} lines state no result; the first is line {number}: {line:?}")
                },
            }]
        }),
        notes: Vec::new(),
        security_test: None,
    })
}

/// The text after the verdict that follows the name ending at `name_end`.
fn reason_of(line: &str, name_end: usize) -> &str {
    let verdict = line
        .get(name_end..)
        .unwrap_or_default()
        .trim_start_matches(':')
        .trim_start();
    let rest = verdict.trim_start_matches(|character: char| character.is_ascii_alphabetic());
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
