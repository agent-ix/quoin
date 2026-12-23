// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! FR-060-AC-29 and AC-30: the summary of a report gives no all-clear while the
//! operational section reports an outage or withholds a claim.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

use ix_trace_rs::trace;
use quoin_measurement::operational::integrity::CheckedOperationalRecord;
use quoin_measurement::report::build_measurement_report_from;
use quoin_measurement::{
    DiskMeasurement, IntakeOrder, MeasurementReport, MemoryMeasurement, build_measurement_report,
    build_portfolio_report, render_measurement_report, render_measurement_report_with_operational,
    render_portfolio_report,
};
use serde_json::{Value, json};

use crate::tc_2607_raw_evidence_integrity::{CHANGED, PATH, RAW, RAW_SHA256, monitoring, write};
use crate::tc_2893_dated_claims::{MORNING, NOON, drilled, observed, raw_path, store_of, with};

/// A record that declares no gap of its own.
fn settled(mut record: Value) -> Value {
    record["gaps"] = json!([]);
    record
}

fn report(workspace: &tempfile::TempDir) -> MeasurementReport {
    let root = workspace.path();
    build_measurement_report(&DiskMeasurement::new(root), root, &IntakeOrder::none())
        .expect("the report builds")
}

/// The attention items of the Markdown report, after checking that a caller
/// that renders the operational section itself gets the same ones.
fn attention(report: &MeasurementReport) -> Vec<String> {
    let own = render_measurement_report(report).expect("the Markdown renders");
    let callers = render_measurement_report_with_operational(report, |_| String::new())
        .expect("the Markdown renders");
    let [own, callers]: [Vec<String>; 2] = [own, callers].map(|human| {
        let (_, rest) = human.split_once("## Attention\n\n").expect("the section");
        let section = rest.split("\n\n").next().expect("the items");
        section.trim_end().lines().map(str::to_owned).collect()
    });
    assert_eq!(own, callers);
    own
}

/// The item about `record` of sensor-1 in production.
fn item(record: &str, counts: &str) -> String {
    format!(
        "- monitoring control sensor-watch for subject sensor-1 (service plant-service, \
         environment production): record {record} has {counts}; see \"Operational evidence\"."
    )
}

/// The control: each current record makes its claim, and nothing is open. The
/// outage of the morning is history.
#[trace("FR-060-AC-29")]
#[test]
fn a_report_without_open_operational_items_says_so() {
    let workspace = store_of(&[
        settled(observed("a-outage", "unavailable", MORNING)),
        settled(observed("b-watch", "available", NOON)),
        settled(drilled("c-drill", "succeeded", NOON)),
    ]);
    let report = report(&workspace);
    assert_eq!(report.operational[1].claims.len(), 1);
    assert_eq!(attention(&report), ["No factual attention items."]);
}

#[trace("FR-060-AC-29", "FR-044-AC-4")]
#[test]
fn changed_or_deleted_raw_evidence_is_an_attention_item() {
    let workspace = store_of(&[settled(observed("watch", "available", NOON))]);
    let expected = [item("watch", "0 items of counterevidence and 2 gaps")];
    write(workspace.path(), &raw_path("watch"), CHANGED);
    assert_eq!(attention(&report(&workspace)), expected);

    let store = workspace.path().join("spec/evidence");
    std::fs::remove_file(store.join(raw_path("watch"))).unwrap();
    assert_eq!(attention(&report(&workspace)), expected);
}

#[trace("FR-060-AC-29", "FR-044-AC-4")]
#[test]
fn an_outage_an_unknown_state_and_a_failed_exercise_are_attention_items() {
    let counter = "1 item of counterevidence and 0 gaps";
    for (record, counts) in [
        (observed("later", "unavailable", NOON), counter),
        (drilled("later", "failed", NOON), counter),
        (
            observed("later", "unknown", NOON),
            "0 items of counterevidence and 1 gap",
        ),
    ] {
        // The older record of the same control is not current.
        let mut older = record.clone();
        older["record_id"] = json!("older");
        older["raw_evidence"][0]["path"] = json!(raw_path("older"));
        older["observed_at"] = json!(MORNING);
        if let Some(exercise) = older.get_mut("exercise") {
            exercise["started_at"] = json!(MORNING);
            exercise["completed_at"] = json!(MORNING);
        }
        let workspace = store_of(&[settled(older), settled(record)]);
        assert_eq!(attention(&report(&workspace)), [item("later", counts)]);
    }
}

/// The store refuses a record without a readable time, but a caller of the
/// library can pass one.
#[trace("FR-060-AC-29")]
#[test]
fn a_record_without_a_readable_time_is_an_attention_item() {
    let record = settled(monitoring("watch", "available", &[PATH], RAW_SHA256));
    let typed = serde_json::from_value(with(record, "/observed_at", "yesterday")).unwrap();
    let source = MemoryMeasurement::new().with_retained_evidence(PATH, RAW);
    let checked = CheckedOperationalRecord::check(&source, typed);
    let report = build_measurement_report_from(
        std::path::Path::new("."),
        &[],
        &[],
        &[],
        &[checked],
        &IntakeOrder::none(),
    )
    .expect("the report builds");
    assert_eq!(
        attention(&report),
        [item("watch", "0 items of counterevidence and 1 gap")]
    );
}

#[trace("FR-060-AC-30")]
#[test]
fn the_portfolio_counts_the_operational_records_of_each_repository() {
    let first = store_of(&[
        settled(observed("a-running", "available", MORNING)),
        settled(observed("b-stopped", "unavailable", NOON)),
        settled(with(
            observed("c-other", "available", NOON),
            "/subject/id",
            "sensor-2",
        )),
    ]);
    let second = tempfile::tempdir().expect("a writable workspace");
    let portfolio =
        build_portfolio_report(&[first.path().to_path_buf(), second.path().to_path_buf()]);
    let human = render_portfolio_report(&portfolio).expect("the Markdown renders");
    let mut lines: Vec<&str> = human
        .lines()
        .filter(|line| line.contains("perational"))
        .collect();
    // The repositories are ordered by their temporary paths.
    lines.sort_unstable();
    assert_eq!(
        lines,
        [
            "Operational records: 3; claims: 1; current records with counterevidence or a gap: 1",
            "Operational records: none",
        ]
    );
}
