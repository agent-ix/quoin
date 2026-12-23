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

/// A word for a failure is no result by itself: only the whole line says
/// whether it means one, so the line is kept and nobody guesses.
#[trace("FR-036-AC-12")]
#[test]
fn a_line_that_states_no_result_is_kept_with_its_number_and_text() {
    for line in [
        "Error count: 0",
        "Errors: 0",
        "FAILURES: 0",
        "NO ERRORS",
        "layering: 2 violations",
        "2 violations",
        "5 checks, 1 FAILED",
        "Compiling thiserror v2.0.0",
        "test result: ok. 3 passed; 0 failed; 0 ignored",
        "a: failed hosts are listed",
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
