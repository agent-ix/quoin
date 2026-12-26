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
use serde_json::{Value, json};

use crate::monitoring_support::{CRITERION, HOLDS, Session, WARD};
use crate::monitoring_ward::{Stream, Ward, at};

const VIOLATED: &str = "say violation 10 0";
const VACUOUS: &str = "vacuous-evidence";
const STALE: &str = "stale-evidence";

/// The two clean sessions follow each other, so that nothing but the record of the
/// killed one can hold the criterion back.
#[trace("FR-280-AC-59")]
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

/// The text of the command has what the next one needs. Rule and request changed, so
/// it needs both options.
#[trace("FR-280-AC-53", "FR-280-AC-54", "FR-280-AC-66")]
#[test]
fn tc_2567_002_the_monitor_prints_the_options_that_state_a_change() {
    let ward = Ward::new();
    let version = |session: &Session| {
        let rule = session.document()["rule"].clone();
        let part = |member: &str| rule[member].as_str().unwrap().to_owned();
        let short = |member: &str| part(member)["sha256:".len()..][..12].to_owned();
        let (clause, digest, request) = (part("clause"), short("digest"), short("request_digest"));
        format!("clause {clause}, rule {digest}, request {request}")
    };
    let first = ward.watch(Stream::new(1, 1, 0), &[]);
    let replaced = [ward.change_rule("one more comment"), ward.change_request()];
    let second = ward.watch(Stream::new(4, 1, 5), &[]);
    second.assert_found("pass", &[]);
    let versions = [version(&first), version(&second)];
    assert_ne!(versions[0], versions[1]);
    for (session, version) in [&first, &second].into_iter().zip(&versions) {
        let named = |line: &str| line.starts_with("  rule: ") && line.ends_with(version.as_str());
        assert!(session.stdout.lines().any(named), "{}", session.stdout);
    }
    for part in &versions {
        assert!(second.stderr.contains(part), "{}", second.stderr);
    }
    let options = replaced
        .each_ref()
        .map(|old| format!("--replaces-rule {old}"));
    let both = options.join(" ");
    assert!(second.stderr.contains(&both), "{}", second.stderr);

    // One of the two is not enough.
    let rule = format!("sha256:{}", replaced[0]);
    ward.watch(Stream::new(7, 1, 10), &[("--replaces-rule", &rule)])
        .assert_found("pass", &[]);
    ward.assert_held_back(VACUOUS, &[&options[1]]);

    ward.site.tell(&[HOLDS]);
    let input = ward.site.home.path().join("more.jsonl");
    std::fs::write(&input, Stream::new(10, 1, 15).text()).unwrap();
    let given = [
        ("--input", input.to_str().unwrap()),
        ("--replaces-rule", rule.as_str()),
    ];
    let mut command = ward.site.monitor(&given);
    let output = command.args(["--replaces-rule", &replaced[1]]).output();
    let session = ward.site.finished(&output.unwrap());
    session.assert_found("pass", &[]);
    assert_eq!(session.stderr, "");
    let mut stated = replaced.map(|old| format!("sha256:{old}"));
    stated.sort();
    assert_eq!(session.document()["replaces_rule"], json!(stated));
    let audit = ward.assert_healthy();
    let changes = &audit["monitoringSeries"][0]["rule_changes"];
    assert_eq!(changes.as_array().map(Vec::len), Some(1), "{audit}");
    assert_ne!(changes[0].get("stated_by"), None, "{audit}");
    let text = ward.text();
    for version in &versions {
        let line = format!("  - {version}, since the session ");
        assert!(text.contains(&line), "{line} is not in {text}");
    }

    let unknown = "0".repeat(64);
    let session = ward.watch(Stream::new(13, 1, 20), &[("--replaces-rule", &unknown)]);
    session.assert_found("pass", &[]);
    let note = format!("--replaces-rule {unknown}: no session of the suite WARD had it\n");
    assert_eq!(session.stderr, note);
}

/// The monitor under the old rule still runs when the new one has begun.
#[trace("FR-280-AC-55")]
#[test]
fn tc_2567_003_a_violation_under_the_replaced_rule_is_stored() {
    let ward = Ward::new();
    let path = ward.site.tool("access_logging.fsl");
    let before = std::fs::read(&path).unwrap();
    ward.watch(Stream::new(1, 1, 0), &[]);
    let old = ward.change_rule("one more comment");
    ward.watch(Stream::new(4, 2, 5), &[("--replaces-rule", &old)]);
    ward.assert_healthy();
    std::fs::write(path, before).unwrap();
    ward.told(Stream::new(4, 1, 5), &[VIOLATED], &[])
        .assert_found("violation", &["rule_violated"]);
    ward.assert_held_back(STALE, &["violation that is open"]);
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

#[trace("FR-280-AC-65")]
#[test]
fn tc_2610_004_the_monitor_names_what_its_suite_lost_and_where_it_paused() {
    let ward = Ward::new();
    let first = ward.watch(Stream::new(1, 3, 0), &[]);
    assert!(!first.stdout.contains("in the suite"), "{}", first.stdout);
    let behind = ward.watch(Stream::new(500, 1, 30), &[]);
    let words = "lost in the suite: events 10 to 499";
    assert!(behind.stdout.contains(words), "{}", behind.stdout);

    let later = ward.watch(Stream::new(503, 1, 45), &[("--json", "")]);
    let shown: Value = serde_json::from_str(&later.stdout).unwrap();
    let series = &shown["series"];
    assert_eq!(series["holes"][0]["missing"]["last"], 499, "{shown}");
    assert_eq!(series["pauses"].as_array().map(Vec::len), Some(1));
    let last = ward.watch(Stream::new(506, 1, 50), &[]);
    let paused = "the source paused from ";
    assert!(last.stdout.contains(paused), "{}", last.stdout);
}

/// Two suites are not compared. Each reader is shown the rule of each.
#[trace("FR-115-AC-35", "FR-280-AC-66")]
#[test]
fn tc_2567_004_the_matrix_and_the_audit_name_the_rule_of_every_suite() {
    let ward = Ward::new();
    ward.watch(Stream::new(1, 1, 0), &[]);
    let old = ward.change_rule("one more comment");
    ward.site.tell(&[HOLDS]);
    let events = Stream::new(1, 1, 0).text();
    ward.site.session(&events, &[("--suite", "LAB")]);
    let digests = [("LAB", ward.rule_digest()), (WARD, old)];
    let (text, json) = ward.matrix();
    let audit = ward.text();
    let rules = json["monitoring_rules"].as_array().unwrap();
    assert_eq!(rules.len(), 2, "{json}");
    for ((suite, digest), named) in digests.iter().zip(rules) {
        assert_eq!(named["suite"], *suite);
        assert_eq!(named["rules"][0]["digest"], format!("sha256:{digest}"));
        let version = format!(", rule {}, request ", &digest[..12]);
        for text in [&text, &audit] {
            assert!(text.contains(&version), "{version} is not in {text}");
        }
        let line = format!("- {CRITERION} {suite}: clause ");
        assert!(text.contains(&line), "{line} is not in {text}");
    }
}

/// The state now is one thing, and what was lost before is another.
#[trace("FR-115-AC-34", "FR-280-AC-64")]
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

/// The same loss in the first session of a suite: its own document states the gap 12.
#[trace("FR-280-AC-73")]
#[test]
fn tc_2610_022_a_lost_first_close_of_the_first_session_is_named() {
    let ward = Ward::new();
    let whole = Stream::new(10, 2, 15).text();
    let lines = whole.lines().enumerate().filter(|(at, _)| *at != 2);
    let cut: Vec<&str> = lines.map(|(_, line)| line).collect();
    ward.site.tell(&[HOLDS]);
    ward.site.session(&format!("{}\n", cut.join("\n")), &[]);
    ward.watch(Stream::new(16, 1, 25), &[])
        .assert_found("pass", &[]);
    let audit = ward.assert_healthy();
    let series = &audit["monitoringSeries"][0];
    let lost = format!("events 12 to 12 are in no session, at {}", at(20));
    assert_eq!(series["lost"], json!([lost]), "{series}");
}

/// The events 1 to 9, then 10 and 11 without the close of their window and the window
/// after it, then a pass. Nobody judged 10 to 12.
pub(crate) fn lose_a_first_close() -> Ward {
    let ward = Ward::new();
    ward.watch(Stream::new(1, 3, 0), &[])
        .assert_found("pass", &[]);
    let whole = Stream::new(10, 2, 15).text();
    let lines = whole.lines().enumerate().filter(|(at, _)| *at != 2);
    let cut: Vec<&str> = lines.map(|(_, line)| line).collect();
    ward.site.tell(&[HOLDS]);
    ward.site.session(&format!("{}\n", cut.join("\n")), &[]);
    ward.watch(Stream::new(16, 1, 25), &[])
        .assert_found("pass", &[]);
    ward
}

/// What is lost there.
pub(crate) fn lost_first_window() -> String {
    format!(
        "events 10 to 12 are in no session, {} to {}",
        at(15),
        at(20)
    )
}

#[trace("FR-280-AC-73")]
#[test]
fn tc_2610_020_a_lost_first_close_is_a_loss_and_no_pause() {
    let ward = lose_a_first_close();
    let lost = lost_first_window();

    let audit = ward.assert_healthy();
    let series = &audit["monitoringSeries"][0];
    assert_eq!(series["lost"], json!([lost]), "{series}");
    assert_eq!(series.get("pauses"), None, "{series}");
    let text = ward.text();
    let first = text.lines().next().unwrap();
    assert!(!first.contains("nothing to report"), "{first}");
    assert!(!first.contains("paused"), "{first}");
    assert!(text.contains(&format!("  - lost: {lost}")), "{text}");

    let (text, json) = ward.matrix();
    let named = &json["monitoring_lost"];
    assert_eq!(named[0]["lost"], json!([lost]), "{json}");
    assert!(text.contains(&lost), "{text}");
}

/// Events 12, a window close, and 13 are lost together in the first session of a suite:
/// 12 is in no session, also when the window from 13 on is recorded again.
fn a_close_and_the_event_after_it_are_lost(is_recorded_again: bool) {
    let ward = Ward::new();
    let whole = Stream::new(10, 2, 15).text();
    let lines = whole.lines().enumerate();
    let cut: Vec<&str> = lines
        .filter(|(at, _)| !matches!(at, 2 | 3))
        .map(|(_, line)| line)
        .collect();
    ward.site.tell(&[HOLDS]);
    ward.site.session(&format!("{}\n", cut.join("\n")), &[]);
    if is_recorded_again {
        ward.watch(Stream::new(13, 1, 20), &[])
            .assert_found("pass", &[]);
    }
    ward.watch(Stream::new(16, 1, 25), &[])
        .assert_found("pass", &[]);
    let audit = ward.audit();
    let series = &audit["monitoringSeries"][0];
    let lost = series["lost"].to_string();
    assert!(
        lost.contains("events 12 to 12 are in no session"),
        "{series}"
    );
}

#[trace("FR-280-AC-73")]
#[test]
fn tc_2610_023_a_close_lost_with_the_next_event_is_named() {
    a_close_and_the_event_after_it_are_lost(false);
}

#[trace("FR-280-AC-73")]
#[test]
fn tc_2610_024_that_loss_stays_when_the_next_window_is_recorded_again() {
    a_close_and_the_event_after_it_are_lost(true);
}
