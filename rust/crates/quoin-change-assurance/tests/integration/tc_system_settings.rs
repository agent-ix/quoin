// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Settings of outside systems: what a manifest refuses, how two manifests
//! differ, and what the delta check makes of a partial export.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "the test inputs are owned fixtures and a panic identifies a failed premise"
)]

use std::slice;

use ix_trace_rs::trace;
use quoin_change_assurance::external::import::ImportMapping;
use quoin_change_assurance::external::{
    BaselineComparison, BaselineManifest, ComparisonLimit, ItemDifference, Moment, NotComparable,
};
use quoin_change_assurance::schemas::{CHANGE_ASSURANCE_RECORD_V2, EXTERNAL_BASELINE_MAPPING_V1};
use quoin_change_assurance::{Outcome, Reason, VerificationInput, record_digest};
use serde_json::{Value, json};

use crate::tc_external_configuration::{
    ENVIRONMENT, approve, asset_is_valid, change, check, manifest, native, reference,
    set_observation, set_record, setting, setting_id, settings_manifest, wire, with_item,
    with_item_from,
};

const JANUARY: &str = "2026-01-31T10:00:00Z";
const FEBRUARY: &str = "2026-02-28T10:00:00Z";

fn formed(document: &Value) -> BaselineManifest {
    BaselineManifest::from_json(&native(document)).unwrap()
}

fn value(name: &str, value: &str) -> Value {
    setting(name, &json!({"value": value}))
}

fn moment(text: &str) -> Moment {
    Moment::parse(text).unwrap()
}

/// `(kind of difference, setting)` in the order of the setting names.
fn found(comparison: &BaselineComparison<'_>) -> Vec<(&'static str, String)> {
    let mut found: Vec<_> = comparison
        .differences()
        .iter()
        .map(|difference| {
            let item = difference.after().or(difference.before()).unwrap();
            let name = item.setting().unwrap().name().to_owned();
            (difference.as_str(), name)
        })
        .collect();
    found.sort_by(|left, right| left.1.cmp(&right.1));
    found
}

#[trace("FR-294-AC-1", "FR-273-AC-1")]
#[test]
fn a_manifest_refuses_settings_that_contradict_their_source_or_state() {
    let valid = settings_manifest(1, JANUARY, &[value("limit", "1000")]);
    assert!(BaselineManifest::from_json(&native(&valid)).is_ok());
    let cases = [
        ("/items/0/item_id", json!(setting_id("another"))),
        ("/items/0/digest", json!(record_digest(b"another"))),
        ("/items/0/state", json!({})),
        ("/items/0/state", json!({"version": "4"})),
        (
            "/items/0/state",
            json!({"value": "1", "export_digest": record_digest(b"1")}),
        ),
        ("/items/0/kind", json!("patch")),
        ("/items/0/changed_by", json!("")),
        ("/items/0/changed_at", json!("2026-01-10")),
        ("/items/0/changed_at", json!("2026-01-31T10:00:01Z")),
        ("/source/system", json!("two:parts")),
        ("/source/environment", json!("another tenant")),
        ("/source/completeness", json!("incomplete")),
        ("/source/fresh_until", json!(JANUARY)),
    ];
    for (pointer, bad) in cases {
        let mut altered = valid.clone();
        *altered.pointer_mut(pointer).unwrap() = bad.clone();
        assert!(
            BaselineManifest::from_json(&native(&altered)).is_err(),
            "{pointer} {bad}"
        );
    }
    // A string is marked as JSON text, or the text is not JSON.
    for state in [
        json!({"value": "\"1\"", "value_format": "json"}),
        json!({"value": "one", "value_format": "json"}),
        json!({"value": "1", "value_format": "xml"}),
    ] {
        let items = [setting("limit", &state)];
        assert!(
            BaselineManifest::from_json(&native(&settings_manifest(1, JANUARY, &items))).is_err(),
            "{state}"
        );
    }
    let mut undated = valid.clone();
    undated["source"]
        .as_object_mut()
        .unwrap()
        .remove("fresh_until");
    assert!(BaselineManifest::from_json(&native(&undated)).is_err());
    undated["source"]["completeness"] = json!("partial");
    assert!(BaselineManifest::from_json(&native(&undated)).is_ok());

    let without_source = manifest(1, "client:scope", &[value("limit", "1000")]);
    assert!(BaselineManifest::from_json(&native(&without_source)).is_err());
    let repeated = settings_manifest(1, JANUARY, &[value("limit", "1"), value("limit", "2")]);
    assert!(BaselineManifest::from_json(&native(&repeated)).is_err());
}

#[trace("FR-294-AC-4")]
#[test]
fn a_later_change_time_alone_is_no_delta() {
    let restated = |member: &str, stated: &str| {
        let mut item = value("set.back", "10");
        item[member] = json!(stated);
        item
    };
    let prior = formed(&settings_manifest(1, JANUARY, &[value("set.back", "10")]));
    for item in [
        restated("changed_at", "2026-02-10T08:00:00Z"),
        restated("changed_by", "eve"),
    ] {
        let candidate = formed(&settings_manifest(2, FEBRUARY, &[item]));
        let comparison =
            BaselineComparison::new(&prior, &candidate, &moment("2026-03-01T00:00:00Z")).unwrap();
        assert_eq!(
            found(&comparison),
            [("changed_in_between", "set.back".to_owned())]
        );
        assert!(!comparison.is_unchanged());
    }

    // A person whom only the later export states, with no change time.
    let mut unattributed = value("set.back", "10");
    let mut attributed = unattributed.clone();
    for member in ["changed_by", "changed_at"] {
        unattributed.as_object_mut().unwrap().remove(member);
    }
    attributed.as_object_mut().unwrap().remove("changed_at");
    attributed["changed_by"] = json!("eve");
    let unattributed = formed(&settings_manifest(1, JANUARY, &[unattributed]));
    let candidate = formed(&settings_manifest(2, FEBRUARY, &[attributed]));
    let as_of = moment("2026-03-01T00:00:00Z");
    assert_eq!(
        found(&BaselineComparison::new(&unattributed, &candidate, &as_of).unwrap()),
        [("changed_in_between", "set.back".to_owned())]
    );
    // With a change time before the earlier capture the person changed nothing
    // in between.
    let candidate = formed(&settings_manifest(2, FEBRUARY, &[value("set.back", "10")]));
    assert!(
        BaselineComparison::new(&unattributed, &candidate, &as_of)
            .unwrap()
            .is_unchanged()
    );

    // The same instant in another offset is no other time, and the earlier
    // manifest need not have stated one.
    let mut same_instant = value("set.back", "10");
    same_instant["changed_at"] = json!("2026-01-10T09:00:00+01:00");
    let candidate = formed(&settings_manifest(2, FEBRUARY, &[same_instant]));
    let as_of = moment("2026-03-01T00:00:00Z");
    assert!(
        BaselineComparison::new(&prior, &candidate, &as_of)
            .unwrap()
            .is_unchanged()
    );
    let mut silent = value("set.back", "10");
    silent.as_object_mut().unwrap().remove("changed_at");
    let prior = formed(&settings_manifest(1, JANUARY, &[silent]));
    let candidate = formed(&settings_manifest(
        2,
        FEBRUARY,
        &[restated("changed_at", "2026-02-10T08:00:00Z")],
    ));
    assert_eq!(
        found(&BaselineComparison::new(&prior, &candidate, &as_of).unwrap()),
        [("changed_in_between", "set.back".to_owned())]
    );
}

#[trace("FR-294-AC-4")]
#[test]
fn a_new_version_with_the_same_value_is_a_change() {
    let version = |version: &str| setting("limit", &json!({"value": "10", "version": version}));
    let prior = formed(&settings_manifest(1, JANUARY, &[version("4")]));
    let candidate = formed(&settings_manifest(2, FEBRUARY, &[version("5")]));
    let comparison =
        BaselineComparison::new(&prior, &candidate, &moment("2026-03-01T00:00:00Z")).unwrap();
    assert_eq!(found(&comparison), [("changed", "limit".to_owned())]);
    assert_eq!(comparison.limits(), []);
}

/// The later manifest changes one setting, adds one and lacks one.
#[trace("FR-294-AC-5")]
#[test]
fn a_limited_export_never_shows_a_removal_or_an_unchanged_system() {
    let prior = settings_manifest(1, JANUARY, &[value("a", "1"), value("b", "1")]);
    let candidate = settings_manifest(2, FEBRUARY, &[value("b", "2"), value("c", "1")]);
    let in_time = "2026-03-01T00:00:00Z";
    let mut partial = candidate.clone();
    partial["source"]["completeness"] = json!("partial");
    let mut not_later = candidate.clone();
    not_later["source"]["captured_at"] = json!(JANUARY);
    let mut same_revision = candidate.clone();
    same_revision["revision"] = json!(1);
    for (candidate, as_of, limits) in [
        (&candidate, in_time, vec![]),
        (&partial, in_time, vec![ComparisonLimit::CandidatePartial]),
        (
            &candidate,
            "2026-03-31T00:00:00Z",
            vec![ComparisonLimit::CandidateOld],
        ),
        (
            &candidate,
            "2026-02-28T09:59:59Z",
            vec![ComparisonLimit::CandidateFromTheFuture],
        ),
        (
            &not_later,
            in_time,
            vec![ComparisonLimit::CandidateNotLater],
        ),
        (
            &same_revision,
            in_time,
            vec![ComparisonLimit::CandidateNotLater],
        ),
    ] {
        let (prior, candidate) = (formed(&prior), formed(candidate));
        let comparison = BaselineComparison::new(&prior, &candidate, &moment(as_of)).unwrap();
        let absent = if limits.is_empty() {
            "removed"
        } else {
            "not_seen"
        };
        assert_eq!(comparison.limits(), limits, "{as_of}");
        assert_eq!(
            found(&comparison),
            [
                (absent, "a".to_owned()),
                ("changed", "b".to_owned()),
                ("added", "c".to_owned())
            ],
            "{limits:?}"
        );
    }

    // Nothing differs, and the old export still is not "unchanged".
    let same = formed(&settings_manifest(2, FEBRUARY, &[value("a", "1")]));
    let first = formed(&settings_manifest(1, JANUARY, &[value("a", "1")]));
    let at = |as_of: &str| BaselineComparison::new(&first, &same, &moment(as_of)).unwrap();
    assert!(at("2026-03-30T23:59:59Z").is_unchanged());
    let old = at("2026-03-31T00:00:00Z");
    assert!(old.differences().is_empty() && !old.is_unchanged());

    let mut partial = prior;
    partial["source"]["completeness"] = json!("partial");
    let (prior, candidate) = (formed(&partial), formed(&candidate));
    let comparison = BaselineComparison::new(&prior, &candidate, &moment(in_time)).unwrap();
    assert_eq!(comparison.limits(), [ComparisonLimit::PriorPartial]);
    assert_eq!(
        found(&comparison),
        [
            ("removed", "a".to_owned()),
            ("changed", "b".to_owned()),
            ("first_seen", "c".to_owned())
        ]
    );
}

#[trace("FR-294-AC-5")]
#[test]
fn a_prepared_inventory_shows_removals_and_names_that_it_is_undated() {
    let patch = |id: &str| json!({"item_id": id, "kind": "patch", "digest": record_digest(b"p")});
    let prior = formed(&manifest(
        1,
        "client:scope",
        &[patch("a:one"), patch("a:two")],
    ));
    let candidate = formed(&manifest(2, "client:scope", &[patch("a:one")]));
    let comparison = BaselineComparison::new(&prior, &candidate, &moment(FEBRUARY)).unwrap();
    assert!(matches!(
        comparison.differences(),
        [ItemDifference::Removed(item)] if item.id() == "a:two"
    ));
    assert_eq!(
        comparison.limits(),
        [
            ComparisonLimit::PriorWithoutSource,
            ComparisonLimit::CandidateWithoutSource
        ]
    );
}

#[trace("FR-294-AC-6")]
#[test]
fn manifests_of_different_things_are_not_compared() {
    let prior = settings_manifest(1, JANUARY, &[]);
    for (pointer, other, cause) in [
        (
            "/baseline_id",
            "client:another",
            NotComparable::OtherBaseline,
        ),
        (
            "/coverage_scope_id",
            "client:another",
            NotComparable::OtherScope,
        ),
        ("/source/system", "crm", NotComparable::OtherSystem),
        (
            "/source/environment",
            "test",
            NotComparable::OtherEnvironment,
        ),
    ] {
        let mut candidate = settings_manifest(2, FEBRUARY, &[]);
        *candidate.pointer_mut(pointer).unwrap() = json!(other);
        assert_eq!(
            BaselineComparison::new(&formed(&prior), &formed(&candidate), &moment(FEBRUARY))
                .unwrap_err(),
            cause
        );
    }
}

fn digest_of(item: &Value) -> Value {
    item["digest"].clone()
}

/// A verified change of `limit` from 1000 to 2000 between two exports, with
/// the given items beside it.
fn with_setting_change(
    before: &[Value],
    after: &[Value],
    completeness: &str,
) -> (VerificationInput, Value) {
    let (old, new) = (value("limit", "1000"), value("limit", "2000"));
    let prior = settings_manifest(1, JANUARY, &[&[old], before].concat());
    let mut candidate = settings_manifest(2, FEBRUARY, &[&[new], after].concat());
    candidate["source"]["completeness"] = json!(completeness);
    with_manifests(&prior, &candidate)
}

/// A verified record over the two manifests, with one delta row for `limit`.
/// The row is an addition when the prior manifest lacks the setting.
fn with_manifests(prior: &Value, candidate: &Value) -> (VerificationInput, Value) {
    let limit = setting_id("limit");
    let digest_in = |manifest: &Value| {
        manifest["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["item_id"] == json!(limit))
            .map_or(Value::Null, digest_of)
    };
    let bytes = [prior, candidate].map(|manifest| formed(manifest).canonical_bytes().unwrap());
    let candidate_reference = reference_to(candidate, &bytes[1]);

    let (mut input, mut observation) = with_item(false);
    let mut record = wire(input.record.document());
    let mut row = change(&limit, "system_setting", None, None, "proof-1");
    row["before_digest"] = digest_in(prior);
    row["after_digest"] = digest_in(candidate);
    record["external_configuration"] = json!({
        "prior": reference_to(prior, &bytes[0]), "candidate": candidate_reference,
        "changes": [row.clone()],
    });
    assert!(asset_is_valid(CHANGE_ASSURANCE_RECORD_V2, &record));
    set_record(&mut input, &record);
    observation["candidate"] = candidate_reference;
    observation["record_digest"] = json!(input.record.digest());
    observation["coverage_scope_id"] = candidate["coverage_scope_id"].clone();
    observation["item_id"] = json!(limit);
    observation["observed_digest"] = digest_in(candidate);
    set_observation(&mut input, &observation);
    let digest = input.record.digest().to_owned();
    approve(&mut input, &digest);
    let [prior, candidate] = bytes;
    input.external_baselines.prior = Some(prior);
    input.external_baselines.candidate = Some(candidate);
    (input, row)
}

fn reference_to(manifest: &Value, bytes: &[u8]) -> Value {
    let mut reference = reference(manifest["revision"].as_u64().unwrap(), bytes);
    reference["baseline_id"] = manifest["baseline_id"].clone();
    reference
}

#[trace("FR-294-AC-4", "FR-294-AC-11")]
#[test]
fn the_delta_check_is_incomplete_over_a_partial_export() {
    let kept = value("kept", "1");
    let mut set_back = kept.clone();
    set_back["changed_at"] = json!("2026-02-10T08:00:00Z");
    for (after, completeness, reasons, outcome) in [
        (vec![kept.clone()], "complete", vec![], Outcome::Valid),
        (vec![set_back], "complete", vec![], Outcome::Valid),
        (
            vec![],
            "complete",
            vec![Reason::ExternalDeltaMismatch],
            Outcome::Invalid,
        ),
        (
            vec![],
            "partial",
            vec![Reason::ExternalCoverageIncomplete],
            Outcome::Incomplete,
        ),
        (
            vec![kept.clone()],
            "partial",
            vec![Reason::ExternalCoverageIncomplete],
            Outcome::Incomplete,
        ),
        (
            vec![value("kept", "2")],
            "partial",
            vec![Reason::ExternalDeltaMismatch],
            Outcome::Invalid,
        ),
    ] {
        let (input, _) = with_setting_change(slice::from_ref(&kept), &after, completeness);
        let receipt = check(&input);
        assert_eq!(receipt.reasons, reasons, "{completeness} {after:?}");
        assert_eq!(receipt.outcome, outcome);
    }
}

#[trace("FR-294-AC-10")]
#[test]
fn an_approved_delta_row_joins_the_difference_to_a_later_export() {
    let (input, row) = with_setting_change(&[], &[], "complete");
    assert_eq!(check(&input).outcome, Outcome::Valid);
    let baselines = &input.external_baselines;
    let prior = BaselineManifest::from_bytes(baselines.prior.as_ref().unwrap()).unwrap();
    let at_the_change =
        BaselineManifest::from_bytes(baselines.candidate.as_ref().unwrap()).unwrap();
    let mut later = value("limit", "2000");
    later["changed_by"] = json!("ana");
    let later = formed(&settings_manifest(3, "2026-03-15T10:00:00Z", &[later]));
    assert_ne!(
        later.reference().unwrap().digest(),
        at_the_change.reference().unwrap().digest()
    );
    let comparison =
        BaselineComparison::new(&prior, &later, &moment("2026-03-16T00:00:00Z")).unwrap();
    let [difference] = comparison.differences() else {
        panic!("one setting differs: {comparison:?}");
    };
    assert_eq!(row["item_id"], json!(difference.item_id()));
    assert_eq!(row["before_digest"], json!(difference.before_digest()));
    assert_eq!(row["after_digest"], json!(difference.after_digest()));
}

#[trace("FR-294-AC-12")]
#[test]
fn the_mapping_schema_and_the_mapping_reader_agree() {
    let csv = json!({
        "schema_version": 1, "format": "csv",
        "baseline_id": "client:finance", "coverage_scope_id": "client:production",
        "system": "erp", "environment": ENVIRONMENT,
        "columns": {"setting": ["Table", "Key"], "value": "Value"},
    });
    let with = |pointer: &str, member: &str, value: Value| {
        let mut mapping = csv.clone();
        mapping.pointer_mut(pointer).unwrap()[member] = value;
        mapping
    };
    let json_format = |member: &str, value: Value| {
        let mut mapping = with("", "format", json!("json"));
        mapping[member] = value;
        mapping
    };
    for (mapping, accepted) in [
        (csv.clone(), true),
        (with("", "delimiter", json!("semicolon")), true),
        (with("", "delimiter", json!(";")), false),
        (with("", "rows", json!(["value"])), false),
        (json_format("rows", json!(["d", "results"])), true),
        (json_format("rows", json!([])), false),
        (json_format("delimiter", json!("comma")), false),
        (with("", "format", json!("xml")), false),
        (with("", "schema_version", json!(2)), false),
        (with("", "system", json!("s".repeat(223))), true),
        (with("", "system", json!("s".repeat(224))), false),
        (with("", "system", json!("an erp")), false),
        (with("", "environment", json!("")), false),
        (with("", "baseline_id", json!("finance")), false),
        (with("", "tenant", json!("100")), false),
        (with("/columns", "setting", json!([])), false),
        (with("/columns", "setting", json!(["Key", "Key"])), false),
        (with("/columns", "setting", json!("Key")), false),
        (with("/columns", "changed_at", json!("Changed")), true),
        (with("/columns", "changed_at", json!("")), false),
        (with("/columns", "owner", json!("Owner")), false),
        (with("", "columns", json!({"setting": ["Key"]})), false),
        (
            with(
                "",
                "columns",
                json!({"setting": ["Key"], "export_digest": "Digest"}),
            ),
            true,
        ),
    ] {
        assert_eq!(
            asset_is_valid(EXTERNAL_BASELINE_MAPPING_V1, &mapping),
            accepted,
            "the schema on {mapping}"
        );
        assert_eq!(
            ImportMapping::from_json(&native(&mapping)).is_ok(),
            accepted,
            "the reader on {mapping}"
        );
    }
}

#[trace("FR-294-AC-11")]
#[test]
fn the_delta_check_is_incomplete_over_a_partial_prior_export() {
    let limit = value("limit", "2000");
    let extra = value("extra", "1");
    for (prior_items, candidate_items) in [
        // Nothing differs beside the declared change.
        (vec![value("limit", "1000")], vec![limit.clone()]),
        // An item that only the candidate has, and no row declares it.
        (vec![value("limit", "1000")], vec![limit.clone(), extra]),
        // An item that only the candidate has, declared as an addition.
        (vec![], vec![limit]),
    ] {
        let mut prior = settings_manifest(1, JANUARY, &prior_items);
        prior["source"]["completeness"] = json!("partial");
        let candidate = settings_manifest(2, FEBRUARY, &candidate_items);
        let receipt = check(&with_manifests(&prior, &candidate).0);
        assert_eq!(receipt.reasons, [Reason::ExternalCoverageIncomplete]);
        assert_eq!(receipt.outcome, Outcome::Incomplete);
    }
}

#[trace("FR-294-AC-11")]
#[test]
fn the_delta_check_is_not_valid_over_a_candidate_that_is_not_later() {
    let prior = settings_manifest(1, FEBRUARY, &[value("limit", "1000")]);
    for captured_at in [JANUARY, FEBRUARY] {
        let candidate = settings_manifest(2, captured_at, &[value("limit", "2000")]);
        let receipt = check(&with_manifests(&prior, &candidate).0);
        assert_eq!(
            receipt.reasons,
            [Reason::ExternalCoverageIncomplete],
            "{captured_at}"
        );
        assert_eq!(receipt.outcome, Outcome::Incomplete);
    }

    // An undated candidate is not shown to be later either.
    let source = settings_manifest(1, JANUARY, &[])["source"].clone();
    let (input, _) = with_item_from(false, Some(source));
    let receipt = check(&input);
    assert_eq!(receipt.reasons, [Reason::ExternalCoverageIncomplete]);
    assert_eq!(receipt.outcome, Outcome::Incomplete);
}

#[trace("FR-294-AC-11")]
#[test]
fn the_delta_check_does_not_compare_another_system_or_environment() {
    let candidate = settings_manifest(2, FEBRUARY, &[value("limit", "2000")]);
    for (member, other) in [("system", "crm"), ("environment", "test")] {
        let mut prior = settings_manifest(1, JANUARY, &[]);
        prior["source"][member] = json!(other);
        let receipt = check(&with_manifests(&prior, &candidate).0);
        assert_eq!(receipt.reasons, [Reason::ExternalScopeMismatch], "{member}");
        assert_eq!(receipt.outcome, Outcome::Invalid);
    }
}

/// The later manifest has no source, so it cannot show that the patch is gone.
#[trace("FR-294-AC-5")]
#[test]
fn an_undated_later_manifest_shows_no_removal_from_a_dated_one() {
    let patch = json!({"item_id": "a:one", "kind": "patch", "digest": record_digest(b"p")});
    let prior = formed(&settings_manifest(1, JANUARY, &[patch]));
    let mut undated = settings_manifest(2, FEBRUARY, &[]);
    undated.as_object_mut().unwrap().remove("source");
    let candidate = formed(&undated);
    let comparison = BaselineComparison::new(&prior, &candidate, &moment(FEBRUARY)).unwrap();
    assert!(matches!(
        comparison.differences(),
        [ItemDifference::NotSeen(item)] if item.id() == "a:one"
    ));
    assert_eq!(
        comparison.limits(),
        [ComparisonLimit::CandidateWithoutSource]
    );
}
