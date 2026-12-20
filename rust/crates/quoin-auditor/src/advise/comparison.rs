// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Compound statement characteristics for paired verification (FR-031).

use std::sync::LazyLock;

use ix_trace_rs::implements;
use regex::Regex;

use super::compound::matches_outside_compound;

pub(super) const CROSS_IMPLEMENTATION: &str = "cross-implementation-comparison";
pub(super) const DOWNSTREAM_CONSUMER: &str = "downstream-consumer-comparison";

fn pattern(pattern: &str) -> Regex {
    #[allow(
        clippy::expect_used,
        reason = "these patterns are application literals"
    )]
    Regex::new(pattern).expect("comparison characteristic pattern compiles")
}

static SHARED_INPUT: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"(?i-u)\b(?:same|identical|common)(?: (?:exact|retained|fixed|frozen|unmodified))* (?:inputs?|request(?:s| bytes| corpus)?|fixture(?:s| corpus)?|test cases?|corpus)\b",
    )
});

static SUBJECT_ROLES: LazyLock<Regex> = LazyLock::new(|| {
    let candidate =
        r"(?:the )?candidate(?: implementation| parser| compiler| engine| binary| executable)?";
    let oracle = r"(?:(?:a|an|the) )?(?:(?:reference|previous|baseline|legacy) implementation|(?:(?:classified|independent|executable|reference) )?oracle)";
    let relation = r"(?:and|against|versus|vs\.?|with|to)";
    pattern(&format!(
        r"(?i-u)\b(?:{candidate} {relation} {oracle}|{oracle} {relation} {candidate})\b"
    ))
});

static NAMED_SUBJECTS: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"(?i-u)\b(?:implementations|oracles) `((?u:[^`\n]+))` (?:and|against|versus) `((?u:[^`\n]+))`",
    )
});

static OBSERVATION_COMPARISON: LazyLock<Regex> = LazyLock::new(|| {
    let observation = r"(?:observations|outputs|records|results|responses|diagnostics)";
    pattern(&format!(
        r"(?i-u)\b(?:(?:compare[sd]?|comparing|match(?:es|ed|ing)?) (?:[a-z-]+ ){{0,4}}{observation}|{observation} (?:agree|match|are (?:equal|identical)|satisfy (?:the|a) (?:declared )?relation))\b"
    ))
});

#[implements("FR-031-AC-25")]
pub(super) fn cross_implementation(text: &str) -> bool {
    matches_outside_compound(&SHARED_INPUT, text)
        && matches_outside_compound(&OBSERVATION_COMPARISON, text)
        && (matches_outside_compound(&SUBJECT_ROLES, text) || distinct_named_subjects(text))
}

fn distinct_named_subjects(text: &str) -> bool {
    matches_outside_compound(&NAMED_SUBJECTS, text)
        && NAMED_SUBJECTS.captures_iter(text).any(|captures| {
            let (_, [first, second]) = captures.extract();
            !first.trim().eq_ignore_ascii_case(second.trim())
        })
}

static CONSUMER_POPULATION: LazyLock<Regex> = LazyLock::new(|| {
    let slug = r"[a-z][a-z0-9_.-]*";
    let named = format!(r"(?:`{slug}(?:/{slug})?`|{slug}/{slug})");
    let validate = r"(?:re[- ]?validat(?:e|es|ed|ing)|validat(?:e|es|ed|ing)|grad(?:e|es|ed|ing))";
    let consumer = r"(?:(?:named|external|downstream|consumer) )*(?:consumer(?: repositor(?:y|ies))?|repositor(?:y|ies))";
    pattern(&format!(
        r"(?i-u)\b(?:{validate} (?:the )?(?:{consumer} )?{named}|{validate} (?:the )?(?:specification )?documents (?:for|of|in|over) (?:the )?{consumer} {named}|findings? (?:for|from|in) (?:the )?{consumer} {named})"
    ))
});

// A distributive clause may introduce bare repository names and identify
// their role in the paired-grading and revision clauses that follow it.
static CONSUMER_GRADING: LazyLock<Regex> = LazyLock::new(|| {
    let name = r"`[a-z][a-z0-9_.-]*(?:/[a-z][a-z0-9_.-]*)?`";
    pattern(&format!(
        r"(?i-u)\bfor each of {name}(?:(?:,| and) {name})*, (?:the )?(?:[a-z-]+ ){{0,6}}documents (?:(?:is|are|was|were) )?graded under both versions\b"
    ))
});

static CONSUMER_REVISION: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"(?i-u:\bconsumer)(?:['’]s|s['’])?(?i-u: (?:commit|revision)\b)"));

static VALIDATION_RUN: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"(?i-u)\b(?:re[- ]?validat(?:e|es|ed|ing|ion)|validat(?:e|es|ed|ing|ion)|grad(?:e|es|ed|ing))\b",
    )
});

static MODULE_VERSIONS: LazyLock<Regex> = LazyLock::new(|| {
    let relation = r"(?:and|against|to|with) (?:the )?";
    pattern(&format!(
        r"(?i-u)\b(?:(?:under|with|against|across) both module versions|(?:baseline and candidate|candidate and baseline) module versions|baseline module version {relation}candidate|candidate module version {relation}baseline)\b"
    ))
});

static FINDING_COMPARISON: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"(?i-u)\b(?:(?:compare[sd]?|comparing) (?:[a-z-]+ ){0,4}findings?|findings? (?:sets? )?(?:differ|agree|match|are compared)|(?:set difference|delta) \(?(?u:[^.;\n]{0,40})\bfindings?|no (?:new|additional) (?:error )?findings?)\b",
    )
});

#[implements("FR-031-AC-26")]
pub(super) fn downstream_consumer(text: &str) -> bool {
    matches_outside_compound(&FINDING_COMPARISON, text)
        && ((matches_outside_compound(&CONSUMER_POPULATION, text)
            && matches_outside_compound(&VALIDATION_RUN, text)
            && matches_outside_compound(&MODULE_VERSIONS, text))
            || (matches_outside_compound(&CONSUMER_GRADING, text)
                && matches_outside_compound(&CONSUMER_REVISION, text)))
}
