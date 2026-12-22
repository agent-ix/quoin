// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The examples in Rust documentation, which `cargo test` runs as tests and
//! names by file and line.

use std::collections::HashMap;

use ix_trace_rs::implements;

use super::proof::Found;
use super::{StandIn, stand_in_names};
use crate::error::EvidenceError;
use crate::source::EvidenceSource;

/// The lines of the files that hold an example, read once.
pub(super) struct Examples<'s, S: ?Sized> {
    source: &'s S,
    lines: HashMap<String, Vec<String>>,
}

impl<'s, S: EvidenceSource + ?Sized> Examples<'s, S> {
    pub(super) fn new(source: &'s S) -> Self {
        let lines = HashMap::new();
        Self { source, lines }
    }

    /// The example that opens on the 1-based `line` of each of these files.
    #[implements("FR-032-AC-48")]
    pub(super) fn read(
        &mut self,
        paths: &[String],
        line: usize,
    ) -> Result<Vec<Found>, EvidenceError> {
        let mut found = Vec::new();
        for path in paths {
            if !self.lines.contains_key(path) {
                let text = self.source.source_text(path)?;
                let lines = text.lines().map(str::to_owned).collect();
                self.lines.insert(path.clone(), lines);
            }
            let lines = self.lines.get(path).map_or(&[][..], Vec::as_slice);
            if is_opening(lines, line) {
                let end = closing(lines, line);
                found.push(Found {
                    path: path.clone(),
                    stand_ins: end.map(|end| stand_ins(lines, line, end)),
                });
            }
        }
        Ok(found)
    }
}

/// A line of documentation without its comment sign.
fn documentation(line: &str) -> Option<&str> {
    let line = line.trim();
    ["///", "//!", "*"]
        .iter()
        .find_map(|sign| line.strip_prefix(sign))
        .map(str::trim)
}

/// The backticks or tildes that open or close an example.
fn fence(text: &str) -> Option<&str> {
    let sign = text
        .chars()
        .next()
        .filter(|sign| matches!(sign, '`' | '~'))?;
    let length = text.len() - text.trim_start_matches(sign).len();
    text.get(..length).filter(|_| length >= 3)
}

/// The line at an index, as documentation reads.
fn text_at(lines: &[String], at: usize) -> Option<&str> {
    let line = lines.get(at)?;
    Some(documentation(line).unwrap_or(line.trim()))
}

/// Whether an example opens on this 1-based line. A fence closes an example or
/// opens one, by the ones before it.
fn is_opening(lines: &[String], line: usize) -> bool {
    let Some(at) = line.checked_sub(1) else {
        return false;
    };
    let before = lines.get(..at).unwrap_or_default().iter().rev();
    let documented = before.take_while(|line| documentation(line).is_some());
    let mut open: Option<&str> = None;
    for text in (at - documented.count()..at).filter_map(|at| text_at(lines, at)) {
        open = match open {
            Some(known) if closes(text, known) => None,
            Some(known) => Some(known),
            None => fence(text),
        };
    }
    open.is_none() && text_at(lines, at).and_then(fence).is_some()
}

/// The 0-based line that closes the example that opens on this 1-based one.
fn closing(lines: &[String], line: usize) -> Option<usize> {
    let open = text_at(lines, line.checked_sub(1)?).and_then(fence)?;
    let mut later = line..lines.len();
    later.find(|at| text_at(lines, *at).is_some_and(|text| closes(text, open)))
}

fn closes(text: &str, open: &str) -> bool {
    text.starts_with(open) && fence(text) == Some(text)
}

fn stand_ins(lines: &[String], line: usize, end: usize) -> Vec<StandIn> {
    let numbered = lines.iter().zip(1_u64..).take(end).skip(line);
    numbered
        .flat_map(|(text, number)| {
            stand_in_names(text).map(move |(_, name)| StandIn {
                name: name.to_owned(),
                line: number,
            })
        })
        .collect()
}
