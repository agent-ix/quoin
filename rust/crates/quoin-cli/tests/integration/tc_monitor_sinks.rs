// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `quoin evidence monitor --record sink-write` against the real binary, with
//! the verdicts that `fsl monitor` gave on the example streams (FR-280).
//! `tc_monitor_sinks_fsl` runs `fsl` itself.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use std::fs;

use agent_ix_monitoring_contracts::SINK_EXAMPLES;
use ix_trace_rs::trace;
use serde_json::{Value, json};

use crate::monitoring_support::{
    CRITERION, HOLDS, SINKS, Session, Site, example, sink_example, split, steps, until,
};
use crate::tc_monitor_command::{assert_recorded, assert_refused};

fn bytes(session: &Session) -> Vec<u8> {
    fs::read(&session.files.as_ref().expect("a session").1).unwrap()
}

#[trace("FR-280-AC-32")]
#[test]
fn tc_1564_030_every_sink_example_is_recorded_as_it_has_to_be() {
    for sink in SINK_EXAMPLES {
        let example = &sink.example;
        let site = Site::for_sinks(sink);
        site.tell(&steps(example));
        let session = site.session(example.stream, &SINKS);
        assert_recorded(&site, example, &session);
        assert_eq!(
            site.calls(),
            example.verdicts.len(),
            "{}: windows run",
            example.name
        );
        let request: Value = serde_json::from_str(sink.request).unwrap();
        let stated = &request["request"]["program"]["source"]["identity"];
        assert_eq!(session.document()["rule"]["identity"], *stated);
        let words = "outcome: nothing observed that the rule is about\n";
        assert_eq!(
            session.stdout.contains(words),
            example.expected.outcome == "nothing_observed",
            "{}",
            session.stdout
        );
    }
}

#[trace("FR-280-AC-34")]
#[test]
fn tc_1564_031_the_kinds_that_differ_are_named_beside_the_result() {
    let sink = sink_example("swapped-kinds");
    let site = Site::for_sinks(sink);
    let session = |extra: &[(&str, &str)]| {
        site.tell(&steps(&sink.example));
        let extra = [&SINKS, extra].concat();
        site.session(sink.example.stream, &extra)
    };
    let text = session(&[]);
    text.assert_found("incomplete", &["window_mismatch"]);
    for line in [
        "  llm_prompt events: window close 13 states 0, received 1 (1 such windows in all)\n",
        "  tool_call events: window close 13 states 1, received 0 (1 such windows in all)\n",
    ] {
        assert!(text.stdout.contains(line), "{}", text.stdout);
    }
    let shown: Value = serde_json::from_str(&session(&[("--json", "")]).stdout).unwrap();
    let named = |kind, stated, received| {
        json!({
            "kind": kind, "window_sequence": 13, "stated": stated, "received": received,
            "windows": 1,
        })
    };
    assert_eq!(
        shown["differing_kinds"],
        json!([named("llm_prompt", 0, 1), named("tool_call", 1, 0)])
    );
    let subjects = &shown["document"]["subjects"];
    assert_eq!(subjects["expected"], subjects["seen"]);

    let correct = sink_example("covered-write");
    let site = Site::for_sinks(correct);
    site.tell(&steps(&correct.example));
    let extra = [&SINKS[..], &[("--json", "")]].concat();
    let passed = site.session(correct.example.stream, &extra);
    let shown: Value = serde_json::from_str(&passed.stdout).unwrap();
    assert_eq!(shown.get("differing_kinds"), None);
}

/// A rule, a stream of the other record, and the arguments.
type Mismatch<'a> = (Site, &'a str, &'a [(&'a str, &'a str)]);

#[trace("FR-280-AC-35")]
#[test]
fn tc_1564_032_a_stream_of_the_other_record_is_incomplete_and_binds_nothing() {
    let sink = sink_example("covered-write");
    let writes = sink.example.stream;
    let accesses = example("complete").stream;
    let cases: [Mismatch<'_>; 3] = [
        (
            Site::for_sinks(sink),
            accesses,
            &[("--record", "sink-write")],
        ),
        (
            Site::new(),
            writes,
            &[("--source", "ward-app"), ("--record", "access")],
        ),
        (Site::new(), writes, &[("--source", "ward-app")]),
    ];
    for (site, stream, extra) in cases {
        site.tell(&[HOLDS, HOLDS]);
        let session = site.session(stream, extra);
        session.assert_found("incomplete", &["event_refused", "no_window"]);
        let refused = format!("refused lines: {}\n", stream.lines().count());
        assert!(session.stdout.contains(&refused), "{}", session.stdout);
        assert_eq!(site.calls(), 0);
        assert!(!site.evidence().join("bindings.json").exists());
    }
}

#[trace("FR-280-AC-36", "FR-280-AC-37")]
#[test]
fn tc_1564_033_a_clause_without_kinds_and_an_unknown_criterion_are_refused_first() {
    let sink = sink_example("covered-write");
    let site = Site::for_sinks(sink);
    let input = site.home.path().join("writes.jsonl");
    fs::write(&input, sink.example.stream).unwrap();
    let base = [&SINKS[..], &[("--input", input.to_str().unwrap())]].concat();
    let with = |more: (&'static str, String)| -> Vec<(&str, String)> {
        let base = base
            .iter()
            .map(|(name, value)| (*name, (*value).to_owned()));
        base.chain([more]).collect()
    };
    let refused = |more: (&'static str, String), reason: &str| {
        let extra = with(more);
        let extra: Vec<(&str, &str)> = extra
            .iter()
            .map(|(name, value)| (*name, value.as_str()))
            .collect();
        assert_refused(&site, &extra, reason);
    };
    let stated = "_kinds_56";
    assert_eq!(sink.request.matches(stated).count(), 1);
    for ending in [
        "",
        "_kinds_",
        "_kinds_0",
        "_kinds_9",
        "_kinds_65",
        "_kinds_55",
        "_kinds_56x",
    ] {
        let path = site.tool("other.json");
        fs::write(&path, sink.request.replace(stated, ending)).unwrap();
        refused(
            ("--request", path.to_str().unwrap().to_owned()),
            "does not state the kinds of sink",
        );
    }
    refused(
        ("--discharges", "FR-001-AC-9".to_owned()),
        "no requirement states this criterion",
    );
    // The control: without a fault, the same arguments are taken.
    site.tell(&steps(&sink.example));
    site.session(sink.example.stream, &SINKS)
        .assert_found("pass", &[]);
}

#[trace("FR-280-AC-37")]
#[test]
fn tc_1564_034_the_same_writes_give_the_same_document_live_and_from_a_file() {
    for name in ["covered-write", "uncovered-write"] {
        let sink = sink_example(name);
        let example = &sink.example;
        let (from, to) = example.expected.period;
        let extra = [&SINKS[..], &[("--from", from), ("--to", to)]].concat();
        let file = Site::for_sinks(sink);
        file.tell(&steps(example));
        let from_file = file.session(example.stream, &extra);

        let site = Site::for_sinks(sink);
        site.tell(&steps(example));
        let mut live = site.live(&extra);
        let (first, rest) = split(example.stream, 3);
        live.send(&first);
        until("the run on the first window", || site.calls() == 1);
        live.send(&rest);
        // The stream stays open: the window close ends the session.
        let from_stdin = live.wait(&site);
        assert_recorded(&site, example, &from_stdin);
        assert_eq!(bytes(&from_stdin), bytes(&from_file), "{name}");
    }
}

#[trace("FR-280-AC-39")]
#[test]
fn tc_1564_035_access_is_the_record_without_the_argument() {
    for (stream, verdicts) in [
        (example("complete").stream, [HOLDS, HOLDS]),
        (example("complete").stream, ["say violation 10 0", HOLDS]),
    ] {
        let site = Site::new();
        let session = |extra: &[(&str, &str)]| {
            site.tell(&verdicts);
            bytes(&site.session(stream, extra))
        };
        assert_eq!(session(&[("--record", "access")]), session(&[]));
    }
}

#[trace("FR-280-AC-38")]
#[test]
fn tc_1564_036_the_audit_lists_a_violation_of_the_rule_under_the_criterion() {
    let sink = sink_example("screen-for-invoicing");
    let site = Site::for_sinks(sink);
    site.tell(&steps(&sink.example));
    site.session(sink.example.stream, &SINKS)
        .assert_found("violation", &["rule_violated"]);
    assert_open(&site, "health-display-for-treatment-only");
}

/// The audit shows one open violation of this rule under the criterion, and the
/// matrix does not show the criterion as passed.
#[track_caller]
pub(crate) fn assert_open(site: &Site, rule: &str) {
    let shown = |command: &[&str]| -> Value {
        let output = site.quoin(&[command, &["--module", ".", "--json"]].concat());
        serde_json::from_slice(&output.stdout)
            .unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&output.stderr)))
    };
    let audit = shown(&["evidence", "audit"]);
    let [session] = audit["monitoringSessions"].as_array().unwrap().as_slice() else {
        panic!("{audit}");
    };
    assert_eq!(session["obligation"], CRITERION);
    assert_eq!(session["violation"]["state"], "open");
    assert_eq!(session["session"]["rule"]["identity"], rule);
    assert_eq!(audit["healthy"], json!([]));
    let matrix = shown(&["matrix"]);
    let criterion = &matrix["requirements"][0]["criteria"][0];
    assert_eq!(criterion["id"], CRITERION);
    assert_eq!(criterion["evidence_status"], "no run evidence");
}
