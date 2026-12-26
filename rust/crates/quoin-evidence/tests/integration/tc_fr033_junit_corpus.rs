// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! For a report of each runner, the stored entries are its cases, one for one
//! (FR-033-AC-18, AC-20, AC-21). `tests/fixtures/junit/README.md` states the origin of
//! each report and which are written by hand.

#![allow(
    clippy::expect_used,
    reason = "in a test, a panic IS the failure report"
)]

use ix_trace_rs::trace;
use quoin_evidence::Outcome;
use quoin_evidence::Outcome::{Error, Fail, Pass, Skip};
use quoin_evidence::adapters::parse_junit_for_tool;

/// The entries are the cases, in any order, and no count is worth a warning.
fn check(report: &str, tool: &str, expected: &[(&str, Outcome)]) {
    check_with_warnings(report, tool, expected, &[]);
}

/// As [`check`], with a part of each warning that is expected.
fn check_with_warnings(report: &str, tool: &str, expected: &[(&str, Outcome)], warnings: &[&str]) {
    let result = parse_junit_for_tool(report, tool).expect("the report reads");
    let mut stored: Vec<String> = result
        .entries
        .into_iter()
        .map(|entry| format!("{} {:?}", entry.symbol, entry.outcome))
        .collect();
    let mut expected: Vec<String> = expected
        .iter()
        .map(|(symbol, outcome)| format!("{symbol} {outcome:?}"))
        .collect();
    stored.sort();
    expected.sort();
    assert_eq!(stored, expected);
    assert_eq!(
        result.warnings.len(),
        warnings.len(),
        "{:?}",
        result.warnings
    );
    for (warning, part) in result.warnings.iter().zip(warnings) {
        assert!(warning.contains(part), "{part}: {warning}");
    }
}

#[trace("FR-033-AC-18", "FR-033-AC-43")]
#[test]
fn node() {
    check(
        include_str!("../fixtures/junit/node.xml"),
        "node 22.22.1",
        &[
            ("panel stops", Pass),
            ("panel stops when speed > 3", Fail),
            // Node escapes a double quote twice.
            ("panel names &quot;a&quot; & <b>", Pass),
            ("panel waits for the rig", Skip),
            ("panel logs", Fail),
            ("holds", Pass),
            ("releases < 2 s", Fail),
            ("holds cold", Skip),
            // Node writes an empty `describe` as a case.
            ("empty", Pass),
            ("sounds", Pass),
        ],
    );
}

#[trace("FR-033-AC-18", "FR-033-AC-16")]
#[test]
fn pytest() {
    check_with_warnings(
        include_str!("../fixtures/junit/pytest.xml"),
        "pytest 9.2.0",
        &[
            ("test_stops", Pass),
            ("test_speed", Fail),
            ("test_speed", Skip),
            ("test_speed", Skip),
            ("test_speed", Skip),
            ("TestBrake.test_holds", Pass),
            ("TestBrake.test_releases", Fail),
            ("test_rig", Skip),
            ("test_known", Skip),
            ("test_needs_power", Error),
            ("test_then_stuck", Error),
            // A failure and a teardown error are two cases.
            ("test_fails_then_stuck", Fail),
            ("test_fails_then_stuck", Error),
        ],
        &["did not pass: 3"],
    );
}

/// pytest counts a teardown error as a further test.
#[trace("FR-033-AC-18", "FR-033-AC-16", "FR-033-AC-21")]
#[test]
fn pytest_7_and_8_count_a_teardown_error_twice() {
    for (tool, report) in [
        (
            "pytest 7.4.4",
            include_str!("../fixtures/junit/pytest-7.xml"),
        ),
        (
            "pytest 8.3.2",
            include_str!("../fixtures/junit/pytest-8.xml"),
        ),
    ] {
        check_with_warnings(
            report,
            tool,
            &[
                ("test_stops", Pass),
                ("test_speed", Fail),
                ("test_speed", Skip),
                ("test_rig", Skip),
                ("test_then_stuck", Error),
                ("TestLamps.test_all_on", Pass),
                ("TestLamps.test_two_off", Fail),
            ],
            &["declares 8 tests but its cases show 7", "did not pass: 1"],
        );
    }
}

/// pytest 9 also counts every subtest, but writes one case.
#[trace("FR-033-AC-18", "FR-033-AC-16", "FR-033-AC-21")]
#[test]
fn pytest_9_counts_subtests() {
    check_with_warnings(
        include_str!("../fixtures/junit/pytest-9.xml"),
        "pytest 9.2.0",
        &[
            ("test_stops", Pass),
            ("test_speed", Fail),
            ("test_speed", Skip),
            ("test_rig", Skip),
            ("test_then_stuck", Error),
            ("TestLamps.test_all_on", Pass),
            ("TestLamps.test_two_off", Fail),
            ("test_every_speed", Pass),
            ("test_one_speed", Fail),
        ],
        &["declares 23 tests but its cases show 9", "did not pass: 1"],
    );
}

#[trace("FR-033-AC-18")]
#[test]
fn unittest_writes_a_case_for_each_failed_subtest() {
    check(
        include_str!("../fixtures/junit/unittest.xml"),
        "unittest-xml-reporting 4.0.0",
        &[
            ("test_lamps::TestLamps::test_all_on", Pass),
            ("test_lamps::TestLamps::test_two_off (lamp=1)", Fail),
            ("test_lamps::TestLamps::test_two_off (lamp=2)", Fail),
            ("test_lamps::TestLamps::test_errors", Error),
            ("test_lamps::TestLamps::test_rig", Skip),
        ],
    );
}

#[trace("FR-033-AC-18", "FR-033-AC-20")]
#[test]
fn behave() {
    check(
        include_str!("../fixtures/junit/behave.xml"),
        "behave 1.3.3",
        &[
            ("panel::Panel::stops", Pass),
            ("panel::Panel::speed > 3", Fail),
            ("panel::Panel::rig", Skip),
            ("panel::Panel::horn", Error),
        ],
    );
}

#[trace("FR-033-AC-18", "FR-033-AC-20")]
#[test]
fn ctest() {
    check(
        include_str!("../fixtures/junit/ctest.xml"),
        "ctest 4.5.1",
        &[
            ("stops", Pass),
            ("speed", Fail),
            // Only its `status` says that a disabled test did not run.
            ("brake", Skip),
            ("rig", Skip),
        ],
    );
}

#[trace("FR-033-AC-18", "FR-120-AC-6")]
#[test]
fn nextest() {
    check(
        include_str!("../fixtures/junit/nextest.xml"),
        "cargo-nextest 0.9",
        &[
            ("panel::tests::stops", Pass),
            ("panel::tests::flaky", Pass),
            // nextest does not write the ignored test.
            ("panel::tests::speed", Fail),
        ],
    );
}

#[trace("FR-033-AC-18", "FR-033-AC-39")]
#[test]
fn gotestsum() {
    check_with_warnings(
        include_str!("../fixtures/junit/gotestsum.xml"),
        "gotestsum 1.13.0",
        &[
            ("TestStops", Pass),
            ("TestSpeed", Fail),
            ("TestSpeed", Skip),
            ("TestSpeed", Fail),
            ("TestRig", Skip),
        ],
        &["did not pass: 1"],
    );
}

#[trace("FR-033-AC-39", "FR-033-AC-16")]
#[test]
fn another_tool_keeps_the_import_path_and_subtest_of_a_go_case() {
    let report = include_str!("../fixtures/junit/gotestsum.xml");
    check(
        report,
        "junit",
        &[
            ("example::com/panel::TestStops", Pass),
            ("example::com/panel::TestSpeed", Fail),
            ("example::com/panel::TestSpeed/above_>_3", Pass),
            ("example::com/panel::TestSpeed/below_<_1", Fail),
            ("example::com/panel::TestRig", Skip),
        ],
    );
    let result = quoin_evidence::adapters::parse_junit_for_tool(report, "GoTestSum 1.13.0")
        .expect("the report is read");
    assert!(result.entries.iter().all(|entry| entry.path.is_none()));
}

/// Under `node`, only the `classname` `test` of its reporter is dropped.
#[trace("FR-033-AC-43")]
#[test]
fn a_node_case_of_another_class_keeps_its_class() {
    check(
        r#"<testsuites>
<testcase name="stops" classname="test"/>
<testcase name="stops" classname="Pump"/>
</testsuites>"#,
        "node 24.15.0",
        &[("stops", Pass), ("Pump::stops", Pass)],
    );
}

/// gotestsum counts what `go` writes to stderr as errors of the root.
#[trace("FR-033-AC-18", "FR-033-AC-21")]
#[test]
fn gotestsum_counts_messages_of_go_as_errors() {
    check_with_warnings(
        include_str!("../fixtures/junit/gotestsum-no-packages.xml"),
        "gotestsum 1.13.0",
        &[("TestA", Pass)],
        &["<testsuites> declares 1 error and failures=\"0\", but no suite below it declares one"],
    );
    check_with_warnings(
        include_str!("../fixtures/junit/gotestsum-compiler-warning.xml"),
        "gotestsum 1.13.0",
        &[
            ("TestSpeed", Skip),
            ("TestTwo", Pass),
            ("TestSpeed", Skip),
            ("TestSpeed", Skip),
        ],
        &[
            "<testsuites> declares 3 errors and failures=\"0\", but no suite below it declares one",
            "did not pass: 2",
        ],
    );
}

/// Jest writes `test.todo("brakes")` as a passing case; only the count of tests
/// tells.
#[trace("FR-033-AC-18", "FR-033-AC-21")]
#[test]
fn jest() {
    let hint = "declares 2 tests but lists 3; every listed case is recorded, but one recorded as \
                passed may not have run";
    check_with_warnings(
        include_str!("../fixtures/junit/jest.xml"),
        "jest 30.5.2",
        &[("stops", Pass), ("brakes", Pass), ("rig", Skip)],
        &[hint, hint],
    );
}

/// doctest counts assertions.
#[trace("FR-033-AC-18", "FR-033-AC-21")]
#[test]
fn doctest() {
    check_with_warnings(
        include_str!("../fixtures/junit/doctest.xml"),
        "doctest 2.5.0",
        &[("d::cpp::panel stops", Pass), ("d::cpp::panel > 3", Pass)],
        &["declares 4 tests but its cases show 2"],
    );
    check_with_warnings(
        include_str!("../fixtures/junit/doctest-marks.xml"),
        "doctest 2.5.0",
        &[
            ("d2::cpp::should fail but did not", Error),
            ("d2::cpp::may fail", Fail),
            ("d2::cpp::slow", Error),
            ("d2::cpp::ok", Pass),
        ],
        &["declares 3 tests but lists 4"],
    );
}

#[trace("FR-033-AC-18", "FR-033-AC-20")]
#[test]
fn googletest() {
    let report = include_str!("../fixtures/junit/googletest.xml");
    check(
        report,
        "googletest 1.17.0",
        &[
            ("Panel::Stops", Pass),
            ("Panel::Speed", Fail),
            ("Panel::Rig", Skip),
            ("Panel::DISABLED_Brake", Skip),
            ("All/Lamp::IsOn/0", Pass),
            ("All/Lamp::IsOn/1", Pass),
        ],
    );
    let traced: Vec<_> = parse_junit_for_tool(report, "googletest 1.17.0")
        .expect("the report reads")
        .entries
        .into_iter()
        .filter_map(|entry| Some((entry.symbol.to_string(), entry.trace_ids?)))
        .collect();
    assert_eq!(
        traced,
        [("Panel::Stops".to_owned(), vec!["FR-001-AC-1".to_owned()])]
    );
}

/// The forms of `TEST_F`, `TEST_P` and typed tests. A passed instance of a test with a
/// skipped or failed instance is not recorded as passed.
#[trace("FR-033-AC-18", "FR-033-AC-44")]
#[test]
fn googletest_instances() {
    check_with_warnings(
        include_str!("../fixtures/junit/googletest-instances.xml"),
        "googletest 1.17.0",
        &[
            ("Panel::Stops", Pass),
            ("Press::Holds", Pass),
            ("Press::DISABLED_Brakes", Skip),
            ("Meter/0::Reads", Pass),
            ("Meter/0::Zeroes", Skip),
            ("Meter/1::Reads", Pass),
            ("Meter/1::Zeroes", Skip),
            ("Big/Valve/0::Opens", Pass),
            ("Big/Valve/1::Opens", Pass),
            ("All/Lamp::IsOn/0", Pass),
            ("All/Lamp::IsOn/1", Pass),
            ("All/Lamp::IsDim/0", Skip),
            ("All/Lamp::IsDim/1", Skip),
            ("All/Lamp::IsRed/0", Skip),
            ("All/Lamp::IsRed/1", Fail),
            ("Lamp::IsOn/0", Pass),
            ("Lamp::IsDim/0", Skip),
            ("Lamp::IsRed/0", Fail),
        ],
        &[
            "passed cases recorded as skipped, because another case of the same test did not pass: 4",
        ],
    );
}

/// `GoogleTest` writes a failure in a global environment as a case with no name.
#[trace("FR-033-AC-20")]
#[test]
fn googletest_failure_outside_a_test() {
    let refusal = parse_junit_for_tool(
        include_str!("../fixtures/junit/googletest-outside-a-test.xml"),
        "googletest 1.17.0",
    )
    .expect_err("no entry could name the failure")
    .to_string();
    assert!(
        refusal.contains("a failed <testcase> with no classname and no name"),
        "{refusal}"
    );
}

#[trace("FR-033-AC-18", "FR-033-AC-20", "FR-120-AC-6")]
#[test]
fn surefire() {
    check(
        include_str!("../fixtures/junit/surefire.xml"),
        "surefire 3.5.6",
        &[
            ("com::example::PanelTest::stops", Pass),
            ("com::example::PanelTest::speed", Fail),
            ("com::example::PanelTest::brake", Pass),
            ("com::example::PanelTest::rig", Skip),
            ("com::example::PanelTest::horn", Error),
        ],
    );
}
