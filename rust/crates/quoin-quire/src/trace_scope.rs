// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The scope rule of the matrix walk, asked about one path of one revision
//! (FR-272-AC-13).

use std::collections::BTreeMap;
use std::fs::{File, create_dir_all};
use std::path::{Component, Path};

use ix_trace_rs::implements;

/// Why the matrix walk would not bind the marks of a source file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Outside {
    /// The file belongs to a project below the scope (FR-030-AC-81).
    #[error("the file belongs to a nested project")]
    NestedProject,
    /// The walk skips the file: a `source_exclude` glob, a template tree or a
    /// Go file that the `go` command ignores.
    #[error("the source walk of `quoin matrix` leaves the file out (source_exclude)")]
    Excluded,
}

/// The trace scope of one revision.
#[derive(Debug)]
pub struct TraceScope<'a> {
    source_exclude: &'a [String],
    nested: BTreeMap<String, bool>,
}

impl<'a> TraceScope<'a> {
    /// The scope under the model's `source_exclude`.
    #[must_use]
    pub fn new(source_exclude: &'a [String]) -> Self {
        Self {
            source_exclude,
            nested: BTreeMap::new(),
        }
    }

    /// Why `path`, relative to the repository root, is outside the scope.
    /// `declares_a_document` says whether a folder of this revision holds a
    /// Markdown document with an `id`.
    ///
    /// # Errors
    /// The temporary tree on which the walk is asked cannot be written.
    #[implements("FR-272-AC-13")]
    pub fn outside(
        &mut self,
        path: &str,
        declares_a_document: impl FnMut(&str) -> bool,
    ) -> std::io::Result<Option<Outside>> {
        if crate::nested::is_nested(path, &mut self.nested, declares_a_document) {
            return Ok(Some(Outside::NestedProject));
        }
        Ok(walk_leaves_out(path, self.source_exclude)?.then_some(Outside::Excluded))
    }
}

/// Ask Quire's own walk, over a tree that holds `path` alone, so the glob rules
/// are the engine's and not a copy of them.
fn walk_leaves_out(path: &str, source_exclude: &[String]) -> std::io::Result<bool> {
    let relative = Path::new(path);
    // A Git tree can name a path that leaves the folder; nothing is written for it.
    if !relative
        .components()
        .all(|part| matches!(part, Component::Normal(_)))
    {
        return Ok(true);
    }
    let root = tempfile::tempdir()?;
    let file = root.path().join(relative);
    if let Some(folder) = file.parent() {
        create_dir_all(folder)?;
    }
    File::create(&file)?;
    let walked = quire_rs::symbols::extract_tree_scoped(root.path(), &[], source_exclude);
    Ok(walked.excluded_source_files > 0)
}
