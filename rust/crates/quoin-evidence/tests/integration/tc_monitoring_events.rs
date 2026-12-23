// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Which events a session judged: the digest and the number of the lines that it
//! took, in the session and in the document that the store holds.

#![allow(
    clippy::panic,
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use agent_ix_monitoring_contracts::{EXAMPLES, SINK_EXAMPLES};
use ix_trace_rs::trace;
use quoin_evidence::ids::SuiteId;
use quoin_evidence::monitoring::{
    End, Judgement, Limits, Line, Lines, Plan, Session, SessionKey, SessionOutcome, StoredSession,
    Window,
};
use quoin_evidence::paths::{ANALYSIS_REPORTS_DIR, record_path};
use quoin_evidence::source::MemoryEvidence;
use quoin_evidence::store::{read_sessions, write_session};
use quoin_store::attachment::sha256_hex;
use serde_json::{Value, json};

use crate::monitoring_support::{
    CONTRACTS, CRITERION, Ran, Stream, example, first_version, moment, plan, replay, result,
    rewrite, run, sink_example, sink_plan,
};

fn holds(_: &Window<'_>) -> Judgement {
    Judgement::Holds
}

/// The digest and the number of whole lines.
fn of(text: &str) -> (String, u64) {
    assert!(text.is_empty() || text.ends_with('\n'));
    let lines = u64::try_from(text.lines().count()).unwrap();
    (format!("sha256:{}", sha256_hex(text.as_bytes())), lines)
}

fn stated(lines: &Lines) -> (String, u64) {
    (lines.digest.clone(), lines.count)
}

fn taken(ran: &Ran) -> (String, u64) {
    stated(&ran.findings.followed.lines)
}

/// A stream with one member of one line changed.
fn with(stream: &str, line: usize, pointer: &str, value: Value) -> String {
    let mut lines: Vec<String> = stream.lines().map(str::to_owned).collect();
    let mut event: Value = serde_json::from_str(&lines[line]).unwrap();
    let member = event.pointer_mut(pointer).expect("the member");
    assert_ne!(*member, value);
    *member = value;
    lines[line] = event.to_string();
    lines.join("\n") + "\n"
}

/// The same stream with every line in the spelling of [`with`].
fn respelled(stream: &str) -> String {
    let spelled = |line| serde_json::from_str::<Value>(line).unwrap().to_string() + "\n";
    stream.lines().map(spelled).collect()
}

#[trace("FR-280-AC-41")]
#[test]
fn tc_2466_010_streams_that_give_the_same_counts_have_different_digests() {
    let access = example("complete");
    let sink = sink_example("covered-write");
    let text = |name: &str| format!("/observation/sample/{name}/text");
    let in_window = "2026-03-02T08:03:00+01:00";
    for (plan, stream, line, pointer, value) in [
        (plan(access), access.stream, 0, text("actor"), json!("u9")),
        (
            plan(access),
            access.stream,
            1,
            "/time".to_owned(),
            json!(in_window),
        ),
        (
            sink_plan(sink),
            sink.example.stream,
            0,
            text("provider"),
            json!("prov-x"),
        ),
        (
            sink_plan(sink),
            sink.example.stream,
            0,
            "/observation/sample/categories/set".to_owned(),
            json!([{ "integer": "2" }]),
        ),
        (
            sink_plan(sink),
            sink.example.stream,
            1,
            "/time".to_owned(),
            json!(in_window),
        ),
    ] {
        let one = run(plan.clone(), &respelled(stream), &mut holds);
        let other = with(&respelled(stream), line, &pointer, value);
        let other = run(plan, &other, &mut holds);
        assert_eq!(one.findings.outcome, SessionOutcome::Pass, "{pointer}");
        assert_ne!(taken(&one).0, taken(&other).0, "{pointer}");
        assert_eq!(taken(&one).1, taken(&other).1, "{pointer}");
        let [one, other] = [one, other].map(|ran| result(ran.findings));
        assert_ne!(one, other, "{pointer}");
        // Version 1 of the document could not tell them apart.
        assert_eq!(first_version(one), first_version(other), "{pointer}");
    }
}

/// Every example, also those with refused, repeated and missing events.
#[trace("FR-280-AC-41")]
#[test]
fn tc_2466_011_the_digest_is_that_of_the_lines_up_to_the_end_of_the_session() {
    let access = EXAMPLES.iter().map(|example| (plan(example), example));
    let sinks = SINK_EXAMPLES
        .iter()
        .map(|sink| (sink_plan(sink), &sink.example));
    let mut cut = 0;
    for (plan, example) in access.chain(sinks) {
        let ran = replay(plan, example);
        let ended = ran
            .steps
            .iter()
            .position(|step| step.end == Some(End::PeriodReached));
        let count = ended.map_or(ran.steps.len(), |last| last + 1);
        cut += usize::from(count < ran.steps.len());
        let lines: String = example
            .stream
            .lines()
            .take(count)
            .flat_map(|line| [line, "\n"])
            .collect();
        assert_eq!(taken(&ran), of(&lines), "{}", example.name);
    }
    assert!(cut > 0, "an example goes on after its session");
}

#[trace("FR-280-AC-41")]
#[test]
fn tc_2466_012_every_line_that_was_taken_counts_and_no_other_does() {
    let complete = example("complete");
    let stream = complete.stream;
    let whole = taken(&run(plan(complete), stream, &mut holds));
    assert_eq!(whole, of(stream));
    assert_eq!(
        taken(&run(plan(complete), stream.trim_end(), &mut holds)),
        whole
    );

    let (first, rest) = stream.split_once('\n').unwrap();
    for (what, more) in [("refused", "{"), ("empty", ""), ("repeated", first)] {
        let text = format!("{first}\n{more}\n{rest}");
        let ran = run(plan(complete), &text, &mut holds);
        assert_eq!(taken(&ran), of(&text), "{what}");
        assert_ne!(taken(&ran).0, whole.0, "{what}");
        assert_eq!(taken(&ran).1, whole.1 + 1, "{what}");
    }

    // The line at which the limit is noticed is no line of the session.
    let mut limited = plan(complete);
    limited.limits.session_lines = whole.1;
    let text = format!("{stream}one more\nand another\n");
    assert_eq!(taken(&run(limited, &text, &mut holds)), whole);

    let mut joining = plan(complete);
    joining.join = true;
    let after_close: String = stream.split_inclusive('\n').skip(3).collect();
    for before in ["", "damaged\n"] {
        let ran = run(joining.clone(), &format!("{before}{stream}"), &mut holds);
        assert_eq!(taken(&ran), of(&after_close));
    }

    let nothing = Session::new(&CONTRACTS, plan(complete)).finish(&moment("2026-03-02T09:00:00Z"));
    assert_eq!(stated(&nothing.followed.lines), of(""));
}

/// The session begins after the second of three closes, and the reader has the whole
/// stream: the document says which part of it was judged.
#[trace("FR-280-AC-41", "FR-280-AC-46")]
#[test]
fn tc_2466_015_a_reader_with_the_whole_stream_finds_where_a_joined_session_begins() {
    let mut stream = Stream::new();
    for _ in 0..3 {
        stream.access().close();
    }
    let whole = stream.text();
    let numbered = |line: &str| -> u64 {
        let event: Value = serde_json::from_str(line).unwrap();
        event["sequence"].as_u64().unwrap()
    };
    let received: String = whole.split_inclusive('\n').skip(3).collect();
    let mut joining = Stream::plan();
    (joining.join, joining.asked) = (true, None);
    let ran = run(joining, &received, &mut holds);
    assert_eq!(ran.findings.windows, 1);
    let span = ran.findings.followed.span.clone().unwrap();
    assert_eq!((span.first, span.last), (7, 9));
    let judged: String = whole
        .split_inclusive('\n')
        .filter(|line| (span.first..=span.last).contains(&numbered(line)))
        .collect();
    assert_eq!(taken(&ran), of(&judged));
}

#[trace("FR-280-AC-42")]
#[test]
fn tc_2466_013_a_line_that_was_too_long_is_that_of_no_other_stream() {
    let limit = Limits::default().line_bytes;
    let session = |lines: &[Line<'_>]| {
        let mut session = Session::new(&CONTRACTS, plan(example("complete")));
        for line in lines {
            session.line(*line, &mut holds);
        }
        let findings = session.finish(&moment("2026-03-02T09:00:00Z"));
        stated(&findings.followed.lines)
    };
    let (before, after) = (Line::Bytes(b"before"), Line::Bytes(b"after"));
    let with = |line| session(&[before, line, after]);
    let skipped = with(Line::TooLong);
    let over = "x".repeat(limit + 1);
    assert_eq!(with(Line::Bytes(over.as_bytes())), skipped);
    let stands_for = format!("before\n{}\nafter\n", "\0".repeat(limit + 1));
    assert_eq!(skipped, of(&stands_for));

    let zeros = vec![0; limit];
    for other in [&b""[..], &over.as_bytes()[..limit], &zeros] {
        let other = with(Line::Bytes(other));
        assert_ne!(other.0, skipped.0);
        assert_eq!(other.1, skipped.1);
    }
    assert_ne!(session(&[before, after]).0, skipped.0);
}

/// The least number of lines that the counts of a session leave possible.
fn least(ran: &Ran) -> u64 {
    ran.findings.windows + ran.findings.events.seen
}

/// The rule by which a reader refuses a number of lines refuses no session.
#[trace("FR-280-AC-44")]
#[test]
fn tc_2466_018_every_session_took_a_line_for_each_window_and_event_it_counts() {
    let access = EXAMPLES.iter().map(|example| (plan(example), example));
    let sinks = SINK_EXAMPLES
        .iter()
        .map(|sink| (sink_plan(sink), &sink.example));
    let mut at_the_least = 0;
    let mut joined_windows = 0;
    for (plan, example) in access.chain(sinks) {
        let twice: String = example
            .stream
            .split_inclusive('\n')
            .flat_map(|line| [line, line])
            .collect();
        let joining = Plan {
            join: true,
            ..plan.clone()
        };
        let once = run(plan.clone(), example.stream, &mut holds);
        let repeated = run(plan, &twice, &mut holds);
        let joined = run(joining.clone(), example.stream, &mut holds);
        let joined_repeated = run(joining, &twice, &mut holds);
        at_the_least += u64::from(once.findings.followed.lines.count == least(&once));
        joined_windows += joined.findings.windows;
        for ran in [once, repeated, joined, joined_repeated] {
            let lines = ran.findings.followed.lines.count;
            assert!(lines >= least(&ran), "{}: {lines}", example.name);
        }
    }
    assert!(at_the_least > 0, "a stream without another line");
    assert!(joined_windows > 0, "a session that joined and saw a window");
}

fn key() -> SessionKey {
    SessionKey {
        suite: SuiteId::new("WARD"),
        timestamp: "2026-03-02T12:00:00.000Z".to_owned(),
        criterion: CRITERION.to_owned(),
    }
}

/// A store with one session over an example.
fn store(name: &str) -> MemoryEvidence {
    let ran = replay(plan(example(name)), example(name));
    let mut store = MemoryEvidence::new();
    write_session(&mut store, &key(), &result(ran.findings), None).unwrap();
    store
}

fn only(store: &MemoryEvidence) -> StoredSession {
    let mut sessions = read_sessions(store).unwrap().sessions;
    assert_eq!(sessions.len(), 1);
    sessions.remove(0)
}

/// So a session that is recorded again from its document says the same.
#[trace("FR-280-AC-43")]
#[test]
fn tc_2466_014_the_document_says_which_events_were_judged() {
    let whole = store("complete");
    let session = only(&whole);
    assert_eq!(session.error, None);
    let result = session.result.unwrap();
    let lines = &result.followed().unwrap().lines;
    assert_eq!(stated(lines), of(example("complete").stream));

    let mut again = MemoryEvidence::new();
    write_session(&mut again, &key(), &result, None).unwrap();
    assert_eq!(again, whole);
}

/// The document of `complete` has two windows and four events, and its session took
/// one line for each.
#[trace("FR-280-AC-44", "FR-280-AC-47")]
#[test]
fn tc_2466_019_fewer_lines_than_the_document_counts_are_refused() {
    let sound = store("complete");
    let result = only(&sound).result.unwrap();
    assert_eq!((result.windows, result.events.seen), (2, 4));
    let path = record_path(ANALYSIS_REPORTS_DIR, &key().suite, &key().timestamp);
    let rule = "/lines/count: it is not below `windows` and `events.seen` together";
    for lines in [0_u64, 5, 6, 7] {
        let mut store = sound.clone();
        rewrite(&mut store, &key(), |document| {
            document["lines"]["count"] = json!(lines);
        });
        let read = only(&store);
        let mut stated = result.clone();
        stated.track.as_mut().unwrap().followed.lines.count = lines;
        let mut empty = MemoryEvidence::new();
        let written = write_session(&mut empty, &key(), &stated, None);
        if lines < 6 {
            assert_eq!(read.error, Some(format!("{path}: {rule}")), "{lines}");
            let refused = written.unwrap_err().to_string();
            assert!(refused.ends_with(rule), "{lines}: {refused}");
            assert_eq!(empty, MemoryEvidence::new(), "{lines}");
        } else {
            assert_eq!(read.error, None, "{lines}");
            assert_eq!(read.result, Some(stated), "{lines}");
            assert!(written.is_ok(), "{lines}");
        }
    }
}
