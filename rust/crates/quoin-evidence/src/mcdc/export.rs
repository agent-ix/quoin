// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The JSON that `llvm-cov export` writes (formats 2 and 3), read for MC/DC.

use std::collections::BTreeMap;

use ix_trace_rs::implements;
use serde::Deserialize;
use serde_json::Value;

use super::MCDC_ADAPTER;
use crate::error::EvidenceError;

/// The region kind of an MC/DC decision.
const DECISION_KIND: u64 = 5;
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
    branches: Vec<Vec<Value>>,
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

/// One branch: where its condition is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Branch {
    /// First line and column.
    pub start: (u64, u64),
    /// Line and column after the last.
    pub end: (u64, u64),
    /// Whether no MC/DC record holds it.
    pub is_plain: bool,
}

/// What Quoin reads from an export.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Export {
    /// Each function.
    pub functions: Vec<ExportFunction>,
    /// Each decision, in each function that has it.
    pub decisions: Vec<ExportDecision>,
    /// The branches of each file of the export; a file without one has none.
    pub files: BTreeMap<String, Vec<Branch>>,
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

/// The conditions of one record: `[line, column, end line, end column, ...,
/// file id, expanded file id, kind, [conditions]]`.
fn record(row: &[Value]) -> Result<(usize, Vec<bool>), EvidenceError> {
    let unreadable = || refused("an MC/DC record is not of a known form");
    let length = row.len();
    if length < 8 || number(row, length - 2)? != DECISION_KIND {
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
    Ok((length - 4, conditions))
}

fn conditions_in(records: &[Vec<Value>]) -> Result<u64, EvidenceError> {
    records.iter().try_fold(0, |total: u64, row| {
        let (_, conditions) = record(row)?;
        Ok(total.saturating_add(conditions.len() as u64))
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
        files: BTreeMap::new(),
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
        for row in &function.mcdc_records {
            let (file_id, conditions) = record(row)?;
            held = held.saturating_add(conditions.len() as u64);
            export.decisions.push(ExportDecision {
                function: index,
                file: name_at(&function.filenames, row, file_id)?.to_owned(),
                line: number(row, 0)?,
                column: number(row, 1)?,
                conditions,
            });
        }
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
        let branches = export.files.entry(file.filename.clone()).or_default();
        for row in &file.branches {
            branches.push(Branch {
                start: (number(row, 0)?, number(row, 1)?),
                end: (number(row, 2)?, number(row, 3)?),
                is_plain: number(row, row.len().saturating_sub(1))? == PLAIN_BRANCH_KIND,
            });
        }
    }
    Ok(())
}

/// The line of the first `&&` or `||` between two branches of which one has no
/// MC/DC record: a compound condition that llvm-cov did not measure.
///
/// Lines and columns count from 1, columns in bytes.
#[must_use]
#[implements("FR-298-AC-2")]
pub fn unmeasured_compound(branches: &[Branch], source: &[u8]) -> Option<u64> {
    let starts: Vec<usize> = std::iter::once(0)
        .chain(
            source
                .iter()
                .enumerate()
                .filter(|(_, byte)| **byte == b'\n')
                .map(|(at, _)| at + 1),
        )
        .collect();
    let offset = |(line, column): (u64, u64)| {
        let line = usize::try_from(line).ok()?.checked_sub(1)?;
        let column = usize::try_from(column).ok()?.checked_sub(1)?;
        starts.get(line)?.checked_add(column)
    };
    let mut sorted = branches.to_vec();
    sorted.sort_unstable();
    sorted.windows(2).find_map(|pair| {
        let [left, right] = pair else { return None };
        if !left.is_plain && !right.is_plain {
            return None;
        }
        let between = source.get(offset(left.end)?..offset(right.start)?)?;
        let operator: Vec<u8> = between
            .iter()
            .copied()
            .filter(|byte| !byte.is_ascii_whitespace() && !matches!(byte, b'(' | b')' | b'!'))
            .collect();
        matches!(operator.as_slice(), b"&&" | b"||").then_some(right.start.0)
    })
}
