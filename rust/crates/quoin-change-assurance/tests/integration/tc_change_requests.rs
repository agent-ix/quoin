// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! A record's links to the tracker issues it implements (FR-063, Change
//! requests).
//!
//! A record names each Linear or Jira Cloud issue by workspace or site and
//! issue identifier. The member is optional, never empty when present, and
//! covered by the record digest. Every workspace, site and issue here is made up.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

use crate::common;

use std::path::Path;

use ix_trace_rs::trace;
use quoin_change_assurance::model::record::ChangeRequest;
use quoin_change_assurance::records::{
    prepare_change_record, read_change_record_json, record_bytes, record_digest,
};
use quoin_change_assurance::schemas::{ASSET_NAMES, asset};
use quoin_jsonschema::SchemaValidator;
use quoin_store::{JsonValue, canonical_bytes};

use self::common::{json, record_text, replacing};

fn request(workspace: &str, issue: &str) -> JsonValue {
    let mut fields = quoin_store::JsonObject::new();
    fields.set("tracker", JsonValue::string("linear"));
    fields.set("workspace", JsonValue::string(workspace));
    fields.set("issue", JsonValue::string(issue));
    JsonValue::Object(fields)
}

fn jira_request(site: &str, issue: &str) -> JsonValue {
    let mut fields = quoin_store::JsonObject::new();
    fields.set("tracker", JsonValue::string("jira"));
    fields.set("site", JsonValue::string(site));
    fields.set("issue", JsonValue::string(issue));
    JsonValue::Object(fields)
}

fn with_requests(requests: Vec<JsonValue>) -> JsonValue {
    replacing(
        &json(&record_text()),
        "change_requests",
        JsonValue::Array(requests),
    )
}

fn written(record: &JsonValue) -> JsonValue {
    let typed = prepare_change_record(record).expect("the record prepares");
    quoin_store::parse_strict_json(&record_bytes(&typed).unwrap()).unwrap()
}

fn validator() -> SchemaValidator {
    let name = ASSET_NAMES[0];
    let schema: serde_json::Value = serde_json::from_str(asset(name).unwrap()).unwrap();
    SchemaValidator::compile_vendored(Path::new(name), &schema, &[]).unwrap()
}

fn as_instance(value: &JsonValue) -> serde_json::Value {
    serde_json::from_slice(&canonical_bytes(value).unwrap()).unwrap()
}

/// Two Linear issues given out of order are written sorted by issue then
/// workspace, re-read unchanged and satisfy the published schema; a record
/// without the member is written without one.
#[trace("FR-063-AC-19", "FR-063-AC-23")]
#[test]
fn tc_change_requests_are_sorted_retained_and_optional() {
    let record = with_requests(vec![
        request("example-co", "ENG-12"),
        request("example-co", "APP-7"),
    ]);
    let stored = written(&record);
    let JsonValue::Array(entries) = stored.as_object().unwrap().get("change_requests").unwrap()
    else {
        panic!("change_requests is not an array");
    };
    let issues: Vec<&str> = entries
        .iter()
        .map(|entry| {
            entry
                .as_object()
                .unwrap()
                .get("issue")
                .unwrap()
                .as_str()
                .unwrap()
        })
        .collect();
    assert_eq!(issues, ["APP-7", "ENG-12"]);
    let reread = read_change_record_json(&stored).expect("the written record reads");
    assert_eq!(reread.change_requests.len(), 2);
    assert_eq!(
        reread.change_requests[0].url(),
        "https://linear.app/example-co/issue/APP-7"
    );
    assert_eq!(written(&stored), stored, "a re-read writes the same record");
    assert!(validator().is_valid(&as_instance(&stored)));

    let plain = written(&json(&record_text()));
    assert!(
        plain.as_object().unwrap().get("change_requests").is_none(),
        "a record without links is written without the member"
    );
    assert!(validator().is_valid(&as_instance(&plain)));

    let same_issue = written(&with_requests(vec![
        request("example-two", "ENG-1"),
        request("example-co", "ENG-1"),
    ]));
    let JsonValue::Array(entries) = same_issue
        .as_object()
        .unwrap()
        .get("change_requests")
        .unwrap()
    else {
        panic!("change_requests is not an array");
    };
    assert_eq!(
        entries[0]
            .as_object()
            .unwrap()
            .get("workspace")
            .unwrap()
            .as_str(),
        Some("example-co"),
        "one issue key in two workspaces is ordered by workspace"
    );
}

/// Mixed tracker links round-trip in canonical order, even when their issue
/// and workspace or site happen to match. URLs are derived from stored coordinates.
#[trace("FR-063-AC-22", "FR-063-AC-23")]
#[test]
fn tc_change_requests_mixed_trackers_round_trip() {
    let links = vec![
        request("example-co", "ENG-12"),
        jira_request("example-two", "ENG-12"),
        jira_request("example-co", "ENG-12"),
        request("example-two", "APP-7"),
        jira_request("example-co", "OPS-1"),
    ];
    let stored = written(&with_requests(links));
    let expected = with_requests(vec![
        request("example-two", "APP-7"),
        jira_request("example-co", "ENG-12"),
        jira_request("example-two", "ENG-12"),
        request("example-co", "ENG-12"),
        jira_request("example-co", "OPS-1"),
    ]);
    assert_eq!(
        stored.as_object().unwrap().get("change_requests"),
        expected.as_object().unwrap().get("change_requests"),
    );
    let reread = read_change_record_json(&stored).unwrap();
    assert_eq!(written(&stored), stored);
    assert!(validator().is_valid(&as_instance(&stored)));
    let urls: Vec<_> = reread
        .change_requests
        .iter()
        .map(ChangeRequest::url)
        .collect();
    assert_eq!(
        urls,
        [
            "https://linear.app/example-two/issue/APP-7",
            "https://example-co.atlassian.net/browse/ENG-12",
            "https://example-two.atlassian.net/browse/ENG-12",
            "https://linear.app/example-co/issue/ENG-12",
            "https://example-co.atlassian.net/browse/OPS-1",
        ]
    );
}

/// The schema checks shape, and the reader also checks uniqueness and order.
#[trace("FR-063-AC-20")]
#[test]
fn tc_change_requests_refuse_malformed_links() {
    let validator = validator();
    let mut extra = request("example-co", "ENG-1");
    if let JsonValue::Object(fields) = &mut extra {
        fields.set("url", JsonValue::string("https://example.invalid/x"));
    }
    let mut jira_without_site = request("example-co", "ENG-1");
    if let JsonValue::Object(fields) = &mut jira_without_site {
        fields.set("tracker", JsonValue::string("jira"));
    }
    let mut unknown = request("example-co", "ENG-1");
    if let JsonValue::Object(fields) = &mut unknown {
        fields.set("tracker", JsonValue::string("unknown"));
    }
    let long_workspace = "a".repeat(65);
    for (label, requests) in [
        ("an empty list", vec![]),
        ("an undeclared member", vec![extra]),
        ("unknown tracker", vec![unknown]),
        ("Jira without site", vec![jira_without_site]),
        ("an upper-case workspace", vec![request("Example", "ENG-1")]),
        ("a long workspace", vec![request(&long_workspace, "ENG-1")]),
        ("a workspace starting with -", vec![request("-co", "ENG-1")]),
        ("an empty workspace", vec![request("", "ENG-1")]),
        ("a lower-case team", vec![request("example-co", "eng-1")]),
        ("a leading zero", vec![request("example-co", "ENG-01")]),
        ("no number", vec![request("example-co", "ENG-")]),
        ("no team", vec![request("example-co", "-1")]),
        (
            "a team over 10",
            vec![request("example-co", "ABCDEFGHIJK-1")],
        ),
        (
            "a team starting with a digit",
            vec![request("example-co", "1EN-1")],
        ),
        (
            "a number over 9 digits",
            vec![request("example-co", "ENG-1234567890")],
        ),
    ] {
        let record = with_requests(requests);
        assert!(
            prepare_change_record(&record).is_err(),
            "the reader must refuse {label}"
        );
        assert!(
            !validator.is_valid(&as_instance(&record)),
            "the schema must refuse {label}"
        );
    }
    let duplicate = with_requests(vec![
        request("example-co", "ENG-1"),
        request("example-co", "ENG-1"),
    ]);
    assert!(
        prepare_change_record(&duplicate).is_err(),
        "write preparation must refuse a duplicate"
    );
    assert!(read_change_record_json(&duplicate).is_err());
    assert!(
        validator.is_valid(&as_instance(&duplicate)),
        "duplicate pairs pass schema validation"
    );

    let unsorted = as_instance(&with_requests(vec![
        request("example-co", "ENG-2"),
        request("example-co", "ENG-1"),
    ]));
    let stored: JsonValue =
        quoin_store::parse_strict_json(&serde_json::to_vec(&unsorted).unwrap()).unwrap();
    assert!(
        validator.is_valid(&unsorted),
        "out-of-order entries pass schema validation"
    );
    assert!(
        read_change_record_json(&stored).is_err(),
        "a stored record whose links are out of order is refused"
    );

    for good in [
        request("a", "A-1"),
        request("example-co-2", "ABCDEFGHIJ-999999999"),
    ] {
        let record = with_requests(vec![good]);
        prepare_change_record(&record).expect("a well-formed link is accepted");
        assert!(validator.is_valid(&as_instance(&record)));
    }
}

/// Jira site and issue coordinates must be structurally valid. Stored mixed
/// lists also have unique triples and canonical tracker/site order.
#[trace("FR-063-AC-20")]
#[test]
fn tc_change_requests_refuse_malformed_jira_links() {
    let validator = validator();
    let mut mixed_fields = jira_request("example-co", "ENG-1");
    if let JsonValue::Object(fields) = &mut mixed_fields {
        fields.set("workspace", JsonValue::string("example-co"));
    }
    let mut linear_with_site = request("example-co", "ENG-1");
    if let JsonValue::Object(fields) = &mut linear_with_site {
        fields.set("site", JsonValue::string("example-co"));
    }
    let mut jira_with_url = jira_request("example-co", "ENG-1");
    if let JsonValue::Object(fields) = &mut jira_with_url {
        fields.set(
            "url",
            JsonValue::string("https://example-co.atlassian.net/browse/ENG-1"),
        );
    }
    for bad in [
        json(r#"{"tracker":"jira","issue":"ENG-1"}"#),
        json(r#"{"tracker":"jira","site":123,"issue":"ENG-1"}"#),
        mixed_fields,
        linear_with_site,
        jira_with_url,
        jira_request("", "ENG-1"),
        jira_request("Example", "ENG-1"),
        jira_request("-example", "ENG-1"),
        jira_request("example-", "ENG-1"),
        jira_request("example.atlassian.net", "ENG-1"),
        jira_request("evil.invalid/", "ENG-1"),
        jira_request("example@evil", "ENG-1"),
        jira_request(&"a".repeat(64), "ENG-1"),
        jira_request("example", "eng-1"),
        jira_request("example", "ENG-01"),
        jira_request("example", "ENG-"),
    ] {
        let record = with_requests(vec![bad.clone()]);
        assert!(
            prepare_change_record(&record).is_err(),
            "writer accepted {bad:?}"
        );
        assert!(
            read_change_record_json(&record).is_err(),
            "reader accepted {bad:?}"
        );
        assert!(
            !validator.is_valid(&as_instance(&record)),
            "schema accepted {bad:?}"
        );
    }
    for good in [
        jira_request("a", "A-1"),
        jira_request(&"a".repeat(63), "ABCDEFGHIJ-999999999"),
    ] {
        let record = with_requests(vec![good]);
        assert!(prepare_change_record(&record).is_ok());
        assert!(validator.is_valid(&as_instance(&record)));
    }
    let duplicate = with_requests(vec![
        jira_request("example-co", "ENG-1"),
        jira_request("example-co", "ENG-1"),
    ]);
    assert!(prepare_change_record(&duplicate).is_err());
    assert!(read_change_record_json(&duplicate).is_err());
    assert!(validator.is_valid(&as_instance(&duplicate)));
    for unsorted in [
        vec![
            request("example-co", "ENG-1"),
            jira_request("example-co", "ENG-1"),
        ],
        vec![jira_request("b", "ENG-1"), jira_request("a", "ENG-1")],
    ] {
        let record = with_requests(unsorted);
        assert!(read_change_record_json(&record).is_err());
        assert!(prepare_change_record(&record).is_ok());
        assert!(validator.is_valid(&as_instance(&record)));
    }
}

/// The links are part of the reviewed record: adding, removing or changing one
/// changes the record digest.
#[trace("FR-063-AC-21")]
#[test]
fn tc_change_requests_change_the_record_digest() {
    let digest = |record: &JsonValue| {
        let typed = prepare_change_record(record).unwrap();
        record_digest(&record_bytes(&typed).unwrap())
    };
    let none = digest(&json(&record_text()));
    let one = digest(&with_requests(vec![request("example-co", "ENG-1")]));
    let two = digest(&with_requests(vec![
        request("example-co", "ENG-1"),
        request("example-co", "ENG-2"),
    ]));
    let other = digest(&with_requests(vec![request("example-co", "ENG-3")]));
    let other_workspace = digest(&with_requests(vec![request("example-two", "ENG-1")]));
    let jira = digest(&with_requests(vec![jira_request("example-co", "ENG-1")]));
    let jira_other_site = digest(&with_requests(vec![jira_request("example-two", "ENG-1")]));
    let jira_other_issue = digest(&with_requests(vec![jira_request("example-co", "ENG-2")]));
    let all = [
        &none,
        &one,
        &two,
        &other,
        &other_workspace,
        &jira,
        &jira_other_site,
        &jira_other_issue,
    ];
    for (index, left) in all.iter().enumerate() {
        for right in &all[index + 1..] {
            assert_ne!(left, right);
        }
    }
}
