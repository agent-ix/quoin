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

/// The refusal of a report whose declared failure no case shows.
fn assert_failure_without_a_case(xml: &str, declares: &str) {
    match parse_junit(xml) {
        Ok(_) => panic!("read: {xml}"),
        Err(error) => {
            let message = error.to_string();
            let expected = format!("{declares} but no case below it shows a failure or an error");
            assert!(message.contains(&expected), "{message}\n{xml}");
        }
    }
}

fn warnings(xml: &str) -> Vec<String> {
    parse_junit(xml)
        .unwrap_or_else(|error| panic!("{error}\n{xml}"))
        .warnings
}

#[trace("FR-033-AC-21")]
#[test]
fn a_declared_failure_that_no_case_shows_is_refused() {
    let skipped = "<testcase name='s'><skipped/></testcase>";
    for (counts, declares) in [
        ("failures='1'", "<testsuite> declares 1 failure"),
        ("tests='2' errors='3'", "<testsuite> declares 3 errors"),
        (
            "failures='2' errors='1'",
            "<testsuite> declares 2 failures and 1 error",
        ),
        (
            "failures='many'",
            "<testsuite> declares failures=\"many\", which is not a whole number,",
        ),
        (
            "errors='-1'",
            "<testsuite> declares errors=\"-1\", which is not a whole number,",
        ),
    ] {
        assert_failure_without_a_case(&suite(counts, &format!("{PASSED}{skipped}")), declares);
        // A suite with no case at all: the tests did not start.
        assert_failure_without_a_case(
            &format!("<testsuites>{}{PASSED}</testsuites>", suite(counts, "")),
            declares,
        );
    }
}

#[trace("FR-033-AC-21")]
#[test]
fn each_suite_answers_for_the_failure_it_declares() {
    let quiet = suite("tests='1' failures='0'", PASSED);
    let failing = suite("tests='1' failures='1'", FAILED);
    let lost = suite("tests='1' failures='1'", PASSED);

    // Only the totals of the root state the failure.
    assert_failure_without_a_case(
        &format!("<testsuites tests='1' failures='1'>{quiet}</testsuites>"),
        "<testsuites> declares 1 failure",
    );
    // Only a nested suite states it, and the suites around it do not.
    assert_failure_without_a_case(
        &format!("<testsuites><testsuite failures='0'>{quiet}{lost}</testsuite></testsuites>"),
        "<testsuite> declares 1 failure",
    );
    // A failure beside it explains nothing, in either order.
    for mixed in [format!("{failing}{lost}"), format!("{lost}{failing}")] {
        assert_failure_without_a_case(
            &format!("<testsuites failures='2'>{mixed}</testsuites>"),
            "<testsuite> declares 1 failure",
        );
    }
    // A failure below does, at any depth.
    let deep = format!(
        "<testsuites failures='1'><testsuite failures='1'>{PASSED}{failing}</testsuite></testsuites>"
    );
    assert_eq!(warnings(&deep), Vec::<String>::new());
}

#[trace("FR-033-AC-21")]
#[test]
fn a_flaky_or_repeated_attempt_shows_the_failure_a_suite_declares() {
    for attempt in ["flakyFailure", "flakyError", "rerunFailure", "rerunError"] {
        // Gradle with merged reruns counts every attempt.
        let xml = suite(
            "tests='1' failures='1'",
            &format!("<testcase name='a'><{attempt}/></testcase>"),
        );
        assert_eq!(warnings(&xml), Vec::<String>::new(), "{attempt}");
    }
    // So does an outcome that only a word states.
    let xml = suite("failures='1'", "<testcase name='a' status='failed'/>");
    assert_eq!(warnings(&xml), Vec::<String>::new());
}

#[trace("FR-033-AC-21")]
#[test]
fn any_other_higher_count_is_recorded_with_a_warning() {
    let both = format!("{PASSED}{FAILED}");
    for (counts, notice) in [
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
        (
            "tests='1,000'",
            "declares tests=\"1,000\", which is not a whole number",
        ),
        (
            "failures='many'",
            "declares failures=\"many\", which is not a whole number",
        ),
    ] {
        let result = parse_junit(&suite(counts, &both)).expect("a count hides no listed case");
        assert_eq!(result.entries.len(), 2, "{counts}");
        let [warning] = result.warnings.as_slice() else {
            panic!("{counts}: {:?}", result.warnings);
        };
        assert!(
            warning.starts_with("junit: line 1, column 1: <testsuite> "),
            "{warning}"
        );
        assert!(warning.contains(notice), "{counts}: {warning}");
        assert!(
            warning.ends_with("very listed case is recorded"),
            "{warning}"
        );
    }
}

#[trace("FR-033-AC-21")]
#[test]
fn errors_that_only_the_root_declares_are_recorded_with_a_warning() {
    let quiet = suite("tests='1' failures='0'", PASSED);
    let root = |counts: &str, inside: &str| format!("<testsuites {counts}>{inside}</testsuites>");
    let result = parse_junit(&root("tests='1' failures='0' errors='1'", &quiet))
        .expect("no suite and no case failed");
    assert_eq!(result.entries.len(), 1);
    assert_eq!(
        result.warnings,
        [
            "junit: line 1, column 1: <testsuites> declares 1 error and failures=\"0\", but no suite \
             below it declares one and no case shows one; gotestsum counts there the lines that \
             `go` writes to stderr. Every listed case is recorded"
        ]
    );

    // Everything else that states an error stays refused.
    for (xml, declares) in [
        // The root does not say that nothing failed.
        (root("errors='1'", &quiet), "<testsuites> declares 1 error"),
        (
            root("failures='1' errors='1'", &quiet),
            "<testsuites> declares 1 failure and 1 error",
        ),
        (
            root("failures='0' errors='x'", &quiet),
            "<testsuites> declares errors=\"x\", which is not a whole number,",
        ),
        // A case stands outside every suite below.
        (
            root("failures='0' errors='1'", &format!("{quiet}{PASSED}")),
            "<testsuites> declares 1 error",
        ),
        // A suite states it too, or states it alone.
        (
            root(
                "failures='0' errors='1'",
                &suite("failures='0' errors='1'", PASSED),
            ),
            "<testsuite> declares 1 error",
        ),
        (
            suite("failures='0' errors='1'", &quiet),
            "<testsuite> declares 1 error",
        ),
        // Not the root.
        (
            root("", &root("failures='0' errors='1'", &quiet)),
            "<testsuites> declares 1 error",
        ),
    ] {
        assert_failure_without_a_case(&xml, declares);
    }
}

#[trace("FR-033-AC-21")]
#[test]
fn a_case_without_a_verdict_is_expected_among_the_cases_that_did_not_run() {
    let warned = "<testcase name='w'><warning/></testcase>";
    // PHPUnit 8 and 9 count it under `warnings` and not under `skipped`.
    let phpunit = suite("tests='1' warnings='1' failures='0' skipped='0'", warned);
    assert_eq!(warnings(&phpunit), Vec::<String>::new());
    for (counts, notice) in [
        (
            "skipped='0'",
            "declares 0 skipped and disabled but lists 2; every listed case is recorded",
        ),
        (
            "warnings='1' skipped='0'",
            "declares 1 skipped, disabled and warnings but lists 2; every listed case is recorded",
        ),
    ] {
        assert_eq!(
            warnings(&suite(counts, &warned.repeat(2))),
            [format!("junit: line 1, column 1: <testsuite> {notice}")]
        );
    }
}

#[trace("FR-033-AC-20", "FR-033-AC-21")]
#[test]
fn a_doubtful_pass_is_listed_first_and_no_other_warning_hides_it() {
    let doubtful = "<testcase name='t' state='failed'/>";
    let nameless = suite("", "<testcase/>").repeat(11);
    let counts = suite("tests='5'", PASSED).repeat(11);
    let listed = warnings(&format!(
        "<testsuites>{counts}{nameless}{}</testsuites>",
        suite("", doubtful)
    ));
    // One doubtful pass, then ten and a closing line of each other kind.
    assert_eq!(listed.len(), 1 + 11 + 11, "{listed:?}");
    let first = listed.first().map(String::as_str).unwrap_or_default();
    assert!(
        first.contains("the case \"t\" is recorded as passed"),
        "{first}"
    );
    assert_eq!(
        listed.get(11).map(String::as_str),
        Some("junit: further cases without a test name, not listed: 1")
    );
    assert_eq!(
        listed.last().map(String::as_str),
        Some("junit: further warnings about counts, not listed: 1")
    );

    let many = suite("", &doubtful.repeat(13));
    assert_eq!(
        warnings(&many).last().map(String::as_str),
        Some("junit: further cases recorded as passed that may not have passed, not listed: 3")
    );
}

#[trace("FR-033-AC-21")]
#[test]
fn only_the_first_warnings_are_listed() {
    let xml = format!(
        "<testsuites>{}</testsuites>",
        suite("tests='5'", PASSED).repeat(25)
    );
    let warnings = warnings(&xml);
    assert_eq!(warnings.len(), 11);
    assert_eq!(
        warnings.last().map(String::as_str),
        Some("junit: further warnings about counts, not listed: 15")
    );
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
             is recorded, but one recorded as passed may not have run: Jest lists `test.todo` as \
             a passing case and does not count it",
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
    // One case with a failure and an error, and one skipped three times (pytest).
    let marks = "<testsuite tests='2' failures='1' errors='1' skipped='3'><testcase name='a'><failure/><error/></testcase><testcase name='b'><skipped/><skipped/><skipped/></testcase></testsuite>".to_owned();
    // A disabled case counted as skipped too, and not.
    let disabled = "<testsuites><testsuite tests='1' skipped='1' disabled='1'><testcase name='a' status='disabled'/></testsuite><testsuite tests='1' skipped='0' disabled='1'><testcase name='a' status='disabled'/></testsuite></testsuites>".to_owned();
    // No counts at all, and empty ones.
    let none =
        format!("<testsuites><testsuite tests='' failures=''>{PASSED}</testsuite></testsuites>");
    for xml in [direct, recursive, marks, disabled, none] {
        let result = parse_junit(&xml).expect("the report reads");
        assert_eq!(result.warnings, Vec::<String>::new(), "{xml}");
    }
}
