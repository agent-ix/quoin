// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Compound statement characteristics for paired verification (FR-031).

use std::sync::LazyLock;

use ix_trace_rs::implements;
use regex::{Match, Regex};

use super::compound::{matches_outside_compound, outside_compound};

pub(super) const CROSS_IMPLEMENTATION: &str = "cross-implementation-comparison";
pub(super) const DOWNSTREAM_CONSUMER: &str = "downstream-consumer-comparison";

fn pattern(pattern: &str) -> Regex {
    #[allow(
        clippy::expect_used,
        reason = "these patterns are application literals"
    )]
    Regex::new(pattern).expect("comparison characteristic pattern compiles")
}

// Sentence and semicolon boundaries leave version numbers and repository
// identifiers intact because their punctuation is followed by a token.
static CLAUSE_BOUNDARY: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"(?i-u)(?:[.!?;][ \t\r\n]+|,? (?:but|while|separately) )"));

static SHARED_INPUT: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"(?i-u)\b(?:same|identical|common)(?: (?:exact|retained|fixed|frozen|unmodified))* (?:inputs?(?: projection| bytes| corpus)?|request(?:s| bytes| corpus)?|fixture(?:s| corpus)?|test cases?|corpus)\b",
    )
});

static SUBJECT_ROLES: LazyLock<Regex> = LazyLock::new(|| {
    let candidate =
        r"(?:the )?candidate(?: implementation| parser| compiler| engine| binary| executable)?";
    let oracle = r"(?:(?:a|an|the) )?(?:(?:reference|previous|baseline|legacy) implementation|(?:(?:classified|independent|executable|reference) )*oracle)";
    let relation = r"(?:and|against|versus|vs|with|to)";
    pattern(&format!(
        r"(?i-u)\b(?:{candidate} {relation} {oracle}|{oracle} {relation} {candidate})\b"
    ))
});

static NAMED_SUBJECTS: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"(?i-u)\b(?:implementations|oracles) `((?u:[^`\n]+))` (?:and|against|versus) `((?u:[^`\n]+))`",
    )
});

const OBSERVATION: &str = r"(?:(?:structured|normalized|corresponding) )?(?:observations|outputs|records|results|responses|diagnostics)";
// A relation or purpose can qualify a comparison without supplying a
// different source for the observations.
const COMPARISON_TAIL: &str = r"(?: for (?:equality|regressions)| (?:under|through|using) (?:a|the) (?:declared )?(?:comparison )?relation)?[.!?]?\z";

static OBSERVATION_SOURCE: LazyLock<Regex> = LazyLock::new(|| {
    pattern(&format!(
        r"(?i-u)\b(?:compare (?:the )?{OBSERVATION} (?:from|of)|{OBSERVATION} (?:agree|match|are (?:equal|identical)) when) \z"
    ))
});

static PAIRED_OBSERVATIONS: LazyLock<Regex> = LazyLock::new(|| {
    pattern(&format!(
        r"(?i-u)\A,? (?:and|then) compare (?:their|the resulting) {OBSERVATION}{COMPARISON_TAIL}"
    ))
});

static END_OF_COMPARISON: LazyLock<Regex> =
    LazyLock::new(|| pattern(&format!(r"(?i-u)\A{COMPARISON_TAIL}")));

static SAME_EXECUTABLE: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"(?i-u)\b(?:(?:aliases (?:for|of)|are|identify|name|resolve to) (?:the same|one|a single) (?:executable|binary|implementation)\b|(?:its|their) own (?:reference implementation|oracle)\b)",
    )
});

static INPUT_TO_SUBJECTS: LazyLock<Regex> = LazyLock::new(|| {
    pattern(r"(?i-u)\A (?:through|against|to|across|on|using|into|for) (?:both )?(?:the )?\z")
});

static SUBJECTS_TO_INPUT: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"(?i-u)\A (?:(?:both |each )?(?:are run|run|runs|execute|process|consume) )?(?:(?:on|with|against|using) )?(?:the )?\z",
    )
});

#[implements("FR-031-AC-25")]
pub(super) fn cross_implementation(text: &str) -> bool {
    !matches_outside_compound(&SAME_EXECUTABLE, text)
        && CLAUSE_BOUNDARY.split(text).any(|clause| {
            SUBJECT_ROLES
                .find_iter(clause)
                .any(|subjects| compares_shared_input(clause, subjects))
                || distinct_named_subjects(clause)
        })
}

fn compares_shared_input(clause: &str, subjects: Match<'_>) -> bool {
    outside_compound(clause, subjects.start(), subjects.end())
        && SHARED_INPUT.find_iter(clause).any(|input| {
            if !outside_compound(clause, input.start(), input.end()) {
                return false;
            }
            let linked_input = clause
                .get(input.end()..subjects.start())
                .is_some_and(|connector| INPUT_TO_SUBJECTS.is_match(connector))
                || clause
                    .get(subjects.end()..input.start())
                    .is_some_and(|connector| SUBJECTS_TO_INPUT.is_match(connector));
            linked_input && compares_pair(clause, input, subjects)
        })
}

// The comparison either points back to the paired runs or identifies those
// runs as the source of the observations being compared.
fn compares_pair(clause: &str, input: Match<'_>, subjects: Match<'_>) -> bool {
    let start = input.start().min(subjects.start());
    let end = input.end().max(subjects.end());
    clause.get(end..).is_some_and(|after| {
        PAIRED_OBSERVATIONS.is_match(after)
            || (END_OF_COMPARISON.is_match(after)
                && clause
                    .get(..start)
                    .is_some_and(|before| OBSERVATION_SOURCE.is_match(before)))
    })
}

fn distinct_named_subjects(clause: &str) -> bool {
    NAMED_SUBJECTS.captures_iter(clause).any(|captures| {
        let (_, [first, second]) = captures.extract();
        let first = first.trim();
        let second = second.trim();
        !first.is_empty()
            && !second.is_empty()
            && !first.eq_ignore_ascii_case(second)
            && captures
                .get(0)
                .is_some_and(|subjects| compares_shared_input(clause, subjects))
    })
}

static PAIRED_CONSUMER_VALIDATION: LazyLock<Regex> = LazyLock::new(|| {
    let slug = r"[a-z][a-z0-9_.-]*";
    let qualified = format!(r"(?:`{slug}/{slug}`|{slug}/{slug})");
    let consumer = r"(?:named )?(?:(?:external|downstream|consumer) repository|(?:external |downstream )?consumer)";
    let measured =
        format!(r"(?:{consumer} (?:`{slug}(?:/{slug})?`|{qualified})|(?:repository )?{qualified})");
    let validate = r"(?:re[- ]?validat(?:e|es|ed|ing)|validat(?:e|es|ed|ing)|grad(?:e|es|ed|ing))";
    let versions = r"(?:under|with|against|across) (?:the )?(?:both|baseline and candidate|candidate and baseline) module versions";
    let documents = r"(?:the |its )?(?:specification )?documents";
    let revision = format!(r"(?: at (?:the |a )?(?:recorded )?(?:revision|commit)(?: `{slug}`)?)?");
    let findings = r"findings?(?: sets?)?";
    let validation = format!(
        r"{validate} (?:{documents} (?:for|of|in|over|from) )?(?:the )?{measured}{revision} {versions}"
    );
    // The coordinated comparison can name the structured findings directly.
    // Both forms end with the same bounded comparison qualification.
    let paired_findings =
        format!(r"(?:(?:its|their|the resulting) (?:structured )?|structured ){findings}");
    pattern(&format!(
        r"(?i-u)\b(?:{validation},? (?:and|then) compare {paired_findings}|compare (?:structured )?{findings} (?:for|from|in) (?:the )?{measured}{revision} (?:after|from|by) {validate} its (?:specification )?documents {versions}){COMPARISON_TAIL}"
    ))
});

// A distributive clause may introduce bare repository names and identify
// their role in the paired-grading and revision clauses that follow it.
static CONSUMER_GRADING: LazyLock<Regex> = LazyLock::new(|| {
    let name = r"`[a-z][a-z0-9_.-]*(?:/[a-z][a-z0-9_.-]*)?`";
    let version = r"(?:v?[0-9]+(?:\.[0-9]+)+|the (?:candidate|baseline) version)";
    pattern(&format!(
        r"(?i-u)\bfor each of {name}(?:(?:,| and) {name})*, (?:the )?(?:[a-z-]+ ){{0,6}}documents (?:(?:is|are|was|were) )?graded under both versions and the set difference \(findings under ({version})\) minus \(findings under ({version})\) is empty[.!?]?\z"
    ))
});

static CONSUMER_REVISION: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"(?i-u:\bconsumer)(?:['’]s|s['’])?(?i-u: (?:commit|revision)\b)"));

fn compares_consumer_versions(clause: &str) -> bool {
    CONSUMER_GRADING.captures_iter(clause).any(|captures| {
        let (_, [left, right]) = captures.extract();
        !left
            .trim_start_matches(['v', 'V'])
            .eq_ignore_ascii_case(right.trim_start_matches(['v', 'V']))
            && captures
                .get(0)
                .is_some_and(|matched| outside_compound(clause, matched.start(), matched.end()))
    })
}

#[implements("FR-031-AC-26")]
pub(super) fn downstream_consumer(text: &str) -> bool {
    let mut clauses = CLAUSE_BOUNDARY.split(text).peekable();
    while let Some(clause) = clauses.next() {
        if matches_outside_compound(&PAIRED_CONSUMER_VALIDATION, clause) {
            return true;
        }
        if compares_consumer_versions(clause)
            && clauses
                .peek()
                .is_some_and(|next| matches_outside_compound(&CONSUMER_REVISION, next))
        {
            return true;
        }
    }
    false
}
