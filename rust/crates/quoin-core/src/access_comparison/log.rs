// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Read exported logs. Everything that is wrong with one is named, and the rows
//! that can be read are kept.

use std::collections::BTreeMap;

use ix_trace_rs::implements;
use quoin_evidence::monitoring::Moment;
use serde::Serialize;
use time::OffsetDateTime;

use super::report::Reason;
use super::request::ComparisonRequest;
use super::wire::{Header, Line, Row};
use super::{ComparisonError, MAX_LINES};

/// What is wrong with a log.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LogProblem {
    /// The first line is no readable `log` line.
    NoHeader,
    /// A line is no line of the format, or a second `log` line.
    UnreadableLine,
    /// The log has no `end` line.
    NoEnd,
    /// The `end` line states another number of rows.
    RowCountDiffers,
    /// The log continues after its `end` line.
    LinesAfterEnd,
    /// The stated coverage reaches beyond the export.
    CoverageAfterExport,
    /// The log says nothing about its coverage.
    NoCoverageStated,
    /// The log has no rows.
    NoRows,
    /// A row has an earlier time than the row before it.
    RowsOutOfOrder,
    /// The same row was read before.
    RepeatedRow,
}

impl LogProblem {
    /// The spelling in a report.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NoHeader => "no_header",
            Self::UnreadableLine => "unreadable_line",
            Self::NoEnd => "no_end",
            Self::RowCountDiffers => "row_count_differs",
            Self::LinesAfterEnd => "lines_after_end",
            Self::CoverageAfterExport => "coverage_after_export",
            Self::NoCoverageStated => "no_coverage_stated",
            Self::NoRows => "no_rows",
            Self::RowsOutOfOrder => "rows_out_of_order",
            Self::RepeatedRow => "repeated_row",
        }
    }

    /// Whether the log can have lost rows, so that its coverage proves nothing.
    const fn is_damage(self) -> bool {
        match self {
            Self::NoHeader
            | Self::UnreadableLine
            | Self::NoEnd
            | Self::RowCountDiffers
            | Self::LinesAfterEnd => true,
            Self::CoverageAfterExport
            | Self::NoCoverageStated
            | Self::NoRows
            | Self::RowsOutOfOrder
            | Self::RepeatedRow => false,
        }
    }
}

/// A problem and where it is. It repeats nothing of the line.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Problem {
    /// The log as the request names it.
    pub log: String,
    /// The line, counted from 1.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
    /// What is wrong.
    pub problem: LogProblem,
}

/// A log after reading.
pub(super) struct ReadLog {
    pub source: usize,
    pub name: String,
    pub header: Option<Header>,
    pub rows: usize,
    pub is_damaged: bool,
}

/// A row, the source that states it and its time.
pub(super) struct ReadRow {
    pub source: usize,
    pub row: Row,
    pub time: Result<OffsetDateTime, Reason>,
    /// Another row of the source has the same id and says something else.
    pub is_contradicted: bool,
}

/// All logs of a request.
#[derive(Default)]
pub(super) struct Reading {
    pub logs: Vec<ReadLog>,
    pub rows: Vec<ReadRow>,
    pub problems: Vec<Problem>,
    lines: usize,
    known: BTreeMap<(usize, String), Vec<usize>>,
}

/// Read every log of a request. `logs` holds the content of the files in the
/// order of the request.
pub(super) fn read(
    request: &ComparisonRequest,
    logs: &[Vec<Vec<u8>>],
) -> Result<Reading, ComparisonError> {
    let is_same_shape = request.sources.len() == logs.len()
        && (request.sources.iter().zip(logs)).all(|(source, logs)| source.logs.len() == logs.len());
    if !is_same_shape {
        return Err(ComparisonError::Refused(
            "the supplied logs are not those of the request".to_owned(),
        ));
    }
    let mut reading = Reading::default();
    for (index, (source, contents)) in request.sources.iter().zip(logs).enumerate() {
        for (path, content) in source.logs.iter().zip(contents) {
            let name = path.display().to_string();
            reading.log(index, &source.name, name, content)?;
        }
    }
    reading.problems.sort_unstable();
    Ok(reading)
}

/// The progress through one log.
#[derive(Default)]
struct Progress {
    header: Option<Header>,
    /// The lines between the first and the `end` line.
    between: u64,
    rows: usize,
    end: Option<u64>,
    latest: Option<OffsetDateTime>,
    problems: Vec<(Option<usize>, LogProblem)>,
}

impl Reading {
    #[implements("FR-293-AC-10", "FR-293-AC-11")]
    fn log(
        &mut self,
        source: usize,
        expected: &str,
        name: String,
        content: &[u8],
    ) -> Result<(), ComparisonError> {
        let mut progress = Progress::default();
        let body = content.strip_suffix(b"\n").unwrap_or(content);
        let lines = body
            .split(|byte| *byte == b'\n')
            .filter(|_| !content.is_empty());
        for (line, number) in lines.zip(1_usize..) {
            self.lines += 1;
            if self.lines > MAX_LINES {
                return Err(ComparisonError::Refused(format!(
                    "the logs have more than {MAX_LINES} lines"
                )));
            }
            self.line(source, number, line, &mut progress);
        }
        if let Some(header) = &progress.header
            && header.source != expected
        {
            return Err(ComparisonError::Refused(format!(
                "{name} is a log of another source than {expected}"
            )));
        }
        progress.finish();
        let is_damaged = (progress.problems.iter()).any(|(_, problem)| problem.is_damage());
        self.problems.extend(
            progress
                .problems
                .into_iter()
                .map(|(line, problem)| Problem {
                    log: name.clone(),
                    line,
                    problem,
                }),
        );
        self.logs.push(ReadLog {
            source,
            name,
            header: progress.header,
            rows: progress.rows,
            is_damaged,
        });
        Ok(())
    }

    fn line(&mut self, source: usize, number: usize, bytes: &[u8], progress: &mut Progress) {
        let line = Line::read(bytes);
        if number == 1 {
            if let Some(Line::Log(header)) = line {
                progress.header = Some(header);
                return;
            }
            progress.problems.push((Some(1), LogProblem::NoHeader));
        } else if progress.end.is_some() {
            progress
                .problems
                .push((Some(number), LogProblem::LinesAfterEnd));
        }
        match line {
            Some(Line::End(end)) => {
                progress.end.get_or_insert(end.rows);
                return;
            }
            Some(Line::Row(row)) => {
                progress.rows += 1;
                self.row(source, number, row, progress);
            }
            Some(Line::Log(_)) | None if number > 1 => progress
                .problems
                .push((Some(number), LogProblem::UnreadableLine)),
            Some(Line::Log(_)) | None => return,
        }
        if progress.end.is_none() {
            progress.between += 1;
        }
    }

    /// Keep a row unless the same one is there.
    #[implements("FR-293-AC-5", "FR-293-AC-11")]
    fn row(&mut self, source: usize, number: usize, row: Row, progress: &mut Progress) {
        let mut time = instant(row.time.as_deref());
        if let Ok(at) = time {
            if progress.latest.is_some_and(|latest| at < latest) {
                progress
                    .problems
                    .push((Some(number), LogProblem::RowsOutOfOrder));
            }
            progress.latest = Some(at);
            let exported = progress.header.as_ref().map(|header| &header.exported_at);
            if exported.is_some_and(|exported| at > exported.instant()) {
                time = Err(Reason::TimeAfterExport);
            }
        }
        let known = self.known.entry((source, row.id.clone())).or_default();
        for index in &*known {
            let Some(other) = self.rows.get_mut(*index) else {
                continue;
            };
            if other.row == row {
                // A time that one export contradicts stays contradicted.
                if time == Err(Reason::TimeAfterExport) {
                    other.time = time;
                }
                progress
                    .problems
                    .push((Some(number), LogProblem::RepeatedRow));
                return;
            }
            other.is_contradicted = true;
        }
        let is_contradicted = !known.is_empty();
        known.push(self.rows.len());
        self.rows.push(ReadRow {
            source,
            row,
            time,
            is_contradicted,
        });
    }
}

impl Progress {
    fn finish(&mut self) {
        let mut add = |found: bool, problem| {
            if found {
                self.problems.push((None, problem));
            }
        };
        add(self.end.is_none(), LogProblem::NoEnd);
        add(
            self.end.is_some_and(|rows| rows != self.between),
            LogProblem::RowCountDiffers,
        );
        add(self.rows == 0, LogProblem::NoRows);
        let Some(header) = &self.header else {
            return;
        };
        let stated: Vec<_> = (header.coverage.iter())
            .flat_map(|stated| stated.complete.iter().chain(&stated.partial))
            .collect();
        add(stated.is_empty(), LogProblem::NoCoverageStated);
        add(
            stated.iter().any(|period| period.end > header.exported_at),
            LogProblem::CoverageAfterExport,
        );
    }
}

/// The instant that a row states, or why it states none.
#[implements("FR-293-AC-5")]
fn instant(text: Option<&str>) -> Result<OffsetDateTime, Reason> {
    let text = text.ok_or(Reason::TimeNotStated)?;
    if let Some(moment) = Moment::parse(text) {
        return Ok(moment.instant());
    }
    let is_local = Moment::parse(&format!("{text}Z")).is_some();
    Err(if is_local {
        Reason::TimeWithoutZone
    } else {
        Reason::TimeUnreadable
    })
}
