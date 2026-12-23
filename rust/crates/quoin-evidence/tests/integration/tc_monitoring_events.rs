// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Which events a session judged: the digest and the number of the lines that it
//! took, in the session and in the run that the store holds.

#![allow(
    clippy::panic,
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use std::collections::BTreeSet;

use agent_ix_monitoring_contracts::{EXAMPLES, SINK_EXAMPLES};
use ix_trace_rs::trace;
use quoin_evidence::ids::SuiteId;
use quoin_evidence::monitoring::{
    End, Judgement, Limits, Line, Plan, Session, SessionEvents, SessionKey, SessionOutcome,
    StoredSession, Window, judge_sessions, session_run,
};
use quoin_evidence::paths::{RUNS_DIR, record_path};
use quoin_evidence::source::{EvidenceSource as _, MemoryEvidence};
use quoin_evidence::store::{
    read_bindings, read_runs, read_sessions, write_session, write_session_with_events,
};
use quoin_store::attachment::sha256_hex;
use serde_json::{Value, json};

use crate::monitoring_support::{
    CONTRACTS, Ran, example, moment, plan, replay, result, run, sink_example, sink_plan,
};

const CRITERION: &str = "FR-1-AC-1";

fn holds(_: &Window<'_>) -> Judgement {
    Judgement::Holds
}

/// The digest and the number of whole lines.
fn of(text: &str) -> (String, u64) {
    assert!(text.is_empty() || text.ends_with('\n'));
    let lines = u64::try_from(text.lines().count()).unwrap();
    (sha256_hex(text.as_bytes()), lines)
}

fn stated(events: &SessionEvents) -> (String, u64) {
    (events.digest().to_owned(), events.lines())
}

fn taken(ran: &Ran) -> (String, u64) {
    stated(&ran.findings.taken)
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
fn tc_2466_010_streams_that_give_the_same_document_have_different_digests() {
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
        let bytes = |ran: Ran| result(ran.findings).bytes().unwrap();
        assert_eq!(bytes(one), bytes(other), "{pointer}");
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
    assert_eq!(stated(&nothing.taken), of(""));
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
        stated(&session.finish(&moment("2026-03-02T09:00:00Z")).taken)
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
        at_the_least += u64::from(once.findings.taken.lines() == least(&once));
        joined_windows += joined.findings.windows;
        for ran in [once, repeated, joined, joined_repeated] {
            let lines = ran.findings.taken.lines();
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

fn run_file() -> String {
    let key = key();
    record_path(RUNS_DIR, &key.suite, &key.timestamp)
}

/// A store with one session over an example, whose run has both members or none.
fn store(name: &str, has_events: bool) -> MemoryEvidence {
    let ran = replay(plan(example(name)), example(name));
    let events = ran.findings.taken.clone();
    let mut store = MemoryEvidence::new();
    let result = result(ran.findings);
    let events = has_events.then_some(&events);
    write_session_with_events(&mut store, &key(), &result, events, None).unwrap();
    store
}

fn only(store: &MemoryEvidence) -> StoredSession {
    let mut sessions = read_sessions(store).unwrap().sessions;
    assert_eq!(sessions.len(), 1);
    sessions.remove(0)
}

#[trace("FR-280-AC-43")]
#[test]
fn tc_2466_014_the_run_says_which_events_were_judged_when_they_were_at_hand() {
    let stream = example("complete").stream;
    let whole = store("complete", true);
    let run: Value = serde_json::from_str(&whole.read(&run_file()).unwrap().unwrap()).unwrap();
    let config = &run["entries"][0]["config"];
    let (digest, lines) = of(stream);
    assert_eq!(config["session_events_digest"], json!(digest));
    assert_eq!(config["session_events_lines"], json!(lines.to_string()));
    let session = only(&whole);
    assert_eq!(session.error, None);
    assert_eq!(stated(&session.events.unwrap()), of(stream));

    // What `quoin evidence record` has: the document alone.
    let result = session.result.unwrap();
    let mut recorded = MemoryEvidence::new();
    write_session(&mut recorded, &key(), &result, None).unwrap();
    assert_eq!(recorded, store("complete", false));
    let session = only(&recorded);
    assert_eq!((session.events, session.error), (None, None));
    let runs = read_runs(&recorded, &key().suite, &mut Vec::new()).unwrap();
    let digest = sha256_hex(&result.bytes().unwrap());
    assert_eq!(runs, [session_run(&key(), &result, &digest)]);

    // The same document again leaves the run as it is, and the reverse is refused.
    let mut again = whole.clone();
    write_session(&mut again, &key(), &result, None).unwrap();
    assert_eq!(again, whole);
    let events = only(&whole).events;
    let taken = write_session_with_events(&mut recorded, &key(), &result, events.as_ref(), None);
    assert!(taken.is_err());
    assert_eq!(recorded, store("complete", false));
}

#[trace("FR-280-AC-44", "FR-280-AC-8")]
#[test]
fn tc_2466_015_a_malformed_or_single_member_is_refused_and_named() {
    let sound = store("complete", true);
    let digest = "session_events_digest";
    let lines = "session_events_lines";
    let hex = "a".repeat(64);
    let over = (quoin_evidence::monitoring::LARGEST + 1).to_string();
    let mut cases: Vec<(&str, Option<String>)> = vec![(digest, None), (lines, None)];
    for text in [
        "",
        &hex[1..],
        &format!("{hex}a"),
        &hex.to_uppercase(),
        &format!("g{}", &hex[1..]),
        &format!("sha256:{hex}"),
    ] {
        cases.push((digest, Some(text.to_owned())));
    }
    for text in [
        "", "+6", "-6", "06", "6.0", "6 ", "six", "6e0", &over, "\u{666}",
    ] {
        cases.push((lines, Some(text.to_owned())));
    }
    for (member, value) in cases {
        let mut store = sound.clone();
        let text = store.read(&run_file()).unwrap().unwrap();
        let mut run: Value = serde_json::from_str(&text).unwrap();
        let config = run["entries"][0]["config"].as_object_mut().unwrap();
        match &value {
            Some(value) => config.insert(member.to_owned(), json!(value)),
            None => config.remove(member),
        };
        store
            .write(&run_file(), run.to_string().as_bytes())
            .unwrap();
        let session = only(&store);
        let error = session
            .error
            .unwrap_or_else(|| panic!("{member} {value:?}"));
        assert_eq!(session.events, None);
        let known = BTreeSet::from([CRITERION]);
        let bindings = read_bindings(&store).unwrap().bindings;
        let sessions = read_sessions(&store).unwrap();
        let report = judge_sessions(&sessions, &bindings, &[], &known).unwrap();
        assert_eq!(report.faults_of(CRITERION).count(), 1, "{member} {value:?}");
        // An empty text or a space at its end makes the record itself invalid as well.
        let invalid = format!("{}: the run record is not valid; ", run_file());
        let expected = format!(
            "{}: /entries/0/config/{member} is missing or malformed",
            run_file()
        );
        assert_eq!(error.strip_prefix(&invalid).unwrap_or(&error), expected);
    }
    // Any other value of the right form is one that only a replay can tell.
    let store = changed(&sound, digest, &hex);
    assert_eq!(only(&store).events.unwrap().digest(), hex);
}

/// The store with another value in a member of the run.
fn changed(sound: &MemoryEvidence, member: &str, value: &str) -> MemoryEvidence {
    let mut store = sound.clone();
    let text = store.read(&run_file()).unwrap().unwrap();
    let mut run: Value = serde_json::from_str(&text).unwrap();
    run["entries"][0]["config"][member] = json!(value);
    store
        .write(&run_file(), run.to_string().as_bytes())
        .unwrap();
    store
}

/// The document of `complete` has two windows and four events, and its session took
/// one line for each.
#[trace("FR-280-AC-44")]
#[test]
fn tc_2466_019_fewer_lines_than_the_document_counts_are_refused() {
    let sound = store("complete", true);
    let session = only(&sound);
    let result = session.result.unwrap();
    assert_eq!((result.windows, result.events.seen), (2, 4));
    let fault = "/entries/0/config/session_events_lines is less than the windows and events of the document";
    let expected = format!("{}: {fault}", run_file());
    for lines in [0_u64, 5, 6, 7] {
        let read = only(&changed(&sound, "session_events_lines", &lines.to_string()));
        let stated = json!({ "digest": "a".repeat(64), "lines": lines });
        let stated: SessionEvents = serde_json::from_value(stated).unwrap();
        let mut empty = MemoryEvidence::new();
        let written = write_session_with_events(&mut empty, &key(), &result, Some(&stated), None);
        if lines < 6 {
            assert_eq!(read.error.as_deref(), Some(expected.as_str()), "{lines}");
            assert_eq!(read.events, None, "{lines}");
            assert_eq!(written.unwrap_err().to_string(), expected, "{lines}");
            assert_eq!(empty, MemoryEvidence::new(), "{lines}");
        } else {
            assert_eq!(read.error, None, "{lines}");
            assert_eq!(read.events.unwrap().lines(), lines);
            assert!(written.is_ok(), "{lines}");
        }
    }
}

#[trace("FR-280-AC-44")]
#[test]
fn tc_2466_016_the_digest_and_the_number_change_nothing_that_is_judged() {
    let mut outcomes = BTreeSet::new();
    for example in EXAMPLES {
        let findings = replay(plan(example), example).findings;
        let lines = json!({ "digest": findings.taken.digest(), "lines": findings.taken.lines() });
        let lines: SessionEvents = serde_json::from_value(lines).unwrap();
        let result = result(findings);
        let judged = |has_events: bool| {
            let mut store = MemoryEvidence::new();
            let events = has_events.then_some(&lines);
            write_session_with_events(&mut store, &key(), &result, events, None).unwrap();
            let sessions = read_sessions(&store).unwrap();
            let bindings = read_bindings(&store).unwrap().bindings;
            let known = BTreeSet::from([CRITERION]);
            let report = judge_sessions(&sessions, &bindings, &[], &known).unwrap();
            (format!("{report:?}"), bindings)
        };
        assert_eq!(judged(true), judged(false), "{}", example.name);
        outcomes.insert(example.expected.outcome);
    }
    assert_eq!(outcomes.len(), 4, "{outcomes:?}");
}

/// The form in which the values go from the reader of a store to its caller.
#[trace("FR-280-AC-44")]
#[test]
fn tc_2466_017_a_malformed_value_is_not_taken_over_from_json() {
    let read = |value: Value| serde_json::from_value::<SessionEvents>(value);
    let hex = "a".repeat(64);
    let sound = read(json!({ "digest": hex, "lines": 6 })).unwrap();
    assert_eq!((sound.digest(), sound.lines()), (hex.as_str(), 6));
    assert_eq!(serde_json::to_value(&sound).unwrap()["digest"], hex);
    for value in [
        json!({ "digest": hex.to_uppercase(), "lines": 6 }),
        json!({ "digest": hex, "lines": -6 }),
        json!({ "digest": hex, "lines": quoin_evidence::monitoring::LARGEST + 1 }),
        json!({ "digest": hex }),
        json!({ "digest": hex, "lines": 6, "more": 1 }),
    ] {
        assert!(read(value.clone()).is_err(), "{value}");
    }
}
