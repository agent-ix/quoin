// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Values and sections of the recovery records.

use quoin_quire::contract_impact::parse_tables;
use quoin_quire::paths::without_comments;
use serde_json::{Map, Value};
use time::{OffsetDateTime, UtcOffset, format_description::well_known::Rfc3339};

/// A non-empty text value.
pub(super) fn text(fields: &Map<String, Value>, key: &str) -> Option<String> {
    let value = fields.get(key)?.as_str()?.trim();
    (!value.is_empty()).then(|| value.to_owned())
}

/// A whole number, zero or more, written without quotes.
pub(super) fn amount(fields: &Map<String, Value>, key: &str) -> Option<u64> {
    fields.get(key)?.as_u64()
}

/// A date, which is its start in UTC, or a date-time with an offset. Seconds may
/// be left out. The result is in UTC; a time that UTC cannot hold is none.
pub(super) fn instant(text: &str) -> Option<OffsetDateTime> {
    let mut text = text.trim().to_owned();
    if text.len() == 10 {
        text.push_str("T00:00:00Z");
    } else if text
        .as_bytes()
        .get(16)
        .is_some_and(|byte| matches!(byte, b'Z' | b'+' | b'-'))
    {
        text.insert_str(16, ":00");
    }
    OffsetDateTime::parse(&text, &Rfc3339)
        .ok()?
        .checked_to_offset(UtcOffset::UTC)
}

/// The text a reader of the record sees: no frontmatter, HTML comment or code
/// block. The flag is set where a comment or a code block is never closed, so
/// that all after it is hidden.
pub(super) fn visible(source: &str) -> (String, bool) {
    let body = source
        .trim_start_matches('\u{feff}')
        .strip_prefix("---")
        .and_then(|rest| rest.split_once("\n---"))
        .map_or(source, |(_, body)| body);
    let mut unclosed = body
        .rsplit_once("<!--")
        .is_some_and(|(_, after)| !after.contains("-->"));
    let mut fence: Option<&str> = None;
    let mut kept = String::new();
    for line in without_comments(body).lines() {
        let start = line.trim_start();
        if let Some(open) = fence {
            if start.starts_with(open) {
                fence = None;
            }
            continue;
        }
        fence = ["```", "~~~"].into_iter().find(|f| start.starts_with(f));
        if fence.is_none() {
            kept.push_str(line);
            kept.push('\n');
        }
    }
    unclosed |= fence.is_some();
    (kept, unclosed)
}

/// Whether a comment or a code block of the record is never closed.
pub(super) fn is_unclosed(source: &str) -> bool {
    visible(source).1
}

/// The content of every `## <heading>` section, its subsections included.
pub(super) fn sections(source: &str, heading: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    let mut inside = false;
    for line in visible(source).0.lines() {
        if let Some(title) = line.strip_prefix("## ") {
            inside = title
                .trim()
                .trim_end_matches('#')
                .trim_end()
                .eq_ignore_ascii_case(heading);
            if inside {
                found.push(String::new());
            }
        } else if line.starts_with("# ") {
            inside = false;
        } else if inside && let Some(content) = found.last_mut() {
            content.push_str(line);
            content.push('\n');
        }
    }
    found
}

/// The list items of the sections of a name, without their marker.
pub(super) fn items(source: &str, heading: &str) -> Vec<String> {
    sections(source, heading)
        .iter()
        .flat_map(|content| content.lines())
        .filter_map(|line| {
            let line = line.trim_start();
            let numbered = line.trim_start_matches(|c: char| c.is_ascii_digit());
            line.strip_prefix(['-', '*', '+']).or_else(|| {
                (numbered.len() < line.len())
                    .then(|| numbered.strip_prefix(['.', ')']))
                    .flatten()
            })
        })
        .filter(|item| item.starts_with(char::is_whitespace))
        .map(|item| item.trim().to_owned())
        .collect()
}

/// The first line of the sections of a name, without its backticks, and whether
/// there is more than one such section.
pub(super) fn line(source: &str, heading: &str) -> (Option<String>, bool) {
    let found = sections(source, heading);
    let first = found
        .iter()
        .flat_map(|content| content.lines())
        .map(|line| line.trim().trim_matches('`').trim())
        .find(|line| !line.is_empty())
        .map(str::to_owned);
    (first, found.len() > 1)
}

/// What the sections of a name hold in tables.
pub(super) struct Rows {
    /// The cells of the asked columns, of every table that has them all. `None`
    /// if no table has them.
    pub(super) rows: Option<Vec<Vec<String>>>,
    /// Whether something is not read as intended: a second section, a row
    /// outside a table, or a table without the columns.
    pub(super) stray: bool,
}

/// Whether a line has a `|` outside inline code.
fn has_pipe(line: &str) -> bool {
    line.split('`').step_by(2).any(|part| part.contains('|'))
}

pub(super) fn table(source: &str, heading: &str, columns: &[&str]) -> Rows {
    let found = sections(source, heading);
    let mut stray = found.len() > 1;
    let mut rows: Option<Vec<Vec<String>>> = None;
    for content in &found {
        let mut read = 0;
        for table in parse_tables(content) {
            let places: Option<Vec<usize>> = columns
                .iter()
                .map(|column| {
                    table
                        .headers
                        .iter()
                        .position(|header| header.trim().eq_ignore_ascii_case(column))
                })
                .collect();
            let Some(places) = places else {
                continue;
            };
            // The header, the separator and the rows.
            read += table.rows.len() + 2;
            rows.get_or_insert_default()
                .extend(table.rows.iter().map(|row| {
                    places
                        .iter()
                        .map(|&place| {
                            row.get(place)
                                .map_or_default(|cell| cell.trim().trim_matches('`').to_owned())
                        })
                        .collect()
                }));
        }
        stray |= content.lines().filter(|line| has_pipe(line)).count() != read;
    }
    Rows { rows, stray }
}
