// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `fsl monitor`, run once on each window.

use std::path::Path;
use std::process::Command;
use std::time::Duration;

use ix_trace_rs::implements;
use quoin_evidence::adapters::{MonitorCategory, is_canonical_semver, read_window_summary};
use quoin_evidence::monitoring::{Judgement, Limit, Window};

use super::process::{self, Bounds, Ended};
use super::rule::RuleFiles;
use super::signals::Signals;

const RUN: Bounds = Bounds {
    time: Duration::from_secs(60),
    output: 4 * 1024 * 1024,
};
const VERSION: Bounds = Bounds {
    time: Duration::from_secs(10),
    output: 64 * 1024,
};

/// Why a run gave no verdict. The list is closed, because the output of `fsl`
/// can hold an event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Failure {
    NotStarted,
    Signal,
    Stopped,
    Summary,
    Status,
    Category,
    Refused,
}

impl std::fmt::Display for Failure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::NotStarted => "the monitor did not start",
            Self::Signal => "the monitor ended by a signal",
            Self::Stopped => "a second signal stopped the monitoring",
            Self::Summary => "the monitor gave no single valid summary of the whole window",
            Self::Status => "the exit status of the monitor does not fit its summary",
            Self::Category => "the monitor refused or does not support the request",
            Self::Refused => "the monitor refused a line of the window",
        })
    }
}

/// What one run says about its window of `lines` log lines.
#[implements("FR-280-AC-14", "FR-292-AC-14")]
fn verdict(ended: Ended, clause: &str, lines: usize) -> Result<Judgement, Failure> {
    let (status, output) = match ended {
        Ended::Exited { status, output } => (status.ok_or(Failure::Signal)?, output),
        Ended::TimeLimit => return Ok(Judgement::Undecided(Some(Limit::RunTime))),
        Ended::OutputLimit => return Ok(Judgement::Undecided(Some(Limit::RunOutput))),
        Ended::Cancelled => return Err(Failure::Stopped),
        Ended::NotStarted => return Err(Failure::NotStarted),
    };
    let summary = std::str::from_utf8(&output)
        .ok()
        .and_then(|output| read_window_summary(output, lines).ok())
        .ok_or(Failure::Summary)?;
    let [judged] = summary.clauses.as_slice() else {
        return Err(Failure::Summary);
    };
    if judged.name != clause {
        return Err(Failure::Summary);
    }
    if judged.category.exit_status() != status {
        return Err(Failure::Status);
    }
    // The exit status does not show a refused line. A violation beside one stays.
    if summary.has_refused {
        return match judged.category {
            MonitorCategory::Violation => Ok(Judgement::ViolatedBesideRefusal {
                position: judged.position,
            }),
            _ => Err(Failure::Refused),
        };
    }
    match judged.category {
        MonitorCategory::Success => Ok(Judgement::Holds),
        MonitorCategory::Violation => Ok(Judgement::Violated {
            position: judged.position,
        }),
        MonitorCategory::Incomplete => Ok(Judgement::Undecided(Some(Limit::Monitor))),
        MonitorCategory::Pending
        | MonitorCategory::Inconclusive
        | MonitorCategory::Indeterminate
        | MonitorCategory::Undefined => Ok(Judgement::Undecided(None)),
        MonitorCategory::Refusal | MonitorCategory::Unsupported | MonitorCategory::Other => {
            Err(Failure::Category)
        }
    }
}

/// Runs the monitor, and remembers the first run that failed.
pub(super) struct Monitor<'a> {
    fsl: &'a Path,
    files: &'a RuleFiles,
    pub(super) signals: Signals,
    /// The number of the window close and why.
    pub(super) failed: Option<(u64, Failure)>,
}

impl<'a> Monitor<'a> {
    pub(super) const fn new(fsl: &'a Path, files: &'a RuleFiles, signals: Signals) -> Self {
        Self {
            fsl,
            files,
            signals,
            failed: None,
        }
    }

    /// Judge one window.
    #[implements("FR-280-AC-7", "FR-280-AC-12")]
    pub(super) fn judge(&mut self, window: &Window<'_>) -> Judgement {
        let ended = if self.signals.stops_monitor() {
            Ended::Cancelled
        } else {
            let mut command = Command::new(self.fsl);
            command
                .arg("monitor")
                .arg(&self.files.request)
                .args(["--format", "json"]);
            let signals = &mut self.signals;
            process::run(command, window.log().into_bytes(), RUN, &mut || {
                signals.stops_monitor()
            })
        };
        // Before the verdict is used: it may be one of another rule.
        if !self.files.are_unchanged() {
            return Judgement::RuleChanged;
        }
        let judgement =
            verdict(ended, &self.files.rule.clause, window.log_lines()).unwrap_or_else(|failure| {
                self.failed.get_or_insert((window.sequence(), failure));
                Judgement::Failed
            });
        if matches!(judgement, Judgement::ViolatedBesideRefusal { .. }) {
            self.failed
                .get_or_insert((window.sequence(), Failure::Refused));
        }
        judgement
    }
}

/// The version that `fsl` prints: three numbers with points between them.
#[implements("FR-280-AC-13")]
pub(super) fn version(fsl: &Path) -> Result<String, String> {
    let shown = fsl.display();
    let mut command = Command::new(fsl);
    command.arg("--version");
    let Ended::Exited {
        status: Some(0),
        output,
    } = process::run(command, Vec::new(), VERSION, &mut || false)
    else {
        return Err(format!("{shown} --version did not succeed"));
    };
    let version = std::str::from_utf8(&output)
        .ok()
        .and_then(|output| output.lines().next())
        .unwrap_or_default();
    if !is_canonical_semver(version) || version.contains(['-', '+']) {
        return Err(format!(
            "{shown} --version gives no version of three numbers, such as 0.3.1; a session names a released fsl"
        ));
    }
    Ok(version.to_owned())
}

#[cfg(test)]
#[allow(clippy::expect_used, reason = "test assertions may panic")]
mod tests {
    use ix_trace_rs::trace;
    use quoin_evidence::monitoring::{Judgement, Limit};
    use serde_json::{Value, json};

    use super::super::process::Ended;
    use super::{Failure, verdict};

    fn clause(name: &str, category: &str) -> Value {
        json!({
            "clause": name, "category": category, "basis": "closed-scope", "settled": false,
            "disposition": { "stage": "evaluate", "category": category },
            "settlement": { "trigger": "finish", "step": "2" },
        })
    }

    fn summary(category: &str) -> Value {
        json!({
            "format": "filament.monitor-summary/1",
            "clauses": [clause("Audited", category)],
            "records": 3,
            "refused": 0,
        })
    }

    fn exited(status: i32, output: &str) -> Ended {
        Ended::Exited {
            status: Some(status),
            output: output.as_bytes().to_vec(),
        }
    }

    fn judged(status: i32, summary: &Value) -> Result<Judgement, Failure> {
        verdict(exited(status, &format!("{summary}\n")), "Audited", 3)
    }

    #[trace("FR-280-AC-14")]
    #[test]
    fn tc_1555_109_each_category_gives_its_verdict() {
        let undecided = Ok(Judgement::Undecided(None));
        for (category, status, expected) in [
            ("success", 0, Ok(Judgement::Holds)),
            ("violation", 10, Ok(Judgement::Violated { position: None })),
            ("pending", 0, undecided),
            ("undefined", 10, undecided),
            ("indeterminate", 11, undecided),
            ("inconclusive", 22, undecided),
            (
                "incomplete",
                22,
                Ok(Judgement::Undecided(Some(Limit::Monitor))),
            ),
            ("refusal", 20, Err(Failure::Category)),
            ("unsupported", 21, Err(Failure::Category)),
            ("something-new", 30, Err(Failure::Category)),
        ] {
            assert_eq!(judged(status, &summary(category)), expected, "{category}");
            let other = if status == 0 { 10 } else { 0 };
            let failed = Err(Failure::Status);
            assert_eq!(judged(other, &summary(category)), failed, "{category}");
        }
    }

    #[trace("FR-280-AC-5", "FR-280-AC-14")]
    #[test]
    fn tc_1555_110_a_violation_keeps_the_position_the_monitor_names() {
        let mut named = summary("violation");
        let judged_clause = named
            .pointer_mut("/clauses/0")
            .and_then(Value::as_object_mut)
            .expect("a clause");
        judged_clause.insert("settled".to_owned(), json!(true));
        judged_clause.insert(
            "settlement".to_owned(),
            json!({
                "trigger": "decided", "step": "1", "basis": "open-scope",
                "horizon": "now", "position": "1",
            }),
        );
        let expected = Judgement::Violated { position: Some(1) };
        assert_eq!(judged(10, &named), Ok(expected));
    }

    #[trace("FR-280-AC-14")]
    #[test]
    fn tc_1555_111_a_run_without_one_whole_summary_is_a_failure() {
        let good = summary("success");
        assert_eq!(judged(0, &good), Ok(Judgement::Holds));
        let changed = |member: &str, value: Value| {
            let mut summary = good.clone();
            let members = summary.as_object_mut().expect("an object");
            members.insert(member.to_owned(), value);
            summary
        };
        let holds = |name| clause(name, "success");
        for broken in [
            changed("records", json!(2)),
            changed("clauses", json!([])),
            changed("clauses", json!([holds("Other")])),
            changed("clauses", json!([holds("Audited"), holds("Other")])),
        ] {
            assert_eq!(judged(0, &broken), Err(Failure::Summary), "{broken}");
        }
        let refused = changed("refused", json!(1));
        assert_eq!(judged(0, &refused), Err(Failure::Refused));
        let mut violation = summary("violation");
        let members = violation.as_object_mut().expect("an object");
        members.insert("refused".to_owned(), json!(1));
        let beside = Ok(Judgement::ViolatedBesideRefusal { position: None });
        assert_eq!(judged(10, &violation), beside);
        let twice = format!("{good}\n{good}\n");
        for output in [twice.as_str(), "", "a person\n"] {
            let read = verdict(exited(0, output), "Audited", 3);
            assert_eq!(read, Err(Failure::Summary), "{output}");
        }
        let killed = Ended::Exited {
            status: None,
            output: Vec::new(),
        };
        for (ended, expected) in [
            (killed, Err(Failure::Signal)),
            (Ended::NotStarted, Err(Failure::NotStarted)),
            (Ended::Cancelled, Err(Failure::Stopped)),
            (
                Ended::TimeLimit,
                Ok(Judgement::Undecided(Some(Limit::RunTime))),
            ),
            (
                Ended::OutputLimit,
                Ok(Judgement::Undecided(Some(Limit::RunOutput))),
            ),
        ] {
            assert_eq!(verdict(ended, "Audited", 3), expected);
        }
    }

    /// What `fsl` 0.3.1 printed for a window with a reading that lacks a value of
    /// the rule and a reading that breaks it, with exit status 10.
    #[trace("FR-292-AC-14")]
    #[test]
    fn tc_2815_015_a_violation_beside_a_refused_reading_is_read_from_fsl() {
        let output = include_str!("testdata/refused-and-violation.jsonl");
        let read = verdict(exited(10, output), "AlarmWhenWarm", 3);
        assert_eq!(
            read,
            Ok(Judgement::ViolatedBesideRefusal { position: Some(1) })
        );
    }
}
