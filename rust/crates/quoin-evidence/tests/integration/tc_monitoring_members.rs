// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! What the run of a session says beside its document: its first event and last
//! close, and what its rule had to check. Each value is worked out here from the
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
    Judgement, Line, Moment, Period, Plan, Session, SessionEvents, SessionKey, SessionOutcome,
    SessionResult, Window, read_result,
};
use quoin_evidence::paths::{RUNS_DIR, record_path};
use quoin_evidence::source::{EvidenceSource as _, MemoryEvidence};
use quoin_evidence::store::{read_bindings, read_sessions, write_session_with_events};
use serde_json::{Value, json};

use crate::monitoring_support::{
    CONTRACTS, Ran, Stream, document, events_of, moment, plan, result, run, sink_example,
    sink_plan, watched,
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
    let mut members = json!({
        "session_watched": found.len().to_string(),
        "session_unclassified": unclassified.to_string(),
    });
    if let (Some(first), Some(last)) = (closes.first(), closes.last()) {
        let events = first["window"]["events"].as_u64().unwrap();
        let start = number(first).checked_sub(events).filter(|start| *start > 0);
        let received = number(&received[0]);
        let start = start.map_or(received, |start| start.min(received));
        members["session_first_event"] = json!(start.to_string());
        members["session_last_close"] = json!(number(last).to_string());
        members["session_opened"] = first["window"]["opened"].clone();
        members["session_closed"] = last["time"].clone();
    }
    found.sort_by_key(|time| moment(time));
    if let (Some(first), Some(last)) = (found.first(), found.last()) {
        members["session_first_watched"] = json!(first);
        members["session_last_watched"] = json!(last);
    }
    members
}

fn key(suite: &str) -> SessionKey {
    SessionKey {
        suite: SuiteId::new(suite),
        timestamp: "2026-03-02T12:00:00.000Z".to_owned(),
        criterion: "FR-1-AC-1".to_owned(),
    }
}

fn run_file(suite: &str) -> String {
    let key = key(suite);
    record_path(RUNS_DIR, &key.suite, &key.timestamp)
}

fn write(store: &mut MemoryEvidence, suite: &str, ran: Ran) -> SessionResult {
    let events = ran.findings.taken.clone();
    let result = result(ran.findings);
    write_session_with_events(store, &key(suite), &result, Some(&events), None)
        .unwrap_or_else(|error| panic!("{suite}: {error}"));
    result
}

fn config(store: &MemoryEvidence, suite: &str) -> Value {
    let text = store.read(&run_file(suite)).unwrap().unwrap();
    let run: Value = serde_json::from_str(&text).unwrap();
    run["entries"][0]["config"].clone()
}

#[trace("FR-280-AC-46", "FR-280-AC-48")]
#[test]
fn tc_2566_020_the_run_says_where_the_session_stands_and_what_was_watched() {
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
            let mut config = config(&store, "WARD");
            for name in ["outcome", "digest", "events_digest", "events_lines"] {
                let config = config.as_object_mut().unwrap();
                assert!(config.remove(&format!("session_{name}")).is_some());
            }
            assert_eq!(config, expected, "{} {join}", example.name);
            watched += findings.taken.track().unwrap().watched;
            joined_windows += if join { findings.windows } else { 0 };
            if findings.outcome == SessionOutcome::Pass {
                passes += 1;
                let span = findings.taken.track().unwrap().span.as_ref().unwrap();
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
    let text: String = lines.iter().map(|line| format!("{line}\n")).collect();
    let ran = run(plan.clone(), &text, &mut holds);
    assert_eq!(ran.findings.outcome, SessionOutcome::Pass, "{value}");
    let track = ran.findings.taken.track().unwrap();
    (track.watched, track.unclassified)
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

/// A rule about the members that is broken: the outcome of the document, the change
/// and the member that the error names.
type Broken = (&'static str, fn(&mut Value), &'static str);

const BROKEN: [Broken; 21] = [
    (
        "pass",
        |track| track["span"] = Value::Null,
        "session_first_event",
    ),
    (
        "incomplete-no-window",
        |track| {
            track["span"] = json!({
                "first": 1, "last": 2,
                "opened": "2026-03-01T00:00:00Z", "closed": "2026-03-03T00:00:00Z",
            });
        },
        "session_first_event",
    ),
    (
        "violation",
        |track| track["span"]["first"] = json!(1_000),
        "session_first_event",
    ),
    (
        "pass",
        |track| track["span"]["first"] = json!(2),
        "session_first_event",
    ),
    (
        "nothing-observed",
        |track| track["span"]["last"] = json!(1_000),
        "session_first_event",
    ),
    (
        "pass",
        |track| track["span"]["opened"] = json!("2026-03-09T00:00:00Z"),
        "session_opened",
    ),
    (
        "pass",
        |track| track["span"]["opened"] = json!("2026-03-01T00:00:01Z"),
        "session_opened",
    ),
    (
        "nothing-observed",
        |track| track["span"]["opened"] = json!("2026-03-01T00:00:01Z"),
        "session_opened",
    ),
    (
        "pass",
        |track| track["span"]["closed"] = json!("2026-03-01T23:59:59Z"),
        "session_closed",
    ),
    (
        "violation",
        |track| track["span"]["last"] = json!(2),
        "session_first_event",
    ),
    (
        "pass",
        |track| track["watched"] = json!(1_000),
        "session_watched",
    ),
    (
        "incomplete",
        |track| track["watched"] = json!(1_000),
        "session_watched",
    ),
    (
        "pass",
        |track| track["unclassified"] = json!(1_000),
        "session_unclassified",
    ),
    (
        "pass",
        |track| track["watched"] = json!(0),
        "session_first_watched",
    ),
    (
        "pass",
        |track| track["watched_between"] = Value::Null,
        "session_first_watched",
    ),
    (
        "pass",
        |track| track["watched_between"]["last"] = json!("2025-01-01T00:00:00Z"),
        "session_first_watched",
    ),
    (
        "pass",
        |track| track["is_unfinished"] = json!(true),
        "session_unfinished",
    ),
    (
        "nothing-observed",
        |track| track["is_unfinished"] = json!(true),
        "session_unfinished",
    ),
    (
        "incomplete",
        |track| track["is_unfinished"] = json!(true),
        "session_unfinished",
    ),
    (
        "incomplete",
        |track| track["span"] = Value::Null,
        "session_first_event",
    ),
    (
        "violation",
        |track| track["span"] = Value::Null,
        "session_first_event",
    ),
];

#[trace("FR-280-AC-47")]
#[test]
fn tc_2566_022_members_that_the_document_rules_out_are_refused_on_both_ways() {
    for (outcome, change, member) in BROKEN {
        let result = document(outcome, (1, 2));
        let events = events_of(&result);
        let mut sound = MemoryEvidence::new();
        write_session_with_events(&mut sound, &key("WARD"), &result, Some(&events), None)
            .unwrap_or_else(|error| panic!("{outcome}: {error}"));

        let mut broken = serde_json::to_value(&events).unwrap();
        change(&mut broken["track"]);
        let broken: SessionEvents = serde_json::from_value(broken).unwrap();
        let mut empty = MemoryEvidence::new();
        let refused =
            write_session_with_events(&mut empty, &key("WARD"), &result, Some(&broken), None);
        let refused = refused.unwrap_err().to_string();
        let expected = format!("{}: /entries/0/config/{member} ", run_file("WARD"));
        assert!(refused.starts_with(&expected), "{outcome}: {refused}");
        assert_eq!(empty, MemoryEvidence::new(), "{outcome} {member}");

        // The same members in a run that somebody changed.
        let mut store = sound.clone();
        let text = store.read(&run_file("WARD")).unwrap().unwrap();
        let mut run: Value = serde_json::from_str(&text).unwrap();
        run["entries"][0]["config"] = config_with(&run["entries"][0]["config"], &broken);
        let watched = broken.track().unwrap().watched;
        if outcome == "pass" && watched == 0 {
            run["entries"][0]["outcome"] = json!("skip");
        }
        let bytes = run.to_string();
        store.write(&run_file("WARD"), bytes.as_bytes()).unwrap();
        let [session] = read_sessions(&store).unwrap().sessions.try_into().unwrap();
        assert_eq!(session.error, Some(refused), "{outcome} {member}");
        assert_eq!(session.events, None);
    }
}

/// The `config` of a run with these members in place of its own.
fn config_with(config: &Value, events: &SessionEvents) -> Value {
    let track = events.track().unwrap();
    let mut changed = json!({
        "session_outcome": config["session_outcome"],
        "session_digest": config["session_digest"],
        "session_events_digest": events.digest(),
        "session_events_lines": events.lines().to_string(),
        "session_watched": track.watched.to_string(),
        "session_unclassified": track.unclassified.to_string(),
    });
    if let Some(span) = &track.span {
        changed["session_first_event"] = json!(span.first.to_string());
        changed["session_last_close"] = json!(span.last.to_string());
        changed["session_opened"] = json!(span.opened);
        changed["session_closed"] = json!(span.closed);
    }
    if let Some(between) = &track.watched_between {
        changed["session_first_watched"] = json!(between.first);
        changed["session_last_watched"] = json!(between.last);
    }
    if track.is_unfinished {
        changed["session_unfinished"] = json!("true");
    }
    changed
}

#[trace("FR-280-AC-47")]
#[test]
fn tc_2566_023_a_missing_or_malformed_member_is_refused_and_named() {
    let result = document("violation", (1, 2));
    let mut events = serde_json::to_value(events_of(&result)).unwrap();
    let digests = ["1", "2"].map(|digit| digit.repeat(64));
    events["track"]["replaces"] = json!(digests);
    events["track"]["is_unfinished"] = json!(true);
    let events: SessionEvents = serde_json::from_value(events).unwrap();
    let mut sound = MemoryEvidence::new();
    write_session_with_events(&mut sound, &key("WARD"), &result, Some(&events), None).unwrap();
    let whole = config(&sound, "WARD");
    assert_eq!(whole["session_replaces_rule"], json!(digests.join(" ")));
    assert_eq!(whole["session_unfinished"], "true");

    let read = |member: &str, value: Option<&str>| {
        let mut store = sound.clone();
        let text = store.read(&run_file("WARD")).unwrap().unwrap();
        let mut run: Value = serde_json::from_str(&text).unwrap();
        let config = run["entries"][0]["config"].as_object_mut().unwrap();
        match value {
            Some(value) => config.insert(member.to_owned(), json!(value)),
            None => config.remove(member),
        };
        let bytes = run.to_string();
        store.write(&run_file("WARD"), bytes.as_bytes()).unwrap();
        let [session] = read_sessions(&store).unwrap().sessions.try_into().unwrap();
        session
    };
    let twice = [digests[0].as_str(), digests[0].as_str()].join(" ");
    let reversed = [digests[1].as_str(), digests[0].as_str()].join(" ");
    let cases: [(&str, &[Option<&str>]); 10] = [
        (
            "session_watched",
            &[None, Some("+2"), Some("02"), Some("two")],
        ),
        ("session_unclassified", &[None, Some("-0"), Some("0.0")]),
        ("session_first_event", &[None, Some("01")]),
        ("session_last_close", &[None, Some("9007199254740992")]),
        (
            "session_opened",
            &[None, Some("2026-01-01"), Some("2026-02-30T00:00:00Z")],
        ),
        ("session_closed", &[None, Some("yesterday")]),
        ("session_first_watched", &[None, Some("08:00")]),
        ("session_last_watched", &[None, Some("08:00")]),
        (
            "session_replaces_rule",
            &[Some("1"), Some(&twice), Some(&reversed)],
        ),
        ("session_unfinished", &[Some("false"), Some("yes")]),
    ];
    for (member, values) in cases {
        for value in values {
            let error = read(member, *value).error;
            let expected = format!(
                "{}: /entries/0/config/{member} is missing or malformed",
                run_file("WARD")
            );
            assert_eq!(error, Some(expected), "{value:?}");
        }
    }
    let unknown = read("session_watched_by", Some("2")).error;
    assert!(unknown.is_some_and(|error| error.contains("/entries/0 does not match")));
    // Both are said by a person or by the command, and only the document rules one out.
    for member in ["session_replaces_rule", "session_unfinished"] {
        assert_eq!(read(member, None).error, None, "{member}");
    }
}

/// No rule about the members refuses a run that a session gives.
#[trace("FR-280-AC-47")]
#[test]
fn tc_2566_024_every_run_that_a_session_can_give_is_accepted() {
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
            let text: String = stream.iter().map(|line| format!("{line}\n")).collect();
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
                    let findings = run(plan.clone(), &text, judge).findings;
                    let events = findings.taken.clone();
                    let result = result(findings);
                    let key = key(&suite);
                    write_session_with_events(&mut store, &key, &result, Some(&events), None)
                        .unwrap_or_else(|error| {
                            panic!("{} {number} {join} {verdict}: {error}", example.name)
                        });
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
    let events = session.events.unwrap();
    let span = events.track().unwrap().span.as_ref().unwrap();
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
            let mut track = so_far.taken.track().unwrap().clone();
            assert!(track.is_unfinished);
            track.is_unfinished = false;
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
            let ended = run(asked, example.stream, &mut violated).findings;
            assert_eq!(*ended.taken.track().unwrap(), track, "{}", example.name);
            assert_eq!(ended.taken.digest(), so_far.taken.digest());
            assert_eq!(ended.taken.lines(), so_far.taken.lines());
            // The document says the same, member by member.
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
