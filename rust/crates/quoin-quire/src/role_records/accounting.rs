// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The account of a record document (FR-299): each line that looks like record
//! data is a row that extraction delivered, or the document is refused.
//!
//! The delivered rows are read with the scanner that extraction itself uses. No
//! other line is excused because of the heading, code block or comment that it
//! stands in: readers differ on where those start and end.

use std::collections::BTreeSet;
use std::ops::Range;

use ix_trace_rs::implements;
use quire_rs::semantic::RecordSource;
use quire_rs::semantic::scan::{self, Block};
use quire_rs::{ExtractionDsl, Locator, LocatorPrimitive, TableResult};

/// What ends a sentence, and no cell of a row without outer pipes.
const SENTENCE_ENDS: [char; 6] = ['.', '!', '?', ':', ';', ','];
/// Stands for a code span with a pipe.
const CODE: &str = "\u{fffc}";

/// A table that a document type declares, and what was delivered of it.
struct RecordTable<'a> {
    section: &'a str,
    columns: &'a [String],
    /// The cells of each delivered row.
    rows: Vec<Vec<String>>,
}

impl RecordTable<'_> {
    /// Whether a table elsewhere with these headers states facts of this one:
    /// two of them name columns of it, or it has one column and they are that
    /// one. A header can have more words than the column, unless `exact`.
    fn shares_columns(&self, headers: &[String], exact: bool) -> bool {
        let headers: Vec<Vec<String>> = headers.iter().map(|header| words(header)).collect();
        let columns: Vec<Vec<String>> = self.columns.iter().map(|column| words(column)).collect();
        let is_named = |column: &[String], header: &[String]| {
            if exact {
                column == header
            } else {
                column.iter().all(|word| header.contains(word))
            }
        };
        let named = columns
            .iter()
            .filter(|column| headers.iter().any(|header| is_named(column, header)))
            .count();
        let naming = headers
            .iter()
            .filter(|header| columns.iter().any(|column| is_named(column, header)))
            .count();
        named.min(naming) >= 2 || (columns.len() == 1 && headers == columns)
    }

    /// Whether one of `cells` is a delivered value of its column.
    fn has_a_value_of(&self, cells: &[impl AsRef<str>]) -> bool {
        self.columns.len() >= 2
            && cells.len() >= self.columns.len()
            && self.rows.iter().any(|row| {
                row.iter().zip(cells).any(|(value, cell)| {
                    !words(value).is_empty() && words(value) == words(cell.as_ref())
                })
            })
    }
}

/// Refuse `text` when it has a line that looks like record data and is not a
/// row that `sources` account for. The error names the line.
#[implements("FR-299-AC-10", "FR-299-AC-12")]
pub(super) fn refuse_unread_rows(
    text: &str,
    dsl: &ExtractionDsl,
    sources: &[RecordSource],
) -> Result<(), String> {
    let lines = scan::lines(text);
    if let Some(index) = lines
        .iter()
        .position(|line| line.trim_end_matches('\r').contains('\r'))
    {
        return Err(format!(
            "{}: a carriage return inside a line, which Markdown takes for a line end and Quire does not",
            index + 1
        ));
    }
    let body = quire_rs::extract_frontmatter(text).body;
    let first = lines.len().saturating_sub(scan::lines(&body).len()) + 1;
    let mut tables = declared(dsl);
    let mut delivered: BTreeSet<usize> = BTreeSet::new();
    let mut spans: Vec<(usize, Range<usize>)> = Vec::new();
    for (index, table) in tables.iter_mut().enumerate() {
        for source in sources
            .iter()
            .filter(|source| name(&source.key) == name(table.section))
        {
            let start = source.source_span.start_line;
            let end = source.source_span.end_line.unwrap_or(start) + 1;
            spans.push((index, start..end));
            let Some(Block::Table(read)) =
                scan::blocks_in(&lines, start + 1, end).into_iter().next()
            else {
                continue;
            };
            delivered.extend([read.line, read.line + 1]);
            delivered.extend(read.rows.iter().map(|(line, _)| *line));
            table.rows = read.rows.iter().map(|(_, cells)| cells.clone()).collect();
        }
        spans.extend(sections(text, first, table.section).map(|span| (index, span)));
    }
    let owner = |line: usize| {
        spans
            .iter()
            .find(|(_, span)| span.contains(&line))
            .and_then(|(index, _)| tables.get(*index))
    };
    refuse_below(&lines, &delivered)?;
    let bare: Vec<&str> = lines
        .iter()
        .skip(first - 1)
        .map(|line| without_markers(line))
        .collect();
    let others = tables_of(&bare);
    let mut covered: BTreeSet<usize> = delivered.clone();
    for (index, table) in &others {
        let number = first + index;
        let below = bare.get(index + 1).copied().unwrap_or_default();
        let opens_with_pipe = bare.get(*index).is_some_and(|line| line.starts_with('|'));
        // `text | text` above a line `---` is a heading or a rule. The lines
        // that this reader adds to a delivered table are looked at below.
        if delivered.contains(&number) || !(below.contains('|') || opens_with_pipe) {
            continue;
        }
        if let Some(owner) = owner(number) {
            return Err(outside(number, owner));
        }
        let rows = index + 2..index + 2 + table.rows.len();
        let headings = std::iter::once((number, table.headers.clone(), false)).chain(
            rows.clone()
                .filter_map(|row| Some((first + row, scan::split_row(bare.get(row)?), true))),
        );
        for (line, cells, is_row) in headings {
            if let Some(like) = tables.iter().find(|record| {
                record.shares_columns(&cells, is_row)
                    || (cells.len() > table.headers.len() && record.has_a_value_of(&cells))
            }) {
                return Err(format!(
                    "{line}: a table outside `## {}` with its columns, which would not be read",
                    like.section
                ));
            }
            if let Some((person, role)) = unstated_role(&cells, &tables) {
                return Err(format!(
                    "{line}: a table gives `{person}` the role `{role}`, which `## Roles` does not state"
                ));
            }
        }
        covered.extend(number..first + rows.end);
    }
    for (index, line) in bare.iter().enumerate() {
        let number = first + index;
        if !covered.contains(&number) {
            refuse_line(number, line, owner(number), &tables)?;
        }
    }
    Ok(())
}

/// Refuse a line directly below a delivered table, with or without a pipe:
/// Markdown shows it as a row.
fn refuse_below(lines: &[&str], delivered: &BTreeSet<usize>) -> Result<(), String> {
    let below = delivered.iter().find(|line| {
        let next = lines.get(**line).map_or("", |next| next.trim());
        !delivered.contains(&(*line + 1))
            && !next.is_empty()
            && !["#", "<!--", ">"]
                .iter()
                .any(|start| next.starts_with(start))
    });
    below.map_or(Ok(()), |line| {
        Err(format!(
            "{}: a line directly below a table, which Markdown shows as a row and which would not be read; put a blank line above a text",
            line + 1
        ))
    })
}

/// The tables of Quire's document parser, each with the index of its header.
fn tables_of(lines: &[&str]) -> Vec<(usize, TableResult)> {
    let mut found = quire_rs::parse_tables(&lines.join("\n")).into_iter();
    let mut tables = Vec::new();
    let mut index = 0;
    while let Some(pair) = lines.get(index..index + 2) {
        if quire_rs::parse_table(&pair.join("\n")).is_none() {
            index += 1;
            continue;
        }
        let Some(table) = found.next() else { break };
        let next = index + 2 + table.rows.len();
        tables.push((index, table));
        index = next;
    }
    tables
}

/// Refuse one line that no table reader has as a part of a table.
fn refuse_line(
    number: usize,
    line: &str,
    owner: Option<&RecordTable<'_>>,
    tables: &[RecordTable<'_>],
) -> Result<(), String> {
    let line = outside_code(line);
    let lower = line.to_lowercase();
    if ["<table", "<tr", "<td", "<th"].iter().any(|tag| {
        lower
            .split(tag)
            .skip(1)
            .any(|after| !after.starts_with(char::is_alphanumeric))
    }) {
        return Err(format!("{number}: an HTML table, which would not be read"));
    }
    if !line.contains('|') {
        return Ok(());
    }
    let (starts, ends) = outer_pipes(&line);
    let is_sentence = line
        .trim_end_matches(|c: char| c.is_whitespace() || matches!(c, '*' | '_' | '"' | '\'' | ')'))
        .ends_with(SENTENCE_ENDS);
    let cells = cells(&line);
    if let Some(owner) = owner {
        let columns = owner.columns.len();
        let is_row = starts || ends || (columns >= 2 && cells.len() >= columns && !is_sentence);
        return if is_row {
            Err(outside(number, owner))
        } else {
            Ok(())
        };
    }
    let resembled = tables.iter().find(|table| {
        (starts && ends && cells.len() >= table.columns.len())
            || (!is_sentence && table.has_a_value_of(&cells))
    });
    resembled.map_or(Ok(()), |table| {
        Err(format!(
            "{number}: a table row outside a table, like those of `## {}`, which would not be read",
            table.section
        ))
    })
}

/// The parts of a cell that each can name one value, as [`words`].
fn parts_of(cell: &str) -> Vec<Vec<String>> {
    let cell = ["<br>", "<br/>", "<br />"]
        .iter()
        .fold(cell.to_lowercase(), |cell, tag| cell.replace(tag, ","));
    cell.split([',', ';', '/', '&'])
        .flat_map(|part| {
            words(part)
                .split(|word| word == "and")
                .filter(|words| !words.is_empty())
                .map(<[String]>::to_vec)
                .collect::<Vec<_>>()
        })
        .collect()
}

/// Whether some neighbouring parts of a cell hold the words of `value`. The
/// cell and the value can be divided at different places: `Smith, Ada` and
/// `Smith Ada` are one value.
fn names(parts: &[Vec<String>], value: &str) -> bool {
    let value = parts_of(value).concat();
    // No part is empty, so a longer run than the value has words cannot match.
    (1..=value.len()).any(|length| parts.windows(length).any(|run| run.concat() == value))
}

/// The person and the role that two cells of a row give together, and that no
/// delivered row of Roles states, for the item too when the row names one.
fn unstated_role(cells: &[String], tables: &[RecordTable<'_>]) -> Option<(String, String)> {
    let delivered = |section: &str, columns: &[&str]| -> Vec<Vec<&String>> {
        let Some(table) = tables
            .iter()
            .find(|table| name(table.section) == name(section))
        else {
            return Vec::new();
        };
        let at: Vec<usize> = columns
            .iter()
            .filter_map(|column| {
                table
                    .columns
                    .iter()
                    .position(|found| words(found) == words(column))
            })
            .collect();
        table
            .rows
            .iter()
            .map(|row| at.iter().filter_map(|at| row.get(*at)).collect())
            .collect()
    };
    let cells: Vec<Vec<Vec<String>>> = cells.iter().map(|cell| parts_of(cell)).collect();
    let people = delivered("People", &["Person", "Identity"]);
    let roles = delivered("Roles", &["Item", "Role", "Person"]);
    let items: Vec<Vec<String>> = delivered("Items", &["Item"])
        .into_iter()
        .flatten()
        .filter(|item| cells.iter().any(|parts| names(parts, item)))
        .map(|item| words(item))
        .collect();
    for (at, parts) in cells.iter().enumerate() {
        for person in people
            .iter()
            .filter(|person| person.iter().any(|value| names(parts, value)))
            .filter_map(|person| person.first())
        {
            let others = cells.iter().enumerate().filter(|(other, _)| *other != at);
            let given = |role: &&&String| others.clone().any(|(_, parts)| names(parts, role));
            for role in roles.iter().filter_map(|row| row.get(1)).filter(given) {
                let held: Vec<_> = roles
                    .iter()
                    .filter_map(|row| match row.as_slice() {
                        [item, found, holder] if words(found) == words(role) => {
                            Some((words(item), *found, words(holder)))
                        }
                        _ => None,
                    })
                    .collect();
                // A row of Roles without an item or a person states no role.
                let Some((_, written, _)) = held.first() else {
                    continue;
                };
                let is_stated = |item: Option<&Vec<String>>| {
                    held.iter().any(|(of, _, holder)| {
                        *holder == words(person) && item.is_none_or(|item| of == item)
                    })
                };
                let stated = if items.is_empty() {
                    is_stated(None)
                } else {
                    items.iter().all(|item| is_stated(Some(item)))
                };
                if !stated {
                    return Some(((*person).clone(), (*written).clone()));
                }
            }
        }
    }
    None
}

fn outside(number: usize, table: &RecordTable<'_>) -> String {
    format!(
        "{number}: a row outside the table of `## {}`, which would not be read; write a pipe in a text as code",
        table.section
    )
}

/// The tables that `dsl` reads, each from its own section.
fn declared(dsl: &ExtractionDsl) -> Vec<RecordTable<'_>> {
    dsl.yield_pattern
        .r#match
        .iter()
        .flat_map(|locators| locators.values())
        .flat_map(|locator| match locator {
            Locator::Primitive(primitive) => std::slice::from_ref(primitive),
            Locator::Fallback(chain) => chain.as_slice(),
            _ => &[],
        })
        .filter_map(|primitive| match primitive {
            LocatorPrimitive::TableRow {
                under_section: Some(section),
                assert: Some(assert),
                ..
            } => Some(RecordTable {
                section,
                columns: assert.columns.as_deref()?,
                rows: Vec::new(),
            }),
            _ => None,
        })
        .collect()
}

/// The sections that `dsl` reads a table from.
pub(super) fn record_sections(dsl: &ExtractionDsl) -> Vec<&str> {
    declared(dsl).iter().map(|table| table.section).collect()
}

/// The document lines of each section `wanted` with its subsections, as Quire's
/// document parser splits them. `first` is the first line of the body.
fn sections(text: &str, first: usize, wanted: &str) -> impl Iterator<Item = Range<usize>> {
    let document = quire_rs::parse_document(text);
    let all: Vec<(bool, u8, usize, usize)> = quire_rs::sections(&document, None)
        .into_iter()
        .map(|section| {
            (
                name(&section.heading) == name(wanted),
                section.level,
                section.start_line,
                section.end_line,
            )
        })
        .collect();
    (0..all.len()).filter_map(move |index| {
        let (is_wanted, level, start, _) = *all.get(index)?;
        let end = all
            .iter()
            .skip(index)
            .enumerate()
            .take_while(|(offset, section)| *offset == 0 || section.1 > level)
            .map(|(_, section)| section.3)
            .last()?;
        is_wanted.then_some(first + start..first + end + 1)
    })
}

/// A section or key name without its number, case, spacing and marks.
fn name(text: &str) -> String {
    text.trim_start_matches(|c: char| !c.is_alphabetic())
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// The words of a cell in lower case, without marks and a plural `s`.
fn words(cell: &str) -> Vec<String> {
    cell.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(|word| {
            let word = word.to_lowercase();
            word.strip_suffix('s')
                .filter(|stem| !stem.is_empty())
                .map_or_else(|| word.clone(), str::to_owned)
        })
        .collect()
}

/// `line` without the marks of quotes, list items and comments before its text.
fn without_markers(line: &str) -> &str {
    let mut rest = line.trim();
    loop {
        let digits = rest.trim_start_matches(|c: char| c.is_ascii_digit());
        let after = [">", "<!--", "- ", "* ", "+ ", "\u{feff}", "\u{200b}"]
            .iter()
            .find_map(|marker| rest.strip_prefix(marker))
            .or_else(|| {
                (digits.len() < rest.len())
                    .then(|| {
                        digits
                            .strip_prefix(". ")
                            .or_else(|| digits.strip_prefix(") "))
                    })
                    .flatten()
            });
        match after {
            Some(after) => rest = after.trim_start(),
            None => return rest,
        }
    }
}

/// `line` without its code spans. A line that is one code span is its content.
fn outside_code(line: &str) -> String {
    let mut text = String::new();
    let mut code = String::new();
    let mut rest = line;
    while let Some(open) = rest.find('`') {
        let (before, ticks) = rest.split_at(open);
        text.push_str(before);
        let inner = ticks.trim_start_matches('`');
        let run = ticks.len() - inner.len();
        let mut from = 0;
        let close = loop {
            let Some(at) = inner.get(from..).and_then(|tail| tail.find('`')) else {
                break None;
            };
            let at = from + at;
            let tail = inner.get(at..).unwrap_or_default();
            let length = tail.len() - tail.trim_start_matches('`').len();
            if length == run {
                break Some(at);
            }
            from = at + length;
        };
        if let Some(close) = close {
            let span = inner.get(..close).unwrap_or_default();
            code.push_str(span);
            // A pipe in a code span divides no text.
            text.push_str(if span.contains('|') { CODE } else { span });
            rest = inner.get(close + run..).unwrap_or_default();
        } else {
            rest = inner;
        }
    }
    text.push_str(rest);
    if text.trim() == CODE { code } else { text }
}

/// Whether the text of `line` starts and ends with a pipe, marks aside.
fn outer_pipes(line: &str) -> (bool, bool) {
    let is_mark = |c: char| {
        !c.is_alphanumeric()
            && c != '|'
            && !CODE.contains(c)
            && !SENTENCE_ENDS.contains(&c)
            && !matches!(
                c,
                '(' | ')' | '[' | ']' | '{' | '}' | '"' | '\'' | '“' | '”'
            )
    };
    (
        line.trim_start_matches(is_mark).starts_with('|'),
        line.trim_end_matches(is_mark).ends_with('|'),
    )
}

/// The cells between the pipes of `line`, without the empty ones outside of its
/// outer pipes. An escaped pipe divides too: a reader sees a pipe.
fn cells(line: &str) -> Vec<&str> {
    let (starts, ends) = outer_pipes(line);
    let mut cells: Vec<&str> = line.split('|').collect();
    if ends {
        cells.pop();
    }
    if starts && !cells.is_empty() {
        cells.remove(0);
    }
    cells
}
