// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The JSON that `llvm-cov export` writes (formats 2 and 3), read for MC/DC.

use std::collections::BTreeSet;

use ix_trace_rs::implements;
use serde::Deserialize;
use serde_json::Value;

use super::MCDC_ADAPTER;
use crate::error::EvidenceError;

/// The region kind of an MC/DC decision.
const DECISION_KIND: u64 = 5;
/// The region kind of a branch that an MC/DC record holds.
const MCDC_BRANCH_KIND: u64 = 6;
/// The region kind of a branch that no MC/DC record holds.
const PLAIN_BRANCH_KIND: u64 = 4;

#[derive(Deserialize)]
struct Document {
    #[serde(rename = "type")]
    kind: String,
    version: String,
    data: Vec<Data>,
}

#[derive(Deserialize)]
struct Data {
    files: Vec<File>,
    #[serde(default)]
    functions: Vec<Function>,
    totals: Summary,
}

#[derive(Deserialize)]
struct File {
    filename: String,
    #[serde(default)]
    mcdc_records: Vec<Vec<Value>>,
    summary: Summary,
}

#[derive(Deserialize)]
struct Summary {
    mcdc: Option<Count>,
}

#[derive(Deserialize)]
struct Count {
    count: u64,
}

#[derive(Deserialize)]
struct Function {
    name: String,
    filenames: Vec<String>,
    regions: Vec<Vec<Value>>,
    #[serde(default)]
    mcdc_records: Vec<Vec<Value>>,
    #[serde(default)]
    branches: Vec<Vec<Value>>,
}

/// A function of the export, under the file names that llvm-cov wrote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportFunction {
    /// Its name.
    pub name: String,
    /// The file of its body.
    pub file: String,
    /// The first line of the body.
    pub line: u64,
    /// The last line of the body.
    pub end_line: u64,
}

/// A decision of the export.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportDecision {
    /// The index of its function in [`Export::functions`].
    pub function: usize,
    /// The file where it is written.
    pub file: String,
    /// Its first line.
    pub line: u64,
    /// Its first column.
    pub column: u64,
    /// For each condition, whether it is covered.
    pub conditions: Vec<bool>,
}

/// One branch of a function: where its condition is written and how often it was
/// true and false.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Branch {
    /// The index of its function in [`Export::functions`].
    pub function: usize,
    /// Which of the files of its function holds it; each macro expansion has one.
    pub file_id: u64,
    /// That file.
    pub file: String,
    /// First line and column.
    pub start: (u64, u64),
    /// Line and column after the last.
    pub end: (u64, u64),
    /// Whether it was both true and false.
    pub is_both: bool,
    /// Whether no MC/DC record holds it.
    pub is_plain: bool,
}

/// What Quoin reads from an export.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Export {
    /// Each function.
    pub functions: Vec<ExportFunction>,
    /// Each decision that llvm-cov measured, in each function that has it.
    pub decisions: Vec<ExportDecision>,
    /// Each branch of each function.
    pub branches: Vec<Branch>,
    /// Each file of the export.
    pub files: BTreeSet<String>,
}

fn refused(message: impl Into<String>) -> EvidenceError {
    EvidenceError::adapter(MCDC_ADAPTER, message.into())
}

fn number(row: &[Value], at: usize) -> Result<u64, EvidenceError> {
    row.get(at)
        .and_then(Value::as_u64)
        .ok_or_else(|| refused(format!("a region has no number at position {at}")))
}

fn name_at<'a>(names: &'a [String], row: &[Value], at: usize) -> Result<&'a str, EvidenceError> {
    let index = usize::try_from(number(row, at)?).ok();
    index
        .and_then(|index| names.get(index))
        .map(String::as_str)
        .ok_or_else(|| refused("a region names a file that its function does not list"))
}

/// One MC/DC record.
struct Record {
    /// Where the file id stands; format 2 states none.
    file_at: Option<usize>,
    conditions: Vec<bool>,
}

/// Format 3 writes `[line, column, end line, end column, ..., file id, expanded
/// file id, kind, [conditions]]`; format 2 writes `[line, column, end line, end
/// column, expanded file id, kind, [conditions]]`.
fn record(row: &[Value]) -> Result<Record, EvidenceError> {
    let unreadable = || refused("an MC/DC record is not of a known form");
    let length = row.len();
    if length < 7 || number(row, length - 2)? != DECISION_KIND {
        return Err(unreadable());
    }
    let conditions = row
        .last()
        .and_then(Value::as_array)
        .ok_or_else(unreadable)?;
    let conditions = conditions
        .iter()
        .map(Value::as_bool)
        .collect::<Option<Vec<_>>>()
        .filter(|conditions| !conditions.is_empty())
        .ok_or_else(unreadable)?;
    let file_at = match length {
        7 => None,
        8 | 9 => return Err(unreadable()),
        _ => Some(length - 4),
    };
    Ok(Record {
        file_at,
        conditions,
    })
}

/// `[line, column, end line, end column, true count, false count, file id,
/// expanded file id, kind]`.
fn branch(
    row: &[Value],
    function: usize,
    names: &[String],
) -> Result<Option<Branch>, EvidenceError> {
    let kind = number(row, 8)?;
    if !matches!(kind, PLAIN_BRANCH_KIND | MCDC_BRANCH_KIND) {
        return Ok(None);
    }
    Ok(Some(Branch {
        function,
        file_id: number(row, 6)?,
        file: name_at(names, row, 6)?.to_owned(),
        start: (number(row, 0)?, number(row, 1)?),
        end: (number(row, 2)?, number(row, 3)?),
        is_both: number(row, 4)? > 0 && number(row, 5)? > 0,
        is_plain: kind == PLAIN_BRANCH_KIND,
    }))
}

/// The file of a record that states none: that of the conditions written within
/// it.
fn file_within<'a>(branches: &'a [Branch], row: &[Value]) -> Result<&'a str, EvidenceError> {
    let start = (number(row, 0)?, number(row, 1)?);
    let end = (number(row, 2)?, number(row, 3)?);
    let mut files: BTreeSet<&str> = branches
        .iter()
        .filter(|it| !it.is_plain && it.start >= start && it.end <= end)
        .map(|it| it.file.as_str())
        .collect();
    files
        .pop_first()
        .filter(|_| files.is_empty())
        .ok_or_else(|| refused("the file of an MC/DC record cannot be told from its branches"))
}

fn conditions_in(records: &[Vec<Value>]) -> Result<u64, EvidenceError> {
    records.iter().try_fold(0, |total: u64, row| {
        Ok(total.saturating_add(record(row)?.conditions.len() as u64))
    })
}

fn counted(summary: &Summary) -> u64 {
    summary.mcdc.as_ref().map_or(0, |mcdc| mcdc.count)
}

/// Read one export.
///
/// # Errors
///
/// [`EvidenceError::Adapter`] when the text is no llvm-cov export of a known
/// version, holds no MC/DC record, or counts more conditions than its records.
#[implements("FR-298-AC-1", "FR-298-AC-2")]
pub fn parse_export(text: &str) -> Result<Export, EvidenceError> {
    let document: Document = serde_json::from_str(text)
        .map_err(|error| refused(format!("not an llvm-cov JSON export: {error}")))?;
    let major = document.version.split('.').next();
    if document.kind != "llvm.coverage.json.export" || !matches!(major, Some("2" | "3")) {
        return Err(refused(format!(
            "not an llvm-cov JSON export of format 2 or 3: type {:?}, version {:?}",
            document.kind, document.version
        )));
    }
    let mut export = Export {
        functions: Vec::new(),
        decisions: Vec::new(),
        branches: Vec::new(),
        files: BTreeSet::new(),
    };
    for data in &document.data {
        read_data(data, &mut export)?;
    }
    if export.decisions.is_empty() {
        return Err(refused(
            "the export holds no MC/DC record: build with clang -fcoverage-mapping -fcoverage-mcdc and export without --summary-only",
        ));
    }
    Ok(export)
}

fn read_data(data: &Data, export: &mut Export) -> Result<(), EvidenceError> {
    let mut held: u64 = 0;
    for function in &data.functions {
        let body = function
            .regions
            .first()
            .ok_or_else(|| refused(format!("function {:?} has no region", function.name)))?;
        let index = export.functions.len();
        export.functions.push(ExportFunction {
            name: function.name.clone(),
            file: name_at(&function.filenames, body, 5)?.to_owned(),
            line: number(body, 0)?,
            end_line: number(body, 2)?,
        });
        let mut branches = Vec::new();
        for row in &function.branches {
            branches.extend(branch(row, index, &function.filenames)?);
        }
        for row in &function.mcdc_records {
            let Record {
                file_at,
                conditions,
            } = record(row)?;
            held = held.saturating_add(conditions.len() as u64);
            let file = match file_at {
                Some(at) => name_at(&function.filenames, row, at)?,
                None => file_within(&branches, row)?,
            };
            export.decisions.push(ExportDecision {
                function: index,
                file: file.to_owned(),
                line: number(row, 0)?,
                column: number(row, 1)?,
                conditions,
            });
        }
        export.branches.append(&mut branches);
    }
    let total = counted(&data.totals);
    if held < total {
        return Err(refused(format!(
            "partial export: it counts {total} MC/DC conditions and its functions hold records for {held}; export without --summary-only"
        )));
    }
    for file in &data.files {
        let (count, listed) = (counted(&file.summary), conditions_in(&file.mcdc_records)?);
        if listed < count {
            return Err(refused(format!(
                "partial export: {} counts {count} MC/DC conditions and lists records for {listed}",
                file.filename
            )));
        }
        export.files.insert(file.filename.clone());
    }
    Ok(())
}

/// The C keywords that may stand alone between two conditions of different
/// decisions, as in `if (a) if (b)`.
const KEYWORDS: [&str; 8] = [
    "case", "do", "else", "for", "if", "return", "switch", "while",
];

/// The tokens of a piece of C, without blanks, line splices and comments. A name
/// or number is one token, and so is `&&` and `||`.
fn tokens(source: &[u8]) -> Vec<&[u8]> {
    let is_word = |byte: &u8| byte.is_ascii_alphanumeric() || *byte == b'_';
    let mut out = Vec::new();
    let mut rest = source;
    while let Some(first) = rest.first() {
        let length = if rest.starts_with(b"//") {
            let end = rest.iter().position(|byte| *byte == b'\n');
            end.unwrap_or(rest.len())
        } else if rest.starts_with(b"/*") {
            let end = rest.windows(2).skip(2).position(|pair| pair == b"*/");
            end.map_or(rest.len(), |at| at + 4)
        } else if first.is_ascii_whitespace() || *first == b'\\' {
            1
        } else {
            let length = if is_word(first) {
                rest.iter().take_while(|byte| is_word(byte)).count()
            } else if rest.starts_with(b"&&") || rest.starts_with(b"||") {
                2
            } else {
                1
            };
            out.extend(rest.get(..length));
            length
        };
        rest = rest.get(length..).unwrap_or_default();
    }
    out
}

/// Whether what stands between two conditions joins them into one decision: an
/// operator, or a name that stands for one.
fn joins(between: &[u8]) -> bool {
    let tokens = tokens(between);
    let is_name = |token: &[u8]| {
        token
            .first()
            .is_some_and(|byte| byte.is_ascii_alphabetic() || *byte == b'_')
            && !KEYWORDS.iter().any(|keyword| keyword.as_bytes() == token)
    };
    if matches!(tokens.as_slice(), [name] | [name, b"!"] if is_name(name)) {
        return true;
    }
    let mut operators = tokens
        .into_iter()
        .filter(|token| !matches!(*token, b"(" | b")" | b"!"));
    matches!(
        (operators.next(), operators.next()),
        (Some(b"&&" | b"||" | b"and" | b"or"), None)
    )
}

/// The byte offset of a line and column, both counted from 1.
struct Lines(Vec<usize>);

impl Lines {
    fn of(source: &[u8]) -> Self {
        let after = source
            .iter()
            .enumerate()
            .filter(|(_, byte)| **byte == b'\n')
            .map(|(at, _)| at + 1);
        Self(std::iter::once(0).chain(after).collect())
    }

    fn offset(&self, (line, column): (u64, u64)) -> Option<usize> {
        let line = usize::try_from(line).ok()?.checked_sub(1)?;
        let column = usize::try_from(column).ok()?.checked_sub(1)?;
        self.0.get(line)?.checked_add(column)
    }
}

/// The line of the first compound condition that llvm-cov did not measure: two
/// branches of one function and file, of which one has no MC/DC record, that an
/// operator joins. `source` is the file that all of `branches` are in.
#[must_use]
#[implements("FR-298-AC-2")]
pub fn unmeasured_compound(branches: &[&Branch], source: &[u8]) -> Option<u64> {
    let lines = Lines::of(source);
    let mut sorted = branches.to_vec();
    sorted.sort_unstable_by_key(|it| (it.start, it.end));
    sorted.windows(2).find_map(|pair| {
        let [left, right] = pair else { return None };
        if !left.is_plain && !right.is_plain {
            return None;
        }
        let between = source.get(lines.offset(left.end)?..lines.offset(right.start)?)?;
        joins(between).then_some(right.start.0)
    })
}

/// Whether a branch without an MC/DC record is a decision of one condition: a
/// `case` or `default` is none, and neither is a constant, which cannot vary.
#[must_use]
#[implements("FR-298-AC-7")]
pub fn is_decision(branch: &Branch, source: &[u8]) -> bool {
    let lines = Lines::of(source);
    let text = lines
        .offset(branch.start)
        .zip(lines.offset(branch.end))
        .and_then(|(start, end)| {
            // The span of a `case` ends before its value.
            let head = source.get(start..)?;
            Some((
                tokens(source.get(start..end)?),
                tokens(head.get(..8).unwrap_or(head)),
            ))
        });
    let Some((span, head)) = text else {
        return true;
    };
    if matches!(head.first(), Some(&(b"case" | b"default" | b"switch"))) {
        return false;
    }
    let mut operands = span
        .into_iter()
        .filter(|token| !matches!(*token, b"(" | b")" | b"!"));
    let constant = |token: &[u8]| {
        token.first().is_some_and(u8::is_ascii_digit) || matches!(token, b"true" | b"false")
    };
    !matches!((operands.next(), operands.next()), (Some(only), None) if constant(only))
}

#[cfg(test)]
mod tests {
    use super::joins;
    use ix_trace_rs::trace;

    #[trace("FR-298-AC-2")]
    #[test]
    fn only_an_operator_or_its_name_joins_two_conditions() {
        for between in [
            " && ",
            ") || !(",
            " && // both\n      ",
            " /* a && b */ && ",
            " and ",
            " AND ",
        ] {
            assert!(joins(between.as_bytes()), "{between:?}");
        }
        for between in [
            ") if (",
            ") else if (",
            ") return ",
            ") log(",
            "; // && \n x = ",
            " ? ",
            " & ",
        ] {
            assert!(!joins(between.as_bytes()), "{between:?}");
        }
    }
}
