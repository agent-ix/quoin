// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Every trace mark on the symbols of a revision's sources (FR-272-AC-14).
//! Quire's impact report names the changed symbols and what they implement,
//! not what a changed test verifies, and it says nothing about most marks that
//! sit on a symbol whose kind does not bind them.
//!
//! What binds is what Quire's binder reads. A mark that does not bind has no
//! such authority, so it is one only where it stands as a mark, which
//! [`as_the_other_kind`] arranges, and names an id, which [`IdSpellings`]
//! decides.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use ix_trace_rs::implements;
use quire_rs::impact::SourceSnapshot;
use quire_rs::symbols::{SymbolExtraction, SymbolKind, extract_file, language_of, trace};
use quire_rs::traceability::TraceabilityModel;

/// A symbol of one file: its path, qualified name and first line.
pub type SymbolSite = (String, String, usize);

/// A test: its path and qualified name.
pub type TestName = (String, String);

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
    /// functions that Quire's impact report calls a test, which can differ from
    /// the file read alone: a `RUN_TEST` in another file makes a C function one.
    /// `ids` are the ids of the specifications under comparison.
    #[must_use]
    #[implements("FR-272-AC-14")]
    pub fn read(
        snapshot: &SourceSnapshot,
        model: &TraceabilityModel,
        tests: &BTreeSet<TestName>,
        ids: &BTreeSet<String>,
    ) -> Self {
        let spellings = IdSpellings::of(ids);
        let mut marks = Self::default();
        for (path, source) in &snapshot.files {
            let Some(language) = language_of(Path::new(path)) else {
                continue;
            };
            let mut extraction = extract_file(path, language, source);
            marks.add(&extraction, model, |_| Some(true));
            if register(&mut extraction, tests) {
                marks.add(&extraction, model, |_| Some(true));
            }
            as_the_other_kind(&mut extraction);
            marks.add(&extraction, model, |id| {
                spellings.admit(id).then_some(false)
            });
        }
        marks
    }

    /// Add what the binder reads in `extraction`. `binds` says whether a mark
    /// with this id binds, or `None` where it is no mark.
    fn add(
        &mut self,
        extraction: &SymbolExtraction,
        model: &TraceabilityModel,
        binds: impl Fn(&str) -> Option<bool>,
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
            let Some(binds) = binds(&id) else {
                continue;
            };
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
        self.0.get(site).into_iter().flatten().map(as_mark)
    }

    /// The marks of each test of `path` with this qualified name. Overloads and
    /// repeated titles share a name.
    #[implements("FR-272-AC-17")]
    pub fn of_test<'a>(
        &'a self,
        path: &str,
        name: &str,
    ) -> impl Iterator<Item = (&'a SymbolSite, Mark<'a>)> {
        let first = (path.to_owned(), name.to_owned(), 0);
        let last = (path.to_owned(), name.to_owned(), usize::MAX);
        self.0
            .range(first..=last)
            .flat_map(|(site, marks)| marks.iter().map(move |mark| (site, as_mark(mark))))
    }
}

fn as_mark<'a>(((kind, id), binds): (&'a (MarkKind, String), &'a bool)) -> Mark<'a> {
    Mark {
        kind: *kind,
        id,
        binds: *binds,
    }
}

/// Make a test of each function that `tests` names, and say whether there was one.
fn register(extraction: &mut SymbolExtraction, tests: &BTreeSet<TestName>) -> bool {
    let mut found = false;
    for symbol in &mut extraction.symbols {
        let test = (symbol.path.clone(), symbol.qualified_name.clone());
        if symbol.kind == SymbolKind::Function && tests.contains(&test) {
            symbol.kind = SymbolKind::TestFunction;
            found = true;
        }
    }
    found
}

/// Make a test of each production symbol and the reverse, so the binder reads
/// the marks that do not bind, and leave it only the places where a mark stands:
/// the attributes, macros and tag calls that the adapter lists for the symbol,
/// and the comments attached to it. A form without a syntax reads the source
/// text of a symbol, so that text keeps nothing but those comments. The body and
/// the string literals are gone from it.
fn as_the_other_kind(extraction: &mut SymbolExtraction) {
    let mut attached: BTreeMap<&str, BTreeMap<usize, String>> = BTreeMap::new();
    for symbol in &mut extraction.symbols {
        symbol.kind = if symbol.kind.carries_implements() {
            SymbolKind::TestFunction
        } else if symbol.kind.binds_trace_ids() {
            SymbolKind::Function
        } else {
            symbol.kind
        };
        symbol.end_line = symbol.line;
        let lines = attached.entry(symbol.path.as_str()).or_default();
        for comment in &symbol.tag_comments {
            for (line, text) in (comment.line..).zip(comment.text.lines()) {
                let kept = lines.entry(line).or_default();
                kept.push_str(text);
                kept.push(' ');
            }
        }
    }
    for file in &mut extraction.files {
        let lines = attached.remove(file.path.as_str()).unwrap_or_default();
        file.source = (1..=file.source.lines().count())
            .map(|line| lines.get(&line).map_or("", String::as_str))
            .collect::<Vec<_>>()
            .join("\n");
    }
}

/// The spellings that make the argument of an unbound mark an id: one that
/// Quire accepts, or one that differs from an id of the specifications only in
/// its letter case, its separators and its numbers.
#[derive(Debug)]
struct IdSpellings(BTreeSet<String>);

impl IdSpellings {
    fn of(ids: &BTreeSet<String>) -> Self {
        Self(ids.iter().map(|id| folded(id)).collect())
    }

    fn admit(&self, text: &str) -> bool {
        // An address, `ix://<org>/<repo>/<id>`, ends in the id.
        let id = text.rsplit('/').next().unwrap_or(text);
        self.0.contains(&folded(id)) || holds_a_numbered_kind(id)
    }
}

/// `id` as Quire compares ids, without case and separators, with `#` for each
/// number: `FR-001-AC-2` and `fr_7_ac_12` are both `FR#AC#`.
fn folded(id: &str) -> String {
    let mut out = String::new();
    let mut in_number = false;
    for c in id.chars() {
        if !c.is_ascii_digit() {
            out.extend(c.is_ascii_alphanumeric().then(|| c.to_ascii_uppercase()));
        } else if !in_number {
            out.push('#');
        }
        in_number = c.is_ascii_digit();
    }
    out
}

/// Whether `id` holds a kind with its number, as in `FR-001`, `StR-004-VC-1`,
/// `CODE-R11`, `interface_004` or, with the name of a repository before it,
/// `FSpec-FR-001`. A kind starts with a capital, which tells it from a name such
/// as `fetch-page-2`.
fn holds_a_numbered_kind(id: &str) -> bool {
    let is_kind = |text: &str| {
        text.len() > 1
            && text.starts_with(|c: char| c.is_ascii_uppercase())
            && text.chars().all(|c| c.is_ascii_alphabetic())
    };
    let is_number = |text: &str| {
        text.starts_with(|c: char| c.is_ascii_uppercase() || c.is_ascii_digit())
            && text.contains(|c: char| c.is_ascii_digit())
            && text.chars().all(|c| c.is_ascii_alphanumeric())
    };
    let of_an_object = id
        .strip_prefix("interface_")
        .is_some_and(|number| number.starts_with(|c: char| c.is_ascii_digit()));
    let parts: Vec<&str> = id.split('-').collect();
    of_an_object
        || parts
            .windows(2)
            .any(|pair| matches!(pair, [kind, number] if is_kind(kind) && is_number(number)))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use ix_trace_rs::trace;

    use super::IdSpellings;

    #[trace("FR-272-AC-14")]
    #[test]
    fn an_unbound_mark_names_an_id_in_a_spelling_near_to_one() {
        let ids = ["FR-002", "FR-002-AC-1", "interface_004-AC-1"].map(str::to_owned);
        let spellings = IdSpellings::of(&BTreeSet::from(ids));
        for id in [
            "FR-002-AC-1",
            "FR-999-AC-12",
            "fr-002-ac-1",
            "FR_002_AC_1",
            "FR.002",
            "fr002ac1",
            "FSpec-FR-002-AC-1",
            "ix://example/shop/fr-002",
            "NFR-002-M-1",
            "SUITE-12",
            "CODE-R11",
            "interface_004",
        ] {
            assert!(spellings.admit(id), "{id}");
        }
        for name in [
            "",
            "do",
            "load page",
            "load_v2",
            "fetch-page-2",
            "http-2",
            "short_name = true",
            "level = 3",
            "A-1",
            "FR",
            "FR-new",
        ] {
            assert!(!spellings.admit(name), "{name}");
        }
    }
}
