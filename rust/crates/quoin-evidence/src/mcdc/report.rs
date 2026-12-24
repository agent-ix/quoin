// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! What a stored MC/DC scan says of each decision and each marked requirement.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use ix_trace_rs::implements;
use serde::Serialize;

use super::{Condition, McdcDecision, McdcEvidence, McdcFunction, TestRun};
use crate::types::SourceObject;

/// Code that a mark names a requirement or criterion on.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct MarkedCode {
    /// The id that the mark names.
    pub requirement: String,
    /// The file.
    pub path: String,
    /// The marked symbol.
    pub symbol: String,
    /// Its first line.
    pub line: u64,
    /// Its last line.
    pub end_line: u64,
}

impl MarkedCode {
    fn holds(&self, path: &str, line: u64) -> bool {
        self.path == path && (self.line..=self.end_line).contains(&line)
    }
}

/// Whether the stored scan speaks for the source as it is now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum ScanState {
    /// The suite has no MC/DC scan.
    NoRecord,
    /// Files of the scan differ now.
    OtherSourceVersion {
        /// Which.
        changed: Vec<String>,
    },
    /// Every file of the scan is as it was.
    Current,
}

/// What is known of one requirement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Status {
    /// Part of its marked code has no MC/DC data.
    MissingData,
    /// A condition is uncovered.
    Uncovered,
    /// Nothing is uncovered, and a condition is excepted.
    CoveredWithExceptions,
    /// Every condition of its marked code is covered.
    Covered,
}

impl Status {
    /// The spelling in the report.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::MissingData => "missing-data",
            Self::Uncovered => "uncovered",
            Self::CoveredWithExceptions => "covered-with-exceptions",
            Self::Covered => "covered",
        }
    }
}

/// One requirement with marked code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Requirement {
    /// Its id.
    pub id: String,
    /// What is known.
    pub status: Status,
    /// Why data is missing, one line each.
    pub missing: Vec<String>,
}

/// One decision of a current scan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ReportDecision {
    /// The requirements whose marked code holds its function.
    pub requirements: Vec<String>,
    /// The decision.
    #[serde(flatten)]
    pub decision: McdcDecision,
}

/// The report of one suite.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Report {
    /// Whether the scan speaks for the source.
    pub scan: ScanState,
    /// The test run of the scan, when there is one.
    pub test_run: Option<TestRun>,
    /// The requirements with marked code.
    pub requirements: Vec<Requirement>,
    /// The decisions of a current scan; of no other.
    pub decisions: Vec<ReportDecision>,
    /// The functions of a current scan that were not measured.
    pub not_measured: Vec<McdcFunction>,
    /// The source files that could not be read for their marks; the caller,
    /// who reads the marks, names them.
    pub not_read: Vec<String>,
}

/// Build the report. `current` holds the Git object of each file of the scan as
/// it is now; `only` limits the report to one requirement.
#[must_use]
#[implements("FR-298-AC-5", "FR-298-AC-6")]
pub fn report(
    evidence: Option<&McdcEvidence>,
    current: &BTreeMap<String, SourceObject>,
    marked: &[MarkedCode],
    only: Option<&str>,
) -> Report {
    let changed: BTreeSet<&String> = evidence
        .into_iter()
        .flat_map(|evidence| evidence.objects.iter().chain(&evidence.test_objects))
        .filter(|(path, object)| current.get(*path) != Some(*object))
        .map(|(path, _)| path)
        .collect();
    let changed: Vec<String> = changed.into_iter().cloned().collect();
    let scan = match evidence {
        None => ScanState::NoRecord,
        Some(_) if !changed.is_empty() => ScanState::OtherSourceVersion { changed },
        Some(_) => ScanState::Current,
    };
    let valid = evidence.filter(|_| scan == ScanState::Current);
    let wanted = |id: &str| only.is_none_or(|only| only == id);
    let decisions: Vec<ReportDecision> = valid
        .into_iter()
        .flat_map(|evidence| &evidence.decisions)
        .map(|decision| {
            let function = &decision.function;
            let ids: BTreeSet<&str> = marked
                .iter()
                .filter(|mark| mark.holds(&function.path, function.line))
                .map(|mark| mark.requirement.as_str())
                .collect();
            ReportDecision {
                requirements: ids.into_iter().map(str::to_owned).collect(),
                decision: decision.clone(),
            }
        })
        .collect();
    let ids: BTreeSet<&str> = marked
        .iter()
        .map(|mark| mark.requirement.as_str())
        .filter(|id| wanted(id))
        .collect();
    let mut requirements: Vec<Requirement> = ids
        .into_iter()
        .map(|id| {
            let code = marked.iter().filter(|mark| mark.requirement == id);
            requirement(id, code, valid, &decisions)
        })
        .collect();
    // A requirement that was asked for and marks no code has no data.
    if let Some(id) = only.filter(|_| requirements.is_empty()) {
        requirements.push(Requirement {
            id: id.to_owned(),
            status: Status::MissingData,
            missing: vec!["no code is marked with this id".to_owned()],
        });
    }
    let not_measured = valid
        .into_iter()
        .flat_map(|evidence| &evidence.not_measured)
        .filter(|function| {
            only.is_none_or(|only| {
                marked.iter().any(|mark| {
                    mark.requirement == only && mark.holds(&function.path, function.line)
                })
            })
        })
        .cloned()
        .collect();
    Report {
        scan,
        test_run: evidence.map(|evidence| evidence.test_run.clone()),
        requirements,
        decisions: decisions
            .into_iter()
            .filter(|it| only.is_none_or(|only| it.requirements.iter().any(|id| id == only)))
            .collect(),
        not_measured,
        not_read: Vec::new(),
    }
}

fn requirement<'a>(
    id: &str,
    code: impl Iterator<Item = &'a MarkedCode>,
    evidence: Option<&McdcEvidence>,
    decisions: &[ReportDecision],
) -> Requirement {
    let mut missing = Vec::new();
    if let Some(evidence) = evidence {
        for mark in code {
            let place = format!("{} {}", mark.path, mark.symbol);
            for function in &evidence.not_measured {
                if mark.holds(&function.path, function.line) {
                    missing.push(format!("{place}: {} was not measured", function.name));
                }
            }
            if !evidence.objects.contains_key(&mark.path) {
                missing.push(format!("{place}: the file is not in the export"));
            } else if !evidence
                .functions
                .iter()
                .any(|function| mark.holds(&function.path, function.line))
            {
                missing.push(format!("{place}: no compiled function in the marked code"));
            }
        }
    } else {
        missing.push("no MC/DC scan of this source".to_owned());
    }
    let mut own = decisions
        .iter()
        .filter(|it| it.requirements.iter().any(|it| it == id))
        .flat_map(|it| &it.decision.conditions)
        .peekable();
    if missing.is_empty() && own.peek().is_none() {
        missing.push("no decision was reported for the marked code".to_owned());
    }
    let status = if missing.is_empty() {
        let conditions: Vec<&Condition> = own.collect();
        if conditions.iter().any(|it| **it == Condition::Uncovered) {
            Status::Uncovered
        } else if conditions.iter().any(|it| **it != Condition::Covered) {
            Status::CoveredWithExceptions
        } else {
            Status::Covered
        }
    } else {
        Status::MissingData
    };
    Requirement {
        id: id.to_owned(),
        status,
        missing,
    }
}

impl Report {
    /// Whether the scan is current, each requirement is covered, and no decision
    /// has an uncovered condition.
    #[must_use]
    pub fn is_complete(&self) -> bool {
        self.scan == ScanState::Current
            && self.not_measured.is_empty()
            && self.not_read.is_empty()
            && self
                .requirements
                .iter()
                .all(|it| matches!(it.status, Status::Covered | Status::CoveredWithExceptions))
            && !self
                .decisions
                .iter()
                .any(|it| it.decision.conditions.contains(&Condition::Uncovered))
    }

    /// The report for a person.
    #[must_use]
    pub fn render(&self) -> String {
        let mut out = match &self.scan {
            ScanState::NoRecord => "MC/DC: missing, the suite has no MC/DC scan".to_owned(),
            ScanState::OtherSourceVersion { changed } => format!(
                "MC/DC: missing, the scan is of another source version; changed: {}",
                changed.join(", ")
            ),
            ScanState::Current => "MC/DC: scan of the current source".to_owned(),
        };
        if let Some(run) = &self.test_run {
            let _ = write!(out, "\ntest run {}@{}", run.suite, run.timestamp);
        }
        for requirement in &self.requirements {
            let _ = write!(
                out,
                "\nrequirement {}: {}",
                requirement.id,
                requirement.status.as_str()
            );
            for line in &requirement.missing {
                let _ = write!(out, "\n  missing: {line}");
            }
        }
        for function in &self.not_measured {
            let _ = write!(
                out,
                "\nnot measured: {}:{} {}, which llvm-cov states no count for",
                function.path, function.line, function.name
            );
        }
        for path in &self.not_read {
            let _ = write!(out, "\nnot read for marks: {path}");
        }
        for item in &self.decisions {
            let decision = &item.decision;
            let ids = if item.requirements.is_empty() {
                "no requirement".to_owned()
            } else {
                item.requirements.join(", ")
            };
            let _ = write!(
                out,
                "\ndecision {}:{}:{} in {} ({ids})",
                decision.path, decision.line, decision.column, decision.function.name
            );
            for (index, condition) in decision.conditions.iter().enumerate() {
                let state = match condition {
                    Condition::Covered => "covered".to_owned(),
                    Condition::Uncovered => "missing".to_owned(),
                    Condition::Excepted { name, reason, date } => {
                        format!("excepted by {name} on {date}: {reason}")
                    }
                };
                let _ = write!(out, "\n  condition {}: {state}", index + 1);
            }
        }
        out
    }
}
