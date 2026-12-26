// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Which source belongs to a project nested below the scope (FR-030-AC-81).
//!
//! Trace ids are unique within one specification only, so a test of a nested
//! project that carries `FR-001-AC-1` says nothing about the outer `FR-001-AC-1`.

use std::collections::BTreeMap;
use std::path::Path;

use ix_trace_rs::implements;
use quire_rs::symbols::SymbolExtraction;
use quoin_quire_types::CoverageMatrixBinder;

use crate::ids::DOCUMENT_ROOT_DIR;

/// Take the symbols and files of nested projects out of `extraction`, and
/// return the tests among them.
#[implements("FR-030-AC-81")]
pub(crate) fn split_off(
    root: &Path,
    extraction: &mut SymbolExtraction,
) -> Vec<CoverageMatrixBinder> {
    let mut known = BTreeMap::new();
    let mut nested = |path: &str| {
        is_nested(path, &mut known, |documents| {
            declares_a_document(&root.join(documents))
        })
    };
    let (inner, outer): (Vec<_>, Vec<_>) = std::mem::take(&mut extraction.symbols)
        .into_iter()
        .partition(|symbol| nested(&symbol.path));
    extraction.symbols = outer;
    extraction.files.retain(|file| !nested(&file.path));
    extraction.lean_source_paths.retain(|path| !nested(path));
    inner
        .iter()
        .filter(|symbol| symbol.kind.binds_trace_ids())
        .map(binder)
        .collect()
}

/// One source symbol as the boundary carries it.
pub(crate) fn binder(symbol: &quire_rs::symbols::Symbol) -> CoverageMatrixBinder {
    CoverageMatrixBinder {
        path: symbol.path.clone(),
        line: u64::try_from(symbol.line).unwrap_or(u64::MAX),
        column: u64::try_from(symbol.column).unwrap_or(u64::MAX),
        qualified_name: symbol.qualified_name.clone(),
        kind: symbol.kind.as_str().to_owned(),
        ignored: symbol.ignored,
        gated: symbol.gated,
    }
}

/// Whether a folder of `path`, below the root itself, is a project of its own.
/// `declares` answers for the document root of one folder, so the rule is the
/// same over a working tree and over a Git revision.
pub(crate) fn is_nested(
    path: &str,
    known: &mut BTreeMap<String, bool>,
    mut declares: impl FnMut(&str) -> bool,
) -> bool {
    path.match_indices('/').any(|(end, _)| {
        let folder = path.get(..end).unwrap_or_default();
        if let Some(found) = known.get(folder) {
            return *found;
        }
        let found = declares(&format!("{folder}/{DOCUMENT_ROOT_DIR}"));
        known.insert(folder.to_owned(), found);
        found
    })
}

/// Whether a Markdown file below `folder` opens with frontmatter that has an `id`.
/// A `spec/` folder of tests, as some languages name it, holds none.
fn declares_a_document(folder: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return false;
    };
    entries.filter_map(Result::ok).any(|entry| {
        let path = entry.path();
        match entry.file_type() {
            // A link is not followed, so a cycle of links ends here.
            Ok(kind) if kind.is_dir() => declares_a_document(&path),
            Ok(kind) if kind.is_file() => {
                path.extension().is_some_and(|extension| extension == "md") && has_id(&path)
            }
            _ => false,
        }
    })
}

fn has_id(path: &Path) -> bool {
    std::fs::read_to_string(path).is_ok_and(|text| opens_with_an_id(&text))
}

/// Whether Markdown opens with frontmatter that has an `id`.
#[must_use]
pub fn opens_with_an_id(text: &str) -> bool {
    let mut lines = text.lines();
    lines.next() == Some("---")
        && lines
            .take_while(|line| *line != "---")
            .any(|line| line.starts_with("id:"))
}
