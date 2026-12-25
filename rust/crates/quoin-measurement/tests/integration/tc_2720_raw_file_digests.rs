// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! FR-252 version 3 and FR-060-AC-35 to AC-37: a record holds a digest for each
//! raw-evidence file, and the report compares each file with its own.
//!
//! The sad paths come first. Every report test writes a store to disk and
//! reads the finished report, because the defect was a claim that outlived
//! its file.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

use std::path::Path;

use ix_trace_rs::trace;
use quoin_measurement::intervention::intake::InterventionRefusalCode;
use quoin_measurement::operational::github_release::{
    GitHubReleaseProducerDefinition, produce_github_release_operational,
};
use quoin_measurement::operational::intake::write_operational_record;
use quoin_measurement::operational::validate::validate_operational_record;
use quoin_measurement::source::SystemClock;
use quoin_measurement::{
    DiskMeasurement, IntakeOrder, OperationalReportEntry, build_measurement_report,
};
use quoin_store::reader_digest::sha256_hex_of;
use serde_json::{Value, json};

use crate::release_evidence;
use crate::tc_2607_raw_evidence_integrity::{
    CHANGED, DECLARED_GAP, PATH, RAW, RAW_SHA256, monitoring, store, write,
};

/// The SHA-256 of no bytes.
const EMPTY_SHA256: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
const ZEROS: &str = "0000000000000000000000000000000000000000000000000000000000000000";
const TO_DO_CHANGED: &str =
    "restore the recorded file, or import the evidence again from its source system";
const TO_DO_FILE: &str = "make the recorded file readable under spec/evidence, or import \
     the evidence again from its source system";

fn sha256(text: &str) -> String {
    sha256_hex_of(text.as_bytes()).expect("bytes in memory can be read")
}

fn file_sha256(root: &Path, path: &str) -> String {
    let bytes = std::fs::read(root.join("spec/evidence").join(path)).expect("a readable file");
    sha256_hex_of(bytes.as_slice()).expect("bytes in memory can be read")
}

/// `record` as version 3: the `source` keeps no digest, and the raw-evidence
/// entry at each index gets the digest at the same index.
fn version_3(mut record: Value, digests: &[&str]) -> Value {
    record["schema_version"] = json!(3);
    record["source"]
        .as_object_mut()
        .expect("a source")
        .remove("digest");
    let entries = record["raw_evidence"].as_array_mut().expect("raw evidence");
    assert_eq!(entries.len(), digests.len(), "one digest for each entry");
    for (entry, digest) in entries.iter_mut().zip(digests) {
        entry["digest"] = json!({ "algorithm": "sha256", "value": digest });
    }
    record
}

fn entries(root: &Path) -> Vec<OperationalReportEntry> {
    build_measurement_report(&DiskMeasurement::new(root), root, &IntakeOrder::none())
        .expect("the report builds")
        .operational
}

/// The gaps that the comparison with the raw evidence added.
fn raw_gaps(entry: &OperationalReportEntry) -> Vec<String> {
    entry
        .gaps
        .iter()
        .filter(|gap| gap.contains(": raw evidence file "))
        .cloned()
        .collect()
}

/// A repository with the synthetic GitHub release exports and the pair that the
/// producer wrote from them.
fn released() -> (tempfile::TempDir, GitHubReleaseProducerDefinition) {
    let workspace = tempfile::tempdir().expect("a writable workspace");
    release_evidence::write_repository(workspace.path());
    let definition: GitHubReleaseProducerDefinition =
        serde_json::from_value(release_evidence::definition_document())
            .expect("the definition reads");
    produce_github_release_operational(workspace.path(), &SystemClock, &definition)
        .expect("the synthetic exports produce a pair");
    (workspace, definition)
}

fn export(name: &str) -> String {
    format!("github-actions/{name}")
}

// ---------------------------------------------------------------- sad paths

/// One export changed and one deleted: neither record makes a claim, and each
/// of the two files gets a gap with both digests. The third keeps none.
#[trace("FR-060-AC-35", "FR-060-AC-13")]
#[test]
fn a_changed_and_a_deleted_export_remove_the_claims_of_a_github_release() {
    let (workspace, _) = released();
    let root = workspace.path();
    let run = export(release_evidence::RUN);
    let jobs = export(release_evidence::JOBS);
    let run_before = file_sha256(root, &run);
    let jobs_before = file_sha256(root, &jobs);
    let changed = format!(
        "{}\n",
        std::fs::read_to_string(root.join("spec/evidence").join(&run)).unwrap()
    );
    write(root, &run, &changed);
    let run_after = file_sha256(root, &run);
    std::fs::remove_file(root.join("spec/evidence").join(&jobs)).unwrap();

    let entries = entries(root);
    assert_eq!(entries.len(), 2);
    for entry in &entries {
        let id = entry.record_id.as_str();
        assert_eq!(entry.claims, Vec::<String>::new(), "{id}");
        assert_eq!(
            raw_gaps(entry),
            [
                format!(
                    "record {id}: raw evidence file {jobs} cannot be checked (retained evidence \
                     file is absent: {jobs}); digest in the record: sha256 {jobs_before}; digest \
                     of the file: none; what to do: {TO_DO_FILE}"
                ),
                format!(
                    "record {id}: raw evidence file {run} does not have the digest in the \
                     record; digest in the record: sha256 {run_before}; digest of the file: \
                     sha256 {run_after}; what to do: {TO_DO_CHANGED}"
                ),
            ],
            "{id}"
        );
    }
}

/// A digest edited by hand in the store, and a file emptied after the import,
/// remove the claim; the gap names the record, the file and both digests.
#[trace("FR-060-AC-36")]
#[test]
fn a_hand_edited_digest_and_an_emptied_file_remove_the_claim() {
    let edited = tempfile::tempdir().unwrap();
    write(edited.path(), PATH, RAW);
    store(
        edited.path(),
        &version_3(monitoring("watch", "available", &[PATH], ""), &[ZEROS]),
    );
    let entry = &entries(edited.path())[0];
    assert_eq!(entry.claims, Vec::<String>::new());
    assert_eq!(
        raw_gaps(entry),
        [format!(
            "record watch: raw evidence file {PATH} does not have the digest in the record; \
             digest in the record: sha256 {ZEROS}; digest of the file: sha256 {RAW_SHA256}; \
             what to do: {TO_DO_CHANGED}"
        )]
    );

    let emptied = tempfile::tempdir().unwrap();
    write(emptied.path(), PATH, "");
    store(
        emptied.path(),
        &version_3(monitoring("watch", "available", &[PATH], ""), &[RAW_SHA256]),
    );
    let entry = &entries(emptied.path())[0];
    assert_eq!(entry.claims, Vec::<String>::new());
    assert_eq!(
        raw_gaps(entry),
        [format!(
            "record watch: raw evidence file {PATH} does not have the digest in the record; \
             digest in the record: sha256 {RAW_SHA256}; digest of the file: sha256 \
             {EMPTY_SHA256}; what to do: {TO_DO_CHANGED}"
        )]
    );
}

/// A link at the path of a file, and a file that cannot be read, give no claim
/// and no digest of the file.
#[cfg(unix)]
#[trace("FR-060-AC-36", "FR-060-AC-14")]
#[test]
fn a_linked_or_unreadable_file_of_a_version_3_record_makes_no_claim() {
    use std::os::unix::fs::PermissionsExt;

    let record = version_3(monitoring("watch", "available", &[PATH], ""), &[RAW_SHA256]);
    let unchecked = |reason: &str| {
        format!(
            "record watch: raw evidence file {PATH} cannot be checked ({reason}); digest in the \
             record: sha256 {RAW_SHA256}; digest of the file: none; what to do: {TO_DO_FILE}"
        )
    };

    let linked = tempfile::tempdir().unwrap();
    store(linked.path(), &record);
    let target = linked.path().join("outside.json");
    std::fs::write(&target, RAW).unwrap();
    let raw = linked.path().join("spec/evidence").join(PATH);
    std::fs::create_dir_all(raw.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(&target, &raw).unwrap();
    let entry = &entries(linked.path())[0];
    assert_eq!(entry.claims, Vec::<String>::new());
    assert_eq!(
        raw_gaps(entry),
        [unchecked(&format!(
            "path resolves outside evidence store: {PATH}"
        ))]
    );

    let locked = tempfile::tempdir().unwrap();
    write(locked.path(), PATH, RAW);
    store(locked.path(), &record);
    let raw = locked.path().join("spec/evidence").join(PATH);
    std::fs::set_permissions(&raw, std::fs::Permissions::from_mode(0o000)).unwrap();
    // The permission bits do not stop root.
    if std::fs::File::open(&raw).is_ok() {
        return;
    }
    let entry = &entries(locked.path())[0];
    assert_eq!(entry.claims, Vec::<String>::new());
    assert_eq!(raw_gaps(entry), [unchecked("the file cannot be read")]);
}

/// A version-3 record in the store that names one path twice is unreadable: the
/// report is refused with an error that names the record file and both entries.
#[trace("FR-060-AC-36")]
#[test]
fn a_stored_record_that_names_a_path_twice_is_unreadable() {
    let workspace = tempfile::tempdir().unwrap();
    write(workspace.path(), PATH, RAW);
    store(
        workspace.path(),
        &version_3(
            monitoring("watch", "available", &[PATH, PATH], ""),
            &[RAW_SHA256, ZEROS],
        ),
    );
    let error = build_measurement_report(
        &DiskMeasurement::new(workspace.path()),
        workspace.path(),
        &IntakeOrder::none(),
    )
    .expect_err("a stored record that names a path twice is refused");
    let message = format!("{error:?}");
    assert!(message.contains("watch.json"), "{message}");
    assert!(
        message.contains("/raw_evidence/1/path: names the same file as /raw_evidence/0/path"),
        "{message}"
    );
}

/// The schema of version 3, and what versions 1 and 2 still refuse.
#[trace("FR-252-AC-6", "FR-252-AC-2")]
#[test]
fn the_version_3_schema_requires_a_digest_on_each_entry_and_none_elsewhere() {
    let valid = version_3(monitoring("watch", "available", &[PATH], ""), &[RAW_SHA256]);
    let refused = |candidate: &Value, what: &str| {
        let error = validate_operational_record(candidate)
            .err()
            .unwrap_or_else(|| panic!("{what} is admitted"));
        assert_eq!(
            error.code(),
            InterventionRefusalCode::InvalidRecord,
            "{what}"
        );
    };

    let typed = validate_operational_record(&valid).expect("a version-3 record is admitted");
    let digest = typed.record().base().raw_evidence[0]
        .digest
        .as_ref()
        .expect("the typed record keeps the digest");
    assert_eq!(digest.value, RAW_SHA256);
    assert_eq!(typed.record().base().schema_version, 3);

    let mut no_digest = valid.clone();
    no_digest["raw_evidence"][0]
        .as_object_mut()
        .unwrap()
        .remove("digest");
    refused(&no_digest, "a version-3 entry without a digest");

    let mut short = valid.clone();
    short["raw_evidence"][0]["digest"]["value"] = json!(&RAW_SHA256[..63]);
    refused(&short, "a digest of the wrong length");

    let mut in_source = valid.clone();
    in_source["source"]["digest"] = json!({ "algorithm": "sha256", "value": RAW_SHA256 });
    refused(&in_source, "a version-3 source digest, a digest of no file");

    let mut version_2 = monitoring("watch", "available", &[PATH], RAW_SHA256);
    version_2["raw_evidence"][0]["digest"] = json!({ "algorithm": "sha256", "value": RAW_SHA256 });
    refused(&version_2, "a raw-evidence digest in version 2");

    let mut version_1 = monitoring("watch", "available", &[PATH], RAW_SHA256);
    version_1["schema_version"] = json!(1);
    // Version 1 has neither monitoring controls nor a `source`.
    version_1["control_kind"] = json!("release");
    version_1.as_object_mut().unwrap().remove("source");
    validate_operational_record(&version_1).expect("a version-1 record is admitted");
    version_1["raw_evidence"][0]["digest"] = json!({ "algorithm": "sha256", "value": RAW_SHA256 });
    refused(&version_1, "a raw-evidence digest in version 1");

    let mut version_4 = valid;
    version_4["schema_version"] = json!(4);
    refused(&version_4, "schema version 4");
}

/// Intake refuses a version-3 record that names one path twice, and one whose
/// file does not have the digest of its entry; it writes nothing.
#[trace("FR-252-AC-7")]
#[test]
fn intake_refuses_a_repeated_path_and_a_file_without_its_digest() {
    let (workspace, _) = released();
    let root = workspace.path();
    let pair: Value = serde_json::from_str(
        &std::fs::read_to_string(
            root.join("spec/evidence/operational/pairs")
                .join(release_evidence::PAIR),
        )
        .unwrap(),
    )
    .unwrap();
    let mut candidate = pair["records"][0].clone();
    candidate["record_id"] = json!("synthetic-release-again");
    let before: Vec<_> = std::fs::read_dir(root.join("spec/evidence/operational"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();

    let mut repeated = candidate.clone();
    let first = repeated["raw_evidence"][0].clone();
    repeated["raw_evidence"].as_array_mut().unwrap().push(first);
    let error = write_operational_record(root, &SystemClock, &repeated).unwrap_err();
    assert_eq!(error.code(), InterventionRefusalCode::InvalidRecord);
    assert!(
        error.findings().iter().any(|finding| finding
            == "/raw_evidence/3/path: names the same file as /raw_evidence/0/path"),
        "{:?}",
        error.findings()
    );

    let mut wrong = candidate;
    wrong["raw_evidence"][1]["digest"]["value"] = json!(ZEROS);
    let error = write_operational_record(root, &SystemClock, &wrong).unwrap_err();
    assert_eq!(error.code(), InterventionRefusalCode::RawEvidenceMismatch);
    assert!(
        error
            .findings()
            .iter()
            .any(|finding| finding.starts_with("/raw_evidence/1/path: ")
                && finding.contains("does not have the digest of its entry")),
        "{:?}",
        error.findings()
    );

    let after: Vec<_> = std::fs::read_dir(root.join("spec/evidence/operational"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(before, after, "intake wrote nothing");
}

/// Records of version 1 and 2 are still read, and answer as before: no digest,
/// no claim, and the advice to import again as version 3.
#[trace("FR-060-AC-14", "FR-060-AC-17")]
#[test]
fn version_1_records_of_the_github_release_producer_still_make_no_claim() {
    let (workspace, _) = released();
    let root = workspace.path();
    let path = root
        .join("spec/evidence/operational/pairs")
        .join(release_evidence::PAIR);
    let mut pair: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    for record in pair["records"].as_array_mut().unwrap() {
        record["schema_version"] = json!(1);
        for entry in record["raw_evidence"].as_array_mut().unwrap() {
            entry.as_object_mut().unwrap().remove("digest");
        }
    }
    std::fs::write(&path, pair.to_string()).unwrap();

    for entry in &entries(root) {
        let id = entry.record_id.as_str();
        assert_eq!(entry.claims, Vec::<String>::new(), "{id}");
        let gaps = raw_gaps(entry);
        assert_eq!(gaps.len(), 3, "one gap for each file: {entry:?}");
        for (gap, raw) in gaps.iter().zip(&entry.raw_evidence) {
            assert_eq!(
                *gap,
                format!(
                    "record {id}: raw evidence file {} cannot be compared, because the record \
                     holds no digest; digest in the record: none; what to do: import the \
                     evidence again from its source system, as a version 3 record",
                    raw.path
                )
            );
        }
    }
}

// --------------------------------------------------------------- good paths

/// A GitHub release import with its three unchanged exports gives its claims,
/// and each entry holds the digest of its file.
#[trace("FR-060-AC-35", "FR-252-AC-8")]
#[test]
fn a_github_release_import_with_unchanged_exports_gives_its_claims() {
    let (workspace, _) = released();
    let root = workspace.path();
    let entries = entries(root);
    assert_eq!(entries.len(), 2);
    for entry in &entries {
        let id = entry.record_id.as_str();
        assert_eq!(entry.claims.len(), 1, "{entry:?}");
        assert!(
            entry.claims[0].starts_with("release control quoin-npm-release was "),
            "{id}: {:?}",
            entry.claims
        );
        assert_eq!(raw_gaps(entry), Vec::<String>::new(), "{id}");
        assert_eq!(entry.raw_evidence.len(), 3);
        for raw in &entry.raw_evidence {
            let digest = raw.digest.as_ref().expect("each entry holds a digest");
            assert_eq!(
                digest.value,
                file_sha256(root, raw.path.as_str()),
                "{}",
                raw.path
            );
        }
    }
}

/// An empty file whose digest is that of no bytes keeps the claim.
#[trace("FR-060-AC-36", "FR-252-AC-7")]
#[test]
fn an_empty_file_with_its_digest_keeps_the_claim() {
    let workspace = tempfile::tempdir().unwrap();
    write(workspace.path(), PATH, "");
    store(
        workspace.path(),
        &version_3(
            monitoring("watch", "available", &[PATH], ""),
            &[EMPTY_SHA256],
        ),
    );
    let entry = &entries(workspace.path())[0];
    assert_eq!(entry.claims.len(), 1, "{entry:?}");
    assert_eq!(entry.gaps, [DECLARED_GAP]);
    assert_eq!(sha256(""), EMPTY_SHA256);
}

/// Several files, each with its own digest, keep the claim; one changed file
/// gets the only gap.
#[trace("FR-060-AC-16", "FR-060-AC-36")]
#[test]
fn several_files_each_with_its_own_digest_keep_the_claim() {
    let second = "raw_evidence/validation.json";
    let workspace = tempfile::tempdir().unwrap();
    write(workspace.path(), PATH, RAW);
    write(workspace.path(), second, CHANGED);
    let changed_sha256 = sha256(CHANGED);
    store(
        workspace.path(),
        &version_3(
            monitoring("watch", "available", &[PATH, second], ""),
            &[RAW_SHA256, &changed_sha256],
        ),
    );
    let entry = &entries(workspace.path())[0];
    assert_eq!(entry.claims.len(), 1, "{entry:?}");
    assert_eq!(entry.gaps, [DECLARED_GAP]);

    write(workspace.path(), second, RAW);
    let entry = &entries(workspace.path())[0];
    assert_eq!(entry.claims, Vec::<String>::new());
    assert_eq!(
        raw_gaps(entry),
        [format!(
            "record watch: raw evidence file {second} does not have the digest in the record; \
             digest in the record: sha256 {changed_sha256}; digest of the file: sha256 \
             {RAW_SHA256}; what to do: {TO_DO_CHANGED}"
        )]
    );
}

/// Importing again from unchanged exports writes the same bytes and keeps the
/// claims. After an export changed, importing again under a new record prefix
/// gives the new records their claims, and the old ones stay without one.
#[trace("FR-060-AC-37", "FR-252-AC-8")]
#[test]
fn importing_again_gets_the_claim_back() {
    let (workspace, definition) = released();
    let root = workspace.path();
    let pair = root
        .join("spec/evidence/operational/pairs")
        .join(release_evidence::PAIR);
    let first = std::fs::read(&pair).unwrap();
    let again = produce_github_release_operational(root, &SystemClock, &definition)
        .expect("importing unchanged exports again is idempotent");
    assert_eq!(again.path, pair);
    assert_eq!(std::fs::read(&pair).unwrap(), first, "the same bytes");
    assert!(entries(root).iter().all(|entry| entry.claims.len() == 1));

    let workflow = export(release_evidence::WORKFLOW);
    let text = std::fs::read_to_string(root.join("spec/evidence").join(&workflow)).unwrap();
    write(root, &workflow, &format!("{text}# reviewed\n"));
    assert!(entries(root).iter().all(|entry| entry.claims.is_empty()));

    let mut renamed = release_evidence::definition_document();
    renamed["record_prefix"] = json!("synthetic-release-reimported");
    let renamed: GitHubReleaseProducerDefinition = serde_json::from_value(renamed).unwrap();
    produce_github_release_operational(root, &SystemClock, &renamed)
        .expect("the changed exports are imported again under new ids");
    for entry in entries(root) {
        let id = entry.record_id.as_str();
        if id.starts_with("synthetic-release-reimported") {
            assert_eq!(entry.claims.len(), 1, "{entry:?}");
            assert_eq!(raw_gaps(&entry), Vec::<String>::new(), "{id}");
        } else {
            assert_eq!(entry.claims, Vec::<String>::new(), "{id}");
        }
    }
}
