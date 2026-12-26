// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! What an access or sink-write session records and says, apart from times. The
//! expected text is what the command of a Quoin without sessions over readings
//! gave for these streams. An example that the contracts have gained since is not
//! in the text, and is not run here.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use std::fmt::Write as _;
use std::fs;

use agent_ix_monitoring_contracts::{EXAMPLES, Example, SINK_EXAMPLES};
use ix_trace_rs::trace;

use crate::monitoring_support::{SINKS, Site, json, steps};

/// What a session over one example leaves and says, with every time that is
/// not one of the stream replaced.
fn said(name: &str, site: &Site, example: &Example, extra: &[(&str, &str)]) -> String {
    let mut extra = extra.to_vec();
    if let Some((from, to)) = example.asked {
        extra.extend([("--from", from), ("--to", to)]);
    }
    site.tell(&steps(example));
    let session = site.session(example.stream, &extra);
    let (run, document) = session.files.as_ref().expect("a session");
    let recorded = json(run);
    let judged = json(document);
    let mut text = format!(
        "== {name}\nexit: {:?}\n-- stdout\n{}-- stderr\n{}-- run\n{}\n-- document\n{}\n",
        session.status,
        session.stdout,
        session.stderr,
        fs::read_to_string(run).unwrap(),
        fs::read_to_string(document).unwrap(),
    );
    // The times of the streams are of this day; every other one is of the clock.
    let mut clock = false;
    for time in [
        &judged["period"]["start"],
        &judged["period"]["end"],
        &judged["covered_until"],
    ] {
        let time = time.as_str().unwrap();
        if !time.starts_with("2026-03-02") {
            text = text.replace(time, "<clock>");
            clock = true;
        }
    }
    // The digest of a document is as variable as the times in it.
    if clock {
        let digest = recorded["entries"][0]["config"]["session_digest"]
            .as_str()
            .unwrap();
        text = text.replace(digest, "<digest>");
    }
    let timestamp = recorded["timestamp"].as_str().unwrap();
    text = text.replace(timestamp, "<clock>");
    let file = run.file_stem().unwrap().to_str().unwrap();
    text = text.replace(file, "<key>");
    text.replace(site.repo.path().to_str().unwrap(), "<repo>")
}

#[trace("FR-292-AC-11")]
#[test]
fn tc_2815_017_access_and_sink_write_sessions_are_byte_for_byte_as_before() {
    let before = include_str!("testdata/sessions-without-readings.txt");
    let listed = |name: &str| before.contains(&format!("== {name}\n"));
    let mut now = String::new();
    for example in EXAMPLES {
        let name = format!("access {}", example.name);
        if !listed(&name) {
            continue;
        }
        let extra = [("--source", example.source)];
        write!(now, "{}", said(&name, &Site::new(), example, &extra)).unwrap();
    }
    for sink in SINK_EXAMPLES {
        let name = format!("sink-write {}", sink.example.name);
        if !listed(&name) {
            continue;
        }
        let site = Site::for_sinks(sink);
        write!(now, "{}", said(&name, &site, &sink.example, &SINKS)).unwrap();
    }
    for (now, before) in now.split("\n== ").zip(before.split("\n== ")) {
        assert_eq!(now, before);
    }
    assert_eq!(now, before);
}
