// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The JSON that `llvm-cov export` writes (formats 2 and 3), read for MC/DC.

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;
use serde::Deserialize;
use serde_json::Value;

use super::MCDC_ADAPTER;
use crate::error::EvidenceError;

/// The region kind of an MC/DC decision.
const DECISION_KIND: u64 = 5;
/// The region kind of a branch that an MC/DC record holds.
const MCDC_BRANCH_KIND: u64 = 6;
/// The region kind of a macro use.
const EXPANSION_KIND: u64 = 1;
/// The region kind of code that the preprocessor left out.
const SKIPPED_KIND: u64 = 2;
/// The region kind of the space between a condition and its statement.
const GAP_KIND: u64 = 3;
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
    /// Whether llvm-cov states no count for it: one region with a count of 0
    /// and no branch or record, as for a function that was never run.
    pub not_run: bool,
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

/// A macro use of a function, inside which there are branches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Expansion {
    /// The index of its function in [`Export::functions`].
    pub function: usize,
    /// Which of the files of its function holds the use.
    pub file_id: u64,
    /// That file.
    pub file: String,
    /// First line and column of the macro name.
    pub start: (u64, u64),
    /// Line and column after it.
    pub end: (u64, u64),
    /// The file id of what the macro writes.
    pub expanded: u64,
}

/// A region of a function that tells how its conditions stand to each other.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Region {
    /// The index of its function in [`Export::functions`].
    pub function: usize,
    /// Which of the files of its function holds it.
    pub file_id: u64,
    /// First line and column.
    pub start: (u64, u64),
    /// Line and column after the last.
    pub end: (u64, u64),
    /// A gap after a condition; else code that was skipped.
    pub is_gap: bool,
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
    /// Each macro use that holds a branch.
    pub expansions: Vec<Expansion>,
    /// Each gap and skipped region.
    pub regions: Vec<Region>,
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

/// The macro uses of a function that hold a branch, however deep.
fn expansions_above(
    function: &Function,
    index: usize,
    branches: &[Branch],
) -> Result<Vec<Expansion>, EvidenceError> {
    let mut uses = Vec::new();
    for row in &function.regions {
        if row.len() > 7 && number(row, 7)? == EXPANSION_KIND {
            uses.push(row);
        }
    }
    let mut held: BTreeSet<u64> = branches.iter().map(|it| it.file_id).collect();
    let mut kept = Vec::new();
    loop {
        let mut above = Vec::new();
        for row in &uses {
            let expanded = number(row, 6)?;
            if held.contains(&expanded)
                && !kept.iter().any(|it: &Expansion| it.expanded == expanded)
            {
                above.push(Expansion {
                    function: index,
                    file_id: number(row, 5)?,
                    file: name_at(&function.filenames, row, 5)?.to_owned(),
                    start: (number(row, 0)?, number(row, 1)?),
                    end: (number(row, 2)?, number(row, 3)?),
                    expanded,
                });
            }
        }
        if above.is_empty() {
            return Ok(kept);
        }
        held.extend(above.iter().map(|it| it.file_id));
        kept.append(&mut above);
    }
}

/// The file of a record that states none: that in which its conditions stand,
/// either as written or where the macro that writes them is used.
fn file_within<'a>(
    branches: &'a [Branch],
    expansions: &'a [Expansion],
    row: &[Value],
    conditions: usize,
) -> Result<&'a str, EvidenceError> {
    let start = (number(row, 0)?, number(row, 1)?);
    let end = (number(row, 2)?, number(row, 3)?);
    let mut within: BTreeMap<u64, (usize, &str)> = BTreeMap::new();
    for branch in branches.iter().filter(|it| !it.is_plain) {
        let mut at = (
            branch.file_id,
            branch.file.as_str(),
            branch.start,
            branch.end,
        );
        for _ in 0..=expansions.len() {
            let (file_id, file, from, to) = at;
            if from >= start && to <= end {
                within.entry(file_id).or_insert((0, file)).0 += 1;
            }
            let Some(used) = expansions.iter().find(|it| it.expanded == file_id) else {
                break;
            };
            at = (used.file_id, used.file.as_str(), used.start, used.end);
        }
    }
    let mut files: BTreeSet<&str> = within
        .into_values()
        .filter(|(count, _)| *count >= conditions)
        .map(|(_, file)| file)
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
        expansions: Vec::new(),
        regions: Vec::new(),
        files: BTreeSet::new(),
    };
    for data in &document.data {
        read_data(data, &mut export)?;
    }
    if export.decisions.is_empty() {
        return Err(refused(
            "the export holds no MC/DC record. llvm-cov writes none for a decision of one condition, so a program with only such decisions cannot be told from one built without -fcoverage-mcdc, and a --summary-only export holds none either; a program with && or || needs clang -fcoverage-mcdc and an export without --summary-only",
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
            not_run: function.regions.len() == 1
                && number(body, 4)? == 0
                && function.branches.is_empty()
                && function.mcdc_records.is_empty(),
        });
        let mut branches = Vec::new();
        for row in &function.branches {
            branches.extend(branch(row, index, &function.filenames)?);
        }
        let mut expansions = expansions_above(function, index, &branches)?;
        for row in &function.mcdc_records {
            let Record {
                file_at,
                conditions,
            } = record(row)?;
            held = held.saturating_add(conditions.len() as u64);
            let file = match file_at {
                Some(at) => name_at(&function.filenames, row, at)?,
                None => file_within(&branches, &expansions, row, conditions.len())?,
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
        export.expansions.append(&mut expansions);
        for row in function.regions.iter().filter(|row| row.len() > 7) {
            let kind = number(row, 7)?;
            if matches!(kind, SKIPPED_KIND | GAP_KIND) {
                export.regions.push(Region {
                    function: index,
                    file_id: number(row, 5)?,
                    start: (number(row, 0)?, number(row, 1)?),
                    end: (number(row, 2)?, number(row, 3)?),
                    is_gap: kind == GAP_KIND,
                });
            }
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
        export.files.insert(file.filename.clone());
    }
    Ok(())
}

/// The C keywords that no expression holds.
const KEYWORDS: [&str; 9] = [
    "case", "do", "else", "for", "goto", "if", "return", "switch", "while",
];

/// The tokens of a piece of C, without blanks, line splices, comments, quoted
/// text and preprocessor lines. A name or number is one token, and so is `&&`
/// and `||`.
fn tokens(source: &[u8]) -> Vec<&[u8]> {
    let is_word = |byte: &u8| byte.is_ascii_alphanumeric() || *byte == b'_';
    let mut out = Vec::new();
    let mut rest = source;
    let mut line_start = false;
    while let Some(first) = rest.first() {
        let length = if let Some(length) = skipped(rest) {
            line_start |= *first == b'\n';
            length
        } else if line_start && *first == b'#' {
            directive(rest)
        } else {
            line_start = false;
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

/// How many bytes of the preprocessor line `rest` starts with, with the lines
/// that continue it.
fn directive(rest: &[u8]) -> usize {
    let mut at = 0;
    while let Some(left) = rest.get(at..).filter(|left| !left.is_empty()) {
        if left.starts_with(b"\\\n") {
            at += 2;
        } else if left.starts_with(b"\n") {
            break;
        } else {
            at += skipped(left)
                .filter(|_| left.starts_with(b"/*"))
                .unwrap_or(1);
        }
    }
    at
}

fn has_operator(tokens: &[&[u8]]) -> bool {
    tokens
        .iter()
        .any(|token| matches!(*token, b"&&" | b"||" | b"and" | b"or"))
}

/// Whether what stands between two conditions shows that they belong to two
/// decisions. Whatever does not show it joins them.
fn separates(between: &[u8]) -> bool {
    let tokens = tokens(between);
    let has_operator = has_operator(&tokens);
    let mut open = Vec::new();
    let mut inside = vec![false; tokens.len()];
    for (at, token) in tokens.iter().enumerate() {
        if *token == b"(" {
            open.push(at);
        } else if *token == b")"
            && let Some(from) = open.pop()
        {
            for it in inside.iter_mut().take(at).skip(from) {
                *it = true;
            }
        }
    }
    tokens.iter().zip(inside).any(|(token, inside)| {
        matches!(*token, b";" | b"{" | b"}")
            || KEYWORDS.iter().any(|keyword| keyword.as_bytes() == *token)
            || (!has_operator && !inside && matches!(*token, b"?" | b":" | b","))
    })
}

/// How many bytes of blank, line splice, comment or quoted text `rest` starts
/// with.
fn skipped(rest: &[u8]) -> Option<usize> {
    let first = *rest.first()?;
    if rest.starts_with(b"//") {
        let end = rest.iter().position(|byte| *byte == b'\n');
        Some(end.unwrap_or(rest.len()))
    } else if rest.starts_with(b"/*") {
        let end = rest.windows(2).skip(2).position(|pair| pair == b"*/");
        Some(end.map_or(rest.len(), |at| at + 4))
    } else if first == b'"' || first == b'\'' {
        let mut at = 1;
        while let Some(byte) = rest.get(at).filter(|byte| **byte != first) {
            at += if *byte == b'\\' { 2 } else { 1 };
        }
        Some(rest.len().min(at + 1))
    } else {
        (first.is_ascii_whitespace() || first == b'\\').then_some(1)
    }
}

/// Where a macro use ends whose name ends at `name_end`: after its arguments,
/// when it has some.
fn use_end(source: &[u8], name_end: usize) -> usize {
    let mut at = name_end;
    let mut depth = 0_usize;
    while let Some(rest) = source.get(at..).filter(|rest| !rest.is_empty()) {
        if let Some(length) = skipped(rest) {
            at += length;
            continue;
        }
        match rest.first() {
            Some(b'(') => depth += 1,
            Some(b')') if depth == 1 => return at + 1,
            Some(b')') => depth = depth.saturating_sub(1),
            _ if depth == 0 => break,
            _ => {}
        }
        at += 1;
    }
    name_end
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

/// Whether the last `#define` of `name` above `before` has parameters; `None`
/// when `source` holds no such line.
fn is_function_like(source: &[u8], name: &[u8], before: usize) -> Option<bool> {
    let above = source.get(..before)?;
    above.split(|byte| *byte == b'\n').rev().find_map(|line| {
        let directive = line.trim_ascii_start().strip_prefix(b"#")?;
        let defined = directive.trim_ascii_start().strip_prefix(b"define")?;
        let after = defined.trim_ascii_start().strip_prefix(name)?;
        let next = after.first();
        (!next.is_some_and(|byte| byte.is_ascii_alphanumeric() || *byte == b'_'))
            .then_some(next == Some(&b'('))
    })
}

/// What an [`Item`] stands for.
#[derive(Clone, Copy)]
enum Origin {
    Branch,
    /// A macro use, and whether MC/DC was recorded in what it writes.
    Use {
        recorded: bool,
    },
}

/// A condition as it stands in one file: written there, or a macro use that
/// writes conditions.
#[derive(Clone, Copy)]
struct Item {
    start: usize,
    end: usize,
    line: u64,
    is_plain: bool,
    origin: Origin,
    /// A system macro or a macro use given an operator, which a system macro may
    /// join unseen.
    joins: bool,
}

impl Item {
    fn holds(&self, other: &Self) -> bool {
        self.start <= other.start && other.end <= self.end
    }

    fn is_recorded(&self) -> bool {
        match self.origin {
            Origin::Branch => !self.is_plain,
            Origin::Use { recorded } => recorded,
        }
    }
}

/// The branches, macro uses and regions of one function.
struct Written<'a> {
    branches: &'a [&'a Branch],
    expansions: &'a [&'a Expansion],
    regions: &'a [&'a Region],
    sources: &'a BTreeMap<&'a str, &'a [u8]>,
}

impl Written<'_> {
    /// Each condition of the file `file_id` and its name, the macro uses with
    /// conditions among them.
    fn items(
        &self,
        file_id: u64,
        depth: usize,
        found: &mut Option<(String, u64)>,
    ) -> (Vec<Item>, Option<&str>) {
        let mut items = Vec::new();
        let mut file = None;
        for branch in self.branches.iter().filter(|it| it.file_id == file_id) {
            file = Some(branch.file.as_str());
            let Some(source) = self.sources.get(branch.file.as_str()) else {
                continue;
            };
            let lines = Lines::of(source);
            if let Some((start, end)) = lines.offset(branch.start).zip(lines.offset(branch.end)) {
                // The branch of a system macro has an empty span at its name,
                // and stands for it with its arguments.
                let mut joins = false;
                let end = if start == end {
                    let name = source.get(start..).unwrap_or_default();
                    let is_word = |byte: &&u8| byte.is_ascii_alphanumeric() || **byte == b'_';
                    let name_end = start + name.iter().take_while(is_word).count();
                    let end = use_end(source, name_end);
                    joins = has_operator(&tokens(source.get(name_end..end).unwrap_or_default()));
                    end
                } else {
                    end
                };
                items.push(Item {
                    start,
                    end,
                    line: branch.start.0,
                    is_plain: branch.is_plain,
                    origin: Origin::Branch,
                    joins,
                });
            }
        }
        for used in self.expansions.iter().filter(|it| it.file_id == file_id) {
            file = Some(used.file.as_str());
            // Each macro use stands above the one before; more are no tree.
            if depth > self.expansions.len() {
                break;
            }
            let (written, body) = self.conditions(used.expanded, depth + 1, found);
            let Some(source) = self.sources.get(used.file.as_str()) else {
                continue;
            };
            let lines = Lines::of(source);
            let span = lines.offset(used.start).zip(lines.offset(used.end));
            if let Some(((start, name_end), first)) = span.zip(written.first()) {
                // Parentheses after the name are arguments of a function-like
                // macro only.
                let defined = body
                    .and_then(|body| self.sources.get(body))
                    .zip(source.get(start..name_end))
                    .and_then(|(body, name)| is_function_like(body, name, first.start));
                if defined.is_none() && found.is_none() {
                    *found = Some((used.file.clone(), used.start.0));
                }
                let arguments = source.get(name_end..use_end(source, name_end));
                items.push(Item {
                    start,
                    end: if defined == Some(true) {
                        use_end(source, name_end)
                    } else {
                        name_end
                    },
                    line: used.start.0,
                    is_plain: written.iter().any(|it| it.is_plain),
                    origin: Origin::Use {
                        recorded: self.recorded(used.expanded, depth + 1),
                    },
                    joins: has_operator(&tokens(arguments.unwrap_or_default())),
                });
            }
        }
        (items, file)
    }

    /// Whether MC/DC was recorded for a condition that the file `file_id` or a
    /// macro used in it writes.
    fn recorded(&self, file_id: u64, depth: usize) -> bool {
        depth <= self.expansions.len()
            && (self
                .branches
                .iter()
                .any(|it| it.file_id == file_id && !it.is_plain)
                || self
                    .expansions
                    .iter()
                    .filter(|it| it.file_id == file_id)
                    .any(|it| self.recorded(it.expanded, depth + 1)))
    }

    /// The outermost conditions of the file `file_id`. `found` takes the file
    /// and line of each compound condition without MC/DC data, here or in a
    /// macro used here, and
    /// of a use without a definition. The name of the file comes with them.
    fn conditions(
        &self,
        file_id: u64,
        depth: usize,
        found: &mut Option<(String, u64)>,
    ) -> (Vec<Item>, Option<&str>) {
        let (mut items, file) = self.items(file_id, depth, found);
        // An outer condition before what it holds.
        items.sort_by_key(|it| (it.start, std::cmp::Reverse(it.end)));
        let Some((file, source)) = file.and_then(|file| self.sources.get_key_value(file)) else {
            return (items, file);
        };
        // A system macro inside a macro of the program stands in that macro's
        // body, so a use given an operator needs a record of its own or within.
        let unseen = items.iter().find(|used| {
            matches!(used.origin, Origin::Use { .. })
                && used.joins
                && !items.iter().any(|it| used.holds(it) && it.is_recorded())
        });
        if let Some(used) = unseen
            && found.is_none()
        {
            *found = Some(((*file).to_owned(), used.line));
        }
        // Branches that share a span are so many conditions with nothing
        // between them; a macro use and what shares its span are one. Two of
        // them without a record are a compound condition, and so is one of a
        // system macro given an operator.
        let items = items
            .chunk_by(|left, right| (left.start, left.end) == (right.start, right.end))
            .filter_map(|same| {
                let mut one = *same.first()?;
                one.is_plain = same.iter().any(|it| it.is_plain);
                let branches = same.iter().filter(|it| matches!(it.origin, Origin::Branch));
                let plain = branches.clone().filter(|it| it.is_plain).count();
                let unseen = same
                    .iter()
                    .any(|it| it.joins && matches!(it.origin, Origin::Branch))
                    && plain == branches.count();
                if (plain > 1 || unseen) && found.is_none() {
                    *found = Some(((*file).to_owned(), one.line));
                }
                Some(one)
            })
            .collect::<Vec<_>>();
        // The conditions that hold the one at hand, and the last one inside each.
        let mut holders: Vec<Item> = Vec::new();
        let mut last: Vec<Option<Item>> = vec![None];
        let mut outermost = Vec::new();
        for item in items {
            while holders.last().is_some_and(|it| !it.holds(&item)) {
                holders.pop();
                last.pop();
            }
            if holders.is_empty() {
                outermost.push(item);
            }
            if let Some(before) = last.last_mut()
                && let Some(left) = before.replace(item)
                && (left.is_plain || item.is_plain)
                && !self.apart(file_id, source, &left, &item)
                && found.is_none()
            {
                *found = Some(((*file).to_owned(), item.line));
            }
            holders.push(item);
            last.push(None);
        }
        (outermost, Some(file))
    }

    /// Whether two neighbouring conditions are two decisions.
    fn apart(&self, file_id: u64, source: &[u8], left: &Item, right: &Item) -> bool {
        let Some(between) = source.get(left.end..right.start) else {
            return false;
        };
        let lines = Lines::of(source);
        let mut between = between.to_vec();
        for region in self.regions.iter().filter(|it| it.file_id == file_id) {
            let Some(start) = lines.offset(region.start) else {
                continue;
            };
            if region.is_gap {
                if (left.end..=right.start).contains(&start) {
                    return true;
                }
            } else if let Some(end) = lines.offset(region.end) {
                for (at, byte) in (left.end..).zip(between.iter_mut()) {
                    if (start..end).contains(&at) && *byte != b'\n' {
                        *byte = b' ';
                    }
                }
            }
        }
        separates(&between)
    }
}

/// The file and line of the first compound condition that llvm-cov did not
/// measure: two neighbouring conditions of one function, of which one has no
/// MC/DC record, that nothing shows to be two decisions. Conditions within
/// another are compared among themselves; a condition that a macro writes stands
/// where the macro is used. `sources` holds each file that `branches` and
/// `expansions` name.
#[must_use]
#[implements("FR-298-AC-2", "FR-298-AC-9")]
pub fn unmeasured_compound(
    branches: &[&Branch],
    expansions: &[&Expansion],
    regions: &[&Region],
    sources: &BTreeMap<&str, &[u8]>,
) -> Option<(String, u64)> {
    let written = Written {
        branches,
        expansions,
        regions,
        sources,
    };
    let roots: BTreeSet<u64> = branches
        .iter()
        .map(|it| it.file_id)
        .chain(expansions.iter().map(|it| it.file_id))
        .filter(|id| !expansions.iter().any(|it| it.expanded == *id))
        .collect();
    let mut found = None;
    for root in roots {
        written.conditions(root, 0, &mut found);
    }
    found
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
    use super::{is_function_like, separates};
    use ix_trace_rs::trace;

    #[trace("FR-298-AC-2")]
    #[test]
    fn a_macro_takes_arguments_only_when_its_definition_has_parameters() {
        let source = b"#define F(x) (x)\n#define O (a) &&\n #  define FF 1\nbody";
        let before = source.len() - 4;
        assert_eq!(is_function_like(source, b"F", before), Some(true));
        assert_eq!(is_function_like(source, b"O", before), Some(false));
        assert_eq!(is_function_like(source, b"FF", before), Some(false));
        assert_eq!(is_function_like(source, b"MISSING", before), None);
        assert_eq!(is_function_like(source, b"O", 4), None);
    }

    #[trace("FR-298-AC-2", "FR-298-AC-9")]
    #[test]
    fn only_what_shows_two_decisions_separates_two_conditions() {
        for between in [
            ") if (",
            ") return ",
            "; x = ",
            ") {\n",
            " ? ",
            ") + (x ? ",
            ", ",
        ] {
            assert!(separates(between.as_bytes()), "{between:?}");
        }
        for between in [
            " && ",
            " ",
            " AND ",
            ") log(",
            " /* ; */ ",
            " \"if ;\" ",
            "\n#define X ;\n && ",
            " && (0, ",
            " f(a, b) ",
        ] {
            assert!(!separates(between.as_bytes()), "{between:?}");
        }
    }
}
