// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `quoin evidence monitor --record sink-write` with the real `fsl monitor`, and
//! the way from a model to a stored session (FR-280, FR-281).
//!
//! Needs `--features fsl-monitor-integration` and `FSL_BIN`, the `fsl` of the
//! release that gave the recorded verdicts.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use std::fs;
use std::path::Path;

use agent_ix_monitoring_contracts::{FSL_VERSION, SINK_EXAMPLES, SinkExample};
use ix_trace_rs::trace;
use serde_json::{Value, json};

use crate::flow_model;
use crate::monitoring_support::{SINKS, Session, Site, files, sink_example, split};
use crate::tc_monitor_command::assert_recorded;
use crate::tc_monitor_sinks::assert_open;

/// The kinds and categories of an event, as FR-063 numbers them.
const SCREEN: u8 = 1;
const PROMPT: u8 = 5;
const TOOL: u8 = 6;
const HEALTH: &[u8] = &[0];
const FINANCIAL: &[u8] = &[2];

fn fsl() -> String {
    std::env::var("FSL_BIN").expect("FSL_BIN must be set to run this test")
}

/// The arguments of a session over sink writes with the real `fsl`.
fn with_fsl<'a>(fsl: &'a str, more: &[(&'a str, &'a str)]) -> Vec<(&'a str, &'a str)> {
    [&SINKS[..], &[("--fsl", fsl)], more].concat()
}

/// One write to a data sink.
struct Write {
    kind: u8,
    sink: &'static str,
    categories: &'static [u8],
    purpose: &'static str,
    provider: &'static str,
}

/// A stream with one window that holds this write and nothing else.
fn stream(write: &Write) -> String {
    let template = sink_example("screen-for-treatment").example.stream;
    let mut events: Vec<Value> = template
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let sample = &mut events[0]["observation"]["sample"];
    sample["kind"]["integer"] = json!(write.kind.to_string());
    sample["sink"]["text"] = json!(write.sink);
    let categories: Vec<Value> = write
        .categories
        .iter()
        .map(|category| json!({ "integer": category.to_string() }))
        .collect();
    sample["categories"]["set"] = json!(categories);
    sample["purpose"]["text"] = json!(write.purpose);
    sample["provider"]["text"] = json!(write.provider);
    let writes = &mut events[1]["window"]["writes"];
    writes["ui_screen"] = json!(0);
    let kind = agent_ix_flow_monitor::KINDS[usize::from(write.kind) - 1];
    writes[kind] = json!(1);
    let lines: Vec<String> = events.iter().map(Value::to_string).collect();
    lines.join("\n") + "\n"
}

/// Hold one write under the rule of an example to an outcome. Both rules that are
/// used here watch health data and nothing else.
#[track_caller]
fn assert_write(rule: &SinkExample, write: &Write, outcome: &str) -> Site {
    let site = Site::for_sinks(rule);
    let fsl = fsl();
    let session = site.session(&stream(write), &with_fsl(&fsl, &[]));
    let reasons: &[&str] = if outcome == "violation" {
        &["rule_violated"]
    } else {
        &[]
    };
    if outcome == "pass" && write.categories != HEALTH {
        session.assert_unwatched();
    } else {
        session.assert_found(outcome, reasons);
    }
    let request: Value = serde_json::from_str(rule.request).unwrap();
    assert_eq!(
        session.document()["rule"]["identity"],
        request["request"]["program"]["source"]["identity"]
    );
    site
}

#[trace("FR-280-AC-33")]
#[test]
fn tc_1564_050_every_sink_example_comes_to_its_outcome_with_the_monitor() {
    let fsl = fsl();
    for sink in SINK_EXAMPLES {
        let site = Site::for_sinks(sink);
        let session = site.session(sink.example.stream, &with_fsl(&fsl, &[]));
        // The windows of a violation are where the recorded verdicts put them.
        assert_recorded(&site, &sink.example, &session);
        assert_eq!(session.document()["fsl_version"], FSL_VERSION);
    }
}

#[trace("FR-280-AC-37")]
#[test]
fn tc_1564_051_a_live_stream_and_a_file_give_the_same_document_with_the_monitor() {
    let fsl = fsl();
    for name in ["covered-write", "uncovered-write"] {
        let sink = sink_example(name);
        let (from, to) = sink.example.expected.period;
        let extra = with_fsl(&fsl, &[("--from", from), ("--to", to)]);
        let file = Site::for_sinks(sink);
        let from_file = file.session(sink.example.stream, &extra);
        let site = Site::for_sinks(sink);
        let mut live = site.live(&extra);
        let (first, rest) = split(sink.example.stream, 3);
        live.send(&first);
        live.send(&rest);
        let from_stdin = live.wait(&site);
        assert_recorded(&site, &sink.example, &from_stdin);
        let bytes = |session: &Session| fs::read(&session.files.as_ref().unwrap().1).unwrap();
        assert_eq!(bytes(&from_stdin), bytes(&from_file), "{name}");
    }
}

/// The cases of the rule about prompts and tool calls. Each sink has the facts
/// that its rule file lists.
#[trace("FR-280-AC-33", "FR-280-AC-38")]
#[test]
fn tc_1566_052_a_prompt_or_tool_call_with_health_data_needs_an_agreement() {
    let rule = sink_example("covered-write");
    for (kind, sink, categories, provider, outcome) in [
        (PROMPT, "SINK-DRAFT", HEALTH, "prov-x", "violation"),
        (PROMPT, "SINK-ASSIST", HEALTH, "prov-unnamed", "violation"),
        (PROMPT, "SINK-ASSIST", HEALTH, "prov-y", "pass"),
        (TOOL, "SINK-CALENDAR", HEALTH, "prov-x", "violation"),
        // An empty provider states nothing; `none` states that there is none.
        (PROMPT, "SINK-ASSIST", HEALTH, "", "violation"),
        (PROMPT, "SINK-LOCAL", HEALTH, "", "violation"),
        (PROMPT, "SINK-LOCAL", HEALTH, "none", "pass"),
        (PROMPT, "SINK-PSEUDO", HEALTH, "none", "pass"),
        (PROMPT, "SINK-ASSIST", HEALTH, "none", "violation"),
        (PROMPT, "SINK-DRAFT", FINANCIAL, "prov-x", "pass"),
        (PROMPT, "SINK-DRAFT", &[], "prov-x", "pass"),
        // Covered at one sink, and used at one that names another processor.
        (TOOL, "SINK-PARTNER", HEALTH, "prov-y", "violation"),
    ] {
        let write = Write {
            kind,
            sink,
            categories,
            purpose: "treatment",
            provider,
        };
        eprintln!("kind {kind} at {sink}, {categories:?}, provider {provider:?}");
        let site = assert_write(rule, &write, outcome);
        if (kind, sink, categories) == (PROMPT, "SINK-DRAFT", HEALTH) {
            assert_open(&site, "health-in-llm-prompt-or-tool-call");
        }
    }
}

#[trace("FR-280-AC-33", "FR-280-AC-38")]
#[test]
fn tc_1564_053_a_screen_with_health_data_needs_the_purpose_treatment() {
    let rule = sink_example("screen-for-treatment");
    for (categories, purpose, outcome) in [
        (HEALTH, "treatment", "pass"),
        (HEALTH, "invoicing", "violation"),
        (HEALTH, "", "violation"),
        (FINANCIAL, "invoicing", "pass"),
    ] {
        let write = Write {
            kind: SCREEN,
            sink: "SINK-DESK-SCREEN",
            categories,
            purpose,
            provider: "none",
        };
        eprintln!("{categories:?} for {purpose:?}");
        let site = assert_write(rule, &write, outcome);
        if outcome == "violation" {
            assert_open(&site, "health-display-for-treatment-only");
        }
    }
}

/// `fsl` finds no clause of that name in the rule file.
#[trace("FR-280-AC-40")]
#[test]
fn tc_1564_054_a_request_that_names_other_kinds_than_the_rule_never_passes() {
    let fsl = fsl();
    for name in ["covered-write", "uncovered-write"] {
        let sink = sink_example(name);
        let site = Site::for_sinks(sink);
        let request = sink.request.replace("_kinds_56", "_kinds_1");
        assert_ne!(request, sink.request);
        fs::write(site.tool("request.json"), request).unwrap();
        // The rule file says what the named clause has to check, and has no clause
        // of that name. Without the line it is refused before fsl runs (FR-280-AC-50).
        let rule: Vec<String> = sink
            .rule
            .lines()
            .map(|line| match line.strip_prefix("// watches ") {
                Some(_) => line.replace("_kinds_56:", "_kinds_1:"),
                None => line.to_owned(),
            })
            .collect();
        let rule = rule.join("\n") + "\n";
        assert_ne!(rule.trim_end(), sink.rule.trim_end());
        fs::write(site.tool("rule.fsl"), rule).unwrap();
        let session = site.session(sink.example.stream, &with_fsl(&fsl, &[]));
        session.assert_found("incomplete", &["monitor_failed"]);
        assert!(!site.evidence().join("bindings.json").exists());
    }
}

/// Write the rule of the model, or compare it, through the command.
fn monitor_rule(site: &Site, out: &Path, more: &[&str]) -> Option<i32> {
    let report = site.tool("flow.json");
    fs::write(&report, flow_model::report(site.repo.path())).unwrap();
    let mut arguments = vec!["evidence", "monitor-rule", "--rule", flow_model::RULE];
    arguments.extend(["--flow-report", report.to_str().unwrap()]);
    arguments.extend(["--out", out.to_str().unwrap()]);
    arguments.extend(more);
    site.quoin(&arguments).status.code()
}

/// From a model through its flow report and the written rule to a stored session,
/// and again after an agreement in the model ended.
#[trace("FR-281-AC-4", "FR-280-AC-38")]
#[test]
fn tc_1566_055_a_model_decides_the_sessions_of_its_system() {
    let fsl = fsl();
    let site = Site::new();
    flow_model::write(site.repo.path());
    let out = site.tool("prompts");
    assert_eq!(monitor_rule(&site, &out, &[]), Some(0));
    let request = out.join("request.json");
    let session = |suite: &str, name: &str| {
        let extra = with_fsl(
            &fsl,
            &[
                ("--request", request.to_str().unwrap()),
                ("--suite", suite),
                ("--json", ""),
            ],
        );
        let input = sink_example(name).example.stream;
        let session = site.session(input, &extra);
        let shown: Value = serde_json::from_str(&session.stdout).unwrap();
        let document = &shown["document"];
        assert_eq!(document["rule"]["identity"], flow_model::RULE);
        let stored = site
            .repo
            .path()
            .join(shown["document_path"].as_str().unwrap());
        assert_eq!(crate::monitoring_support::json(&stored), *document);
        let outcome = document["outcome"].as_str().unwrap().to_owned();
        (outcome, document["violations"]["positions"].clone())
    };
    let at = |window: u64, event: u64| {
        let position = json!([{ "window_sequence": window, "event_sequence": event }]);
        ("violation".to_owned(), position)
    };
    assert_eq!(
        session("COVERED", "covered-write"),
        ("pass".to_owned(), json!([]))
    );
    assert_eq!(session("UNCOVERED", "uncovered-write"), at(15, 14));

    flow_model::withdraw(site.repo.path());
    assert_eq!(monitor_rule(&site, &out, &["--check"]), Some(1));
    assert_eq!(monitor_rule(&site, &out, &[]), Some(0));
    assert_eq!(monitor_rule(&site, &out, &["--check"]), Some(0));
    assert_eq!(session("COVERED", "covered-write"), at(13, 11));
}

/// Only the digest shows that a write went to another provider.
#[trace("FR-280-AC-45")]
#[test]
fn tc_2466_056_two_streams_with_the_same_counts_have_two_digests_with_the_monitor() {
    let rule = sink_example("covered-write");
    let [one, other] = ["prov-x", "prov-y"].map(|provider| {
        let write = Write {
            kind: PROMPT,
            sink: "SINK-DRAFT",
            categories: FINANCIAL,
            purpose: "treatment",
            provider,
        };
        let site = assert_write(rule, &write, "pass");
        let [document] = files(&site.evidence().join("analysis-reports"))
            .try_into()
            .expect("one document");
        let mut document = crate::monitoring_support::json(&document);
        let lines = document["lines"].take();
        let (digest, count) = crate::tc_monitor_events::of(&stream(&write));
        assert_eq!(lines, json!({ "digest": digest, "count": count }));
        (digest, document)
    });
    assert_ne!(one.0, other.0);
    assert_eq!(one.1, other.1);
}
