// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! What a session says to the person who ran it. Nothing here comes from the
//! content of an event.

use ix_trace_rs::implements;
use quoin_evidence::monitoring::{
    Counts, DifferingKind, EventSchema, Limit, LimitNote, Refused, RuleVersion, SeriesReport,
    SessionResult, coverage_words, outcome_words,
};

use super::run::Failure;

/// The refused lines that are named; the rest is counted.
const NAMED: usize = 5;

/// What the result document has no member for.
#[derive(Debug, Default)]
pub(super) struct Notes {
    refused: Vec<Refused>,
    refused_count: u64,
    /// The input ended with a read error.
    pub(super) is_broken: bool,
    /// The file has more lines after the end of the period.
    pub(super) goes_on: bool,
    /// The number of the first window close whose run failed, and why.
    pub(super) failed: Option<(u64, Failure)>,
    pub(super) limits: Vec<LimitNote>,
    /// The kinds of which a window close states another number than was received.
    pub(super) differing: Vec<DifferingKind>,
}

impl Notes {
    pub(super) fn refuse(&mut self, refused: Refused) {
        self.refused_count = self.refused_count.saturating_add(1);
        if self.refused.len() < NAMED {
            self.refused.push(refused);
        }
    }
}

/// The summary, one line for each fact.
#[implements(
    "FR-280-AC-6",
    "FR-280-AC-10",
    "FR-280-AC-11",
    "FR-280-AC-34",
    "FR-280-AC-49",
    "FR-280-AC-66"
)]
pub(super) fn lines(result: &SessionResult, notes: &Notes) -> Vec<String> {
    let reasons: Vec<&str> = result
        .reasons
        .iter()
        .map(|reason| reason.as_str())
        .collect();
    let counts = |counts: Counts| format!("{} of {} stated", counts.seen, counts.expected);
    let version = RuleVersion::of(&result.rule);
    let mut lines = vec![format!("  outcome: {}", outcome_words(result))];
    if !reasons.is_empty() {
        lines.push(format!("  reasons: {}", reasons.join(", ")));
    }
    lines.extend([
        format!("  period: {} to {}", result.period.start, result.period.end),
        format!("  {}", coverage_words(result)),
        format!("  windows: {}", result.windows),
        format!("  events received: {}", counts(result.events)),
    ]);
    let is_of_readings = result
        .followed()
        .is_some_and(|followed| followed.record == EventSchema::Reading);
    let (subjects, checked) = if is_of_readings {
        ("readings", "readings")
    } else {
        ("subject events", "events")
    };
    lines.push(format!(
        "  {subjects} received: {}",
        counts(result.subjects)
    ));
    if let Some(followed) = result.followed() {
        let watched = &followed.watched;
        lines.push(format!(
            "  {checked} that the rule had to check: {}",
            watched.count
        ));
        if watched.unclassified > 0 {
            lines.push(format!(
                "  subject events without a category: {}",
                watched.unclassified
            ));
        }
    }
    lines.extend([
        format!("  gaps: {}", result.gaps.count),
        format!("  violations: {}", result.violations.count),
        format!(
            "  rule: {} {}, {version}",
            result.rule.authority, result.rule.identity
        ),
    ]);
    if notes.refused_count > 0 {
        lines.push(format!("  refused lines: {}", notes.refused_count));
        lines.extend(
            notes
                .refused
                .iter()
                .map(|refused| format!("    line {}: {}", refused.line, refused.refusal)),
        );
    }
    if notes.is_broken {
        lines.push("  the input ended with a read error".to_owned());
    }
    if let Some((window, failure)) = notes.failed {
        lines.push(format!("  window close {window}: {failure}"));
    }
    lines.extend(notes.differing.iter().map(|it| {
        format!(
            "  {} events: window close {} states {}, received {} ({} such windows in all)",
            it.kind, it.window_sequence, it.stated, it.received, it.windows
        )
    }));
    lines.extend(notes.limits.iter().map(|note| format!("  {}", limit(note))));
    if notes.goes_on {
        lines.push(
            "  the file goes on after the window close that reaches --to; what follows was not judged"
                .to_owned(),
        );
    }
    lines
}

/// What the suite of the session lost, and where its source paused.
#[implements("FR-280-AC-65")]
pub(super) fn of_suite(series: Result<Option<SeriesReport>, String>) -> Vec<String> {
    let series = match series {
        Ok(Some(series)) => series,
        Ok(None) => return Vec::new(),
        Err(error) => {
            return vec![format!("  {}", unread(&error))];
        }
    };
    let lost = series.lost.iter();
    let lost = lost.map(|lost| format!("  lost in the suite: {lost}"));
    let paused = series.pauses.iter().map(|pause| {
        format!(
            "  the source paused from {} to {}; no event number is missing",
            pause.from, pause.to
        )
    });
    lost.chain(paused).collect()
}

/// What to say of the record `left`, which the session made before its end and could not
/// remove, beside the record `ended` of the whole session.
#[implements("FR-280-AC-61")]
pub(super) fn left_behind(left: &str, ended: &str, suite: &str) -> String {
    format!(
        "this one session has two records in the suite {suite}: {left}, which it made before its end and could not remove, and {ended}, which holds every violation of the first. The audit shows a violation for each. One inspection attestation that lists the files of both closes both"
    )
}

/// What to say of the record `stored`, which the session made before its end, when the
/// store refused the record `ended` of the whole session.
#[implements("FR-280-AC-61")]
pub(super) fn refused_beside(stored: &str, ended: &str) -> String {
    format!(
        "The store has the record {stored}, which this session made before its end. When {ended} is recorded too, this one session has two records: {ended} holds every violation of the first, and the audit shows a violation for each. One inspection attestation that lists the files of both closes both."
    )
}

/// What to say when the suite of a session that was recorded cannot be read.
pub(super) fn unread(error: &str) -> String {
    format!("the other sessions of the suite cannot be read: {error}")
}

fn limit(note: &LimitNote) -> String {
    let (what, place, advice) = match note.limit {
        Limit::LineLength => ("a line has more than 64 KiB", "line", ""),
        Limit::WindowEvents => (
            "a window has more than 1,000 events",
            "window close",
            "; use shorter windows",
        ),
        Limit::RunTime => (
            "a monitor run took more than 60 seconds",
            "window close",
            "; use shorter windows",
        ),
        Limit::RunOutput => (
            "a monitor run printed more than 4 MiB",
            "window close",
            "; use shorter windows",
        ),
        Limit::Monitor => (
            "fsl reached a limit of its own",
            "window close",
            "; use shorter windows",
        ),
        Limit::SessionLines => ("a session has more than 1,000,000 lines", "line", ""),
    };
    format!(
        "limit reached: {what} (first at {place} {}, {} in all){advice}",
        note.first, note.times
    )
}

#[cfg(test)]
#[allow(
    clippy::expect_used,
    reason = "in a test, a panic IS the failure report"
)]
mod tests {
    use agent_ix_monitoring_contracts::RESULTS_VALID;
    use ix_trace_rs::trace;
    use quoin_evidence::monitoring::{
        Contracts, DifferingKind, Limit, LimitNote, Refusal, Refused, read_result,
    };

    use super::{Failure, Notes, limit, lines};

    /// Each fact that the document has no member for has its own line, and is
    /// not said when it is not so.
    #[trace("FR-280-AC-10", "FR-280-AC-11", "FR-280-AC-34")]
    #[test]
    fn tc_1555_114_the_summary_says_what_the_document_does_not() {
        let contracts = Contracts::load().expect("the schemas compile");
        let (_, text) = RESULTS_VALID
            .iter()
            .find(|(name, _)| *name == "pass")
            .expect("a shipped result");
        let result = read_result(&contracts, text.as_bytes()).expect("a valid result");
        let plain = lines(&result, &Notes::default());
        let added = |notes: &Notes| -> Vec<String> {
            let mut lines = lines(&result, notes);
            assert_eq!(lines.drain(..plain.len()).collect::<Vec<_>>(), plain);
            lines
        };

        let broken = Notes {
            is_broken: true,
            ..Notes::default()
        };
        assert_eq!(added(&broken), ["  the input ended with a read error"]);
        let longer = Notes {
            goes_on: true,
            ..Notes::default()
        };
        let [line] = added(&longer).try_into().expect("one line");
        assert!(line.starts_with("  the file goes on after"), "{line}");
        let failed = Notes {
            failed: Some((46, Failure::Stopped)),
            ..Notes::default()
        };
        let [line] = added(&failed).try_into().expect("one line");
        assert!(line.starts_with("  window close 46: "), "{line}");

        let differing = Notes {
            differing: vec![DifferingKind {
                kind: "llm_prompt",
                window_sequence: 13,
                stated: 0,
                received: 1,
                windows: 2,
            }],
            ..Notes::default()
        };
        assert_eq!(
            added(&differing),
            ["  llm_prompt events: window close 13 states 0, received 1 (2 such windows in all)"]
        );

        // Seven refused lines: all are counted, and the first five are named.
        let mut refused = Notes::default();
        for line in 1..=7 {
            refused.refuse(Refused {
                line,
                refusal: Refusal::TooLong,
            });
        }
        let shown = added(&refused);
        assert_eq!(shown.len(), 6);
        assert_eq!(shown.first().expect("a line"), "  refused lines: 7");
        let last = shown.last().expect("a line");
        assert!(last.starts_with("    line 5: "), "{last}");
    }

    #[trace("FR-280-AC-10")]
    #[test]
    fn tc_1555_112_each_limit_is_named_with_its_place_and_advice() {
        for (reached, name, advice) in [
            (Limit::LineLength, "64 KiB (first at line 7,", false),
            (
                Limit::WindowEvents,
                "1,000 events (first at window close 7,",
                true,
            ),
            (Limit::RunTime, "60 seconds (first at window close 7,", true),
            (Limit::RunOutput, "4 MiB (first at window close 7,", true),
            (Limit::Monitor, "its own (first at window close 7,", true),
            (
                Limit::SessionLines,
                "1,000,000 lines (first at line 7,",
                false,
            ),
        ] {
            let text = limit(&LimitNote {
                limit: reached,
                times: 2,
                first: 7,
            });
            assert!(text.contains(name), "{text}");
            assert_eq!(text.ends_with("; use shorter windows"), advice, "{text}");
        }
    }
}
