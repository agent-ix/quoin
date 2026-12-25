// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The ids that the test tags of a revision's sources verify (FR-272-AC-14).
//! Quire's impact report names the changed symbols and what they implement,
//! not what a changed test verifies.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use ix_trace_rs::implements;
use quire_rs::impact::SourceSnapshot;
use quire_rs::symbols::{extract_file, language_of, trace};
use quire_rs::traceability::TraceabilityModel;

/// The ids that each test of a snapshot verifies.
#[derive(Debug, Default)]
pub struct VerifiedIds(BTreeMap<(String, String, usize), BTreeSet<String>>);

impl VerifiedIds {
    /// Read and bind each file alone, as Quire's impact engine reads them.
    #[must_use]
    #[implements("FR-272-AC-14")]
    pub fn read(snapshot: &SourceSnapshot, model: &TraceabilityModel) -> Self {
        let mut ids = Self::default();
        for (path, source) in &snapshot.files {
            let Some(language) = language_of(Path::new(path)) else {
                continue;
            };
            for edge in trace::bind(&extract_file(path, language, source), model).verifies {
                ids.0
                    .entry((edge.path, edge.symbol_id, edge.line))
                    .or_default()
                    .insert(edge.trace_id);
            }
        }
        ids
    }

    /// The ids of the symbol `id` of `path` that starts on `line`.
    pub fn of(&self, path: &str, id: &str, line: usize) -> impl Iterator<Item = &str> {
        self.0
            .get(&(path.to_owned(), id.to_owned(), line))
            .into_iter()
            .flatten()
            .map(String::as_str)
    }
}
