// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Brings the model's inputs to the implementation: events as lines of JSON.

use std::sync::LazyLock;

use quoin_evidence::monitoring::{
    Contracts, Findings, Judgement, Limits, Line as Bytes, Moment, Period, Plan, Record as Reads,
    Session, SessionOutcome, watches,
};

use super::model::{Bad, Category, Change, Event, Input, Kind, Line, Outcome, Reason, Verdict};

pub(crate) static CONTRACTS: LazyLock<Contracts> =
    LazyLock::new(|| Contracts::load().expect("the schemas compile"));

pub(crate) const SOURCE: &str = "ward-records";

/// Days from 1970-01-01 to 2026-03-01, the instant 0 of the model.
const EPOCH: i64 = 20_513;

/// The model's instant, written with an offset of whole hours.
fn written(at: i64, offset: u8) -> String {
    let local = at + i64::from(offset) * 3_600;
    let (days, second) = (local.div_euclid(86_400), local.rem_euclid(86_400));
    // Days to a civil date, by the 400-year cycle that begins on 1 March.
    let shifted = days + EPOCH + 719_468;
    let (cycle, day) = (shifted.div_euclid(146_097), shifted.rem_euclid(146_097));
    let year = (day - day / 1_460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let day = day - (153 * month + 2) / 5 + 1;
    let (month, next) = if month < 10 {
        (month + 3, 0)
    } else {
        (month - 9, 1)
    };
    let year = year + cycle * 400 + next;
    let (hour, minute, second) = (second / 3_600, second / 60 % 60, second % 60);
    let zone = if offset == 0 {
        "Z".to_owned()
    } else {
        format!("+{offset:02}:00")
    };
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}{zone}")
}

/// The model's instant in UTC, as a record's timestamp is written.
pub(crate) fn stamp(at: i64) -> String {
    written(at, 0)
}

pub(crate) fn moment(at: i64) -> Moment {
    Moment::parse(&stamp(at)).expect("a real time")
}

pub(crate) fn period((start, end): (i64, i64)) -> Period {
    Period {
        start: moment(start),
        end: moment(end),
    }
}

fn observation(kind: u8, who: &str, category: &str) -> String {
    let text = |value: &str| format!(r#"{{"kind":"string","text":"{value}"}}"#);
    format!(
        r#"{{"sample":{{"kind":{{"integer":"{kind}"}},"actor":{},"item":{},"action":{},"classification":{}}}}}"#,
        text(who),
        text(who),
        text(if who.is_empty() { "" } else { "read" }),
        text(category),
    )
}

/// One event as a line. `body` is the actor, the item and the category, or on a close
/// nothing.
fn event_line(event: &Event) -> String {
    let who = format!("u{}", event.body);
    let (observation, window) = match event.kind {
        Kind::Access => {
            let category = match event.category() {
                Category::Health => "health",
                Category::None => "",
                Category::Other => "financial",
            };
            (observation(0, &who, category), String::new())
        }
        Kind::Audit => (observation(1, &who, ""), String::new()),
        Kind::Close {
            opened,
            events,
            accesses,
        } => {
            assert_eq!(event.body, 0, "the line of a close cannot show a body");
            (
                observation(2, "", ""),
                format!(
                    r#","window":{{"opened":"{}","events":{events},"accesses":{accesses}}}"#,
                    stamp(opened)
                ),
            )
        }
    };
    format!(
        r#"{{"schema":"numbered-monitor-event/v1","source":"{SOURCE}","sequence":{},"time":"{}","observation":{observation}{window}}}"#,
        event.seq,
        written(event.time, event.offset),
    )
}

/// A line that has to be refused: an event with the number `seq`, damaged.
fn refused_line(why: Bad, seq: u64) -> String {
    let good = event_line(&Event {
        seq,
        time: 10,
        kind: Kind::Access,
        body: 0,
        offset: 0,
    });
    let time = stamp(10);
    match why {
        Bad::Empty => String::new(),
        Bad::CutShort => good.trim_end_matches('}').to_owned(),
        Bad::TwoObjects => format!("{good}{good}"),
        Bad::RepeatedMember => good.replacen('{', &format!(r#"{{"source":"{SOURCE}","#), 1),
        Bad::ImpossibleDay => good.replace(&time, "2026-02-30T00:00:10Z"),
        Bad::Second60 => good.replace(&time, "2026-03-01T00:00:60Z"),
        Bad::FractionalSequence => good.replace(
            &format!(r#""sequence":{seq}"#),
            &format!(r#""sequence":{seq}.0"#),
        ),
        Bad::OtherSource => good.replace(SOURCE, "lab-records"),
        Bad::OtherRecord => good.replace("numbered-monitor-event/v1", "numbered-sink-event/v1"),
        Bad::EndLine => r#"{"end":true}"#.to_owned(),
    }
}

/// What the implementation finds, and the closes of the windows it asked for.
pub(crate) struct Ran {
    pub(crate) findings: Findings,
    pub(crate) runs: Vec<u64>,
}

pub(crate) fn run(input: &Input) -> Ran {
    let line = "// watches Rule: categories health";
    let watches = watches(line, "Rule").expect("a well-formed line");
    let plan = Plan {
        record: Reads::access(),
        watches: watches.expect("a line for the clause"),
        source: SOURCE.to_owned(),
        asked: input.asked.map(period),
        join: input.join,
        limits: Limits {
            window_events: usize::try_from(input.limit).expect("a small limit"),
            ..Limits::default()
        },
    };
    let mut session = Session::new(&CONTRACTS, plan);
    let mut runs = Vec::new();
    for (seq, line) in (1..).zip(&input.lines) {
        let text = match line {
            Line::Event(event) => event_line(event),
            Line::Refused(why) => refused_line(*why, seq),
        };
        session.line(Bytes::Bytes(text.as_bytes()), &mut |window| {
            let close = window.sequence();
            runs.push(close);
            if input.change == Change::AfterRun(runs.len()) {
                return Judgement::RuleChanged;
            }
            // The log holds the events of the window, its close and an end line.
            let events = u64::try_from(window.log_lines()).expect("few lines") - 2;
            match input.verdicts.get(&close).unwrap_or(&Verdict::Holds) {
                Verdict::Holds => Judgement::Holds,
                Verdict::Broken(at) => Judgement::Violated {
                    position: at.map(|at| at + events - close),
                },
                Verdict::Undecided => Judgement::Undecided(None),
                Verdict::Failed => Judgement::Failed,
            }
        });
    }
    if input.change == Change::AtEnd {
        session.rule_changed();
    }
    Ran {
        findings: session.finish(&moment(input.ended)),
        runs,
    }
}

pub(crate) fn outcome(outcome: SessionOutcome) -> Outcome {
    match outcome {
        SessionOutcome::Pass => Outcome::Pass,
        SessionOutcome::NothingObserved => Outcome::NothingObserved,
        SessionOutcome::Violation => Outcome::Violation,
        SessionOutcome::Incomplete => Outcome::Incomplete,
    }
}

impl Outcome {
    /// The spelling of the result document.
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Pass => "pass",
            Self::NothingObserved => "nothing_observed",
            Self::Violation => "violation",
            Self::Incomplete => "incomplete",
        }
    }
}

impl Reason {
    /// The spelling of the result document.
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::RuleViolated => "rule_violated",
            Self::NoSubjectEvent => "no_subject_event",
            Self::SequenceGap => "sequence_gap",
            Self::SequenceConflict => "sequence_conflict",
            Self::EventRefused => "event_refused",
            Self::WindowMismatch => "window_mismatch",
            Self::StreamCut => "stream_cut",
            Self::NoWindow => "no_window",
            Self::VerdictUndecided => "verdict_undecided",
            Self::MonitorFailed => "monitor_failed",
            Self::RuleChanged => "rule_changed",
        }
    }
}
