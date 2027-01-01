// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Read exported logs. Everything that is wrong with one is named, and the rows
//! that can be read are kept.

use std::{cmp::Reverse, collections::BTreeMap};

use ix_trace_rs::implements;
use quoin_evidence::monitoring::Moment;
use serde::Serialize;
use time::OffsetDateTime;

use super::report::Reason;
use super::request::{ComparisonRequest, Session};
use super::wire::{Event, Header, Line, Row};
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
    /// The source numbers every row, and no log has these numbers.
    RowsMissing,
    /// The source numbers every row, and this row has no number.
    RowWithoutNumber,
    /// The source numbers every row, and this row has the number of another one,
    /// so the numbers cannot show whether rows are missing.
    NumberOfTwoRows,
    /// A session began here, and no row ends it.
    SessionWithoutEnd,
    /// A session ended here, and no row before it begins it.
    SessionWithoutStart,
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
            Self::RowsMissing => "rows_missing",
            Self::RowWithoutNumber => "row_without_number",
            Self::NumberOfTwoRows => "number_of_two_rows",
            Self::SessionWithoutEnd => "session_without_end",
            Self::SessionWithoutStart => "session_without_start",
        }
    }

    /// Whether the log can have lost rows, so that its coverage proves nothing.
    const fn is_damage(self) -> bool {
        match self {
            Self::NoHeader
            | Self::UnreadableLine
            | Self::NoEnd
            | Self::RowCountDiffers
            | Self::LinesAfterEnd
            | Self::NumberOfTwoRows
            | Self::RowsMissing => true,
            Self::CoverageAfterExport
            | Self::NoCoverageStated
            | Self::NoRows
            | Self::RowsOutOfOrder
            | Self::RepeatedRow
            | Self::RowWithoutNumber
            | Self::SessionWithoutEnd
            | Self::SessionWithoutStart => false,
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
    /// The numbers of the missing rows. The line is that of the row after them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub missing: Option<MissingNumbers>,
}

/// The first and the last of some numbers in a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct MissingNumbers {
    /// The first missing number.
    pub first: u64,
    /// The last missing number.
    pub last: u64,
}

/// The numbers of a source that numbers every row. Rows before the first and
/// after the last can be missing without a hole.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RowNumbers {
    /// The source.
    pub source: String,
    /// The smallest number.
    pub first: u64,
    /// The largest number.
    pub last: u64,
}

/// The number at the end of the id of a row, and what stands before it.
fn number_of(id: &str) -> Option<(&str, u64)> {
    let digits = id.bytes().rev().take_while(u8::is_ascii_digit).count();
    let (before, number) = id.split_at_checked(id.len().checked_sub(digits)?)?;
    Some((before, number.parse().ok()?))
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
    /// The log and the line in which it was read first.
    at: (usize, usize),
}

/// All logs of a request.
#[derive(Default)]
pub(super) struct Reading {
    pub logs: Vec<ReadLog>,
    pub rows: Vec<ReadRow>,
    pub problems: Vec<Problem>,
    /// Rows have numbers with holes, and the request does not say what they mean.
    pub has_unexplained_numbers: bool,
    /// The numbers of each source that numbers every row.
    pub numbers: Vec<RowNumbers>,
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
        reading.numbers(index, &source.name, source.numbers_every_row);
        for session in &source.sessions {
            reading.sessions(index, session);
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
    /// Name the numbers that no log of the source has, if it numbers every row.
    /// Only the first row of a log whose number another row has is named.
    #[implements("FR-293-AC-16", "FR-293-AC-18")]
    fn numbers(&mut self, source: usize, name: &str, numbers_every_row: bool) {
        let mut found = Vec::new();
        let mut numbers = BTreeMap::new();
        let mut twice = BTreeMap::new();
        let rows = || self.rows.iter().filter(|row| row.source == source);
        // What stands before the number is the same in most rows, as in E-17.
        let mut before = BTreeMap::<_, usize>::new();
        for (text, _) in rows().filter_map(|row| number_of(&row.row.id)) {
            *before.entry(text).or_default() += 1;
        }
        let usual = (before.iter()).max_by_key(|(text, count)| (**count, Reverse(*text)));
        let usual = usual.map(|(text, _)| *text);
        for row in rows() {
            match number_of(&row.row.id).filter(|(text, _)| Some(*text) == usual) {
                Some((_, number)) => {
                    if numbers.insert(number, row.at).is_some() {
                        twice.entry(row.at.0).or_insert(row.at);
                    }
                }
                None => found.push((row.at, LogProblem::RowWithoutNumber, None)),
            }
        }
        let has_only_numbers = found.is_empty();
        found.extend((twice.into_values()).map(|at| (at, LogProblem::NumberOfTwoRows, None)));
        for (before, (after, at)) in numbers.keys().zip(numbers.iter().skip(1)) {
            if after - before > 1 {
                let missing = MissingNumbers {
                    first: before + 1,
                    last: after - 1,
                };
                found.push((*at, LogProblem::RowsMissing, Some(missing)));
            }
        }
        if !numbers_every_row {
            self.has_unexplained_numbers |= has_only_numbers && !found.is_empty();
            return;
        }
        let ends = numbers.keys().next().zip(numbers.keys().next_back());
        self.numbers.extend(ends.map(|(first, last)| RowNumbers {
            source: name.to_owned(),
            first: *first,
            last: *last,
        }));
        for (at, problem, missing) in found {
            self.found(at, problem, missing);
        }
    }

    /// Name each session that no later row of the same actor and item ends before
    /// the next one begins, and each end without a start before it. A row whose
    /// time cannot be compared is left out.
    #[implements("FR-293-AC-17", "FR-293-AC-18")]
    fn sessions(&mut self, source: usize, session: &Session) {
        // At one time, an end comes before a start.
        let mut rows: Vec<_> = (self.rows.iter())
            .filter(|row| row.source == source && row.row.event == Event::Executed)
            .filter_map(|row| {
                let action = row.row.action.as_deref()?;
                let begins = action == session.start;
                let of = (row.row.actor.as_deref()?, row.row.item.as_deref()?);
                (begins || action == session.end).then_some((of, row.time.ok()?, begins, row.at))
            })
            .collect();
        rows.sort_unstable();
        let mut found = Vec::new();
        let mut open = None;
        let mut rows = rows.into_iter().peekable();
        while let Some((of, _, begins, at)) = rows.next() {
            let ends = rows
                .peek()
                .is_some_and(|(next, _, begins, _)| *next == of && !begins);
            if begins && !ends {
                found.push((at, LogProblem::SessionWithoutEnd));
            } else if !begins && open != Some(of) {
                found.push((at, LogProblem::SessionWithoutStart));
            }
            open = begins.then_some(of);
        }
        for (at, problem) in found {
            self.found(at, problem, None);
        }
    }

    fn found(
        &mut self,
        (log, line): (usize, usize),
        problem: LogProblem,
        missing: Option<MissingNumbers>,
    ) {
        if let Some(log) = self.logs.get_mut(log) {
            log.is_damaged |= problem.is_damage();
            self.problems.push(Problem {
                log: log.name.clone(),
                line: Some(line),
                problem,
                missing,
            });
        }
    }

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
                    missing: None,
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
            at: (self.logs.len(), number),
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
