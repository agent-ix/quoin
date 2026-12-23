// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! FR-060-AC-18 to AC-28: a claim is a dated observation of one subject in one
//! environment, and a later record of the same control can stop it.
//!
//! The tests write a store to disk and read the finished report, because the
//! defect was in what the user reads.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

use ix_trace_rs::trace;
use quoin_measurement::operational::integrity::CheckedOperationalRecord;
use quoin_measurement::operational::report::{OperationalReportEntry, build_operational_report};
use quoin_measurement::{
    DiskMeasurement, IntakeOrder, MemoryMeasurement, build_measurement_report,
    render_measurement_report, render_measurement_report_json,
};
use serde_json::{Value, json};

use crate::tc_2607_raw_evidence_integrity::{
    CHANGED, DECLARED_GAP, PATH, RAW, RAW_SHA256, exercised, monitoring, store, withheld, write,
};

pub(crate) const MORNING: &str = "2026-12-20T08:00:00Z";
pub(crate) const NOON: &str = "2026-12-20T12:00:00Z";
const EVENING: &str = "2026-12-20T18:00:00Z";

/// A monitoring capability of sensor-1 in production, pulled when it was
/// observed, with raw evidence of its own, so that a test can change the
/// evidence of one record.
pub(crate) fn observed(id: &str, status: &str, at: &str) -> Value {
    let mut record = monitoring(id, status, &[raw_path(id).as_str()], RAW_SHA256);
    record["observed_at"] = json!(at);
    record["source"]["pulled_at"] = json!(at);
    record
}

pub(crate) fn raw_path(id: &str) -> String {
    format!("raw_evidence/{id}.json")
}

/// A drill of the same control that was completed and recorded at `at`.
pub(crate) fn drilled(id: &str, outcome: &str, at: &str) -> Value {
    recorded_later(id, outcome, at, at)
}

/// A drill that was completed at `completed` and recorded at `recorded`.
fn recorded_later(id: &str, outcome: &str, completed: &str, recorded: &str) -> Value {
    let mut record = exercised(observed(id, "available", recorded));
    record["exercise"]["started_at"] = json!(completed);
    record["exercise"]["completed_at"] = json!(completed);
    record["exercise"]["outcome"] = json!(outcome);
    record
}

pub(crate) fn with(mut record: Value, pointer: &str, value: &str) -> Value {
    *record.pointer_mut(pointer).expect("a member of the record") = json!(value);
    record
}

/// A store with these records and their unchanged raw evidence.
pub(crate) fn store_of(records: &[Value]) -> tempfile::TempDir {
    let workspace = tempfile::tempdir().expect("a writable workspace");
    for record in records {
        let id = record["record_id"].as_str().expect("an identity");
        write(workspace.path(), &raw_path(id), RAW);
        store(workspace.path(), record);
    }
    workspace
}

/// The entries of the report on `workspace`, after checking that its Markdown
/// and its JSON show every line of them.
fn entries(workspace: &tempfile::TempDir) -> Vec<OperationalReportEntry> {
    let root = workspace.path();
    let report = build_measurement_report(&DiskMeasurement::new(root), root, &IntakeOrder::none())
        .expect("the report builds");
    let human = render_measurement_report(&report).expect("the Markdown renders");
    let wire = render_measurement_report_json(&report).expect("the JSON renders");
    let wire: Value = serde_json::from_str(&wire).expect("the JSON reads");
    assert_eq!(
        wire["operational"],
        serde_json::to_value(&report.operational).unwrap()
    );
    for entry in &report.operational {
        for line in [
            &entry.claims,
            &entry.evidence,
            &entry.counterevidence,
            &entry.gaps,
        ]
        .into_iter()
        .flatten()
        {
            assert!(human.contains(&format!("\n- {line}\n")), "{line}: {human}");
        }
    }
    report.operational
}

pub(crate) fn entry<'a>(
    entries: &'a [OperationalReportEntry],
    id: &str,
) -> &'a OperationalReportEntry {
    entries
        .iter()
        .find(|entry| entry.record_id.as_str() == id)
        .unwrap_or_else(|| panic!("{id} is in the report: {entries:?}"))
}

pub(crate) fn place(subject: &str, environment: &str) -> String {
    format!("for subject {subject} (service plant-service, environment {environment})")
}

/// The claim that sensor-1 was available in production.
fn available(at: &str) -> String {
    let place = place("sensor-1", "production");
    format!("monitoring control sensor-watch was observed available at {at} {place}")
}

fn unavailable(at: &str, subject: &str, environment: &str) -> String {
    let place = place(subject, environment);
    format!("monitoring control sensor-watch was observed unavailable at {at} {place}")
}

pub(crate) fn drill_claim(at: &str) -> String {
    let place = place("sensor-1", "production");
    format!("monitoring control sensor-watch was exercised successfully at {at} {place}")
}

/// The entry makes exactly this claim, and nothing argues against it.
fn assert_claims(entry: &OperationalReportEntry, claim: &str) {
    assert_eq!(entry.claims, [claim]);
    assert_eq!(entry.gaps, [DECLARED_GAP]);
    assert_eq!(entry.counterevidence, Vec::<String>::new());
}

/// The entry makes no claim, supports none, and gives exactly this gap.
fn assert_stopped(entry: &OperationalReportEntry, claim: &str, reason: &str) {
    assert_eq!(entry.claims, Vec::<String>::new());
    let gap = format!(
        "record {} makes no claim that {claim}: {reason}",
        entry.record_id
    );
    assert_eq!(entry.gaps, [DECLARED_GAP.to_owned(), gap]);
    assert!(
        entry
            .evidence
            .iter()
            .all(|line| line.starts_with("pulled from ")),
        "{:?}",
        entry.evidence
    );
}

#[trace("FR-060-AC-18")]
#[test]
fn an_old_observation_is_claimed_with_its_date_and_subject() {
    let at = "2021-03-04T05:06:07Z";
    let entries = entries(&store_of(&[observed("old", "available", at)]));
    assert_claims(
        &entries[0],
        "monitoring control sensor-watch was observed available at 2021-03-04T05:06:07Z for \
         subject sensor-1 (service plant-service, environment production)",
    );
    assert_eq!(
        entries[0].evidence[0],
        "surface sensor console; coverage one sensor"
    );
}

/// The environment is free text, so it must not add a line to the report.
#[trace("FR-060-AC-18")]
#[test]
fn a_line_break_in_the_environment_stays_on_the_line_of_the_claim() {
    let record = with(
        observed("watch", "available", NOON),
        "/scope/environment",
        "a\n- forged claim",
    );
    let entries = entries(&store_of(&[record]));
    let place = place("sensor-1", r"a\n- forged claim");
    assert_claims(
        &entries[0],
        &format!("monitoring control sensor-watch was observed available at {NOON} {place}"),
    );
}

#[trace("FR-060-AC-19")]
#[test]
fn a_stopped_sensor_does_not_speak_for_the_other_one() {
    let entries = entries(&store_of(&[
        observed("first", "available", MORNING),
        with(
            observed("second", "unavailable", NOON),
            "/subject/id",
            "sensor-2",
        ),
        with(
            observed("third", "unavailable", NOON),
            "/scope/service",
            "other-service",
        ),
    ]));
    assert_claims(entry(&entries, "first"), &available(MORNING));
    let stopped = entry(&entries, "second");
    assert_eq!(stopped.claims, Vec::<String>::new());
    assert_eq!(
        stopped.counterevidence,
        [unavailable(NOON, "sensor-2", "production")]
    );
    assert_eq!(
        entry(&entries, "third").counterevidence,
        [
            "monitoring control sensor-watch was observed unavailable at 2026-12-20T12:00:00Z \
             for subject sensor-1 (service other-service, environment production)"
        ]
    );
}

#[trace("FR-060-AC-20")]
#[test]
fn a_later_record_that_is_not_available_stops_the_claim() {
    for status in ["unavailable", "unknown", "not_applicable"] {
        let workspace = store_of(&[
            observed("running", "available", MORNING),
            observed("later", status, NOON),
        ]);
        let reason = format!("record later, observed at {NOON}, states {status}");
        let shown = entries(&workspace);
        assert_stopped(entry(&shown, "running"), &available(MORNING), &reason);
        assert_eq!(entry(&shown, "later").claims, Vec::<String>::new());

        // Doubt about the later record never helps the older claim.
        let reason = format!("{reason}, and its raw evidence is not confirmed");
        write(workspace.path(), &raw_path("later"), CHANGED);
        let changed = entries(&workspace);
        assert_stopped(entry(&changed, "running"), &available(MORNING), &reason);
        std::fs::remove_file(
            workspace
                .path()
                .join("spec/evidence")
                .join(raw_path("later")),
        )
        .unwrap();
        let deleted = entries(&workspace);
        assert_stopped(entry(&deleted, "running"), &available(MORNING), &reason);
    }
}

#[trace("FR-060-AC-20")]
#[test]
fn a_later_available_record_without_confirmed_evidence_stops_the_claim() {
    let workspace = store_of(&[
        observed("running", "available", MORNING),
        observed("later", "available", NOON),
    ]);
    write(workspace.path(), &raw_path("later"), CHANGED);
    let entries = entries(&workspace);
    assert_stopped(
        entry(&entries, "running"),
        &available(MORNING),
        &format!(
            "record later, observed at {NOON}, states available, and its raw evidence is not \
             confirmed"
        ),
    );
    let later = entry(&entries, "later");
    assert_eq!(later.claims, Vec::<String>::new());
    assert_eq!(later.gaps[1], withheld("later", &available(NOON)));
}

#[trace("FR-060-AC-21")]
#[test]
fn a_sensor_that_runs_again_claims_from_the_newest_record_only() {
    let entries = entries(&store_of(&[
        observed("a-running", "available", MORNING),
        observed("b-stopped", "unavailable", NOON),
        observed("c-again", "available", EVENING),
    ]));
    assert_claims(entry(&entries, "c-again"), &available(EVENING));

    let stopped = entry(&entries, "b-stopped");
    assert_eq!(stopped.claims, Vec::<String>::new());
    assert_eq!(
        stopped.counterevidence,
        [unavailable(NOON, "sensor-1", "production")]
    );

    let oldest = entry(&entries, "a-running");
    assert_eq!(oldest.claims, Vec::<String>::new());
    assert_eq!(oldest.gaps, [DECLARED_GAP]);
    assert_eq!(
        oldest.evidence[0],
        format!(
            "history: {}; record c-again, observed at {EVENING}, is newer",
            available(MORNING)
        )
    );
}

/// The order of the texts is the opposite of the order of the instants.
#[trace("FR-060-AC-21")]
#[test]
fn times_with_different_offsets_are_compared_as_instants() {
    let earlier = "2026-12-20T13:30:00+02:00";
    let entries = entries(&store_of(&[
        observed("running", "available", earlier),
        observed("stopped", "unavailable", NOON),
    ]));
    assert_stopped(
        entry(&entries, "running"),
        &available(earlier),
        &format!("record stopped, observed at {NOON}, states unavailable"),
    );
}

#[trace("FR-060-AC-22")]
#[test]
fn two_records_of_the_same_time_that_disagree_make_no_claim() {
    let entries = entries(&store_of(&[
        observed("one", "available", NOON),
        // The same instant, in another spelling.
        observed("two", "unavailable", "2026-12-20T13:00:00.000+01:00"),
    ]));
    assert_stopped(
        entry(&entries, "one"),
        &available(NOON),
        "record two, observed at 2026-12-20T13:00:00.000+01:00, states unavailable",
    );
    assert_eq!(entry(&entries, "two").claims, Vec::<String>::new());
}

#[trace("FR-060-AC-22")]
#[test]
fn two_records_of_the_same_time_that_agree_keep_their_claims() {
    let entries = entries(&store_of(&[
        observed("one", "available", NOON),
        observed("two", "available", NOON),
    ]));
    for id in ["one", "two"] {
        assert_claims(entry(&entries, id), &available(NOON));
    }
}

#[trace("FR-060-AC-23")]
#[test]
fn a_capability_and_an_exercise_are_separate_claims() {
    let entries = entries(&store_of(&[
        drilled("drill", "succeeded", MORNING),
        observed("watch", "available", NOON),
        drilled("failed", "failed", EVENING),
    ]));
    // The failed drill stops the claim of the older drill, and no other.
    assert_claims(entry(&entries, "watch"), &available(NOON));
    assert_stopped(
        entry(&entries, "drill"),
        &drill_claim(MORNING),
        &format!(
            "record failed, completed at {EVENING}, states outcome failed; clock not_applicable"
        ),
    );
    assert_eq!(
        entry(&entries, "failed").counterevidence,
        [format!(
            "monitoring control sensor-watch was exercised at {EVENING} {}: outcome failed; \
             clock not_applicable",
            place("sensor-1", "production")
        )]
    );
}

#[trace("FR-060-AC-23")]
#[test]
fn a_successful_exercise_stands_until_the_control_is_not_available() {
    let drill = drilled("drill", "succeeded", NOON);
    let kept = entries(&store_of(&[
        drill.clone(),
        observed("watch", "available", EVENING),
    ]));
    assert_claims(entry(&kept, "drill"), &drill_claim(NOON));

    for at in [NOON, EVENING] {
        let stopped = entries(&store_of(&[
            drill.clone(),
            observed("watch", "unavailable", at),
        ]));
        assert_stopped(
            entry(&stopped, "drill"),
            &drill_claim(NOON),
            &format!("record watch, observed at {at}, states unavailable"),
        );
    }

    let before = entries(&store_of(&[
        drill,
        observed("watch", "unavailable", MORNING),
    ]));
    assert_claims(entry(&before, "drill"), &drill_claim(NOON));
}

/// The reader of the store refuses such records, so only a caller of the
/// library can reach the gap.
#[trace("FR-060-AC-24", "FR-060-AC-32")]
#[test]
fn a_record_without_a_readable_subject_or_time_makes_no_claim() {
    let source = MemoryMeasurement::new().with_retained_evidence(PATH, RAW);
    let watch = |id: &str, status: &str| monitoring(id, status, &[PATH], RAW_SHA256);
    let records: Vec<CheckedOperationalRecord> = [
        watch("good", "available"),
        with(watch("no-subject", "available"), "/subject/id", " "),
        with(watch("no-time", "unavailable"), "/observed_at", "yesterday"),
        with(
            exercised(watch("no-end", "available")),
            "/exercise/completed_at",
            "later",
        ),
        with(watch("no-pull", "available"), "/source/pulled_at", "soon"),
    ]
    .into_iter()
    .map(|record| {
        let typed = serde_json::from_value(record).expect("the typed record reads");
        CheckedOperationalRecord::check(&source, typed)
    })
    .collect();
    let entries = build_operational_report(&records);
    assert_claims(entry(&entries, "good"), &available(NOON));
    for (id, reason) in [
        ("no-subject", "its subject is empty"),
        ("no-time", "its time \"yesterday\" cannot be read"),
        ("no-end", "its time \"later\" cannot be read"),
        ("no-pull", "its pull time \"soon\" cannot be read"),
    ] {
        let entry = entry(&entries, id);
        assert_eq!(entry.claims, Vec::<String>::new(), "{id}");
        assert_eq!(
            entry.gaps[1],
            format!("record {id} makes no claim: {reason}")
        );
    }
}

#[trace("FR-060-AC-25")]
#[test]
fn staging_does_not_speak_for_production() {
    let staging = |status: &str| {
        with(
            observed("staging", status, NOON),
            "/scope/environment",
            "staging",
        )
    };
    let down = entries(&store_of(&[
        observed("production", "unavailable", MORNING),
        staging("available"),
    ]));
    let production = entry(&down, "production");
    assert_eq!(production.claims, Vec::<String>::new());
    assert_eq!(
        production.counterevidence,
        [unavailable(MORNING, "sensor-1", "production")]
    );
    assert_claims(
        entry(&down, "staging"),
        &format!(
            "monitoring control sensor-watch was observed available at {NOON} {}",
            place("sensor-1", "staging")
        ),
    );

    let up = entries(&store_of(&[
        observed("production", "available", MORNING),
        staging("unavailable"),
    ]));
    assert_claims(entry(&up, "production"), &available(MORNING));
    assert_eq!(
        entry(&up, "staging").counterevidence,
        [unavailable(NOON, "sensor-1", "staging")]
    );
}

/// The record of the drill is newer than the outage, but the drill is not.
#[trace("FR-060-AC-26")]
#[test]
fn an_outage_after_the_exercise_stops_its_claim() {
    let completed = "2026-12-20T11:10:00Z";
    let outage = "2026-12-20T11:30:00Z";
    let entries = entries(&store_of(&[
        recorded_later("drill", "succeeded", completed, NOON),
        observed("watch", "unavailable", outage),
    ]));
    assert_stopped(
        entry(&entries, "drill"),
        &drill_claim(completed),
        &format!("record watch, observed at {outage}, states unavailable"),
    );
}

#[trace("FR-060-AC-26")]
#[test]
fn a_newer_failed_exercise_stops_a_success_that_was_recorded_later() {
    let (old, new) = ("2026-01-10T08:00:00Z", "2026-12-01T08:00:00Z");
    let entries = entries(&store_of(&[
        recorded_later("success", "succeeded", old, NOON),
        drilled("failure", "failed", new),
    ]));
    assert_stopped(
        entry(&entries, "success"),
        &drill_claim(old),
        &format!("record failure, completed at {new}, states outcome failed; clock not_applicable"),
    );
}

#[trace("FR-060-AC-26")]
#[test]
fn an_old_failed_exercise_that_was_recorded_late_does_not_stop_a_newer_success() {
    let (old, new) = ("2026-01-10T08:00:00Z", "2026-12-01T08:00:00Z");
    let entries = entries(&store_of(&[
        recorded_later("failure", "failed", old, NOON),
        drilled("success", "succeeded", new),
    ]));
    assert_claims(entry(&entries, "success"), &drill_claim(new));
    assert_eq!(entry(&entries, "failure").counterevidence.len(), 1);
}

/// Such as a correction of the first record.
#[trace("FR-060-AC-26")]
#[test]
fn two_exercises_of_the_same_time_that_disagree_make_no_claim() {
    let entries = entries(&store_of(&[
        recorded_later("correction", "failed", MORNING, NOON),
        recorded_later("success", "succeeded", MORNING, EVENING),
    ]));
    assert_stopped(
        entry(&entries, "success"),
        &drill_claim(MORNING),
        &format!(
            "record correction, completed at {MORNING}, states outcome failed; clock \
             not_applicable"
        ),
    );
}

#[trace("FR-060-AC-27")]
#[test]
fn two_controls_of_different_kinds_with_one_id_do_not_affect_each_other() {
    for outcome in ["succeeded", "failed"] {
        let entries = entries(&store_of(&[
            with(
                drilled("rollback", "succeeded", MORNING),
                "/control_kind",
                "rollback",
            ),
            with(
                drilled("kill-switch", outcome, NOON),
                "/control_kind",
                "kill_switch",
            ),
        ]));
        assert_claims(
            entry(&entries, "rollback"),
            &drill_claim(MORNING).replace("monitoring", "rollback"),
        );
    }
}

/// The two spellings can mean one place, and only the user knows.
#[trace("FR-060-AC-28")]
#[test]
fn a_near_spelling_of_the_environment_gives_a_gap_beside_the_claim() {
    for spelling in ["Production", "production "] {
        let other = |id: &str, status: &str, at: &str| {
            with(observed(id, status, at), "/scope/environment", spelling)
        };
        let entries = entries(&store_of(&[
            observed("watch", "available", MORNING),
            // Not current, so no gap names it.
            other("before", "available", MORNING),
            other("outage", "unavailable", NOON),
        ]));
        let watch = entry(&entries, "watch");
        assert_eq!(watch.claims, [available(MORNING)]);
        assert_eq!(
            watch.gaps,
            [
                DECLARED_GAP.to_owned(),
                format!(
                    "record outage, observed at {NOON}, is not compared with this record, because \
                     it spells the environment \"{spelling}\" and not \"production\"; if both \
                     mean the same, spell the name the same way in every record"
                ),
            ]
        );
        let before = entry(&entries, "before");
        assert_eq!(before.claims, Vec::<String>::new());
        assert_eq!(before.gaps.len(), 2, "{:?}", before.gaps);
    }
}
