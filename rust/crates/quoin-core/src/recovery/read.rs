// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Values and sections of the recovery records.

use quoin_quire::contract_impact::{parse_document, parse_tables};
use serde_json::{Map, Value};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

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
/// be left out.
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
    OffsetDateTime::parse(&text, &Rfc3339).ok()
}

/// The content of the `## <heading>` section, without its HTML comments.
fn section(source: &str, heading: &str) -> Option<String> {
    let document = parse_document(source);
    let mut queue: Vec<_> = document.sections.iter().collect();
    while let Some(section) = queue.pop() {
        if section.level == 2 && section.heading.eq_ignore_ascii_case(heading) {
            return Some(without_comments(&section.content));
        }
        queue.extend(&section.children);
    }
    None
}

fn without_comments(mut text: &str) -> String {
    let mut kept = String::new();
    while let Some((before, rest)) = text.split_once("<!--") {
        kept.push_str(before);
        text = rest.split_once("-->").map_or("", |(_, after)| after);
    }
    kept.push_str(text);
    kept
}

/// The first line of a section, without its backticks.
pub(super) fn line(source: &str, heading: &str) -> Option<String> {
    section(source, heading)?
        .lines()
        .map(|line| line.trim().trim_matches('`').trim())
        .find(|line| !line.is_empty())
        .map(str::to_owned)
}

/// The rows of the first table of a section that has all of `columns`, with the
/// cells of those columns. `None` if there is no such table.
pub(super) fn table(source: &str, heading: &str, columns: &[&str]) -> Option<Vec<Vec<String>>> {
    let content = section(source, heading)?;
    parse_tables(&content).into_iter().find_map(|table| {
        let places: Vec<usize> = columns
            .iter()
            .map(|column| {
                table
                    .headers
                    .iter()
                    .position(|header| header.trim().eq_ignore_ascii_case(column))
            })
            .collect::<Option<_>>()?;
        Some(
            table
                .rows
                .iter()
                .map(|row| {
                    places
                        .iter()
                        .map(|&place| {
                            row.get(place)
                                .map(|cell| cell.trim().trim_matches('`').to_owned())
                                .unwrap_or_default()
                        })
                        .collect()
                })
                .collect(),
        )
    })
}
