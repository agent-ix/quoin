// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! What a finding-shaped scan says about an obligation (FR-034, FR-310).
//!
//! A scan holds findings and no pass or fail, so none of the rungs of `ladder.rs` that
//! read run entries can judge one.

use std::collections::BTreeSet;

use ix_trace_rs::implements;
use quoin_combinatorial::js;
use quoin_evidence::types::{Binding, FindingRecord, RetestState, SecurityTestEvidence};
use quoin_finding_types::{Finding, FindingKind, Severity, UnevaluatedCheck};
use quoin_quire_types::Obligation;

use super::Indexed;

/// ── Finding-shaped vacuity ──
///
/// A scan that ran every rule and reported nothing is a CLEAN RESULT, and is
/// precisely the evidence FR-034 exists to preserve. What proves nothing is a
/// scan that evaluated NO RULES: it reports zero findings too, and from the
/// findings list alone the two are identical.
pub(super) fn vacuous_scan(
    indexed: &Indexed<'_>,
    obligation: &Obligation,
    bindings: &[&Binding],
) -> Option<Finding> {
    let mut named: Vec<String> = bindings
        .iter()
        .filter_map(|binding| indexed.scans_by_suite.get(binding.suite.as_str()))
        .filter(|scan| {
            indexed
                .vacuous_suites
                .iter()
                .any(|suite| suite == scan.suite.as_str())
        })
        .map(|scan| format!("{suite} ({tool})", suite = scan.suite, tool = scan.tool))
        .collect();
    if named.is_empty() {
        return None;
    }
    named.sort_by(|left, right| js::compare(left, right));
    Some(Finding::new(
        FindingKind::VACUOUS_EVIDENCE,
        &obligation.id,
        Severity::high(),
        format!(
            "{id} rests on a scan that evaluated no rules: {list}. It reported no finding \
             because it looked for nothing.",
            id = obligation.id,
            list = named.join(", ")
        ),
    ))
}

/// The check of an obligation that only scans speak for. A scan holds no pass or fail,
/// so neither a clean one nor one with findings makes the obligation healthy.
#[implements("FR-032-AC-59")]
pub(super) fn scan_only(
    indexed: &Indexed<'_>,
    obligation: &Obligation,
    bindings: &[&Binding],
) -> UnevaluatedCheck {
    let scans = scans_of(indexed, bindings);
    let said: Vec<String> = scans
        .iter()
        .map(|scan| {
            let words = scan.findings.iter().map(|it| it.severity.as_deref());
            let found = counted("finding", words.collect());
            format!("{} ({}) reported {found}", scan.suite, scan.tool)
        })
        .collect();
    let reason = format!(
        "only a scan is bound, and a scan does not say whether the criterion holds: {}. \
         Record a test run for it",
        said.join("; ")
    );
    let suites = bindings.iter().map(|it| it.suite.as_str()).collect();
    scan_result(obligation, suites, reason)
}

/// The check of an obligation with a test run and a scan that found something. The test
/// does not answer the finding, so it stays until a newer scan is clean.
#[implements("FR-032-AC-59")]
pub(super) fn open_scan_findings(
    indexed: &Indexed<'_>,
    obligation: &Obligation,
    bindings: &[&Binding],
) -> Option<UnevaluatedCheck> {
    let mut suites = BTreeSet::new();
    let mut said = Vec::new();
    for scan in scans_of(indexed, bindings) {
        let open = open_findings(scan);
        if !open.is_empty() {
            suites.insert(scan.suite.as_str());
            let found = counted("open finding", open);
            said.push(format!("{} ({}) reported {found}", scan.suite, scan.tool));
        }
    }
    (!said.is_empty()).then(|| {
        let reason = format!(
            "a passing test does not answer what a scan found: {}. Correct it and record \
             the scan again",
            said.join("; ")
        );
        scan_result(obligation, suites, reason)
    })
}

/// The check of an obligation whose scan read other files than there are now. Neither
/// its findings nor their absence say anything about these.
#[implements("FR-310-AC-7")]
pub(super) fn outdated_scan(
    indexed: &Indexed<'_>,
    obligation: &Obligation,
    bindings: &[&Binding],
) -> Option<UnevaluatedCheck> {
    let mut suites = BTreeSet::new();
    let mut said = Vec::new();
    for scan in scans_of(indexed, bindings) {
        if let Some(why) = indexed.outdated_scans.get(scan.suite.as_str()) {
            suites.insert(scan.suite.as_str());
            said.push(format!("{} ({}): {why}", scan.suite, scan.tool));
        }
    }
    (!said.is_empty()).then(|| {
        let reason = format!(
            "a scan does not speak for the files as they are now: {}. Run it and record it again",
            said.join("; ")
        );
        scan_result(obligation, suites, reason)
    })
}

/// The scans of the bound suites, in the order of their names.
fn scans_of<'a>(indexed: &Indexed<'a>, bindings: &[&Binding]) -> Vec<&'a FindingRecord> {
    let suites: BTreeSet<&str> = bindings.iter().map(|it| it.suite.as_str()).collect();
    let scans = suites.iter();
    scans
        .filter_map(|suite| indexed.scans_by_suite.get(suite).copied())
        .collect()
}

/// The severity word of each finding that neither the scanner nor a retest closed.
fn open_findings(scan: &FindingRecord) -> Vec<Option<&str>> {
    let retests = match &scan.security_test {
        Some(SecurityTestEvidence::PenTest { findings, .. }) => findings.as_slice(),
        _ => &[],
    };
    let is_closed = |at: usize| {
        let retest = retests.get(at).map(|finding| finding.retest);
        retest == Some(RetestState::Closed)
    };
    let findings = scan.findings.iter().enumerate();
    let open = findings.filter(|(at, it)| it.closed.is_none() && !is_closed(*at));
    open.map(|(_, it)| it.severity.as_deref()).collect()
}

/// `2 findings (error, warning)`, with the tool's own severity words.
fn counted(noun: &str, words: Vec<Option<&str>>) -> String {
    let count = words.len();
    let words: BTreeSet<&str> = words.into_iter().flatten().collect();
    let words = words.into_iter().collect::<Vec<_>>().join(", ");
    let count = match count {
        0 => format!("no {noun}s"),
        1 => format!("1 {noun}"),
        count => format!("{count} {noun}s"),
    };
    if words.is_empty() {
        count
    } else {
        format!("{count} ({words})")
    }
}

fn scan_result(
    obligation: &Obligation,
    suites: BTreeSet<&str>,
    reason: String,
) -> UnevaluatedCheck {
    UnevaluatedCheck {
        check: UnevaluatedCheck::SCAN_RESULT.to_owned(),
        obligation: obligation.id.clone(),
        suites: suites.into_iter().map(str::to_owned).collect(),
        reason,
        other: quoin_finding_types::OtherMembers::new(),
    }
}
