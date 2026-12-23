// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The session rules of FR-280 over streams of sink events, where they differ
//! from a session over accesses. The other rules are those of
//! `tc_monitoring_session`, over the same code.

#![allow(
    clippy::panic,
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use agent_ix_flow_monitor::KINDS;
use agent_ix_monitoring_contracts::{EXAMPLES, SINK_EXAMPLES};
use ix_trace_rs::trace;
use quoin_evidence::monitoring::{
    Counts, DifferingKind, EventSchema, Findings, Judgement, Plan, Reason, Record, Refusal,
    SessionOutcome, Window,
};
use serde_json::{Value, json};

use crate::monitoring_support::{
    Ran, assert_expected, example, plan, replay, run, sink_example, sink_plan,
};

/// The two kinds that the prompt rule is about.
const OF_RULE: [&str; 2] = ["llm_prompt", "tool_call"];

fn holds(_: &Window<'_>) -> Judgement {
    Judgement::Holds
}

/// The lines of an example.
fn events(name: &str) -> Vec<Value> {
    let stream = sink_example(name).example.stream;
    stream
        .lines()
        .map(|line| serde_json::from_str(line).expect("an event"))
        .collect()
}

fn text(events: &[Value]) -> String {
    let lines: Vec<String> = events.iter().map(Value::to_string).collect();
    lines.join("\n")
}

/// A session over changed lines, in which each window that is run holds.
fn session(events: &[Value]) -> Ran {
    let text = text(events);
    run(sink_plan(sink_example("covered-write")), &text, &mut holds)
}

fn count<'a>(event: &'a mut Value, kind: &str) -> &'a mut Value {
    &mut event["window"]["writes"][kind]
}

#[trace("FR-280-AC-32", "FR-280-AC-34")]
#[test]
fn tc_1564_010_every_sink_example_gives_what_it_has_to_report() {
    let differing = |kind, window_sequence, stated, received| DifferingKind {
        kind,
        window_sequence,
        stated,
        received,
        windows: 1,
    };
    for sink in SINK_EXAMPLES {
        let found = replay(sink_plan(sink), &sink.example).findings;
        assert_expected(&sink.example, &found);
        let expected = match sink.example.name {
            "swapped-kinds" => vec![
                differing("llm_prompt", 13, 0, 1),
                differing("tool_call", 13, 1, 0),
            ],
            "subject-count-off" => vec![differing("tool_call", 15, 2, 1)],
            _ => vec![],
        };
        assert_eq!(found.differing, expected, "{}", sink.example.name);
    }
}

#[trace("FR-280-AC-34")]
#[test]
fn tc_1564_011_one_write_more_or_less_is_seen_for_each_kind_of_the_rule_alone() {
    let correct = session(&events("covered-write"));
    assert_eq!(correct.findings.outcome, SessionOutcome::Pass);
    for (close, window) in [(2, 13), (4, 15)] {
        for kind in KINDS {
            for change in [-1, 1] {
                let mut events = events("covered-write");
                let stated = count(&mut events[close], kind);
                let right = stated.as_i64().unwrap();
                let Ok(wrong) = u64::try_from(right + change) else {
                    continue;
                };
                *stated = json!(wrong);
                let ran = session(&events);
                let case = format!("{kind} {change} at {window}");
                if !OF_RULE.contains(&kind) {
                    // Only the digest shows it.
                    let followed = correct.findings.followed.clone();
                    assert_ne!(ran.findings.followed, followed, "{case}");
                    let findings = Findings {
                        followed,
                        ..ran.findings
                    };
                    assert_eq!(findings, correct.findings, "{case}");
                    assert_eq!(ran.judged, correct.judged, "{case}");
                    continue;
                }
                assert_eq!(ran.findings.outcome, SessionOutcome::Incomplete, "{case}");
                assert!(
                    ran.findings.reasons.contains(&Reason::WindowMismatch),
                    "{case}"
                );
                assert!(!ran.judged.contains(&window), "{case}");
                let [differing] = ran.findings.differing[..] else {
                    panic!("{case}: {:?}", ran.findings.differing);
                };
                assert_eq!(differing.kind, kind, "{case}");
                assert_eq!(differing.window_sequence, window, "{case}");
                assert_eq!(
                    (differing.stated, differing.received),
                    (wrong, u64::try_from(right).unwrap()),
                    "{case}"
                );
            }
        }
    }
}

/// The first window close is named, and the others are counted.
#[trace("FR-280-AC-34")]
#[test]
fn tc_1564_012_a_kind_that_differs_in_two_windows_is_named_once() {
    let mut events = events("covered-write");
    for close in [2, 4] {
        *count(&mut events[close], "llm_prompt") = json!(7);
    }
    let ran = session(&events);
    let [differing] = ran.findings.differing[..] else {
        panic!("{:?}", ran.findings.differing);
    };
    assert_eq!((differing.window_sequence, differing.windows), (13, 2));
    assert_eq!(ran.judged, [] as [u64; 0]);
}

/// The numbers differ then because an event is missing, which is a gap.
#[trace("FR-280-AC-34")]
#[test]
fn tc_1564_013_no_kind_is_named_for_a_window_with_a_missing_event() {
    let mut events = events("covered-write");
    events.remove(3);
    let ran = session(&events);
    assert_eq!(ran.findings.reasons.len(), 1);
    assert!(ran.findings.reasons.contains(&Reason::SequenceGap));
    assert_eq!(
        ran.findings.subjects,
        Counts {
            expected: 2,
            seen: 1
        }
    );
    assert_eq!(ran.findings.differing, []);
}

#[trace("FR-280-AC-34")]
#[test]
fn tc_1564_014_an_access_session_names_its_one_kind_too() {
    let example = example("complete");
    let mut events: Vec<Value> = example
        .stream
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    events[2]["window"]["accesses"] = json!(2);
    let text = text(&events);
    let ran = run(plan(example), &text, &mut holds);
    let found: Vec<_> = ran
        .findings
        .differing
        .iter()
        .map(|it| (it.kind, it.stated, it.received))
        .collect();
    assert_eq!(found, [("access", 2, 1)]);
}

/// Two closes with one number are the same event only when every count is equal,
/// also one that the rule is not about.
#[trace("FR-280-AC-32")]
#[test]
fn tc_1564_015_a_repeated_close_with_another_count_is_a_conflict() {
    let mut events = events("covered-write");
    let mut again = events[2].clone();
    events.insert(3, again.clone());
    assert_eq!(session(&events).findings.outcome, SessionOutcome::Pass);
    *count(&mut again, "log") = json!(1);
    events[3] = again;
    let ran = session(&events);
    assert!(ran.findings.reasons.contains(&Reason::SequenceConflict));
}

#[trace("FR-280-AC-32")]
#[test]
fn tc_1564_016_each_of_the_eight_counts_is_a_plain_whole_number() {
    let stream = sink_example("covered-write").example.stream;
    for kind in KINDS {
        let close: Value = serde_json::from_str(stream.lines().nth(2).unwrap()).unwrap();
        let stated = format!("\"{kind}\":{}", close["window"]["writes"][kind]);
        for (wrong, refusal) in [
            (format!("\"{kind}\":-0"), Refusal::NotWhole),
            (format!("\"{kind}\":1.0"), Refusal::NotWhole),
            (
                format!("\"{kind}\":-1"),
                Refusal::AgainstSchema(EventSchema::SinkWrite),
            ),
        ] {
            assert!(stream.contains(&stated), "{stated}");
            let text = stream.replacen(&stated, &wrong, 1);
            let ran = run(sink_plan(sink_example("covered-write")), &text, &mut holds);
            let refused = ran.steps[2].refused.expect("a refused line");
            assert_eq!(refused.refusal, refusal, "{wrong}");
        }
    }
}

#[trace("FR-280-AC-35")]
#[test]
fn tc_1564_017_a_stream_of_the_other_record_is_refused_line_by_line() {
    let sink = sink_plan(sink_example("covered-write"));
    let as_sink = |source: &str| Plan {
        source: source.to_owned(),
        ..sink.clone()
    };
    let accesses = EXAMPLES.iter().map(|example| {
        let schema = EventSchema::SinkWrite;
        (example, as_sink(example.source), schema)
    });
    let writes = SINK_EXAMPLES.iter().map(|sink| {
        let example = &sink.example;
        (example, plan(example), EventSchema::Access)
    });
    let mut refused = 0;
    for (example, plan, schema) in accesses.chain(writes) {
        let ran = run(plan, example.stream, &mut holds);
        assert_eq!(ran.judged, [] as [u64; 0], "{}", example.name);
        assert_eq!(ran.findings.windows, 0, "{}", example.name);
        assert_eq!(
            ran.findings.outcome,
            SessionOutcome::Incomplete,
            "{}",
            example.name
        );
        for step in &ran.steps {
            let refusal = step.refused.expect("a refused line").refusal;
            if refusal == Refusal::AgainstSchema(schema) {
                assert!(refusal.to_string().contains(&schema.to_string()));
                refused += 1;
            }
        }
    }
    // Some lines of the examples are no event at all; the others name the schema.
    assert!(refused > 40, "{refused}");
}

#[trace("FR-280-AC-36")]
#[test]
fn tc_1564_018_a_clause_name_states_the_kinds_or_gives_no_record() {
    for clause in [
        "AccessIsAudited",
        "Rule_kinds_",
        "Rule_kinds_0",
        "Rule_kinds_9",
        "Rule_kinds_65",
        "Rule_kinds_55",
        "Rule_kinds_56x",
    ] {
        assert_eq!(Record::sink_write(clause), None, "{clause}");
    }
    let record = Record::sink_write("Rule_kinds_56");
    assert!(record.is_some());
    assert_ne!(record, Record::sink_write("Rule_kinds_5"));
}
