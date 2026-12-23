// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Sessions over text, for the tests of `quoin_evidence::monitoring`.
//!
//! No rule is evaluated here. A verdict is one that `fsl monitor` gave and the
//! contracts crate recorded, or one that a test states as its input.

#![allow(
    clippy::panic,
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use agent_ix_monitoring_contracts::{
    ENDED, EXAMPLES, Example, READING_RULE, RESULTS_VALID, RULE, SINK_EXAMPLES, SinkExample,
    Verdict,
};
use quoin_evidence::monitoring::{
    Contracts, Counts, EventSchema, Findings, Followed, Judgement, Limits, Line, Lines, Moment,
    Period, Plan, Record, Rule, Session, SessionIdentity, SessionKey, SessionResult, Span, Step,
    Track, Watched, Watches, Window, read_result, watches,
};
use quoin_evidence::paths::{ANALYSIS_REPORTS_DIR, RUNS_DIR, record_path};
use quoin_evidence::source::{EvidenceSource as _, MemoryEvidence};
use serde_json::{Value, json};

pub(crate) static CONTRACTS: LazyLock<Contracts> =
    LazyLock::new(|| Contracts::load().expect("the schemas compile"));

/// The criterion of every session, where a test does not say another one.
pub(crate) const CRITERION: &str = "FR-1-AC-1";

pub(crate) fn moment(text: &str) -> Moment {
    Moment::parse(text).expect("a real time")
}

pub(crate) fn period(asked: (&str, &str)) -> Period {
    Period {
        start: moment(asked.0),
        end: moment(asked.1),
    }
}

pub(crate) fn example(name: &str) -> &'static Example {
    EXAMPLES
        .iter()
        .find(|example| example.name == name)
        .unwrap_or_else(|| panic!("no example {name}"))
}

pub(crate) fn sink_example(name: &str) -> &'static SinkExample {
    SINK_EXAMPLES
        .iter()
        .find(|sink| sink.example.name == name)
        .unwrap_or_else(|| panic!("no example {name}"))
}

/// What a rule file says that its clause watches.
pub(crate) fn watched(rule: &str, clause: &str) -> Watches {
    let stated = watches(rule, clause).expect("a well-formed line");
    stated.expect("a line for the clause")
}

pub(crate) fn plan(example: &Example) -> Plan {
    Plan {
        record: Record::access(),
        watches: watched(RULE, "AccessIsAudited"),
        source: example.source.to_owned(),
        asked: example.asked.map(period),
        join: false,
        limits: Limits::default(),
    }
}

/// The plan of a session over sink writes, under the clause of the example's rule.
pub(crate) fn sink_plan(sink: &SinkExample) -> Plan {
    let request: Value = serde_json::from_str(sink.request).expect("a request");
    let clause = request["request"]["clauses"][0]["name"].as_str();
    let clause = clause.expect("a clause");
    Plan {
        record: Record::sink_write(clause).expect("kinds"),
        watches: watched(sink.rule, clause),
        ..plan(&sink.example)
    }
}

/// The plan of a session over readings, under the shipped rule about a cold store.
pub(crate) fn reading_plan(example: &Example) -> Plan {
    Plan {
        record: Record::reading(),
        watches: watched(READING_RULE, "AlarmWhenWarm"),
        ..plan(example)
    }
}

/// What a session over a text did.
pub(crate) struct Ran {
    pub(crate) findings: Findings,
    /// The step of each line that was given, the ones after the end included.
    pub(crate) steps: Vec<Step>,
    /// The closes of the windows whose verdict was asked for.
    pub(crate) judged: Vec<u64>,
}

pub(crate) fn run(plan: Plan, text: &str, judge: &mut dyn FnMut(&Window<'_>) -> Judgement) -> Ran {
    let mut judged = Vec::new();
    let mut session = Session::new(&CONTRACTS, plan);
    // Not `lines`, which also drops a carriage return.
    let steps = text
        .split_terminator('\n')
        .map(|line| {
            session.line(Line::Bytes(line.as_bytes()), &mut |window| {
                judged.push(window.sequence());
                judge(window)
            })
        })
        .collect();
    Ran {
        findings: session.finish(&moment(ENDED)),
        steps,
        judged,
    }
}

/// A session over an example with its recorded verdicts. A window without one
/// fails the test, and so does a verdict that no window asked for.
pub(crate) fn replay(plan: Plan, example: &Example) -> Ran {
    let mut recorded: BTreeMap<u64, Verdict> = example
        .verdicts
        .iter()
        .map(|entry| (entry.window_sequence, entry.verdict))
        .collect();
    let ran = run(plan, example.stream, &mut |window| {
        let verdict = recorded
            .remove(&window.sequence())
            .unwrap_or_else(|| panic!("{}: no verdict on {}", example.name, window.sequence()));
        judgement(verdict, window)
    });
    assert!(
        recorded.is_empty(),
        "{}: nothing asked for {recorded:?}",
        example.name
    );
    ran
}

/// Hold findings against what an example has to report.
pub(crate) fn assert_expected(example: &Example, found: &Findings) {
    let name = example.name;
    let expected = &example.expected;
    assert_eq!(found.outcome.as_str(), expected.outcome, "{name}");
    let reasons: BTreeSet<&str> = found.reasons.iter().map(|reason| reason.as_str()).collect();
    let wanted: BTreeSet<&str> = expected.reasons.iter().copied().collect();
    assert_eq!(reasons, wanted, "{name}");
    assert_eq!(found.period, period(expected.period), "{name}");
    assert_eq!(
        found.covered_until,
        moment(expected.covered_until),
        "{name}"
    );
    let first_sequence = found.followed.span.as_ref().map(|span| span.first);
    assert_eq!(first_sequence, expected.first_sequence, "{name}");
    assert_eq!(found.windows, expected.windows, "{name}");
    let counts = |counts: Counts| (counts.expected, counts.seen);
    assert_eq!(
        counts(found.events),
        (expected.events.expected, expected.events.seen),
        "{name}"
    );
    assert_eq!(
        counts(found.subjects),
        (expected.subjects.expected, expected.subjects.seen),
        "{name}"
    );
    let gaps: Vec<_> = found
        .gaps
        .ranges
        .iter()
        .map(|gap| (gap.first, gap.last))
        .collect();
    assert_eq!(gaps, expected.gaps, "{name}");
    assert_eq!(found.gaps.count, expected.gaps.len() as u64, "{name}");
    let violations: Vec<_> = found
        .violations
        .positions
        .iter()
        .map(|at| (at.window_sequence, at.event_sequence))
        .collect();
    assert_eq!(violations, expected.violations, "{name}");
    assert_eq!(found.limits, [], "{name}");
}

/// A recorded verdict as the monitor states it: with a stamp in the window's log.
fn judgement(verdict: Verdict, window: &Window<'_>) -> Judgement {
    match verdict {
        Verdict::Holds => Judgement::Holds,
        Verdict::Undecided => Judgement::Undecided(None),
        Verdict::Refused => Judgement::Failed,
        Verdict::Violated { event_sequence } => Judgement::Violated {
            position: event_sequence.map(|event| {
                // The log holds every event of the window, the close, and an end line.
                let events = u64::try_from(window.log_lines()).unwrap() - 2;
                event - (window.sequence() - events)
            }),
        },
    }
}

pub(crate) fn identity() -> SessionIdentity {
    SessionIdentity {
        source: "ward-records".to_owned(),
        rule: Rule {
            authority: "agent-ix".to_owned(),
            identity: "access-logging".to_owned(),
            clause: "AccessIsAudited".to_owned(),
            digest: format!("sha256:{}", "1".repeat(64)),
            request_digest: format!("sha256:{}", "2".repeat(64)),
        },
        fsl_version: "0.3.1".to_owned(),
        criterion: CRITERION.to_owned(),
        replaces_rule: BTreeSet::new(),
    }
}

pub(crate) fn result(findings: Findings) -> SessionResult {
    SessionResult::new(identity(), findings)
}

/// A stream made of the events of the example `complete`, renumbered.
pub(crate) struct Stream {
    templates: Vec<Value>,
    lines: Vec<Value>,
    next: u64,
    events: u64,
    accesses: u64,
    minute: u64,
    opened: u64,
}

impl Stream {
    /// A stream from the number 1 and 08:00 on.
    pub(crate) fn new() -> Self {
        let templates = example("complete")
            .stream
            .lines()
            .map(|line| serde_json::from_str(line).expect("an event"))
            .collect();
        Self {
            templates,
            lines: Vec::new(),
            next: 1,
            events: 0,
            accesses: 0,
            minute: 0,
            opened: 0,
        }
    }

    fn time(minute: u64) -> String {
        format!("2026-03-02T{:02}:{:02}:00Z", 8 + minute / 60, minute % 60)
    }

    fn push(&mut self, template: usize) -> &mut Value {
        let mut event = self.templates[template].clone();
        event["sequence"] = json!(self.next);
        event["time"] = json!(Self::time(self.minute));
        self.next += 1;
        self.lines.push(event);
        self.lines.last_mut().expect("just pushed")
    }

    /// An access and its audit.
    pub(crate) fn access(&mut self) -> &mut Self {
        self.push(0);
        self.push(1);
        self.events += 2;
        self.accesses += 1;
        self
    }

    /// Skip a number that a window close still counts.
    pub(crate) fn lose(&mut self) -> &mut Self {
        self.next += 1;
        self.events += 1;
        self
    }

    /// A window close, a minute after the last one.
    pub(crate) fn close(&mut self) -> &mut Self {
        let window = json!({
            "opened": Self::time(self.opened),
            "events": self.events,
            "accesses": self.accesses,
        });
        self.minute += 1;
        self.push(2)["window"] = window;
        self.opened = self.minute;
        self.events = 0;
        self.accesses = 0;
        self
    }

    /// Change the last event.
    pub(crate) fn change(&mut self, pointer: &str, value: Value) -> &mut Self {
        let last = self.lines.last_mut().expect("an event");
        *last.pointer_mut(pointer).expect("the member") = value;
        self
    }

    pub(crate) fn text(&self) -> String {
        let mut text = String::new();
        for line in &self.lines {
            text.push_str(&line.to_string());
            text.push('\n');
        }
        text
    }

    pub(crate) fn plan() -> Plan {
        plan(example("complete"))
    }
}

/// A shipped valid result, about other days of March 2026: from the beginning
/// of the first to the beginning of the last. See [`placed`].
pub(crate) fn document(name: &str, days: (u8, u8)) -> SessionResult {
    let (_, text) = RESULTS_VALID
        .iter()
        .find(|(valid, _)| *valid == name)
        .unwrap_or_else(|| panic!("no result {name}"));
    let mut result: SessionResult = serde_json::from_str(text).expect("a document");
    let at = |day: u8| moment(&format!("2026-03-{day:02}T00:00:00Z"));
    result.period = Period {
        start: at(days.0),
        end: at(days.1),
    };
    // No session covers anything without a window.
    result.covered_until = at(if result.windows > 0 { days.1 } else { days.0 });
    let result = placed(result);
    let bytes = result.bytes().expect("a document");
    read_result(&CONTRACTS, &bytes).unwrap_or_else(|refusal| panic!("{name}: {refusal}"))
}

/// The result with what a session with it can have followed. All its subject events
/// were watched. Each such session has the number 1 as its first one and opened on the
/// first day of the year, so that no two of them have a hole between them.
pub(crate) fn placed(mut result: SessionResult) -> SessionResult {
    let opened = moment("2026-01-01T00:00:00Z");
    let closed = result.period.end.clone();
    let lines = result.windows + result.events.seen;
    let positions = result.violations.positions.iter();
    let listed = positions.map(|at| at.window_sequence.max(at.event_sequence));
    let last = listed.fold(lines, u64::max);
    let watched = result.subjects.seen;
    result.track = Some(Track {
        criterion: CRITERION.to_owned(),
        replaces_rule: BTreeSet::new(),
        followed: Followed {
            record: EventSchema::Access,
            watched: Watched {
                count: watched,
                unclassified: 0,
                first: (watched > 0).then(|| opened.clone()),
                last: (watched > 0).then(|| closed.clone()),
            },
            span: (result.windows > 0).then_some(Span {
                first: 1,
                last,
                opened,
                closed,
            }),
            lines: Lines {
                count: lines,
                digest: format!("sha256:{}", "a".repeat(64)),
            },
            faults: BTreeSet::new(),
            ended: true,
        },
    });
    result
}

/// The result of a session for another criterion.
pub(crate) fn about(mut result: SessionResult, criterion: &str) -> SessionResult {
    criterion.clone_into(&mut result.track.as_mut().expect("version 2").criterion);
    result
}

/// The result as version 1 of the document says it.
pub(crate) fn first_version(mut result: SessionResult) -> SessionResult {
    result.track = None;
    result
}

/// Change a JSON file of the store.
pub(crate) fn change(store: &mut MemoryEvidence, path: &str, change: impl FnOnce(&mut Value)) {
    let text = store.read(path).unwrap().expect("the file");
    let mut value = serde_json::from_str(&text).unwrap();
    change(&mut value);
    store.write(path, value.to_string().as_bytes()).unwrap();
}

/// Change the document of a session, and write its new digest into the run.
pub(crate) fn rewrite(
    store: &mut MemoryEvidence,
    key: &SessionKey,
    change_it: impl FnOnce(&mut Value),
) {
    let path = |family| record_path(family, &key.suite, &key.timestamp);
    let document = path(ANALYSIS_REPORTS_DIR);
    change(store, &document, change_it);
    let text = store.read(&document).unwrap().expect("the document");
    let digest = quoin_store::attachment::sha256_hex(text.as_bytes());
    change(store, &path(RUNS_DIR), |run| {
        run["entries"][0]["config"]["session_digest"] = json!(digest);
    });
}
