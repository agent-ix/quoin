// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The document that `quoin evidence monitor` writes says which lines were judged
//! (FR-280). `tc_monitor_sinks_fsl` has the case with the real `fsl`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use crate::monitoring_support::{HOLDS, Session, Site, example, split, steps, until};
use ix_trace_rs::trace;
use quoin_store::attachment::sha256_hex;
use rustix::process::Signal;

/// The digest and the number of lines that the document states.
fn events(session: &Session) -> (String, usize) {
    let lines = session.document()["lines"].clone();
    let count = lines["count"].as_u64().expect("a number");
    let digest = lines["digest"].as_str().expect("a text").to_owned();
    (digest, count.try_into().unwrap())
}

/// Those of whole lines.
pub(crate) fn of(lines: &str) -> (String, usize) {
    assert!(lines.ends_with('\n'));
    let digest = format!("sha256:{}", sha256_hex(lines.as_bytes()));
    (digest, lines.lines().count())
}

#[trace("FR-280-AC-41", "FR-280-AC-43")]
#[test]
fn tc_2466_030_the_same_lines_give_the_same_digest_live_and_from_a_file() {
    // The file of the second goes on after the close that ends the session.
    for name in ["complete-asked-exactly", "violation-after-period-asked"] {
        let example = example(name);
        let (from, to) = example.asked.unwrap();
        let period = [("--from", from), ("--to", to)];
        let whole = example.stream;
        let mut seen = Vec::new();
        for text in [whole, whole.trim_end()] {
            let site = Site::new();
            site.tell(&steps(example));
            seen.push(events(&site.session(text, &period)));

            let site = Site::new();
            site.tell(&steps(example));
            let mut live = site.live(&period);
            live.send(text);
            // Without a line feed, only the end of the input ends the last line.
            seen.push(events(&live.close(&site)));
        }
        let taken = seen[0].1;
        let goes_on = name == "violation-after-period-asked";
        assert_eq!(taken < whole.lines().count(), goes_on);
        let lines: String = whole.split_inclusive('\n').take(taken).collect();
        for found in seen {
            assert_eq!(found, of(&lines), "{name}");
        }
    }
}

#[trace("FR-280-AC-41")]
#[test]
fn tc_2466_032_a_carriage_return_is_in_the_digest() {
    let stream = example("complete").stream;
    let file = stream.replace('\n', "\r\n");
    let site = Site::new();
    site.tell(&[HOLDS, HOLDS]);
    let session = site.session(&file, &[]);
    session.assert_found("pass", &[]);
    let found = events(&session);
    assert_eq!(found, of(&file));
    assert_eq!(found.1, 6);
    assert_ne!(found.0, of(stream).0);
}

#[trace("FR-280-AC-41", "FR-280-AC-12")]
#[test]
fn tc_2466_033_a_line_that_a_signal_cuts_off_is_not_taken() {
    let (whole, _) = split(example("complete").stream, 3);
    let site = Site::new();
    site.tell(&[HOLDS]);
    let mut live = site.live(&[
        ("--from", "2026-03-02T07:00:00Z"),
        ("--to", "2026-03-02T09:00:00Z"),
    ]);
    // Written at once, so the beginning was read when the window is judged.
    live.send(&format!("{whole}{{\"schema"));
    until("the run on the window", || site.calls() == 1);
    live.signal(Signal::INT);
    let session = live.wait(&site);
    session.assert_found("incomplete", &["stream_cut"]);
    assert_eq!(events(&session), of(&whole));
}
