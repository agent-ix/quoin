// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! What several sessions of one suite say together (FR-280): what was lost between
//! two of them, which rule judged them, whether it had something to check, and
//! what is left of a session that was killed.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use ix_trace_rs::trace;
use rustix::process::Signal;

use crate::monitoring_support::HOLDS;
use crate::monitoring_ward::{Stream, Ward, at};

const VIOLATED: &str = "say violation 10 0";
const VACUOUS: &str = "vacuous-evidence";
const STALE: &str = "stale-evidence";

/// The two clean sessions follow each other, so that nothing but the record of the
/// killed one can hold the criterion back.
#[trace("FR-280-AC-59")]
#[ignore = "PLAT-2566"]
#[test]
fn tc_2566_001_a_killed_session_that_saw_a_violation_is_not_healthy_after_two_clean_ones() {
    let ward = Ward::new();
    ward.site.tell(&[VIOLATED, HOLDS]);
    let mut live = ward.site.live(&[("--from", &at(0)), ("--to", &at(15))]);
    live.send(&Stream::new(1, 1, 0).text());
    assert_eq!(live.first_words(), "violation: window close 3, event 1\n");
    live.signal(Signal::KILL);
    assert_eq!(live.wait(&ward.site).status, None, "it was killed");

    ward.watch(Stream::new(4, 1, 5), &[])
        .assert_found("pass", &[]);
    ward.watch(Stream::new(7, 1, 10), &[])
        .assert_found("pass", &[]);
    ward.assert_held_back(STALE, &["violation that is open", "still running"]);
}

#[trace("FR-280-AC-53")]
#[test]
fn tc_2567_001_a_change_of_the_rule_that_nobody_states_is_not_healthy() {
    let ward = Ward::new();
    ward.watch(Stream::new(1, 1, 0), &[])
        .assert_found("pass", &[]);
    ward.assert_healthy();
    let replaced = ward.change_rule("weakened");
    ward.watch(Stream::new(4, 1, 5), &[])
        .assert_found("pass", &[]);
    ward.assert_held_back(VACUOUS, &[&replaced[..12], &ward.rule_digest()[..12]]);
}

/// The numbers follow on in the control, and in nothing else does it differ.
#[trace("FR-280-AC-51")]
#[test]
fn tc_2610_001_a_hole_between_two_sessions_is_not_healthy() {
    let ward = Ward::new();
    ward.watch(Stream::new(1, 3, 0), &[])
        .assert_found("pass", &[]);
    ward.watch(Stream::new(500, 1, 30), &[])
        .assert_found("pass", &[]);
    ward.assert_held_back(VACUOUS, &["10 to 499", &at(15), &at(30)]);

    let control = Ward::new();
    control
        .watch(Stream::new(1, 3, 0), &[])
        .assert_found("pass", &[]);
    control
        .watch(Stream::new(10, 1, 30), &[])
        .assert_found("pass", &[]);
    control.assert_healthy();
}

/// The words are those that a reader of a healthy criterion needs: something was
/// lost before, and where.
#[trace("FR-280-AC-51", "FR-280-AC-64")]
#[test]
fn tc_2610_002_the_audit_names_a_healed_hole_in_text_and_json() {
    let ward = Ward::new();
    ward.watch(Stream::new(1, 3, 0), &[]);
    ward.watch(Stream::new(500, 1, 30), &[]);
    ward.watch(Stream::new(503, 1, 35), &[]);
    let audit = ward.assert_healthy();
    let hole = &audit["monitoringSeries"][0]["holes"][0];
    assert_eq!(hole["missing"]["first"], 10, "{audit}");
    assert_eq!(hole["missing"]["last"], 499, "{audit}");
    assert_eq!(
        audit["monitoringSeries"][0]["claim"]["claim"],
        "not_complete"
    );
    let text = ward.text();
    let first = text.lines().next().unwrap();
    assert!(!first.contains("nothing to report"), "{first}");
    assert!(first.contains("lost"), "{first}");
    assert!(text.contains("events 10 to 499"), "{text}");
}

/// The state now is one thing, and what was lost before is another.
#[trace("FR-115-AC-33", "FR-280-AC-64")]
#[test]
fn tc_2610_003_the_matrix_names_a_healed_hole_and_no_pause() {
    let ward = Ward::new();
    ward.watch(Stream::new(1, 3, 0), &[]);
    ward.watch(Stream::new(500, 1, 30), &[]);
    ward.watch(Stream::new(503, 1, 35), &[]);
    let (text, json) = ward.matrix();
    let lost = &json["monitoring_lost"];
    assert_eq!(lost.as_array().map(Vec::len), Some(1), "{json}");
    let words = lost[0]["lost"][0].as_str().unwrap();
    assert!(words.contains("events 10 to 499"), "{lost}");
    assert!(text.contains(words), "{text}");
    assert!(json.to_string().contains(r#""evidence_status":"bound""#));

    let paused = Ward::new();
    paused.watch(Stream::new(1, 3, 0), &[]);
    paused.watch(Stream::new(10, 1, 30), &[]);
    let (text, json) = paused.matrix();
    assert_eq!(json.get("monitoring_lost"), None);
    assert!(!text.contains("lost"), "{text}");
    let text = paused.text();
    let first = text.lines().next().unwrap();
    assert!(first.contains("nothing to report"), "{first}");
    assert!(first.contains("paused without losing an event"), "{first}");
}

#[trace("FR-280-AC-49")]
#[ignore = "PLAT-2613"]
#[test]
fn tc_2613_001_a_pass_without_a_watched_event_supports_nothing() {
    let ward = Ward::new();
    let session = ward.watch(Stream::new(1, 2, 0).about("personal"), &[]);
    assert_eq!(session.document()["outcome"], "pass");
    assert_eq!(session.status, Some(1));
    assert_eq!(session.run()["entries"][0]["outcome"], "skip");
    assert!(!ward.site.evidence().join("bindings.json").exists());
    let words = "nothing to check: 0 of 2 subject events";
    assert!(session.stdout.contains(words), "{}", session.stdout);
    assert!(!session.stdout.contains("held"), "{}", session.stdout);
    ward.assert_held_back("undischarged", &[words]);

    // The next one with something to check supports the criterion.
    ward.watch(Stream::new(7, 1, 10), &[])
        .assert_found("pass", &[]);
    ward.assert_healthy();
}
