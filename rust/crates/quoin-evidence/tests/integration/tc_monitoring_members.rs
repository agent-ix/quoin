// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! What the document of a session says of its place among others: its first event and
//! last close, and what its rule had to check. Each value is worked out here from the
//! lines alone.

#![allow(
    clippy::panic,
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use std::collections::BTreeSet;

use agent_ix_flow_monitor::CATEGORIES;
use agent_ix_monitoring_contracts::{EXAMPLES, Example, SINK_EXAMPLES};
use ix_trace_rs::trace;
use quoin_evidence::ids::SuiteId;
use quoin_evidence::monitoring::{
    Judgement, Line, Moment, Period, Plan, ResultRefusal, Session, SessionKey, SessionOutcome,
    SessionResult, Window, read_result,
};
use quoin_evidence::paths::{ANALYSIS_REPORTS_DIR, RUNS_DIR, record_path};
use quoin_evidence::source::{EvidenceSource as _, MemoryEvidence};
use quoin_evidence::store::{read_bindings, read_sessions, write_session};
use serde_json::{Value, json};

use crate::monitoring_support::{
    CONTRACTS, CRITERION, Ran, Stream, change, document, first_version, moment, plan, result,
    rewrite, run, sink_example, sink_plan, watched,
};

fn holds(_: &Window<'_>) -> Judgement {
    Judgement::Holds
}

/// What an example's rule is about, read from its text alone.
struct About {
    /// The categories that each line of the rule lists.
    lists: Vec<Vec<&'static str>>,
    /// The kinds of write that the name of its clause states.
    kinds: BTreeSet<String>,
}

/// Every shipped example, with the plan of its session.
fn examples() -> impl Iterator<Item = (Plan, &'static Example, About)> {
    let access = EXAMPLES.iter().map(|example| {
        let about = About {
            lists: vec![vec!["health"]],
            kinds: BTreeSet::new(),
        };
        (plan(example), example, about)
    });
    let sinks = SINK_EXAMPLES.iter().map(|sink| {
        let mut about = About {
            lists: Vec::new(),
            kinds: BTreeSet::new(),
        };
        for line in sink.rule.lines() {
            let Some(line) = line.strip_prefix("// watches ") else {
                continue;
            };
            let (clause, listed) = line.split_once(": categories ").expect("a list");
            let (_, digits) = clause.split_once("_kinds_").expect("the kinds");
            about.lists.push(listed.split('|').collect());
            about.kinds.extend(digits.chars().map(String::from));
        }
        (sink_plan(sink), &sink.example, about)
    });
    access.chain(sinks)
}

/// The categories of a subject event, and `None` for any other event.
fn categories(event: &Value, kinds: &BTreeSet<String>) -> Option<Vec<String>> {
    let sample = &event["observation"]["sample"];
    let kind = sample["kind"]["integer"].as_str().unwrap();
    if event["schema"] == "numbered-monitor-event/v1" {
        let category = sample["classification"]["text"].as_str().unwrap();
        return (kind == "0").then(|| vec![category.to_owned()]);
    }
    let set = sample["categories"]["set"].as_array();
    kinds.contains(kind).then(|| {
        let places = set.into_iter().flatten().map(|it| it["integer"].as_str());
        let place = |text: Option<&str>| text.unwrap().parse::<usize>().unwrap();
        places
            .map(|text| CATEGORIES[place(text)].to_owned())
            .collect()
    })
}

/// The members that the lines of a session give. A line that the session refused is
/// left out, which other tests hold against the schema.
fn members(ran: &Ran, text: &str, join: bool, about: &About) -> Value {
    let mut received: Vec<Value> = Vec::new();
    let mut is_joining = join;
    for (line, step) in text.split_terminator('\n').zip(&ran.steps) {
        let event = serde_json::from_str::<Value>(line).ok();
        if is_joining {
            // A refused close is no close. No example that is joined has one.
            is_joining = event.is_none_or(|event| event.get("window").is_none());
            continue;
        }
        let Some(event) = event.filter(|_| step.refused.is_none()) else {
            continue;
        };
        let number = event["sequence"].as_u64().unwrap();
        let newest = received.last().and_then(|event| event["sequence"].as_u64());
        if newest.is_none_or(|newest| number > newest) {
            received.push(event);
        }
        if step.end.is_some() {
            break;
        }
    }
    let number = |event: &Value| event["sequence"].as_u64().unwrap();
    let closes: Vec<&Value> = received
        .iter()
        .filter(|event| event.get("window").is_some())
        .collect();
    let mut found: Vec<&str> = Vec::new();
    let mut unclassified = 0;
    let mut before = 0;
    for close in &closes {
        let events = close["window"]["events"].as_u64().unwrap();
        let start = number(close).saturating_sub(events);
        if start > before {
            for event in &received {
                let is_inside = number(event) >= start && number(event) < number(close);
                let Some(stated) = categories(event, &about.kinds).filter(|_| is_inside) else {
                    continue;
                };
                unclassified += u64::from(stated == [""]);
                let meets = |list: &Vec<&str>| stated.iter().any(|it| list.contains(&it.as_str()));
                if about.lists.iter().all(meets) {
                    found.push(event["time"].as_str().unwrap());
                }
            }
        }
        before = number(close);
    }
    let mut watched = json!({ "count": found.len(), "unclassified": unclassified });
    let mut span = None;
    if let (Some(first), Some(last)) = (closes.first(), closes.last()) {
        let events = first["window"]["events"].as_u64().unwrap();
        let start = number(first).checked_sub(events).filter(|start| *start > 0);
        let received = number(&received[0]);
        // The range of the first window, not an event before it.
        let start = start.unwrap_or(received);
        span = Some(json!({
            "first_sequence": start,
            "last_sequence": number(last),
            "opened": first["window"]["opened"],
            "closed": last["time"],
        }));
    }
    found.sort_by_key(|time| moment(time));
    if let (Some(first), Some(last)) = (found.first(), found.last()) {
        watched["first"] = json!(first);
        watched["last"] = json!(last);
    }
    json!({ "span": span, "watched": watched })
}

fn key(suite: &str) -> SessionKey {
    SessionKey {
        suite: SuiteId::new(suite),
        timestamp: "2026-03-02T12:00:00.000Z".to_owned(),
        criterion: CRITERION.to_owned(),
    }
}

fn run_file(suite: &str) -> String {
    let key = key(suite);
    record_path(RUNS_DIR, &key.suite, &key.timestamp)
}

fn document_file(suite: &str) -> String {
    let key = key(suite);
    record_path(ANALYSIS_REPORTS_DIR, &key.suite, &key.timestamp)
}

fn write(store: &mut MemoryEvidence, suite: &str, ran: Ran) -> SessionResult {
    let result = result(ran.findings);
    write_session(store, &key(suite), &result, None)
        .unwrap_or_else(|error| panic!("{suite}: {error}"));
    result
}

fn json_of(store: &MemoryEvidence, path: &str) -> Value {
    serde_json::from_str(&store.read(path).unwrap().unwrap()).unwrap()
}

#[trace("FR-280-AC-46", "FR-280-AC-48")]
#[test]
fn tc_2566_020_the_document_says_where_the_session_stands_and_what_was_watched() {
    let (mut passes, mut joined_windows, mut watched) = (0, 0, 0);
    for (plan, example, about) in examples() {
        let twice: String = example
            .stream
            .split_inclusive('\n')
            .flat_map(|line| [line, line])
            .collect();
        for (join, text) in [
            (false, example.stream),
            (false, twice.as_str()),
            (true, example.stream),
        ] {
            let plan = Plan {
                join,
                ..plan.clone()
            };
            let ran = run(plan, text, &mut holds);
            let findings = ran.findings.clone();
            let expected = members(&ran, text, join, &about);
            let mut store = MemoryEvidence::new();
            write(&mut store, "WARD", ran);
            let path = document_file("WARD");
            let document = json_of(&store, &path);
            let found = json!({ "span": document.get("span"), "watched": document["watched"] });
            assert_eq!(found, expected, "{} {join}", example.name);
            // The run has the outcome and the digest of the document, and no copy.
            let run = json_of(&store, &run_file("WARD"));
            let config = run["entries"][0]["config"].as_object().unwrap();
            let names: Vec<&String> = config.keys().collect();
            assert_eq!(names, ["session_digest", "session_outcome"]);
            watched += findings.followed.watched.count;
            joined_windows += if join { findings.windows } else { 0 };
            if findings.outcome == SessionOutcome::Pass {
                passes += 1;
                let span = findings.followed.span.as_ref().unwrap();
                let numbers = span.last - span.first + 1;
                assert_eq!(
                    numbers,
                    findings.events.seen + findings.windows,
                    "{}",
                    example.name
                );
            }
        }
    }
    assert!(passes > 0 && joined_windows > 0 && watched > 0);
}

/// One access or one write in a window that holds.
fn watched_of(plan: &Plan, stream: &str, line: usize, pointer: &str, value: &Value) -> (u64, u64) {
    let mut lines: Vec<Value> = stream
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    *lines[line].pointer_mut(pointer).expect("the member") = value.clone();
    let text: String = lines.iter().map(|line| line.to_string() + "\n").collect();
    let ran = run(plan.clone(), &text, &mut holds);
    assert_eq!(ran.findings.outcome, SessionOutcome::Pass, "{value}");
    let watched = ran.findings.followed.watched;
    (watched.count, watched.unclassified)
}

#[trace("FR-280-AC-48")]
#[test]
fn tc_2566_021_an_event_is_watched_by_its_categories_and_every_line_of_the_rule() {
    let stream = Stream::new().access().close().text();
    let under = |lines: &[&str]| Plan {
        watches: watched(&lines.join("\n"), "Rule"),
        ..Stream::plan()
    };
    let health = "// watches Rule: categories health";
    let either = "// watches Rule: categories health|financial";
    let any = "// watches Rule: any category";
    let pointer = "/observation/sample/classification/text";
    for (lines, category, expected) in [
        (vec![health], "health", (1, 0)),
        (vec![health], "personal", (0, 0)),
        (vec![health], "", (0, 1)),
        (vec![either], "financial", (1, 0)),
        (vec![either], "physical_operation", (0, 0)),
        (vec![either, health], "financial", (0, 0)),
        (vec![either, health], "health", (1, 0)),
        (vec![any], "personal", (1, 0)),
        (vec![any], "", (1, 1)),
    ] {
        let found = watched_of(&under(&lines), &stream, 0, pointer, &json!(category));
        assert_eq!(found, expected, "{lines:?} {category:?}");
    }

    // The first two lines are writes of a kind that the rule is about.
    let sink = sink_example("covered-write");
    let write = |lines: &[&str], set: &[&str]| {
        let plan = Plan {
            watches: watched(&lines.join("\n"), "Rule"),
            ..sink_plan(sink)
        };
        let of_first = Value::from_iter(set.iter().map(|place| json!({ "integer": place })));
        let pointer = "/observation/sample/categories/set";
        let with = watched_of(&plan, sink.example.stream, 0, pointer, &of_first);
        let without = watched_of(&plan, sink.example.stream, 0, pointer, &json!([]));
        assert_eq!(
            (with.1, without.1),
            (0, 0),
            "only an access is unclassified"
        );
        with.0 - without.0
    };
    assert_eq!(write(&[health], &["0"]), 1);
    assert_eq!(write(&[health], &["1", "2"]), 0);
    assert_eq!(write(&[health], &["0", "3"]), 1);
    assert_eq!(write(&[either], &["2"]), 1);
    let personal = "// watches Rule: categories personal";
    assert_eq!(write(&[either, personal], &["0", "1"]), 1);
    assert_eq!(write(&[either, personal], &["0"]), 0);
    // Watched with and without a category.
    assert_eq!(write(&[any], &["0"]), 0);
}

#[trace("FR-280-AC-49", "FR-280-AC-5")]
#[test]
fn tc_2613_010_a_pass_without_a_watched_event_is_a_skip_and_binds_nothing() {
    let access = |category: &str| {
        let text = Stream::new().access().close().text();
        text.replace("\"health\"", &json!(category).to_string())
    };
    let covered = sink_example("covered-write");
    for (name, plan, text, is_support) in [
        ("HEALTH", Stream::plan(), access("health"), true),
        ("PERSONAL", Stream::plan(), access("personal"), false),
        ("NONE", Stream::plan(), access(""), false),
        (
            "COVERED",
            sink_plan(covered),
            covered.example.stream.to_owned(),
            true,
        ),
    ] {
        let mut store = MemoryEvidence::new();
        let written = write(&mut store, name, run(plan, &text, &mut holds));
        assert_eq!(written.outcome, SessionOutcome::Pass, "{name}");
        let run: Value =
            serde_json::from_str(&store.read(&run_file(name)).unwrap().unwrap()).unwrap();
        let outcome = if is_support { "pass" } else { "skip" };
        assert_eq!(run["entries"][0]["outcome"], outcome, "{name}");
        let bindings = read_bindings(&store).unwrap().bindings;
        assert_eq!(bindings.len(), usize::from(is_support), "{name}");
        let [session] = read_sessions(&store).unwrap().sessions.try_into().unwrap();
        assert_eq!(session.error, None, "{name}");
        assert_eq!(session.standing(false).supports, is_support, "{name}");
    }
}

/// A rule about the members of version 2 that is broken: the outcome of the document,
/// the member, its new value, and the member that the error names.
type Broken = (
    &'static str,
    &'static str,
    &'static str,
    Value,
    &'static str,
);

/// Those that the schema accepts.
fn broken_rules() -> Vec<Broken> {
    let digest = |digit: &str| format!("sha256:{}", digit.repeat(64));
    vec![
        (
            "violation",
            "/span",
            "first_sequence",
            json!(1_000),
            "/span/last_sequence",
        ),
        ("pass", "/span", "first_sequence", json!(2), "/span"),
        (
            "nothing-observed",
            "/span",
            "last_sequence",
            json!(1_000),
            "/span",
        ),
        ("violation", "/span", "last_sequence", json!(2), "/span"),
        (
            "pass",
            "/span",
            "opened",
            json!("2026-03-09T00:00:00Z"),
            "/span/opened",
        ),
        (
            "pass",
            "/span",
            "opened",
            json!("2026-03-01T00:00:01Z"),
            "/span/opened",
        ),
        (
            "nothing-observed",
            "/span",
            "opened",
            json!("2026-03-01T00:00:01Z"),
            "/span/opened",
        ),
        (
            "pass",
            "/span",
            "closed",
            json!("2026-03-01T23:59:59Z"),
            "/span/closed",
        ),
        (
            "incomplete",
            "/span",
            "closed",
            json!("2026-02-30T00:00:00Z"),
            "/span/closed",
        ),
        ("pass", "/watched", "count", json!(1_000), "/watched/count"),
        (
            "incomplete",
            "/watched",
            "count",
            json!(1_000),
            "/watched/count",
        ),
        (
            "pass",
            "/watched",
            "unclassified",
            json!(1_000),
            "/watched/unclassified",
        ),
        (
            "pass",
            "/watched",
            "last",
            json!("2025-01-01T00:00:00Z"),
            "/watched/first",
        ),
        ("pass", "/lines", "count", json!(5), "/lines/count"),
        (
            "violation",
            "",
            "replaces_rule",
            json!([digest("2"), digest("1")]),
            "/replaces_rule",
        ),
        (
            "pass",
            "",
            "record",
            json!("numbered-reading-event/v1"),
            "/record",
        ),
    ]
}

/// Those that the schema refuses.
fn broken_forms() -> Vec<Broken> {
    let span = json!({
        "first_sequence": 1, "last_sequence": 2,
        "opened": "2026-03-01T00:00:00Z", "closed": "2026-03-03T00:00:00Z",
    });
    let digest = "1".repeat(64);
    vec![
        ("pass", "", "span", Value::Null, "/"),
        ("incomplete", "", "span", Value::Null, "/"),
        ("violation", "", "span", Value::Null, "/"),
        ("incomplete-no-window", "", "span", span, "/"),
        ("pass", "/watched", "count", json!(0), "/watched"),
        ("pass", "/watched", "first", Value::Null, "/watched"),
        ("pass", "", "ended", json!(false), "/"),
        ("nothing-observed", "", "ended", json!(false), "/"),
        ("incomplete", "", "ended", json!(false), "/"),
        ("incomplete", "", "faults", json!(["late"]), "/"),
        ("pass", "", "criterion", json!("one two"), "/criterion"),
        ("pass", "", "criterion", Value::Null, "/criterion"),
        ("pass", "", "record", json!("numbered-event/v1"), "/record"),
        ("pass", "/lines", "digest", json!(digest), "/lines/digest"),
        (
            "pass",
            "/span",
            "last_sequence",
            json!(9_007_199_254_740_992_u64),
            "/span",
        ),
        (
            "violation",
            "",
            "replaces_rule",
            json!([digest]),
            "/replaces_rule",
        ),
        (
            "pass",
            "",
            "schema",
            json!("monitoring-session-result/v1"),
            "/",
        ),
    ]
}

/// Put `value` into the document, or take the member out for `null`.
fn put(document: &mut Value, object: &str, member: &str, value: &Value) {
    let object = document.pointer_mut(object).expect("the object");
    let object = object.as_object_mut().unwrap();
    if value.is_null() {
        object.remove(member);
    } else {
        object.insert(member.to_owned(), value.clone());
    }
}

/// The run has the digest of the changed document, so that nothing else refuses it.
#[trace("FR-280-AC-47", "FR-280-AC-71")]
#[test]
fn tc_2566_022_a_document_that_contradicts_itself_is_refused_and_the_member_named() {
    for (is_form, cases) in [(false, broken_rules()), (true, broken_forms())] {
        for (outcome, object, member, value, named) in cases {
            let case = format!("{outcome} {object}/{member} {value}");
            let mut store = MemoryEvidence::new();
            let result = document(outcome, (1, 2));
            write_session(&mut store, &key("WARD"), &result, None)
                .unwrap_or_else(|error| panic!("{outcome}: {error}"));
            rewrite(&mut store, &key("WARD"), |document| {
                put(document, object, member, &value);
            });
            let text = store.read(&document_file("WARD")).unwrap().unwrap();
            let refusal = read_result(&CONTRACTS, text.as_bytes()).unwrap_err();
            assert_eq!(
                matches!(refusal, ResultRefusal::AgainstSchema { .. }),
                is_form,
                "{case}: {refusal}"
            );
            let refusal = refusal.to_string();
            assert!(refusal.starts_with(named), "{case}: {refusal}");
            let [session] = read_sessions(&store).unwrap().sessions.try_into().unwrap();
            let expected = format!("{}: {refusal}", document_file("WARD"));
            assert_eq!(session.error, Some(expected), "{case}");
            assert_eq!(session.result, None, "{case}");
        }
    }
}

/// The store does not write what no reader would accept.
#[trace("FR-280-AC-47")]
#[test]
fn tc_2566_023_a_result_that_a_reader_refuses_is_not_written() {
    let mut result = document("pass", (1, 2));
    let track = result.track.as_mut().unwrap();
    track.followed.span.as_mut().unwrap().last += 1;
    let mut store = MemoryEvidence::new();
    let refused = write_session(&mut store, &key("WARD"), &result, None).unwrap_err();
    assert!(refused.to_string().contains("/span: "), "{refused}");
    assert_eq!(store, MemoryEvidence::new());
}

/// What a run could once say about the events, and any other member, is refused: only
/// the document says it.
#[trace("FR-280-AC-46")]
#[test]
fn tc_2566_027_a_run_with_a_further_member_is_refused() {
    let mut sound = MemoryEvidence::new();
    write_session(&mut sound, &key("WARD"), &document("pass", (1, 2)), None).unwrap();
    for member in ["session_last_close", "session_watched", "session_note"] {
        let mut store = sound.clone();
        change(&mut store, &run_file("WARD"), |run| {
            run["entries"][0]["config"][member] = json!("6");
        });
        let [session] = read_sessions(&store).unwrap().sessions.try_into().unwrap();
        let error = session.error.unwrap();
        assert!(
            error.contains("/entries/0 does not match"),
            "{member}: {error}"
        );
    }
}

/// A document of version 1 is read, keeps its bytes, and supports nothing.
#[trace("FR-280-AC-70", "FR-280-AC-49")]
#[test]
fn tc_2566_028_a_document_of_version_1_is_read_and_supports_nothing() {
    for (name, is_open) in [("pass", false), ("incomplete", false), ("violation", true)] {
        let old = first_version(document(name, (1, 2)));
        let bytes = old.bytes().unwrap();
        let written: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(written["schema"], "monitoring-session-result/v1");
        assert_eq!(written.as_object().unwrap().len(), 13);
        let mut store = MemoryEvidence::new();
        write_session(&mut store, &key("WARD"), &old, None).unwrap();
        let stored = store.read(&document_file("WARD")).unwrap().unwrap();
        assert_eq!(stored.as_bytes(), bytes, "{name}");
        assert!(read_bindings(&store).unwrap().bindings.is_empty(), "{name}");
        let [session] = read_sessions(&store).unwrap().sessions.try_into().unwrap();
        assert_eq!(
            (&session.error, &session.document_criterion),
            (&None, &None)
        );
        let standing = session.standing(false);
        assert!(!standing.supports, "{name}");
        assert_eq!((standing.span, standing.violation), (None, is_open));
        assert_eq!(session.result, Some(old), "{name}");
    }
}

/// No rule refuses a document that a session gives.
#[trace("FR-280-AC-47")]
#[test]
fn tc_2566_024_every_document_that_a_session_can_give_is_accepted() {
    let mut store = MemoryEvidence::new();
    let mut written = 0;
    for (plan, example, _) in examples() {
        let lines: Vec<&str> = example.stream.lines().collect();
        let mut streams = vec![lines.clone()];
        for index in 0..lines.len() {
            let mut lost = lines.clone();
            lost.remove(index);
            let mut repeated = lines.clone();
            repeated.insert(index, lines[index]);
            let mut refused = lines.clone();
            refused[index] = "{";
            let mut turned = lines.clone();
            turned.swap(index, (index + 1).min(lines.len() - 1));
            streams.extend([lost, repeated, refused, turned]);
        }
        for (number, stream) in streams.iter().enumerate() {
            let text: String = stream.iter().map(|line| line.to_string() + "\n").collect();
            for join in [false, true] {
                let plan = Plan {
                    join,
                    ..plan.clone()
                };
                let mut odd = |window: &Window<'_>| {
                    if window.sequence().is_multiple_of(2) {
                        Judgement::Holds
                    } else {
                        Judgement::Violated { position: Some(0) }
                    }
                };
                for (verdict, judge) in [
                    ("H", &mut holds as &mut dyn FnMut(&Window<'_>) -> Judgement),
                    ("V", &mut odd),
                ] {
                    let suite = format!("S{written}");
                    let result = result(run(plan.clone(), &text, judge).findings);
                    write_session(&mut store, &key(&suite), &result, None).unwrap_or_else(
                        |error| panic!("{} {number} {join} {verdict}: {error}", example.name),
                    );
                    written += 1;
                }
            }
        }
    }
    let sessions = read_sessions(&store).unwrap().sessions;
    assert_eq!(sessions.len(), written);
    let refused: Vec<_> = sessions.iter().filter_map(|it| it.error.as_ref()).collect();
    assert_eq!(refused, Vec::<&String>::new());
}

/// A window close that goes back in time breaks no rule of an incomplete session.
#[trace("FR-280-AC-47")]
#[test]
fn tc_2566_025_a_session_whose_closes_go_back_in_time_is_accepted() {
    let mut stream = Stream::new();
    stream.access().close().access().close();
    stream.change("/time", json!("2026-03-02T07:00:00Z"));
    let ran = run(Stream::plan(), &stream.text(), &mut holds);
    assert_eq!(ran.findings.outcome, SessionOutcome::Incomplete);
    let mut store = MemoryEvidence::new();
    write(&mut store, "WARD", ran);
    let [session] = read_sessions(&store).unwrap().sessions.try_into().unwrap();
    assert_eq!(session.error, None);
    let result = session.result.unwrap();
    let span = result.followed().unwrap().span.as_ref().unwrap();
    assert!(span.closed < span.opened);
}

#[trace("FR-280-AC-60")]
#[test]
fn tc_2566_026_the_record_of_a_running_session_is_that_of_one_asked_to_end_there() {
    let mut compared = 0;
    for (plan, example, _) in examples() {
        let mut session = Session::new(&CONTRACTS, plan.clone());
        let mut violated = |_: &Window<'_>| Judgement::Violated { position: Some(0) };
        let mut latest: Option<Moment> = None;
        for line in example.stream.lines() {
            let step = session.line(Line::Bytes(line.as_bytes()), &mut violated);
            let Some(so_far) = session.unfinished() else {
                assert_eq!(step.violation, None, "{}", example.name);
                continue;
            };
            let close: Value = serde_json::from_str(line).unwrap();
            let closed = moment(close["time"].as_str().unwrap());
            assert_eq!(so_far.outcome, SessionOutcome::Violation);
            assert!(!so_far.followed.ended);
            let is_later = latest.as_ref().is_none_or(|latest| closed > *latest);
            if !is_later || closed < so_far.period.start {
                continue;
            }
            latest = Some(closed.clone());
            assert_eq!(so_far.period.end, closed, "{}", example.name);
            let asked = Plan {
                asked: Some(Period {
                    start: so_far.period.start.clone(),
                    end: closed,
                }),
                ..plan.clone()
            };
            let mut ended = run(asked, example.stream, &mut violated).findings;
            assert!(ended.followed.ended);
            // The document says the same, member by member, apart from the end.
            ended.followed.ended = false;
            let bytes = |found| result(found).bytes().unwrap();
            let so_far = bytes(so_far);
            assert_eq!(bytes(ended), so_far, "{}", example.name);
            read_result(&CONTRACTS, &so_far).unwrap();
            compared += 1;
        }
    }
    assert!(compared > 0);

    // Not between two closes, and not without a violation.
    let text = Stream::new().access().close().access().text();
    let steps = |judge: &mut dyn FnMut(&Window<'_>) -> Judgement| -> Vec<bool> {
        let mut session = Session::new(&CONTRACTS, Stream::plan());
        let lines = text.lines().map(|line| {
            session.line(Line::Bytes(line.as_bytes()), judge);
            session.unfinished().is_some()
        });
        lines.collect()
    };
    let violated = steps(&mut |_| Judgement::Violated { position: None });
    assert_eq!(violated, [false, false, true, false, false]);
    assert_eq!(steps(&mut holds), [false; 5]);
}
