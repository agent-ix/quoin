// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! FR-252: operational evidence schema version 2, which adds general control
//! kinds, a system-of-record `source` and the records the evidence `supports`
//! to the FR-059 family without changing version 1.
//!
//! Trace: FR-252-AC-1, FR-252-AC-2, FR-252-AC-3, FR-252-AC-4, FR-252-AC-5

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

use crate::release_evidence;

use ix_trace_rs::trace;
use release_evidence::write_repository;

use quoin_measurement::intervention::intake::InterventionRefusalCode;
use quoin_measurement::operational::discharge::{Discharged, operational_discharge};
use quoin_measurement::operational::intake::{write_operational_pair, write_operational_record};
use quoin_measurement::operational::integrity::CheckedOperationalRecord;
use quoin_measurement::operational::read::read_operational_records;
use quoin_measurement::operational::record::{OperationalControlKind, OperationalObligation};
use quoin_measurement::operational::report::{build_operational_report, render_operational_report};
use quoin_measurement::operational::validate::{
    ValidOperationalRecord, validate_operational_record,
};
use quoin_measurement::source::{MemoryMeasurement, SystemClock};
use serde_json::{Value, json};

/// The kinds version 2 adds, written out rather than read back from the enum.
const V2_KINDS: [&str; 9] = [
    "monitoring",
    "backup_restore",
    "access_control",
    "identity_proofing",
    "build_configuration",
    "vulnerability_scanning",
    "threat_intelligence",
    "configuration_baseline",
    "document_control",
];

const SHA256: &str = "0f343b0931126a20f133d67c2b018a3b5c3b1b6f2f6c6d1d4f5e6a7b8c9d0e1f";

/// The producer's standing-capability record, as version 1.
fn capability_v1() -> Value {
    evidence_pair_v1().0
}

fn evidence_pair_v1() -> (Value, Value) {
    let workspace = tempfile::tempdir().expect("a writable workspace");
    write_repository(workspace.path());
    let definition = serde_json::from_value(release_evidence::definition_document())
        .expect("the definition reads");
    let produced =
        quoin_measurement::operational::github_release::produce_github_release_operational(
            workspace.path(),
            &SystemClock,
            &definition,
        )
        .expect("the synthetic exports produce a pair");
    let text = std::fs::read_to_string(&produced.path).expect("the pair is readable");
    let envelope: Value = serde_json::from_str(&text).expect("the pair is JSON");
    let records = envelope["records"].as_array().expect("records");
    let capability = records
        .iter()
        .find(|record| record["record_shape"] == json!("standing_capability"))
        .expect("a capability")
        .clone();
    let exercise = records
        .iter()
        .find(|record| record["record_shape"] == json!("exercise"))
        .expect("an exercise")
        .clone();
    (
        release_evidence::as_version_1(capability),
        release_evidence::as_version_1(exercise),
    )
}

fn source() -> Value {
    json!({
        "system": "example document control system",
        "item_id": "DOC-0042",
        "item_revision": "7",
        "pulled_at": "2026-12-20T10:00:00Z",
        "digest": { "algorithm": "sha256", "value": SHA256 }
    })
}

/// The same capability as version 2, pulled from a system of record and
/// supporting a control and an asset.
fn capability_v2() -> Value {
    let mut record = capability_v1();
    let object = record.as_object_mut().expect("an object");
    object.insert("schema_version".to_owned(), json!(2));
    object.insert("source".to_owned(), source());
    object.insert("supports".to_owned(), json!(["CTRL-7", "ASSET-3"]));
    record
}

fn with(base: &Value, member: &str, value: Value) -> Value {
    let mut record = base.clone();
    record
        .as_object_mut()
        .expect("an object")
        .insert(member.to_owned(), value);
    record
}

/// The operational section for one record. Its raw evidence is not in the source,
/// which changes the claims and gaps, not the lines that these tests read.
fn rendered_report(valid: &ValidOperationalRecord) -> String {
    let checked =
        CheckedOperationalRecord::check(&MemoryMeasurement::new(), valid.record().clone());
    render_operational_report(&build_operational_report(&[checked]))
}

fn refused_naming(candidate: &Value, needle: &str, what: &str) {
    let error = validate_operational_record(candidate)
        .err()
        .unwrap_or_else(|| panic!("{what}: admitted, and FR-252 says it is refused"));
    assert_eq!(
        error.code(),
        InterventionRefusalCode::InvalidRecord,
        "{what}"
    );
    assert!(
        error
            .findings()
            .iter()
            .any(|finding| finding.contains(needle)),
        "{what}: no finding names {needle:?}; the findings were {:?}",
        error.findings()
    );
}

#[trace("FR-252-AC-1")]
#[test]
fn a_version_2_record_keeps_its_source_and_what_it_supports() {
    let valid = validate_operational_record(&capability_v2())
        .unwrap_or_else(|error| panic!("refused: {:?}", error.findings()));
    let base = valid.record().base();
    assert_eq!(base.schema_version, 2);
    let source = base.source.as_ref().expect("the source is kept");
    assert_eq!(source.system, "example document control system");
    assert_eq!(source.item_id, "DOC-0042");
    assert_eq!(source.item_revision.as_deref(), Some("7"));
    assert_eq!(
        source.digest.as_ref().map(|digest| digest.value.as_str()),
        Some(SHA256)
    );
    let supports: Vec<&str> = base
        .supports
        .as_ref()
        .expect("supports is kept")
        .iter()
        .map(quoin_measurement::common::identity::RecordId::as_str)
        .collect();
    assert_eq!(supports, ["CTRL-7", "ASSET-3"]);
}

#[trace("FR-252-AC-2")]
#[test]
fn every_version_2_kind_validates_and_version_1_refuses_them_and_the_new_members() {
    let declared: Vec<&str> = OperationalControlKind::all()
        .iter()
        .map(|kind| kind.as_str())
        .skip(11)
        .collect();
    assert_eq!(declared.as_slice(), V2_KINDS.as_slice());
    let v2 = capability_v2();
    let v1 = capability_v1();
    for kind in V2_KINDS {
        validate_operational_record(&with(&v2, "control_kind", json!(kind)))
            .unwrap_or_else(|error| panic!("{kind}: refused: {:?}", error.findings()));
        refused_naming(
            &with(&v1, "control_kind", json!(kind)),
            "/control_kind",
            &format!("version 1 with the version-2 kind {kind}"),
        );
    }
    let decimal_version = with(&v2, "schema_version", json!(2.0));
    let decimal_valid = validate_operational_record(&decimal_version)
        .unwrap_or_else(|error| panic!("2.0: refused: {:?}", error.findings()));
    assert_eq!(decimal_valid.record().base().schema_version, 2);
    assert_eq!(decimal_valid.document()["schema_version"], json!(2.0));
    refused_naming(
        &with(&v1, "schema_version", json!(1.0)),
        "schema_version",
        "version 1.0 retains the legacy typed-integer refusal",
    );
    refused_naming(
        &with(&v1, "source", source()),
        "source",
        "version 1 with a source",
    );
    refused_naming(
        &with(&v1, "supports", json!(["CTRL-7"])),
        "supports",
        "version 1 with supports",
    );
    refused_naming(
        &with(&v2, "schema_version", json!(4)),
        "/schema_version",
        "an unknown schema version",
    );
}

#[trace("FR-252-AC-3")]
#[test]
fn a_malformed_source_or_supports_is_refused() {
    let v2 = capability_v2();
    let mut no_digest = source();
    no_digest.as_object_mut().unwrap().remove("digest");
    refused_naming(
        &with(&v2, "source", no_digest),
        "digest",
        "a source without a digest",
    );
    let mut short = source();
    short["digest"]["algorithm"] = json!("sha512");
    refused_naming(
        &with(&v2, "source", short),
        "/source/digest/value",
        "a sha512 digest of 64 digits",
    );
    let mut upper = source();
    upper["digest"]["value"] = json!(SHA256.to_uppercase());
    refused_naming(
        &with(&v2, "source", upper),
        "/source/digest/value",
        "an uppercase digest",
    );
    let mut late = source();
    late["pulled_at"] = json!("2026-02-30T00:00:00Z");
    refused_naming(
        &with(&v2, "source", late),
        "/source/pulled_at",
        "an impossible pull time",
    );
    refused_naming(
        &with(&v2, "supports", json!([])),
        "/supports",
        "empty supports",
    );
    refused_naming(
        &with(&v2, "supports", json!(["CTRL-7", "CTRL-7"])),
        "/supports",
        "a repeated supported record",
    );
    let mut extra = source();
    extra["url"] = json!("https://example.invalid/item");
    refused_naming(
        &with(&v2, "source", extra),
        "url",
        "an undeclared source member",
    );
    // A source without a revision is admitted: not every system has one.
    let mut unrevised = source();
    unrevised.as_object_mut().unwrap().remove("item_revision");
    validate_operational_record(&with(&v2, "source", unrevised))
        .unwrap_or_else(|error| panic!("refused: {:?}", error.findings()));
}

#[trace("FR-252-AC-4")]
#[test]
fn the_report_lists_the_source_and_what_is_supported_only_for_version_2() {
    let v2 = validate_operational_record(&capability_v2()).unwrap();
    let rendered = rendered_report(&v2);
    assert!(
        rendered.contains(&format!(
            "- pulled from example document control system item DOC-0042 revision 7 at 2026-12-20T10:00:00Z; sha256 {SHA256}"
        )),
        "{rendered}"
    );
    assert!(
        rendered.contains("- supports CTRL-7, ASSET-3"),
        "{rendered}"
    );
    let v1 = validate_operational_record(&capability_v1()).unwrap();
    let rendered = rendered_report(&v1);
    assert!(!rendered.contains("pulled from"), "{rendered}");
    assert!(!rendered.contains("supports"), "{rendered}");

    let mut source_only = capability_v2();
    source_only.as_object_mut().unwrap().remove("supports");
    let source_only_valid = validate_operational_record(&source_only).unwrap();
    let rendered = rendered_report(&source_only_valid);
    assert!(
        rendered.contains("pulled from example document control system"),
        "{rendered}"
    );
    assert!(!rendered.contains("- supports "), "{rendered}");

    let mut supports_only = capability_v2();
    supports_only.as_object_mut().unwrap().remove("source");
    let supports_only_valid = validate_operational_record(&supports_only).unwrap();
    let rendered = rendered_report(&supports_only_valid);
    assert!(
        rendered.contains("- supports CTRL-7, ASSET-3"),
        "{rendered}"
    );
    assert!(!rendered.contains("pulled from"), "{rendered}");

    let mut multiline = source();
    multiline["system"] = json!("München\nsystem");
    multiline["item_id"] = json!("café\u{2028}42");
    multiline["item_revision"] = json!("révision\n7");
    let mut multiline_record = with(&capability_v2(), "source", multiline.clone());
    multiline_record.as_object_mut().unwrap().remove("supports");
    let valid = validate_operational_record(&multiline_record).unwrap();
    assert_eq!(
        valid
            .record()
            .base()
            .source
            .as_ref()
            .unwrap()
            .item_revision
            .as_deref(),
        Some("révision\n7")
    );
    let rendered = rendered_report(&valid);
    let source_lines: Vec<&str> = rendered
        .lines()
        .filter(|line| line.starts_with("- pulled from "))
        .collect();
    assert_eq!(source_lines.len(), 1, "{rendered}");
    assert!(source_lines[0].contains("München\\nsystem"), "{rendered}");
    assert!(source_lines[0].contains("café\\u{2028}42"), "{rendered}");
    assert!(source_lines[0].contains("révision\\n7"), "{rendered}");
}

#[trace("FR-252-AC-5")]
#[trace("FR-060-AC-7")]
#[test]
fn a_version_2_record_round_trips_through_the_store_unchanged() {
    let workspace = tempfile::tempdir().expect("a writable workspace");
    let root = workspace.path();
    write_repository(root);
    let record = capability_v2();
    let expected_bytes = validate_operational_record(&record)
        .expect("the candidate validates")
        .canonical_bytes()
        .expect("the candidate has canonical bytes");
    let path = write_operational_record(root, &SystemClock, &record)
        .unwrap_or_else(|error| panic!("refused at intake: {:?}", error.findings()));
    assert!(path.exists());
    assert_eq!(
        std::fs::read(&path).expect("the stored bytes read"),
        expected_bytes
    );
    let retained = read_operational_records(root).expect("the store reads back");
    assert_eq!(retained.len(), 1);
    assert_eq!(retained[0].document(), &record);
    // Writing the same bytes again is idempotent, as for version 1.
    let repeated = write_operational_record(root, &SystemClock, &record).expect("idempotent");
    assert_eq!(repeated, path);
    assert_eq!(
        std::fs::read(&repeated).expect("the repeated bytes read"),
        expected_bytes
    );
    assert_eq!(read_operational_records(root).unwrap().len(), 1);

    let workspace = tempfile::tempdir().expect("a writable exercise workspace");
    let root = workspace.path();
    write_repository(root);
    let (mut capability, mut exercise) = evidence_pair_v1();
    let obligation: OperationalObligation = serde_json::from_value(json!({
        "control_kind": "release",
        "subject": { "id": "agent-ix/quoin" },
        "scope": {
            "service": "agent-ix/quoin",
            "environment": "npm-production",
            "population": "synthetic package release"
        },
        "accepted_modes": ["actual"],
        "clock": {
            "applicability": "operational_with_clock",
            "started_at": "2026-08-29T23:11:00Z",
            "deadline_at": "2026-08-29T23:21:00.000Z"
        }
    }))
    .expect("the matching obligation reads");
    let version_1 = validate_operational_record(&exercise).expect("the v1 exercise validates");
    let version_1_discharge = operational_discharge(&version_1, &obligation);
    assert_eq!(version_1_discharge, Ok(Discharged));
    for record in [&mut capability, &mut exercise] {
        record["schema_version"] = json!(2);
        record["source"] = source();
        record["supports"] = json!(["CTRL-7"]);
    }
    write_operational_pair(root, &SystemClock, &capability, &exercise)
        .unwrap_or_else(|error| panic!("v2 pair refused at intake: {:?}", error.findings()));
    let retained = read_operational_records(root).expect("the v2 pair reads");
    assert_eq!(retained.len(), 2);
    let retained_exercise = retained
        .iter()
        .find(|record| record.document()["record_shape"] == json!("exercise"))
        .expect("the v2 exercise reads");
    assert_eq!(retained_exercise.record().base().schema_version, 2);
    let version_2_discharge = operational_discharge(retained_exercise, &obligation);
    assert_eq!(
        version_2_discharge, version_1_discharge,
        "v2 intake and read preserve clocked discharge behavior"
    );
}

/// A controlled document revision as its source states it.
fn document_v2(approval: Value) -> Value {
    let mut pulled = source();
    pulled["coverage"] = json!("complete");
    pulled["approval"] = approval;
    let mut record = with(&capability_v2(), "source", pulled);
    record["control_kind"] = json!("document_control");
    record
}

fn superseded() -> Value {
    json!({
        "state": "superseded",
        "stated_value": "Obsolete",
        "effective_on": "2026-03-01"
    })
}

#[trace("FR-295-AC-1")]
#[test]
fn a_document_record_keeps_its_coverage_and_approval() {
    let record = document_v2(superseded());
    let valid = validate_operational_record(&record)
        .unwrap_or_else(|error| panic!("refused: {:?}", error.findings()));
    let base = valid.record().base();
    assert_eq!(base.control_kind.as_str(), "document_control");
    let kept = serde_json::to_value(base.source.as_ref().expect("source")).unwrap();
    assert_eq!(kept, record["source"]);

    let workspace = tempfile::tempdir().expect("a writable workspace");
    write_repository(workspace.path());
    let written = write_operational_record(workspace.path(), &SystemClock, &record)
        .expect("intake writes the record");
    let bytes = std::fs::read(&written).expect("the record is readable");
    let again =
        write_operational_record(workspace.path(), &SystemClock, &record).expect("a repeat");
    assert_eq!(written, again);
    assert_eq!(std::fs::read(&again).unwrap(), bytes);
    let read = read_operational_records(workspace.path()).expect("the store reads");
    assert_eq!(read.len(), 1);
    assert_eq!(
        serde_json::to_value(read[0].record().base().source.as_ref()).unwrap(),
        record["source"]
    );
}

#[trace("FR-295-AC-2")]
#[test]
fn a_malformed_document_state_is_refused() {
    let base = document_v2(superseded());

    let mut v1 = capability_v1();
    v1["control_kind"] = json!("document_control");
    refused_naming(&v1, "/control_kind", "a version-1 document record");

    let mut coverage = base.clone();
    coverage["source"]["coverage"] = json!("full");
    refused_naming(&coverage, "/source/coverage", "an unknown coverage");

    for (approval, needle, what) in [
        (
            json!({ "state": "draft", "stated_value": "Draft" }),
            "/source/approval/state",
            "an unknown state",
        ),
        (
            json!({ "stated_value": "Approved" }),
            "state",
            "an approval without a state",
        ),
        (
            json!({ "state": "approved" }),
            "stated_value",
            "an approval without the source's value",
        ),
        (
            json!({ "state": "approved", "stated_value": "" }),
            "/source/approval/stated_value",
            "an empty source value",
        ),
        (
            json!({ "state": "approved", "stated_value": "A", "effective_on": "2026-02-30" }),
            "/source/approval/effective_on",
            "an impossible day",
        ),
        (
            json!({ "state": "approved", "stated_value": "A", "by": "x" }),
            "by",
            "an undeclared member",
        ),
    ] {
        refused_naming(&document_v2(approval), needle, what);
    }

    for approval in [
        json!({ "state": "not_approved", "stated_value": "Draft" }),
        json!({ "state": "approved", "stated_value": "A", "effective_on": "2026-03-01T08:30:00Z" }),
    ] {
        validate_operational_record(&document_v2(approval.clone()))
            .unwrap_or_else(|error| panic!("{approval}: {:?}", error.findings()));
    }
    validate_operational_record(&capability_v2()).expect("neither member is required");
}

#[trace("FR-295-AC-3")]
#[test]
fn the_report_lists_the_coverage_and_the_approval_of_a_document() {
    let mut approval = superseded();
    approval["stated_value"] = json!("Obsolete\n- supports CTRL-9");
    let valid = validate_operational_record(&document_v2(approval)).unwrap();
    let rendered = rendered_report(&valid);
    assert!(
        rendered.contains("- reading coverage complete"),
        "{rendered}"
    );
    assert!(
        rendered.contains(
            "- source approval superseded (stated as Obsolete\\n- supports CTRL-9), effective on 2026-03-01"
        ),
        "{rendered}"
    );

    let valid = validate_operational_record(&capability_v2()).unwrap();
    let rendered = rendered_report(&valid);
    assert!(!rendered.contains("reading coverage"), "{rendered}");
    assert!(!rendered.contains("source approval"), "{rendered}");
}
