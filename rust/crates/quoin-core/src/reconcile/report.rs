// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The report of one stage and its verdict (FR-301).

use std::fmt::Write as _;

use ix_trace_rs::implements;
use serde::Serialize;

use super::data::DataSummary;
use super::mask::Mask;
use super::matrix::MatrixSummary;
use super::{Difference, Explanation, Unused, explain};
use crate::error::{CoreError, CoreErrorCode};

/// The counts of one mode.
#[derive(Debug, Serialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum Summary {
    /// FR-301.
    Data(DataSummary),
    /// FR-302.
    Replay {
        /// Cases run.
        cases: usize,
        /// Cases whose recorded outputs have no standard error.
        stderr_not_compared: usize,
        /// The program under test.
        new: Ran,
        /// The old program, when it was run.
        #[serde(skip_serializing_if = "Option::is_none")]
        old: Option<Ran>,
        /// The time limit of one run.
        timeout_seconds: u64,
        /// Whether standard output was compared as JSON values.
        json_stdout: bool,
        /// The masks the outputs were compared under.
        masks: Vec<Mask>,
        /// What of the working directory is not compared.
        not_compared: &'static str,
    },
    /// FR-303.
    Matrix(MatrixSummary),
}

/// A program as a replay started it.
#[derive(Debug, Serialize)]
pub struct Ran {
    /// As the request names it.
    pub program: String,
    /// Its leading arguments.
    pub args: Vec<String>,
    /// The SHA-256 of the program file.
    pub sha256: String,
}

impl Ran {
    fn line(&self) -> String {
        format!(
            "{} {} {}",
            cell(&self.program),
            cell(&self.args.join(" ")),
            self.sha256
        )
    }
}

/// One input file.
#[derive(Debug, Serialize)]
pub struct Input {
    /// As the request names it.
    pub path: String,
    /// The SHA-256 of its bytes.
    pub sha256: String,
    /// Its size.
    pub bytes: usize,
}

/// The result of one stage.
#[derive(Debug, Serialize)]
pub struct Report {
    /// The stage.
    pub stage: String,
    /// `pass` or `fail`.
    pub verdict: &'static str,
    /// The differences without an explanation.
    pub unexplained: usize,
    /// The counts of the mode.
    pub summary: Summary,
    /// What was read.
    pub inputs: Vec<Input>,
    /// Every difference.
    pub differences: Vec<Difference>,
    /// Explanations that covered nothing.
    pub unused_explanations: Vec<Unused>,
}

fn reasons(dropped: &std::collections::BTreeMap<String, String>) -> String {
    let each: Vec<String> = dropped
        .iter()
        .map(|(field, reason)| format!("{field} ({reason})"))
        .collect();
    each.join(", ")
}

fn cell(text: &str) -> String {
    text.replace('|', "\\|").replace(['\r', '\n'], " ")
}

impl Report {
    /// Judge the differences of one stage against the recorded explanations.
    #[implements("FR-301-AC-1", "FR-301-AC-2")]
    #[must_use]
    pub fn new(
        stage: String,
        summary: Summary,
        inputs: Vec<Input>,
        mut differences: Vec<Difference>,
        explanations: &[Explanation],
    ) -> Self {
        differences.sort_by(|a, b| {
            (a.kind, &a.source, &a.key, &a.field, &a.id)
                .cmp(&(b.kind, &b.source, &b.key, &b.field, &b.id))
        });
        differences.dedup_by(|a, b| a.id == b.id);
        let unused_explanations = explain(&mut differences, explanations);
        let unexplained = differences
            .iter()
            .filter(|difference| difference.explanation.is_none())
            .count();
        Self {
            stage,
            verdict: if unexplained == 0 { "pass" } else { "fail" },
            unexplained,
            summary,
            inputs,
            differences,
            unused_explanations,
        }
    }

    /// Why the stage fails, when it does.
    #[must_use]
    pub fn qualification(&self) -> Option<CoreError> {
        (self.unexplained > 0).then(|| {
            CoreError::new(
                CoreErrorCode::Rejected,
                format!(
                    "stage `{}` fails: {} differences have no recorded explanation",
                    self.stage, self.unexplained
                ),
            )
        })
    }

    /// The report as markdown.
    #[must_use]
    pub fn to_markdown(&self) -> String {
        let mut out = format!(
            "# Reconciliation of stage {}\n\nVerdict: {} ({} differences, {} unexplained)\n",
            self.stage,
            self.verdict,
            self.differences.len(),
            self.unexplained
        );
        self.summary_markdown(&mut out);
        out.push_str("\n## Inputs\n\n");
        for input in &self.inputs {
            let _ = writeln!(
                out,
                "- {} ({} bytes) {}",
                input.path, input.bytes, input.sha256
            );
        }
        self.differences_markdown(&mut out);
        out
    }

    fn summary_markdown(&self, out: &mut String) {
        match &self.summary {
            Summary::Data(data) => {
                out.push_str(
                    "\n| Source | Records | Matched | Lost | Unmapped | Mapped fields | Dropped fields | Unmapped fields |\n|---|---|---|---|---|---|---|---|\n",
                );
                for source in &data.sources {
                    let _ = writeln!(
                        out,
                        "| {} | {} | {} | {} | {} | {} | {} | {} |",
                        cell(&source.name),
                        source.records,
                        source.matched,
                        source.lost,
                        source.unmapped,
                        cell(&source.mapped_fields.join(", ")),
                        cell(&reasons(&source.dropped_fields)),
                        cell(&source.unmapped_fields.join(", ")),
                    );
                }
                let _ = write!(
                    out,
                    "\nTarget records: {}, added: {}, changed pairs: {}\nMapped source digest: {}\nTarget digest: {}\n",
                    data.target_records,
                    data.added,
                    data.changed_records,
                    data.mapped_digest,
                    data.target_digest
                );
                if !data.target_dropped.is_empty() {
                    let _ = writeln!(
                        out,
                        "Target fields left out: {}",
                        cell(&reasons(&data.target_dropped))
                    );
                }
            }
            Summary::Replay {
                cases,
                stderr_not_compared,
                new,
                old,
                timeout_seconds,
                json_stdout,
                masks,
                not_compared,
            } => {
                let _ = write!(
                    out,
                    "\nCases run: {cases}, standard error not compared: {stderr_not_compared}\nTime limit: {timeout_seconds} seconds, standard output as JSON: {json_stdout}\nNew program: {}\n",
                    new.line()
                );
                if let Some(old) = old {
                    let _ = writeln!(out, "Old program: {}", old.line());
                }
                if masks.is_empty() {
                    out.push_str("Masks: none\n");
                }
                for mask in masks {
                    let _ = writeln!(out, "Mask: {}", cell(&mask.line()));
                }
                let _ = writeln!(out, "Not compared: {not_compared}");
            }
            Summary::Matrix(matrix) => {
                let _ = write!(
                    out,
                    "\nTraced in the old matrix: {} requirements in code, {} criteria in tests\nTraced in the new matrix: {} requirements in code, {} criteria in tests\n",
                    matrix.old.code, matrix.old.tests, matrix.new.code, matrix.new.tests
                );
            }
        }
    }

    fn differences_markdown(&self, out: &mut String) {
        if !self.differences.is_empty() {
            out.push_str(
                "\n## Differences\n\n| Kind | Source | Key | Field | Old | New | Explanation | Id |\n|---|---|---|---|---|---|---|---|\n",
            );
            for difference in &self.differences {
                let text = |value: &Option<String>| cell(value.as_deref().unwrap_or("-"));
                let explanation = difference.explanation.as_ref().map_or_else(
                    || "**unexplained**".to_owned(),
                    |recorded| cell(&format!("{} ({})", recorded.reason, recorded.recorded_by)),
                );
                let _ = writeln!(
                    out,
                    "| {} | {} | {} | {} | {} | {} | {explanation} | {} |",
                    difference.kind.as_str(),
                    text(&difference.source),
                    text(&difference.key),
                    text(&difference.field),
                    text(&difference.old),
                    text(&difference.new),
                    difference.id,
                );
            }
        }
        if !self.unused_explanations.is_empty() {
            out.push_str("\n## Explanations that cover nothing\n\n");
            for unused in &self.unused_explanations {
                let expected = unused
                    .expected
                    .map_or_else(String::new, |count| format!(", states {count}"));
                let _ = writeln!(
                    out,
                    "- {}: matches {}{expected}{}: {}",
                    unused.selector,
                    unused.found,
                    unused
                        .covers
                        .as_ref()
                        .map_or_else(String::new, |covers| format!(", covers {covers}")),
                    unused.reason
                );
            }
        }
    }
}
