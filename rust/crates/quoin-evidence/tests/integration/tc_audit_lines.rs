// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Which lines of an audit script are results, and how the others stay visible
//! (FR-036).

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "in a test, a panic IS the failure report"
)]

use ix_trace_rs::trace;
use quoin_evidence::adapters::parse_audit_script;

const REAL: &str = include_str!("../../../../../tests/fixtures/evidence/audit-static-real.txt");
const DETAIL_REAL: &str =
    include_str!("../../../../../tests/fixtures/evidence/audit-static-detail-real.txt");

/// The captured output of audit scripts in which every rule passed.
#[trace("FR-036-AC-12")]
#[test]
fn a_correct_run_is_stored_without_a_finding() {
    let result = parse_audit_script(DETAIL_REAL).unwrap();
    assert_eq!(result.findings, []);
    assert_eq!(result.rules_evaluated, Some(3));
    let lines = DETAIL_REAL.lines().filter(|line| !line.is_empty()).count();
    assert_eq!(result.notes.len(), lines - 3, "{:#?}", result.notes);
    assert!(parse_audit_script(REAL).is_ok());
}

/// A word for a failure is no result by itself: its place and the count beside
/// it decide.
#[trace("FR-036-AC-12")]
#[test]
fn a_line_that_states_no_result_is_kept_with_its_number_and_text() {
    for line in [
        "Error count: 0",
        "Errors: 0",
        "FAILURES: 0",
        "NO ERRORS",
        "layering: 0 violations",
        "2 violations allowed",
        "3 known errors",
        "allowed violations: 2",
        "12 error handlers read",
        "0 of 12 failed",
        "0/12 rules violated",
        "3 passed 0 failed",
        "12 files read without errors",
        "checked 40 files for violations",
        "4 rules not violated",
        "0 rules failed",
        "0 of 12 rules FAILED",
        "0 rules not ok",
        "layering: nothing failed",
        "stops on error",
        "3 violations (max 5)",
        "2 violations (expected: 2)",
        "3 known layering errors",
        "2 violations exempt",
        "3 exempted violations",
        "1 sanctioned violation",
        "scanning: error.rs",
        "scanning: ERROR.md",
        "scanning: error-log.txt",
        "uses core: error::Kind",
        "changed: NO",
        "layering: errors are listed in the log",
        "core::error",
        "uses core::Error (allowed)",
        "Compiling thiserror v2.0.0",
        "test result: ok. 3 passed; 0 failed; 0 ignored",
        "make[1]: Entering directory '/work'",
    ] {
        let result = parse_audit_script(&format!("deps: OK\n{line}\n")).unwrap();
        assert_eq!(result.findings, [], "{line}");
        assert_eq!(result.unrepresented, None, "{line}");
        assert_eq!(
            result.notes,
            [format!("line 2 states no result: {line:?}")],
            "{line}"
        );
    }
}

/// A line that states a failure in other words than `<name>: FAIL` is never only
/// a note, because a note changes no verdict.
///
/// Provenance: PLAT-2576
#[trace("FR-036-AC-10")]
#[test]
fn a_line_that_states_a_failure_in_its_own_words_is_a_finding() {
    for line in [
        "layering: failed because core imports cli",
        "layering: Error in 3 files",
        "layering: broken since core imports cli",
        "layering: 2 violations",
        "2 violations",
        "layering: 3 new boundary violations",
        "4 architecture rule violations found",
        "3 tests failing",
        "layering: 2 rules violated",
        "2 of 12 failed",
        "0 errors 3 failures",
        "2 not allowed violations",
        "3 allowed imports broken",
        "layering is NOT OK",
        "layering is not ok",
        "layering failed",
        "2 rules not ok",
        "FAILED",
        "layering: 3 violations (expected 0)",
        "layering: 3 violations (max 0)",
        "3 violations (allowed: at most 2)",
        "0 errors found 3 violations",
        "found 1 error",
        "1 rule failed",
        "1,000 errors",
        "5 checks, 1 FAILED",
        "12 passed, 0 errors, 3 failures",
        "Error count: 2",
        "FAILURES: 3",
        "errors=1",
        "bash: audits/x.sh: No such file or directory",
        "/bin/sh: 1: cargo-deny: not found",
        "audits/x.sh: line 3: jq: command not found",
        "audits/x.sh: line 9: syntax error near unexpected token `fi'",
        "fatal: not a git repository",
        "Segmentation fault (core dumped)",
        "deps: OK, but layering: failed because core imports cli",
        "deps: OK, layering: not ok",
        "deps: OK - 3 errors",
        "deps: OK - FAILED",
        "deps: OK error: cannot open the workspace",
    ] {
        let result = parse_audit_script(&format!("deps: OK\n{line}\n")).unwrap();
        assert_eq!(result.findings.len(), 1, "{line}");
        assert_eq!(result.findings[0].rule_id, "unclassified", "{line}");
        assert_eq!(result.findings[0].message.as_deref(), Some(line));
        assert_eq!(result.notes, [] as [&str; 0], "{line}");
    }
}

/// `not ok` is the opposite of the verdict `OK`, in any case.
///
/// Provenance: PLAT-2576
#[trace("FR-036-AC-10")]
#[test]
fn a_result_that_is_not_ok_is_a_rule_that_failed() {
    for verdict in ["NOT OK", "not ok", "Not Ok"] {
        let raw = format!("deps: OK\nlayering: {verdict} - core imports cli (FR-036-AC-6)\n");
        let result = parse_audit_script(&raw).unwrap();
        assert_eq!(result.rules_evaluated, Some(2), "{verdict}");
        assert_eq!(result.findings.len(), 1, "{verdict}");
        assert_eq!(result.findings[0].rule_id, "layering", "{verdict}");
        assert_eq!(
            result.findings[0].message.as_deref(),
            Some("core imports cli (FR-036-AC-6)"),
            "{verdict}"
        );
        assert!(result.findings[0].trace_ids.is_some(), "{verdict}");
    }
}

/// The name of a rule can hold a word for a failure. Only the text behind `OK`
/// can state one.
///
/// Provenance: PLAT-2576
#[trace("FR-036-AC-12")]
#[test]
fn a_rule_whose_name_speaks_of_failures_can_pass() {
    for line in ["error handling: OK", "2 broken inputs refused: OK"] {
        let result = parse_audit_script(line).unwrap();
        assert_eq!(result.findings, [], "{line}");
        assert_eq!(result.rules_evaluated, Some(1), "{line}");
    }
}

/// `OK` followed by more is not silently a pass.
#[trace("FR-036-AC-12")]
#[test]
fn a_passing_line_that_says_more_is_a_pass_with_a_note() {
    for line in ["deps: OK", "deps: OK.", "deps: OK \u{2014} 12 files (core)"] {
        let result = parse_audit_script(line).unwrap();
        assert_eq!(result.notes, [] as [&str; 0], "{line}");
    }
    for line in [
        "deps: OK - 0 FAILED",
        "deps: OK except core",
        "deps: OK (2 violations allowed)",
    ] {
        let result = parse_audit_script(line).unwrap();
        assert_eq!(result.findings, [], "{line}");
        assert_eq!(
            result.notes,
            [format!(
                "line 1 says more than that a rule passed: {line:?}"
            )],
            "{line}"
        );
    }
}

#[trace("FR-036-AC-12")]
#[test]
fn the_first_twenty_lines_are_shown_and_the_others_counted() {
    let long = "x".repeat(300);
    let raw = format!("deps: OK\n{long}\n{}", "noise\n".repeat(24));
    let notes = parse_audit_script(&raw).unwrap().notes;
    assert_eq!(notes.len(), 21);
    assert_eq!(
        notes[0],
        format!("line 2 states no result: \"{}\u{2026}\"", "x".repeat(200))
    );
    assert_eq!(
        notes[20],
        "further lines that are not read as a result, from line 22: 5"
    );
}

/// A line that can matter is shown however many lines stand before it.
///
/// Provenance: PLAT-2576
#[trace("FR-036-AC-12")]
#[test]
fn a_line_with_a_word_for_a_failure_is_always_shown() {
    let filler = "x".repeat(300);
    let raw = format!(
        "deps: OK\n{}see what failed in the log\n{filler} cannot continue\nnoise\n",
        "noise\n".repeat(30)
    );
    let result = parse_audit_script(&raw).unwrap();
    assert_eq!(result.findings, []);
    let notes = result.notes;
    assert_eq!(notes.len(), 23, "{notes:#?}");
    assert_eq!(
        notes[20],
        "line 32 states no result: \"see what failed in the log\""
    );
    assert!(
        notes[21].ends_with("x\u{2026}cannot continue\""),
        "{}",
        notes[21]
    );
    assert_eq!(
        notes[22],
        "further lines that are not read as a result, from line 22: 11"
    );
}

/// A progress line that the script writes over with a carriage return holds two
/// texts.
#[trace("FR-036-AC-10")]
#[test]
fn a_text_after_a_carriage_return_is_a_line_of_its_own() {
    let result = parse_audit_script("checking\rdeps: OK\r\nlayering: OK\rlayering: FAIL\r\n");
    let result = result.unwrap();
    assert_eq!(result.rules_evaluated, Some(3));
    assert_eq!(result.findings.len(), 1);
    assert_eq!(result.findings[0].rule_id, "layering");
}

/// `no` or `none` takes back a verdict of its own clause.
///
/// Provenance: PLAT-2576
#[trace("FR-036-AC-12")]
#[test]
fn a_failure_denied_in_the_same_clause_is_no_finding() {
    for line in [
        "No rules failed",
        "no rules FAILED",
        "None of the rules failed",
        "none of the 12 rules failed",
        "no layering rule failed",
        "no checks failed.",
        "No rules are broken",
    ] {
        let result = parse_audit_script(&format!("deps: OK\n{line}\n")).unwrap();
        assert_eq!(result.findings, [], "{line}");
        assert_eq!(
            result.notes,
            [format!("line 2 states no result: {line:?}")],
            "{line}"
        );
    }
}

/// A negation of another clause, or of another word, takes nothing back.
///
/// Provenance: PLAT-2576
#[trace("FR-036-AC-12")]
#[test]
fn a_failure_behind_a_negated_clause_is_a_finding() {
    for line in [
        "no cycles, layering failed",
        "layering: no baseline found, check failed",
        "not all rules passed, layering failed",
        "check no 3 failed",
        "no fewer than 3 tests failed",
        "no cache used 3 tests failed",
        "no baseline so layering failed",
        "found no baseline and layering failed",
    ] {
        let result = parse_audit_script(&format!("deps: OK\n{line}\n")).unwrap();
        assert_eq!(result.findings.len(), 1, "{line}");
        assert_eq!(result.findings[0].message.as_deref(), Some(line));
    }
}
