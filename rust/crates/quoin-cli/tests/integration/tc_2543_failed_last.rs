// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! A test that failed last keeps its criterion from healthy until it passes or is gone
//! from the source (FR-032-AC-24, AC-60, AC-61).

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use std::fs;

use ix_trace_rs::trace;
use serde_json::{Value, json};

use crate::tc_2512_recorded_failures::Fixture;

const WORKS: &str = "#[trace(\"FR-001-AC-1\")]\n#[test]\nfn works() {}\n";
const OTHER: &str = "#[trace(\"FR-001-AC-1\")]\n#[test]\nfn other() {}\n";

/// Record `suite` at `second`, each result naming the criterion.
pub(super) fn record(fixture: &Fixture, suite: &str, second: u32, results: &[(&str, &str)]) {
    let entries: Vec<Value> = results
        .iter()
        .map(|(symbol, outcome)| {
            json!({"symbol": symbol, "outcome": outcome, "traceIds": ["FR-001-AC-1"]})
        })
        .collect();
    let results = json!({ "entries": entries }).to_string();
    fixture.record(suite, second, ["entries", "t 1.0.0"], &results, &[]);
    fixture.quoin(&["evidence", "inspect-mocks", "--suite", suite]);
}

pub(super) fn source(fixture: &Fixture, text: &str) {
    fs::write(fixture.repo.path().join("tests/a.rs"), text).unwrap();
}

/// `works` passed and `other` failed, both of the criterion.
fn one_failed(other: &str) -> Fixture {
    let fixture = Fixture::new();
    source(&fixture, &format!("{WORKS}{OTHER}"));
    record(
        &fixture,
        "SUITE-1",
        1,
        &[("works", "pass"), (other, "fail")],
    );
    fixture
}

fn assert_not_healthy(fixture: &Fixture) {
    let (text, strict) = fixture.text();
    assert_eq!(strict, Some(1), "{text}");
    assert!(text.contains("stale-evidence"), "{text}");
    assert_eq!(fixture.json()["healthy"], json!([]), "{text}");
}

fn assert_healthy(fixture: &Fixture) -> String {
    let (text, strict) = fixture.text();
    assert_eq!(strict, Some(0), "{text}");
    assert_eq!(fixture.json()["healthy"], json!(["FR-001-AC-1"]), "{text}");
    text
}

#[trace("FR-032-AC-24", "FR-032-AC-60")]
#[test]
fn a_second_test_that_failed_last_fails_strict_until_it_passes() {
    let fixture = one_failed("other");
    assert_not_healthy(&fixture);
    let matrix = fixture.quoin(&["matrix", "--module", "."]);
    let matrix = String::from_utf8(matrix.stdout).unwrap();
    assert!(matrix.contains("stale"), "{matrix}");

    record(
        &fixture,
        "SUITE-1",
        2,
        &[("works", "pass"), ("other", "pass")],
    );
    let text = assert_healthy(&fixture);
    assert!(!text.contains("Recorded failures"), "{text}");
}

#[trace("FR-032-AC-61", "FR-032-AC-27", "FR-030-AC-68")]
#[test]
fn a_failed_test_that_is_gone_from_the_source_is_listed_and_has_no_effect() {
    let renamed = "#[trace(\"FR-001-AC-1\")]\n#[test]\nfn renamed() {}\n";
    for now in [WORKS.to_owned(), format!("{WORKS}{renamed}")] {
        let fixture = one_failed("other");
        let run = fixture
            .repo
            .path()
            .join("spec/evidence/runs/SUITE-1/2026-12-22T00~3A00~3A01Z.json");
        let stored: Value = serde_json::from_slice(&fs::read(run).unwrap()).unwrap();
        assert_eq!(
            stored["entries"][1]["foundInSource"],
            json!(["FR-001-AC-1"]),
            "{stored}"
        );

        source(&fixture, &now);
        let text = assert_healthy(&fixture);
        assert!(text.contains("(no longer in the source)"), "{text}");
    }
}

#[trace("FR-032-AC-61")]
#[test]
fn a_failed_result_that_named_no_test_of_the_source_is_never_taken_for_gone() {
    let fixture = one_failed("other[case-1]");
    source(&fixture, WORKS);
    assert_not_healthy(&fixture);
}

#[trace("FR-032-AC-61")]
#[test]
fn a_failed_test_in_a_file_that_cannot_be_read_still_counts() {
    let fixture = one_failed("other");
    fs::write(
        fixture.repo.path().join("tests/a.rs"),
        [WORKS.as_bytes(), OTHER.as_bytes(), b"// \xff\xfe\n"].concat(),
    )
    .unwrap();
    let (text, strict) = fixture.text();
    assert_eq!(strict, Some(1), "{text}");
    assert!(!text.contains("(no longer in the source)"), "{text}");
}
