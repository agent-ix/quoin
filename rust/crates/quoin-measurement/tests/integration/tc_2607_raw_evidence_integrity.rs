// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! FR-060-AC-12 to AC-17: the report makes an operational claim only while the
//! raw evidence behind it has the digest that the record states.
//!
//! Every test writes a store to disk and reads the finished report, because the
//! defect was a claim that outlived its file.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

use std::path::Path;

use ix_trace_rs::trace;
use quoin_measurement::operational::github_release::produce_github_release_operational;
use quoin_measurement::operational::integrity::CheckedOperationalRecord;
use quoin_measurement::operational::report::{build_operational_report, render_operational_report};
use quoin_measurement::source::SystemClock;
use quoin_measurement::{
    DiskMeasurement, IntakeOrder, MemoryMeasurement, OperationalReportEntry,
    build_measurement_report, build_portfolio_report, render_measurement_report,
    render_measurement_report_json, render_portfolio_report_json,
};
use serde_json::{Value, json};

use crate::release_evidence;

/// The raw evidence, and its digests as `sha256sum` and `sha512sum` print them.
pub(crate) const RAW: &str = "{\"status\":\"running\"}\n";
pub(crate) const RAW_SHA256: &str =
    "04a76f293f2f3f50ea77e3089903fefe616c084fb087c0d9b58b7e50f266ff18";
const RAW_SHA512: &str = "2581439c7e24c9d09272865044077f4abafc3146f5ec4e47f49e4de77ee77ca6b2db9175f98f9e7871fe441f1a00f10fb310dfa6791c203a2bb287879019c0b7";
/// The same file with one more line.
pub(crate) const CHANGED: &str = "{\"status\":\"running\"}\n{\"status\":\"stopped\"}\n";
const CHANGED_SHA256: &str = "2e83377f33df119873f291eca8d094acb09a6845d3f50e0da79f442bc36b5ba7";
const ZEROS: &str = "0000000000000000000000000000000000000000000000000000000000000000";

pub(crate) const PATH: &str = "raw_evidence/monitoring.json";
const CLAIM: &str = "monitoring control sensor-watch was observed available at \
     2026-12-20T12:00:00Z for subject sensor-1 (service plant-service, environment production)";
const SUPPORT: &str = "surface sensor console; coverage one sensor";
const EXERCISE_CLAIM: &str = "monitoring control sensor-watch was exercised successfully at \
     2026-12-20T11:10:00Z for subject sensor-1 (service plant-service, environment production)";
pub(crate) const DECLARED_GAP: &str = "one sensor only";
/// What each gap tells the user to do.
const TO_DO_CHANGED: &str =
    "restore the recorded file, or import the evidence again from its source system";
const TO_DO_FILE: &str = "make the recorded file readable under spec/evidence, or import \
     the evidence again from its source system";
const TO_DO_IMPORT: &str = "import the evidence again from its source system, as a version 2 \
     record with one raw evidence file";

/// A version-2 monitoring capability that names `paths` as raw evidence.
pub(crate) fn monitoring(id: &str, status: &str, paths: &[&str], digest: &str) -> Value {
    json!({
        "schema_version": 2,
        "record_type": "operational_evidence",
        "record_id": id,
        "observed_at": "2026-12-20T12:00:00Z",
        "record_shape": "standing_capability",
        "control_kind": "monitoring",
        "subject": { "id": "sensor-1" },
        "producer": {
            "tool_identity": "example/importer",
            "tool_version": "1.0.0",
            "configuration_ref": "example",
            "environment": { "mode": "test" },
            "definition_version": "importer/1.0.0"
        },
        "strength": "observed",
        "scope": {
            "service": "plant-service",
            "environment": "production",
            "population": "one sensor"
        },
        "capability": {
            "control_id": "sensor-watch",
            "status": status,
            "surface": "sensor console",
            "authorized_roles": ["operator"],
            "coverage": "one sensor",
            "limitations": [],
            "supported_transitions": ["available"],
            "clock_support": { "supported": false }
        },
        "owner": "operations",
        "gaps": [DECLARED_GAP],
        "actions": ["review the sensor"],
        "raw_evidence": paths
            .iter()
            .map(|path| json!({ "path": path, "media_type": "application/json" }))
            .collect::<Vec<_>>(),
        "source": {
            "system": "example sensor system",
            "item_id": "sensor-1",
            "pulled_at": "2026-12-20T12:05:00Z",
            "digest": { "algorithm": "sha256", "value": digest }
        }
    })
}

/// Turn `record` into a successful exercise of the same control.
pub(crate) fn exercised(mut record: Value) -> Value {
    let object = record.as_object_mut().unwrap();
    object.remove("capability");
    object.insert("record_shape".to_owned(), json!("exercise"));
    object.insert(
        "exercise".to_owned(),
        json!({
            "control_id": "sensor-watch",
            "mode": "drill",
            "started_at": "2026-12-20T11:00:00Z",
            "completed_at": "2026-12-20T11:10:00Z",
            "actor": "operator",
            "trigger": "planned drill",
            "outcome": "succeeded",
            "state_before": {},
            "state_after": {},
            "observations": ["the alarm was raised"],
            "clock": { "applicability": "not_applicable", "status": "not_applicable" }
        }),
    );
    record
}

pub(crate) fn write(root: &Path, path: &str, text: &str) {
    let target = root.join("spec/evidence").join(path);
    std::fs::create_dir_all(target.parent().unwrap()).expect("a writable store");
    std::fs::write(target, text).expect("a writable file");
}

pub(crate) fn store(root: &Path, record: &Value) {
    let id = record["record_id"].as_str().expect("an identity");
    write(root, &format!("operational/{id}.json"), &record.to_string());
}

/// A store with one record and its unchanged raw evidence.
fn store_with(record: &Value) -> tempfile::TempDir {
    let workspace = tempfile::tempdir().expect("a writable workspace");
    write(workspace.path(), PATH, RAW);
    store(workspace.path(), record);
    workspace
}

fn entries(root: &Path) -> Vec<OperationalReportEntry> {
    build_measurement_report(&DiskMeasurement::new(root), root, &IntakeOrder::none())
        .expect("the report builds")
        .operational
}

/// The one entry of the report on `root`, after checking that the Markdown and
/// JSON views of the report and the JSON view of the portfolio agree with it.
fn entry(root: &Path) -> OperationalReportEntry {
    let report = build_measurement_report(&DiskMeasurement::new(root), root, &IntakeOrder::none())
        .expect("the report builds");
    assert_eq!(report.operational.len(), 1);
    let entry = report.operational[0].clone();

    let human = render_measurement_report(&report).expect("the human view renders");
    let claims = human
        .split_once("#### Claims\n\n")
        .and_then(|(_, rest)| rest.split_once("\n\n#### Evidence"))
        .expect("a claims section")
        .0;
    let expected = if entry.claims.is_empty() {
        "No affirmative claim.".to_owned()
    } else {
        format!("- {}", entry.claims.join("\n- "))
    };
    assert_eq!(claims, expected);
    for gap in &entry.gaps {
        assert!(human.contains(&format!("\n- {gap}\n")), "{gap}: {human}");
    }

    let wire = json!([serde_json::to_value(&entry).unwrap()]);
    let json: Value =
        serde_json::from_str(&render_measurement_report_json(&report).unwrap()).unwrap();
    assert_eq!(json["operational"], wire);
    let portfolio = build_portfolio_report(&[root.to_path_buf()]);
    let portfolio: Value =
        serde_json::from_str(&render_portfolio_report_json(&portfolio).unwrap()).unwrap();
    assert_eq!(
        portfolio["repositories"][0]["measurements"]["operational"], wire,
        "the portfolio states something else"
    );
    entry
}

/// The gap that stands in for `claim` of record `id`.
pub(crate) fn withheld(id: &str, claim: &str) -> String {
    format!("record {id} makes no claim that {claim}: its raw evidence is not confirmed")
}

/// Assert that the entry makes no claim and gives exactly these reasons.
fn assert_withheld(entry: &OperationalReportEntry, reasons: &[String]) {
    assert_eq!(entry.claims, Vec::<String>::new());
    assert!(
        !entry.evidence.iter().any(|line| line == SUPPORT),
        "the evidence still supports the claim: {:?}",
        entry.evidence
    );
    let mut expected = vec![
        DECLARED_GAP.to_owned(),
        withheld(entry.record_id.as_str(), CLAIM),
    ];
    expected.extend(reasons.iter().cloned());
    assert_eq!(entry.gaps, expected);
}

/// The control of every test below: nothing changed, so the claim stands.
#[trace("FR-060-AC-12")]
#[test]
fn unchanged_raw_evidence_keeps_the_claim() {
    let workspace = store_with(&monitoring("watch", "available", &[PATH], RAW_SHA256));
    let entry = entry(workspace.path());
    assert_eq!(entry.claims, [CLAIM]);
    assert_eq!(entry.evidence[0], SUPPORT);
    assert_eq!(entry.gaps, [DECLARED_GAP]);
}

#[trace("FR-060-AC-12", "FR-060-AC-13")]
#[test]
fn the_digest_is_computed_with_the_algorithm_of_the_record() {
    let mut record = monitoring("watch", "available", &[PATH], RAW_SHA512);
    record["source"]["digest"]["algorithm"] = json!("sha512");
    let workspace = store_with(&record);
    let kept = entry(workspace.path());
    assert_eq!(kept.claims, [CLAIM]);
    assert_eq!(kept.gaps, [DECLARED_GAP]);

    write(workspace.path(), PATH, CHANGED);
    let withheld = entry(workspace.path());
    assert_eq!(withheld.claims, Vec::<String>::new());
    let gap = withheld.gaps.last().unwrap();
    assert!(
        gap.contains(&format!(
            "digest in the record: sha512 {RAW_SHA512}; digest of the file: sha512 "
        )),
        "{gap}"
    );
}

#[trace("FR-060-AC-13")]
#[test]
fn changed_raw_evidence_removes_the_claim() {
    let workspace = store_with(&monitoring("watch", "available", &[PATH], RAW_SHA256));
    write(workspace.path(), PATH, CHANGED);
    assert_withheld(
        &entry(workspace.path()),
        &[format!(
            "record watch: raw evidence file {PATH} does not have the digest in the record; \
             digest in the record: sha256 {RAW_SHA256}; digest of the file: sha256 {CHANGED_SHA256}; \
             what to do: {TO_DO_CHANGED}"
        )],
    );
}

#[trace("FR-060-AC-13")]
#[test]
fn deleted_raw_evidence_removes_the_claim() {
    let workspace = store_with(&monitoring("watch", "available", &[PATH], RAW_SHA256));
    std::fs::remove_dir_all(workspace.path().join("spec/evidence/raw_evidence")).unwrap();
    assert_withheld(
        &entry(workspace.path()),
        &[format!(
            "record watch: raw evidence file {PATH} cannot be checked (retained evidence file is \
             absent: {PATH}); digest in the record: sha256 {RAW_SHA256}; digest of the file: none; \
             what to do: {TO_DO_FILE}"
        )],
    );
}

#[trace("FR-060-AC-13")]
#[test]
fn a_record_digest_of_zeros_removes_the_claim() {
    let workspace = store_with(&monitoring("watch", "available", &[PATH], ZEROS));
    assert_withheld(
        &entry(workspace.path()),
        &[format!(
            "record watch: raw evidence file {PATH} does not have the digest in the record; \
             digest in the record: sha256 {ZEROS}; digest of the file: sha256 {RAW_SHA256}; \
             what to do: {TO_DO_CHANGED}"
        )],
    );
}

#[trace("FR-060-AC-12", "FR-060-AC-13")]
#[test]
fn a_successful_exercise_needs_its_raw_evidence_too() {
    let record = exercised(monitoring("drill", "available", &[PATH], RAW_SHA256));
    let workspace = store_with(&record);
    let kept = entry(workspace.path());
    assert_eq!(kept.claims, [EXERCISE_CLAIM]);
    let completed = "drill exercise completed 2026-12-20T11:10:00Z; clock not_applicable";
    assert_eq!(kept.evidence[0], completed);

    write(workspace.path(), PATH, CHANGED);
    let changed = entry(workspace.path());
    assert_eq!(changed.claims, Vec::<String>::new());
    assert!(!changed.evidence.iter().any(|line| line == completed));
    assert_eq!(changed.gaps[1], withheld("drill", EXERCISE_CLAIM));
}

/// The GitHub release producer writes version-1 records, which hold no digest.
#[trace("FR-060-AC-14")]
#[test]
fn the_records_of_the_github_release_producer_make_no_claim() {
    let workspace = tempfile::tempdir().expect("a writable workspace");
    let root = workspace.path();
    release_evidence::write_repository(root);
    let definition = serde_json::from_value(release_evidence::definition_document())
        .expect("the definition reads");
    produce_github_release_operational(root, &SystemClock, &definition)
        .expect("the synthetic exports produce a pair");

    let entries = entries(root);
    assert_eq!(entries.len(), 2);
    for entry in &entries {
        let id = entry.record_id.as_str();
        assert_eq!(entry.claims, Vec::<String>::new(), "{id}");
        assert_eq!(entry.evidence, Vec::<String>::new(), "{id}");
        assert!(
            entry.gaps[1].starts_with(&format!(
                "record {id} makes no claim that release control quoin-npm-release was "
            )) && entry.gaps[1].ends_with(": its raw evidence is not confirmed"),
            "{entry:?}"
        );
        assert_eq!(entry.gaps.len(), 5, "one gap for each file: {entry:?}");
        for (gap, raw) in entry.gaps[2..].iter().zip(&entry.raw_evidence) {
            let expected = format!(
                "record {id}: raw evidence file {} cannot be compared, because the record holds \
                 no digest; digest in the record: none; what to do: {TO_DO_IMPORT}",
                raw.path
            );
            assert_eq!(*gap, expected);
        }
    }
}

#[trace("FR-060-AC-14")]
#[test]
fn a_version_2_record_without_a_source_makes_no_claim() {
    let mut record = monitoring("watch", "available", &[PATH], RAW_SHA256);
    record.as_object_mut().unwrap().remove("source");
    let workspace = store_with(&record);
    assert_withheld(
        &entry(workspace.path()),
        &[format!(
            "record watch: raw evidence file {PATH} cannot be compared, because the record holds \
             no digest; digest in the record: none; what to do: {TO_DO_IMPORT}"
        )],
    );
}

#[trace("FR-060-AC-14", "FR-060-AC-16")]
#[test]
fn one_digest_does_not_cover_several_raw_evidence_files() {
    let second = "raw_evidence/validation.json";
    let record = monitoring("watch", "available", &[PATH, second], RAW_SHA256);
    let workspace = store_with(&record);
    write(workspace.path(), second, CHANGED);
    assert_withheld(
        &entry(workspace.path()),
        &[format!(
            "record watch: raw evidence file {second} does not have the digest in the record, \
             and one digest cannot cover several files: the record names 2; digest in the record: \
             sha256 {RAW_SHA256}; what to do: {TO_DO_IMPORT}"
        )],
    );
}

#[cfg(unix)]
#[trace("FR-060-AC-14")]
#[test]
fn a_file_outside_the_evidence_store_is_not_read() {
    let outside = "raw_evidence/../../../outside.json";
    let workspace = store_with(&monitoring("watch", "available", &[outside], RAW_SHA256));
    std::fs::write(workspace.path().join("outside.json"), RAW).unwrap();
    assert_withheld(
        &entry(workspace.path()),
        &[format!(
            "record watch: raw evidence file {outside} cannot be checked (unsafe relative path \
             \"{outside}\"); digest in the record: sha256 {RAW_SHA256}; digest of the file: none; \
             what to do: {TO_DO_FILE}"
        )],
    );

    // A link out of the store has the right bytes and is still not in the store.
    let linked = store_with(&monitoring("watch", "available", &[PATH], RAW_SHA256));
    let target = linked.path().join("outside.json");
    std::fs::write(&target, RAW).unwrap();
    let raw = linked.path().join("spec/evidence").join(PATH);
    std::fs::remove_file(&raw).unwrap();
    std::os::unix::fs::symlink(&target, &raw).unwrap();
    assert_withheld(
        &entry(linked.path()),
        &[format!(
            "record watch: raw evidence file {PATH} cannot be checked (path resolves outside \
             evidence store: {PATH}); digest in the record: sha256 {RAW_SHA256}; \
             digest of the file: none; \
             what to do: {TO_DO_FILE}"
        )],
    );
}

/// Each file here exists and has no bytes to compare. The report is still
/// built, and it does not name a folder of this host.
#[cfg(unix)]
#[trace("FR-060-AC-14")]
#[test]
fn a_file_that_cannot_be_read_makes_no_claim() {
    use std::os::unix::fs::PermissionsExt;

    let assert_unreadable = |root: &Path, reason: &str| {
        let entry = entry(root);
        assert_withheld(
            &entry,
            &[format!(
                "record watch: raw evidence file {PATH} cannot be checked ({reason}); digest in \
                 the record: sha256 {RAW_SHA256}; digest of the file: none; what to do: \
                 {TO_DO_FILE}"
            )],
        );
        let shown = render_operational_report(&[entry]);
        assert!(!shown.contains(&root.display().to_string()), "{shown}");
    };
    let record = monitoring("watch", "available", &[PATH], RAW_SHA256);

    let directory = store_with(&record);
    let raw = directory.path().join("spec/evidence").join(PATH);
    std::fs::remove_file(&raw).unwrap();
    std::fs::create_dir(&raw).unwrap();
    assert_unreadable(
        directory.path(),
        &format!("retained evidence path is not a file: {PATH}"),
    );

    // The permission bits do not stop root, so these two cases need another user.
    let mode = |path: &Path, mode: u32| {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    };
    let locked = store_with(&record);
    let raw = locked.path().join("spec/evidence").join(PATH);
    mode(&raw, 0o000);
    if std::fs::File::open(&raw).is_ok() {
        return;
    }
    assert_unreadable(locked.path(), "the file cannot be read");

    mode(&raw, 0o644);
    let folder = raw.parent().unwrap();
    mode(folder, 0o000);
    let reported = std::panic::catch_unwind(|| {
        assert_unreadable(
            locked.path(),
            &format!("retained evidence file cannot be read: {PATH}"),
        );
    });
    // Without this the temporary folder cannot be deleted.
    mode(folder, 0o755);
    reported.unwrap();
}

#[trace("FR-060-AC-16")]
#[test]
fn several_files_with_the_digest_keep_the_claim() {
    let copy = "raw_evidence/copy.json";
    for paths in [[PATH, PATH], [PATH, copy]] {
        let workspace = store_with(&monitoring("watch", "available", &paths, RAW_SHA256));
        write(workspace.path(), copy, RAW);
        let kept = entry(workspace.path());
        assert_eq!(kept.claims, [CLAIM], "{paths:?}");
        assert_eq!(kept.gaps, [DECLARED_GAP], "{paths:?}");
    }

    // The same path twice is one file, so one gap says that this file changed.
    let twice = store_with(&monitoring("watch", "available", &[PATH, PATH], RAW_SHA256));
    write(twice.path(), PATH, CHANGED);
    assert_withheld(
        &entry(twice.path()),
        &[format!(
            "record watch: raw evidence file {PATH} does not have the digest in the record; \
             digest in the record: sha256 {RAW_SHA256}; digest of the file: sha256 \
             {CHANGED_SHA256}; what to do: {TO_DO_CHANGED}"
        )],
    );
}

/// A user who records the digest of a kept file turns a changed file into
/// confirmed evidence. Where nothing shows which bytes were recorded, the gap
/// neither prints that digest nor advises to record it.
#[trace("FR-060-AC-17")]
#[test]
fn no_gap_helps_to_confirm_a_kept_file() {
    // Version 2 without a source: the file was changed and nothing can show it.
    let mut unstated = monitoring("watch", "available", &[PATH], RAW_SHA256);
    unstated.as_object_mut().unwrap().remove("source");
    let without_digest = store_with(&unstated);
    write(without_digest.path(), PATH, CHANGED);

    // An exact copy kept the claim. Then the copy was changed.
    let copy = "raw_evidence/copy.json";
    let several = store_with(&monitoring("watch", "available", &[PATH, copy], RAW_SHA256));
    write(several.path(), copy, CHANGED);

    for (workspace, changed) in [(&without_digest, PATH), (&several, copy)] {
        let entry = entry(workspace.path());
        assert_eq!(entry.claims, Vec::<String>::new());
        let [_, _, gap] = entry.gaps.as_slice() else {
            panic!("one gap for the changed file: {:?}", entry.gaps);
        };
        assert!(
            gap.contains(&format!("raw evidence file {changed} ")),
            "{gap}"
        );
        assert!(
            gap.ends_with(&format!("; what to do: {TO_DO_IMPORT}")),
            "{gap}"
        );
        let shown = render_operational_report(&[entry]);
        assert!(!shown.contains(CHANGED_SHA256), "{shown}");
    }
}

#[trace("FR-060-AC-15")]
#[test]
fn unconfirmed_raw_evidence_leaves_the_rest_of_the_report() {
    let workspace = store_with(&monitoring("a-kept", "available", &[PATH], RAW_SHA256));
    let root = workspace.path();
    let gone = "raw_evidence/gone.json";
    for (id, status) in [("b-unknown", "unknown"), ("c-unavailable", "unavailable")] {
        // Another subject: a record of the same sensor would stop the claim.
        let mut other = monitoring(id, status, &[gone], RAW_SHA256);
        other["subject"]["id"] = json!(format!("sensor-{id}"));
        store(root, &other);
    }
    let entries = entries(root);
    let [kept, unknown, unavailable] = entries.as_slice() else {
        panic!("three entries: {entries:?}");
    };
    assert_eq!(kept.claims, [CLAIM]);
    assert_eq!(kept.gaps, [DECLARED_GAP]);

    let missing = |id: &str| {
        format!(
            "record {id}: raw evidence file {gone} cannot be checked (retained evidence file is \
             absent: {gone}); digest in the record: sha256 {RAW_SHA256}; digest of the file: none; \
             what to do: {TO_DO_FILE}"
        )
    };
    assert_eq!(
        unknown.gaps,
        [
            DECLARED_GAP.to_owned(),
            "the state of monitoring control sensor-watch was unknown at 2026-12-20T12:00:00Z for \
             subject sensor-b-unknown (service plant-service, environment production)"
                .to_owned(),
            missing("b-unknown"),
        ]
    );
    assert_eq!(
        unavailable.counterevidence,
        [
            "monitoring control sensor-watch was observed unavailable at 2026-12-20T12:00:00Z for \
             subject sensor-c-unavailable (service plant-service, environment production)"
        ]
    );
    assert_eq!(
        unavailable.gaps,
        [DECLARED_GAP.to_owned(), missing("c-unavailable")]
    );
    let human = render_operational_report(&entries);
    assert_eq!(human.matches(CLAIM).count(), 1);
}

/// The schema refuses such a record, so only a library caller can reach the gap.
#[trace("FR-060-AC-14")]
#[test]
fn a_record_that_names_no_raw_evidence_makes_no_claim() {
    let record = monitoring("watch", "available", &[], RAW_SHA256);
    let workspace = store_with(&record);
    let root = workspace.path();
    let refused = build_measurement_report(&DiskMeasurement::new(root), root, &IntakeOrder::none())
        .expect_err("the schema requires raw evidence");
    assert!(refused.to_string().contains("/raw_evidence"), "{refused}");

    let typed = serde_json::from_value(record).expect("the typed record reads");
    let checked = CheckedOperationalRecord::check(&MemoryMeasurement::new(), typed);
    assert_withheld(
        &build_operational_report(&[checked])[0],
        &["record watch names no raw evidence".to_owned()],
    );
}

/// A line break in a path must not add a line of its own to the gaps.
#[trace("FR-060-AC-14")]
#[test]
fn a_path_with_a_line_break_stays_on_the_line_of_its_gap() {
    let broken = "raw_evidence/a\n- forged claim.json";
    let workspace = store_with(&monitoring("watch", "available", &[broken], RAW_SHA256));
    let entries = entries(workspace.path());
    assert_eq!(entries[0].claims, Vec::<String>::new());
    let gap = entries[0].gaps.last().unwrap();
    assert!(!gap.contains('\n'), "{gap}");
    assert!(
        gap.contains(r"raw_evidence/a\n- forged claim.json"),
        "{gap}"
    );
}
