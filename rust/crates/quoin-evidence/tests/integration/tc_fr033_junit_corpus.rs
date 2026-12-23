// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! For a report of each runner, the stored entries are its cases, one for one
//! (FR-033-AC-18, AC-20). `tests/fixtures/junit/README.md` states the origin of
//! each report and which are written by hand.

#![allow(
    clippy::expect_used,
    reason = "in a test, a panic IS the failure report"
)]

use ix_trace_rs::trace;
use quoin_evidence::Outcome;
use quoin_evidence::Outcome::{Error, Fail, Pass, Skip};
use quoin_evidence::adapters::parse_junit_for_tool;

fn check(report: &str, tool: &str, expected: &[(&str, Outcome)]) {
    let stored: Vec<(String, Outcome)> = parse_junit_for_tool(report, tool)
        .expect("the report reads")
        .entries
        .into_iter()
        .map(|entry| (entry.symbol.to_string(), entry.outcome))
        .collect();
    let expected: Vec<(String, Outcome)> = expected
        .iter()
        .map(|(symbol, outcome)| ((*symbol).to_owned(), *outcome))
        .collect();
    assert_eq!(stored, expected);
}

#[trace("FR-033-AC-18")]
#[test]
fn node() {
    check(
        include_str!("../fixtures/junit/node.xml"),
        "node 22.22.1",
        &[
            ("test::panel stops", Pass),
            ("test::panel stops when speed > 3", Fail),
            // Node escapes a double quote twice.
            ("test::panel names &quot;a&quot; & <b>", Pass),
            ("test::panel waits for the rig", Skip),
            ("test::panel logs", Fail),
            ("test::holds", Pass),
            ("test::releases < 2 s", Fail),
            ("test::holds cold", Skip),
            // Node writes an empty `describe` as a case.
            ("test::empty", Pass),
            ("test::sounds", Pass),
        ],
    );
}

#[trace("FR-033-AC-18", "FR-033-AC-16")]
#[test]
fn pytest() {
    check(
        include_str!("../fixtures/junit/pytest.xml"),
        "pytest 9.2.0",
        &[
            ("test_stops", Pass),
            ("test_speed", Fail),
            ("test_speed", Pass),
            ("test_speed", Pass),
            ("test_speed", Pass),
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
    );
}

#[trace("FR-033-AC-18")]
#[test]
fn nextest() {
    check(
        include_str!("../fixtures/junit/nextest.xml"),
        "cargo-nextest 0.9.100",
        &[
            ("panel::tests::stops", Pass),
            ("panel::tests::flaky", Pass),
            ("panel::tests::generic<u8>", Pass),
            ("panel::brake::releases", Fail),
        ],
    );
}

#[trace("FR-033-AC-18")]
#[test]
fn gotestsum() {
    check(
        include_str!("../fixtures/junit/gotestsum.xml"),
        "gotestsum 1.12.0",
        &[
            ("example::com/panel::TestStops", Pass),
            ("example::com/panel::TestSpeed", Fail),
            ("example::com/panel::TestSpeed/above_>_3", Pass),
            ("example::com/panel::TestRig", Skip),
        ],
    );
}

#[trace("FR-033-AC-18", "FR-033-AC-20")]
#[test]
fn googletest() {
    check(
        include_str!("../fixtures/junit/googletest.xml"),
        "googletest 1.15.2",
        &[
            ("Panel::Stops", Pass),
            ("Panel::Speed", Fail),
            ("Panel::Rig", Skip),
            ("Panel::DISABLED_Brake", Skip),
        ],
    );
}

#[trace("FR-033-AC-18", "FR-033-AC-20")]
#[test]
fn surefire() {
    check(
        include_str!("../fixtures/junit/surefire.xml"),
        "surefire 3.5",
        &[
            ("com::example::PanelTest::stops", Pass),
            ("com::example::PanelTest::speed(int)[1] > 3", Fail),
            ("com::example::PanelTest::brake", Pass),
            ("com::example::PanelTest::rig", Skip),
            ("com::example::PanelTest::horn", Error),
        ],
    );
}
