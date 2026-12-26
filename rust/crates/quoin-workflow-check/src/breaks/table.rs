// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The breaks. A break of a rule that decides "healthy" belongs here, with the
//! tests that must notice it.

use super::{Break, Tests};

const fn evidence(filters: &'static [&'static str]) -> Tests {
    Tests {
        package: "quoin-evidence",
        target: &["--test", "integration"],
        filters,
    }
}

const fn auditor(filters: &'static [&'static str]) -> Tests {
    Tests {
        package: "quoin-auditor",
        target: &["--test", "integration"],
        filters,
    }
}

const fn assurance(filters: &'static [&'static str]) -> Tests {
    Tests {
        package: "quoin-change-assurance",
        target: &["--test", "integration"],
        filters,
    }
}

const fn command_line(filters: &'static [&'static str]) -> Tests {
    Tests {
        package: "quoin-cli",
        target: &["--test", "integration"],
        filters,
    }
}

const COUNTED: &[Tests] = &[evidence(&["tc_2525", "tc_2526_case_table", "tc_2543"])];
const GC: &[Tests] = &[evidence(&[
    "tc_2543_gc_retention",
    "tc_monitoring_store",
    "store_behaviour",
])];
const SESSIONS: &[Tests] = &[evidence(&[
    "tc_monitoring_state",
    "tc_monitoring_series",
    "tc_monitoring_store",
])];
const LADDER: &[Tests] = &[auditor(&[
    "tc_audit_ladder",
    "tc_160_class",
    "tc_2512",
    "tc_1963",
])];
// A test-case tag is found only by a real coverage run (FR-030-AC-50).
const TEST_CASES: &[Tests] = &[command_line(&["tc_2525"])];
const STRICT: &[Tests] = &[command_line(&["tc_2525", "tc_2526"])];
const PROOFS: &[Tests] = &[assurance(&["tc_455", "tc_1788", "tc_proof_integrity"])];

const ORIGIN: &str = "quoin-evidence/src/origin.rs";
const SERIES: &str = "quoin-evidence/src/monitoring/series.rs";
const CLOSING: &str = "quoin-evidence/src/monitoring/closing.rs";
const LADDER_RS: &str = "quoin-auditor/src/audit/ladder.rs";
const GC_RS: &str = "quoin-evidence/src/store/gc.rs";
const PROOFS_RS: &str = "quoin-change-assurance/src/verify/proofs.rs";
const INTAKE_RS: &str = "quoin-change-assurance/src/intake/mod.rs";
const AUDIT_RS: &str = "quoin-cli-support/src/evidence/audit.rs";

macro_rules! broke {
    ($name:literal, $rule:literal, $file:expr, $old:expr, $new:expr, $tests:expr) => {
        Break {
            name: $name,
            rule: $rule,
            file: $file,
            old: $old,
            new: $new,
            tests: $tests,
        }
    };
}

pub(super) const BREAKS: &[Break] = &[
    // Withdrawn, replaced, moved and unread tests.
    broke!(
        "tag-removed-counts",
        "FR-030-AC-46",
        ORIGIN,
        "(Some(Tagged), Now::Untagged | Now::NotTagged | Now::HiddenUntagged) => {\n                Some(UnbackedReason::TagRemoved)\n            }",
        "(Some(Tagged), Now::Untagged | Now::NotTagged | Now::HiddenUntagged) => None,",
        COUNTED
    ),
    broke!(
        "gone-counts",
        "FR-030-AC-46",
        ORIGIN,
        "(Some(Tagged | Untagged), Now::Gone) => Some(UnbackedReason::TestRemoved)",
        "(Some(Tagged | Untagged), Now::Gone) => None",
        COUNTED
    ),
    broke!(
        "origin-unknown-counts",
        "FR-030-AC-46",
        ORIGIN,
        "(Some(Untagged) | None, _) => Some(UnbackedReason::OriginNotRecorded)",
        "(Some(Untagged) | None, _) => None",
        COUNTED
    ),
    broke!(
        "path-ignored",
        "FR-030-AC-46",
        ORIGIN,
        "deciding = is_stored_unread.then_some(stored);\n        }",
        "deciding = is_stored_unread.then_some(stored);\n        }\n        let deciding = None;",
        COUNTED
    ),
    broke!(
        "failed-dropped",
        "FR-030-AC-52",
        ORIGIN,
        "let stays = failed || is_kept(&test);",
        "let stays = is_kept(&test);",
        COUNTED
    ),
    broke!(
        "testcase-binders",
        "FR-030-AC-46",
        ORIGIN,
        "criterion.binders.iter().chain(named)",
        "criterion.binders.iter().chain(named.take(0))",
        TEST_CASES
    ),
    broke!(
        "replay-origin",
        "FR-030-AC-48",
        ORIGIN,
        "if is_replay {",
        "if false && is_replay {",
        COUNTED
    ),
    broke!(
        "other-suite-origin",
        "FR-030-AC-47",
        ORIGIN,
        "if binding.suite == run.suite || is_known {",
        "if binding.suite == run.suite {",
        COUNTED
    ),
    // Closing a violation.
    broke!(
        "close-other-criterion",
        "FR-280-AC-20",
        CLOSING,
        "if !is_named {",
        "if false && !is_named {",
        SESSIONS
    ),
    broke!(
        "close-one-file",
        "FR-280-AC-20",
        CLOSING,
        "if let Some(file) = session.files().find(|file| !self.files.contains(*file)) {",
        "if let Some(file) = session.files().find(|file| !self.files.contains(*file)).filter(|_| false) {",
        SESSIONS
    ),
    broke!(
        "close-changed",
        "FR-280-AC-20",
        CLOSING,
        "Some(false) => return Err(\"a file it lists changed after it\".to_owned()),",
        "Some(false) => {}",
        SESSIONS
    ),
    broke!(
        "close-failed-question",
        "FR-280-AC-20",
        CLOSING,
        "if question.finding != Finding::Pass {",
        "if false && question.finding != Finding::Pass {",
        SESSIONS
    ),
    broke!(
        "session-member",
        "FR-280-AC-16",
        "quoin-evidence/src/monitoring/stored.rs",
        "if expected == stored {\n        return None;",
        "if expected.entries.first().map(|e| &e.symbol) == stored.entries.first().map(|e| &e.symbol) {\n        return None;",
        SESSIONS
    ),
    // The audit's verdict.
    broke!(
        "vacuous-any",
        "FR-032-AC-4",
        LADDER_RS,
        "vacuous.is_empty() || vacuous.len() != bound_symbols",
        "true",
        LADDER
    ),
    broke!(
        "uninspected",
        "FR-032-AC-39",
        LADDER_RS,
        "pass.unevaluated.push(check);",
        "drop(check);",
        LADDER
    ),
    broke!(
        "undecided",
        "FR-032-AC-33",
        LADDER_RS,
        "pass.unevaluated.extend(undecided);",
        "drop(undecided);",
        LADDER
    ),
    broke!(
        "class-failed",
        "FR-160-AC-14",
        "quoin-auditor/src/audit/class.rs",
        "self.passed && !self.failed",
        "self.passed",
        LADDER
    ),
    broke!(
        "history-newer",
        "FR-032-AC-28",
        "quoin-auditor/src/audit/failures.rs",
        "*pass > at &&",
        "*pass >= at &&",
        LADDER
    ),
    broke!(
        "junit-error",
        "FR-033",
        "quoin-evidence/src/adapters/junit_xml.rs",
        "if self.elements.errors > 0 || self.words.error {",
        "if false {",
        &[evidence(&["tc_fr033_junit"])]
    ),
    // Strict exit codes and the material of a manual act.
    broke!(
        "material-dirty",
        "FR-116-AC-22",
        "quoin-cli-support/src/manual_acts.rs",
        "Some(1) => unchanged = false,",
        "Some(1) => {}",
        &[Tests {
            package: "quoin-cli-support",
            target: &["--lib"],
            filters: &["manual_acts"]
        }]
    ),
    // Change assurance.
    broke!(
        "ca-candidate",
        "FR-064",
        PROOFS_RS,
        "reasons.push(Reason::CandidateRevisionMismatch)",
        "drop(Reason::CandidateRevisionMismatch)",
        PROOFS
    ),
    broke!(
        "ca-record",
        "FR-064",
        PROOFS_RS,
        "reasons.push(Reason::RecordBindingMismatch)",
        "drop(Reason::RecordBindingMismatch)",
        PROOFS
    ),
    broke!(
        "ca-command",
        "FR-064",
        PROOFS_RS,
        "reasons.push(Reason::CommandMismatch)",
        "drop(Reason::CommandMismatch)",
        PROOFS
    ),
    broke!(
        "ca-failed",
        "FR-064",
        PROOFS_RS,
        "reasons.push(Reason::ResultFailed)",
        "drop(Reason::ResultFailed)",
        PROOFS
    ),
    broke!(
        "ca-output",
        "FR-064",
        PROOFS_RS,
        "reasons.push(Reason::OutputIntegrityMismatch)",
        "drop(Reason::OutputIntegrityMismatch)",
        PROOFS
    ),
    broke!(
        "ca-audit-healthy",
        "FR-064",
        PROOFS_RS,
        "if !audit.healthy_obligation_ids.contains(obligation) {",
        "if false && !audit.healthy_obligation_ids.contains(obligation) {",
        PROOFS
    ),
    broke!(
        "ca-intake-output",
        "FR-063",
        INTAKE_RS,
        "check_output(&attestation, output)?;",
        "let _ = check_output(&attestation, output);",
        PROOFS
    ),
    broke!(
        "ca-intake-path",
        "FR-064",
        INTAKE_RS,
        "if &attestation.attestation_id != attestation_id {",
        "if false && &attestation.attestation_id != attestation_id {",
        PROOFS
    ),
    broke!(
        "ca-record-path",
        "FR-063",
        INTAKE_RS,
        "if &record.record_id == record_id && record.revision == revision {",
        "if true || (&record.record_id == record_id && record.revision == revision) {",
        PROOFS
    ),
    // Unread files, results, joins, monitoring state, collection and strict exit.
    broke!(
        "hidden-gone",
        "FR-030-AC-49",
        ORIGIN,
        "(Some(Tagged), Now::Hidden) | (Some(Untagged), Now::Hidden | Now::HiddenUntagged) => {\n                Some(UnbackedReason::SourceUnreadable)\n            }",
        "(Some(Tagged), Now::Hidden) | (Some(Untagged), Now::Hidden | Now::HiddenUntagged) => None,",
        COUNTED
    ),
    broke!(
        "error-not-failed",
        "FR-030-AC-52",
        "quoin-evidence/src/results.rs",
        "const fn is_failure(outcome: Outcome) -> bool {\n    matches!(outcome, Outcome::Fail | Outcome::Error)",
        "const fn is_failure(outcome: Outcome) -> bool {\n    matches!(outcome, Outcome::Fail)",
        COUNTED
    ),
    broke!(
        "ambiguous-join",
        "FR-030-AC-18",
        "quoin-evidence/src/results.rs",
        "let is_only = count == 1 || Self::is_one_file(held, Some(carriers));",
        "let is_only = true;",
        &[evidence(&["tc_fr030_symbol_path_join", "tc_2525"])]
    ),
    broke!(
        "first-entry-only",
        "FR-032-AC-4",
        "quoin-evidence/src/types/binding.rs",
        "filter(move |it| it.symbol == *symbol);",
        "filter(move |it| it.symbol == *symbol).take(1);",
        LADDER
    ),
    broke!(
        "mocked-one",
        "FR-032-AC-43",
        LADDER_RS,
        "&& !paired.iter().any(|paired| is_real(*paired, &mocked))\n",
        "\n",
        LADDER
    ),
    broke!(
        "open-violation",
        "FR-280-AC-18",
        SERIES,
        "if session.violation && !session.closed {",
        "if session.violation && !session.closed && is_newest {",
        SESSIONS
    ),
    broke!(
        "no-later-pass",
        "FR-280-AC-19",
        SERIES,
        "(Some(reached), Some(end)) if reached > end",
        "(Some(reached), Some(end)) if reached >= end",
        SESSIONS
    ),
    broke!(
        "ahead-300",
        "FR-280-AC-26",
        SERIES,
        "end.instant() - recorded.instant() > AHEAD",
        "end.instant() - recorded.instant() >= AHEAD",
        SESSIONS
    ),
    broke!(
        "by-timestamp",
        "FR-280-AC-26",
        SERIES,
        "[series.by_period, series.by_timestamp].contains(&Some(index))",
        "series.by_period == Some(index)",
        SESSIONS
    ),
    broke!(
        "behind-hole",
        "FR-280-AC-51",
        SERIES,
        "is_newest && series.behind.contains_key(&index)",
        "false && is_newest && series.behind.contains_key(&index)",
        SESSIONS
    ),
    broke!(
        "rule-not-stated",
        "FR-280-AC-23",
        SERIES,
        "&& !sessions.iter().any(|later| later.covers(session))\n    {\n        Some(Fault::RuleNotStated)",
        "&& false\n    {\n        Some(Fault::RuleNotStated)",
        SESSIONS
    ),
    broke!(
        "gc-sessions",
        "FR-280-AC-22",
        GC_RS,
        "if !sessions.is_empty() {",
        "if false {",
        GC
    ),
    broke!(
        "gc-standing-failure",
        "FR-030-AC-53",
        GC_RS,
        "matches!(entry.outcome, Outcome::Fail | Outcome::Error)\n            && !(is_mutant",
        "matches!(entry.outcome, Outcome::Fail)\n            && !(is_mutant",
        GC
    ),
    broke!(
        "gc-attested",
        "FR-030-AC-55",
        GC_RS,
        ".any(|at| references.named.contains(&format!(\"{at}/{name}\")))",
        ".any(|at| false && references.named.contains(&format!(\"{at}/{name}\")))",
        GC
    ),
    broke!(
        "gc-keep-newest",
        "FR-030-AC-12",
        GC_RS,
        "let newest = readable.len().checked_sub(1);",
        "let newest: Option<usize> = None;",
        GC
    ),
    broke!(
        "strict-unevaluated",
        "FR-032",
        AUDIT_RS,
        "(findings > 0 || unevaluated > 0 || !not_seen.is_empty() || unread_input)",
        "(findings > 0 || !not_seen.is_empty() || unread_input)",
        STRICT
    ),
    broke!(
        "strict-findings",
        "FR-032",
        AUDIT_RS,
        "(findings > 0 || unevaluated > 0 || !not_seen.is_empty() || unread_input)",
        "(unevaluated > 0 || !not_seen.is_empty() || unread_input)",
        STRICT
    ),
    // The ReqIF scope lock.
    broke!(
        "reqif-lock-release",
        "FR-254-AC-10",
        "quoin-cli/src/reqif_import.rs",
        "let _ = self.0.unlock();",
        "let _ = &self.0;",
        &[Tests {
            package: "quoin-cli",
            target: &["--bin", "quoin"],
            filters: &["reqif_import::tests"]
        }]
    ),
];
