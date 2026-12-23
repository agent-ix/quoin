// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The session result document: what is written, and what is refused.

#![allow(
    clippy::panic,
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use agent_ix_monitoring_contracts::{EXAMPLES, RESULTS_REFUSED, RESULTS_V1, RESULTS_VALID};
use ix_trace_rs::trace;
use quoin_evidence::monitoring::{ResultRefusal, read_result};
use serde_json::{Value, json};

use crate::monitoring_support::{CONTRACTS, plan, replay, result};

fn valid(name: &str) -> &'static str {
    RESULTS_VALID
        .iter()
        .find(|(valid, _)| *valid == name)
        .unwrap_or_else(|| panic!("no result {name}"))
        .1
}

#[trace("FR-280-AC-2")]
#[test]
fn tc_1555_030_the_document_of_every_example_reads_back_as_it_was_written() {
    for example in EXAMPLES {
        let document = result(replay(plan(example), example).findings);
        let bytes = document.bytes().unwrap();
        assert_eq!(
            read_result(&CONTRACTS, &bytes),
            Ok(document),
            "{}",
            example.name
        );
        assert_eq!(bytes.last(), Some(&b'\n'), "{}", example.name);
    }
}

#[trace("FR-280-AC-17", "FR-280-AC-71")]
#[test]
fn tc_1555_031_the_shipped_results_are_read_or_refused_as_the_schema_says() {
    let mut readings = 0;
    for (name, text) in RESULTS_VALID {
        let read = read_result(&CONTRACTS, text.as_bytes());
        // Its events are none that a rule for subject events is about.
        if text.contains("numbered-reading-event/v1") {
            let refusal = read.unwrap_err().to_string();
            assert!(refusal.starts_with("/record: "), "{name}: {refusal}");
            readings += 1;
            continue;
        }
        let read = read.unwrap_or_else(|refusal| panic!("{name}: {refusal}"));
        let written: Value = serde_json::from_slice(&read.bytes().unwrap()).unwrap();
        assert_eq!(
            written,
            serde_json::from_str::<Value>(text).unwrap(),
            "{name}"
        );
    }
    assert!(readings > 0, "a document of a session over readings");
    for (name, text) in RESULTS_REFUSED {
        assert!(
            matches!(
                read_result(&CONTRACTS, text.as_bytes()),
                Err(ResultRefusal::AgainstSchema { .. })
            ),
            "{name}"
        );
    }
}

/// A stored document of version 1 is held against its own schema, and the rules for
/// readers hold for it as well.
#[trace("FR-280-AC-17", "FR-280-AC-70")]
#[test]
fn tc_2566_029_a_stored_document_of_version_1_is_read_as_that() {
    for (name, text) in RESULTS_V1 {
        let read = read_result(&CONTRACTS, text.as_bytes());
        let read = read.unwrap_or_else(|refusal| panic!("{name}: {refusal}"));
        assert_eq!(read.track, None, "{name}");
        let written: Value = serde_json::from_slice(&read.bytes().unwrap()).unwrap();
        let old: Value = serde_json::from_str(text).unwrap();
        assert_eq!(written, old, "{name}");

        // A member of version 2 does not make it one.
        let mut mixed = old.clone();
        mixed["criterion"] = json!("FR-1-AC-1");
        let mut renamed = old.clone();
        renamed["schema"] = json!("monitoring-session-result/v2");
        for wrong in [mixed, renamed] {
            let read = read_result(&CONTRACTS, wrong.to_string().as_bytes());
            let is_form = matches!(read, Err(ResultRefusal::AgainstSchema { .. }));
            assert!(is_form, "{name}: {read:?}");
        }
        let mut early = old;
        early["covered_until"] = json!("2026-03-01T00:00:00Z");
        let refusal = read_result(&CONTRACTS, early.to_string().as_bytes()).unwrap_err();
        let expected = "/covered_until: it is not before `period.start`";
        assert_eq!(refusal.to_string(), expected, "{name}");
    }
}

/// Each case breaks one rule that the schema accepts.
#[trace("FR-280-AC-17")]
#[test]
fn tc_1555_032_a_document_that_breaks_a_rule_for_readers_is_refused() {
    let gap = |first: u64, last: u64| json!({ "first": first, "last": last });
    let position = json!({ "window_sequence": 43, "event_sequence": 41 });
    let early = json!("2026-03-02T07:59:59+01:00");
    let cases = [
        ("pass", "/events/seen", json!(3), "/events"),
        ("pass", "/subjects/expected", json!(3), "/subjects"),
        ("nothing-observed", "/events/expected", json!(9), "/events"),
        (
            "pass",
            "/covered_until",
            json!("2026-03-02T08:09:59+01:00"),
            "/covered_until",
        ),
        ("incomplete", "/period/end", early.clone(), "/period/end"),
        ("violation", "/covered_until", early, "/covered_until"),
        (
            "pass",
            "/covered_until",
            json!("2026-02-30T08:10:00+01:00"),
            "/covered_until",
        ),
        (
            "pass",
            "/period/start",
            json!("2026-02-30T08:10:00+01:00"),
            "/period/start",
        ),
        (
            "violation-with-gap",
            "/gaps/ranges",
            json!([gap(45, 44)]),
            "/gaps/ranges",
        ),
        ("violation-with-gap", "/gaps/count", json!(2), "/gaps/count"),
        (
            "violation-with-gap",
            "/gaps/ranges",
            json!([gap(44, 44), gap(47, 47)]),
            "/gaps/count",
        ),
        (
            "violation-with-gap",
            "/violations/count",
            json!(101),
            "/violations/count",
        ),
        (
            "violation-with-gap",
            "/violations/positions",
            json!([position, position]),
            "/violations/count",
        ),
    ];
    for (name, pointer, value, member) in cases {
        let mut document: Value = serde_json::from_str(valid(name)).unwrap();
        *document.pointer_mut(pointer).unwrap() = value;
        match read_result(&CONTRACTS, document.to_string().as_bytes()) {
            Err(ResultRefusal::AgainstRule { member: named, .. }) => {
                assert_eq!(named, member, "{name} {pointer}");
            }
            other => panic!("{name} {pointer}: {other:?}"),
        }
    }
}

/// No session gives any of these, and the schema accepts each.
#[trace("FR-280-AC-67")]
#[test]
fn tc_2566_010_a_document_that_no_session_gives_is_refused() {
    let gaps = |ranges: &[(u64, u64)]| {
        let ranges: Vec<Value> = ranges
            .iter()
            .map(|(first, last)| json!({ "first": first, "last": last }))
            .collect();
        json!({ "count": ranges.len(), "ranges": ranges })
    };
    let later = json!("2026-03-02T08:20:00+01:00");
    for (name, pointer, value, member) in [
        (
            "incomplete",
            "/events",
            json!({ "expected": 4, "seen": 5 }),
            "/events",
        ),
        (
            "incomplete-no-window",
            "/covered_until",
            later,
            "/covered_until",
        ),
        (
            "violation-with-gap",
            "/violations",
            json!({ "count": 3, "positions": [
                { "window_sequence": 43, "event_sequence": 41 },
                { "window_sequence": 46, "event_sequence": 44 },
                { "window_sequence": 49, "event_sequence": 47 },
            ] }),
            "/violations/count",
        ),
        (
            "violation-with-gap",
            "/gaps",
            gaps(&[(50, 52), (44, 45)]),
            "/gaps/ranges",
        ),
        (
            "violation-with-gap",
            "/gaps",
            gaps(&[(44, 46), (45, 48)]),
            "/gaps/ranges",
        ),
        (
            "violation-with-gap",
            "/gaps",
            gaps(&[(44, 45), (46, 48)]),
            "/gaps/ranges",
        ),
    ] {
        let mut document: Value = serde_json::from_str(valid(name)).unwrap();
        *document.pointer_mut(pointer).unwrap() = value;
        match read_result(&CONTRACTS, document.to_string().as_bytes()) {
            Err(ResultRefusal::AgainstRule { member: named, .. }) => {
                assert_eq!(named, member, "{name} {pointer}");
            }
            other => panic!("{name} {pointer}: {other:?}"),
        }
    }
    let mut control: Value = serde_json::from_str(valid("violation-with-gap")).unwrap();
    control["gaps"] = gaps(&[(44, 45), (47, 48)]);
    assert!(read_result(&CONTRACTS, control.to_string().as_bytes()).is_ok());
}

#[trace("FR-280-AC-17")]
#[test]
fn tc_1555_033_a_full_list_goes_with_any_count_from_its_length_on() {
    for (count, accepted) in [(99, false), (100, true), (101, true)] {
        let mut document: Value = serde_json::from_str(valid("violation-with-gap")).unwrap();
        let ranges: Vec<Value> = (0..100_u64)
            .map(|index| json!({ "first": 2 * index + 1, "last": 2 * index + 1 }))
            .collect();
        document["gaps"] = json!({ "count": count, "ranges": ranges });
        let read = read_result(&CONTRACTS, document.to_string().as_bytes());
        assert_eq!(read.is_ok(), accepted, "{count}");
    }
}

#[trace("FR-280-AC-17")]
#[test]
fn tc_1555_034_a_damaged_document_is_refused() {
    let pass = valid("pass");
    let repeated = pass.replacen(
        "\"outcome\": \"pass\"",
        "\"outcome\": \"incomplete\", \"outcome\": \"pass\"",
        1,
    );
    assert_ne!(repeated, pass);
    for damaged in ["", "[]x", &pass[..pass.len() / 2], &repeated] {
        assert_eq!(
            read_result(&CONTRACTS, damaged.as_bytes()),
            Err(ResultRefusal::Damaged)
        );
    }
    let fraction = pass.replacen("\"windows\": 2", "\"windows\": 2.0", 1);
    assert_ne!(fraction, pass);
    assert!(matches!(
        read_result(&CONTRACTS, fraction.as_bytes()),
        Err(ResultRefusal::AgainstRule { member: "/", .. })
    ));
}

#[trace("FR-280-AC-8")]
#[test]
fn tc_1555_035_a_refusal_names_the_member_and_never_a_value() {
    let secret = "person u1 with r1";
    for (pointer, member) in [
        ("/source", "/source"),
        ("/rule/identity", "/rule/identity"),
        ("/covered_until", "/covered_until"),
        ("/outcome", "/outcome"),
        ("/reasons/0", "/reasons"),
    ] {
        let mut document: Value = serde_json::from_str(valid("violation-with-gap")).unwrap();
        *document.pointer_mut(pointer).unwrap() = json!(secret);
        let refusal = read_result(&CONTRACTS, document.to_string().as_bytes()).unwrap_err();
        let text = refusal.to_string();
        assert!(text.starts_with(member), "{text}");
        assert!(!text.contains(secret), "{text}");
        assert!(!format!("{refusal:?}").contains(secret));
    }
    let mut document: Value = serde_json::from_str(valid("pass")).unwrap();
    document["rule"].as_object_mut().unwrap().remove("clause");
    let refusal = read_result(&CONTRACTS, document.to_string().as_bytes()).unwrap_err();
    assert!(
        refusal.to_string().starts_with("/rule/clause: "),
        "{refusal}"
    );
}
