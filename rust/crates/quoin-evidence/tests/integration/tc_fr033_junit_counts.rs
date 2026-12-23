// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The counts a suite declares about itself (FR-033-AC-21).

#![allow(
    clippy::expect_used,
    clippy::panic,
    reason = "in a test, a panic IS the failure report"
)]

use ix_trace_rs::trace;
use quoin_evidence::adapters::parse_junit;

const PASSED: &str = "<testcase name='a'/>";
const FAILED: &str = "<testcase name='b'><failure/></testcase>";

fn suite(counts: &str, cases: &str) -> String {
    format!("<testsuite {counts}>{cases}</testsuite>")
}

#[trace("FR-033-AC-21")]
#[test]
fn a_count_higher_than_the_cases_show_is_refused_with_both_numbers() {
    let both = format!("{PASSED}{FAILED}");
    for (counts, numbers) in [
        ("tests='3'", "declares 3 tests but its cases show 2"),
        (
            "failures='2'",
            "declares 2 failures and errors but its cases show 1",
        ),
        (
            "failures='1' errors='1'",
            "declares 2 failures and errors but its cases show 1",
        ),
        ("skipped='1'", "declares 1 skipped but its cases show 0"),
        ("disabled='1'", "declares 1 disabled but its cases show 0"),
        ("tests='many'", "is not a number"),
    ] {
        match parse_junit(&suite(counts, &both)) {
            Ok(_) => panic!("{counts} was read"),
            Err(error) => assert!(error.to_string().contains(numbers), "{counts}: {error}"),
        }
    }
}

#[trace("FR-033-AC-21")]
#[test]
fn a_lower_count_is_recorded_with_a_warning() {
    let result = parse_junit(&suite(
        "tests='1' failures='0'",
        &format!("{PASSED}{FAILED}"),
    ))
    .expect("nothing is hidden");
    assert_eq!(result.entries.len(), 2);
    assert_eq!(
        result.warnings,
        [
            "junit: line 1, column 1: <testsuite> declares 1 tests but lists 2; every listed case \
             is recorded",
            "junit: line 1, column 1: <testsuite> declares 0 failures and errors but lists 1; \
             every listed case is recorded",
        ]
    );
}

#[trace("FR-033-AC-21")]
#[test]
fn the_ways_writers_count_are_read_without_a_warning() {
    // Direct children, a nested suite counting as one (Node).
    let direct = format!(
        "<testsuite tests='2' failures='0'>{PASSED}<testsuite tests='2' failures='1'>{PASSED}{FAILED}</testsuite></testsuite>"
    );
    // Everything below, and an empty suite counted as a test.
    let recursive = format!(
        "<testsuites tests='3' failures='1'><testsuite tests='2' failures='1'>{PASSED}{FAILED}</testsuite><testsuite/></testsuites>"
    );
    // No counts at all, and empty ones.
    let none =
        format!("<testsuites><testsuite tests='' failures=''>{PASSED}</testsuite></testsuites>");
    for xml in [direct, recursive, none] {
        let result = parse_junit(&xml).expect("the report reads");
        assert_eq!(result.warnings, Vec::<String>::new(), "{xml}");
    }
    for fixture in [
        include_str!("../fixtures/junit/node.xml"),
        include_str!("../fixtures/junit/pytest.xml"),
        include_str!("../fixtures/junit/nextest.xml"),
        include_str!("../fixtures/junit/gotestsum.xml"),
        include_str!("../fixtures/junit/googletest.xml"),
        include_str!("../fixtures/junit/surefire.xml"),
    ] {
        let result = parse_junit(fixture).expect("the report reads");
        assert_eq!(result.warnings, Vec::<String>::new(), "{fixture}");
    }
}
