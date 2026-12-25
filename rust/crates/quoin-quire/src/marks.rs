// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Every trace mark on the symbols of a revision's sources (FR-272-AC-14).
//! Quire's impact report names the changed symbols and what they implement,
//! not what a changed test verifies, and it says nothing about a mark that
//! sits on a symbol whose kind does not bind it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use ix_trace_rs::implements;
use quire_rs::impact::SourceSnapshot;
use quire_rs::symbols::{SymbolExtraction, SymbolKind, extract_file, language_of, trace};
use quire_rs::traceability::{SourceLanguage, TraceabilityModel};

/// A symbol of one file: its path, qualified name and first line.
pub type SymbolSite = (String, String, usize);

/// What a mark says about its requirement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum MarkKind {
    /// The code is what the requirement is about.
    Implements,
    /// The test fails when the behaviour breaks.
    Verifies,
}

/// One trace mark on a symbol.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mark<'a> {
    /// The relation that the mark states.
    pub kind: MarkKind,
    /// The id, as written.
    pub id: &'a str,
    /// Whether the mark binds on this symbol.
    pub binds: bool,
}

/// The marks of each symbol of a snapshot, each with whether it binds.
#[derive(Debug, Default)]
pub struct TraceMarks(BTreeMap<SymbolSite, BTreeMap<(MarkKind, String), bool>>);

impl TraceMarks {
    /// Read the marks of each file alone with Quire's binder. `tests` are the
    /// symbols that Quire's impact report calls a test, which can differ from
    /// the file read alone: a `RUN_TEST` in another file makes a C function one.
    #[must_use]
    #[implements("FR-272-AC-14")]
    pub fn read(
        snapshot: &SourceSnapshot,
        model: &TraceabilityModel,
        tests: &BTreeSet<SymbolSite>,
    ) -> Self {
        let mut marks = Self::default();
        for (path, source) in &snapshot.files {
            let Some(language) = language_of(Path::new(path)) else {
                continue;
            };
            let mut extraction = extract_file(path, language, source);
            marks.add(&extraction, model, |_, _| true);
            // The binder reads an implements mark on production code only and a
            // test tag on a test only, so read each symbol as the other too.
            // What only this reading finds binds on a test that the report
            // calls one, and nowhere else.
            for symbol in &mut extraction.symbols {
                symbol.kind = match symbol.kind {
                    // A TypeScript test tag is a plain call, `trace("..")`, which
                    // production code also writes for logging.
                    SymbolKind::Function if language != SourceLanguage::Typescript => {
                        SymbolKind::TestFunction
                    }
                    SymbolKind::TestFunction => SymbolKind::Function,
                    other => other,
                };
            }
            marks.add(&extraction, model, |kind, site| {
                kind == MarkKind::Verifies && tests.contains(site)
            });
        }
        marks
    }

    fn add(
        &mut self,
        extraction: &SymbolExtraction,
        model: &TraceabilityModel,
        binds: impl Fn(MarkKind, &SymbolSite) -> bool,
    ) {
        let graph = trace::bind(extraction, model);
        let implemented = graph.implements.into_iter().map(|edge| {
            let site = (edge.path, edge.symbol, edge.line);
            (site, MarkKind::Implements, edge.trace_id)
        });
        let verified = graph.verifies.into_iter().map(|edge| {
            let site = (edge.path, edge.symbol, edge.line);
            (site, MarkKind::Verifies, edge.trace_id)
        });
        for (site, kind, id) in implemented.chain(verified) {
            let binds = binds(kind, &site);
            *self
                .0
                .entry(site)
                .or_default()
                .entry((kind, id))
                .or_default() |= binds;
        }
    }

    /// The marks of the symbol at `site`.
    pub fn of(&self, site: &SymbolSite) -> impl Iterator<Item = Mark<'_>> {
        self.0
            .get(site)
            .into_iter()
            .flatten()
            .map(|((kind, id), binds)| Mark {
                kind: *kind,
                id,
                binds: *binds,
            })
    }
}
