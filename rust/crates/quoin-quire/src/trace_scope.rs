// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The scope rule of the matrix walk, asked about one path of one revision
//! (FR-272-AC-13).

use std::collections::BTreeMap;
use std::fs::{create_dir_all, write};
use std::path::{Component, Path};

use ix_trace_rs::implements;

/// Why the matrix walk would not bind the marks of a source file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Outside {
    /// The file belongs to a project below the scope (FR-030-AC-81).
    #[error("the file belongs to a nested project")]
    NestedProject,
    /// The walk does not keep the file: a `source_exclude` glob, a hidden or
    /// ignored path, a template tree or a Go file that the `go` command ignores.
    #[error(
        "the source walk of `quoin matrix` leaves the file out \
         (source_exclude, an ignore file or a hidden path)"
    )]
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
    /// Markdown document with an `id`. `ignore_file` reads an ignore file of
    /// this revision by its path, and answers `None` where there is none.
    ///
    /// # Errors
    /// An ignore file cannot be read, or the temporary tree on which the walk
    /// is asked cannot be written.
    #[implements("FR-272-AC-13")]
    pub fn outside(
        &mut self,
        path: &str,
        declares_a_document: impl FnMut(&str) -> bool,
        ignore_file: impl FnMut(&str) -> std::io::Result<Option<String>>,
    ) -> std::io::Result<Option<Outside>> {
        if crate::nested::is_nested(path, &mut self.nested, declares_a_document) {
            return Ok(Some(Outside::NestedProject));
        }
        let kept = walk_keeps(path, self.source_exclude, ignore_file)?;
        Ok((!kept).then_some(Outside::Excluded))
    }
}

/// The ignore files that the walk reads in a folder.
const IGNORE_FILES: [&str; 2] = [".gitignore", ".ignore"];

/// Ask Quire's own walk, over a tree that holds `path` and the ignore files
/// above it, so the rules are the engine's and not a copy of them. Quire has no
/// function that answers this for a path alone.
fn walk_keeps(
    path: &str,
    source_exclude: &[String],
    mut ignore_file: impl FnMut(&str) -> std::io::Result<Option<String>>,
) -> std::io::Result<bool> {
    let relative = Path::new(path);
    // A Git tree can name a path that leaves the folder; nothing is written for it.
    if !relative
        .components()
        .all(|part| matches!(part, Component::Normal(_)))
    {
        return Ok(false);
    }
    let root = tempfile::tempdir()?;
    let file = root.path().join(relative);
    if let Some(folder) = file.parent() {
        create_dir_all(folder)?;
    }
    let folders = std::iter::once(0).chain(path.match_indices('/').map(|(end, _)| end + 1));
    for folder in folders.map(|end| path.get(..end).unwrap_or_default()) {
        for name in IGNORE_FILES {
            let name = format!("{folder}{name}");
            if let Some(text) = ignore_file(&name)? {
                write(root.path().join(&name), text)?;
            }
        }
    }
    // A byte that is no UTF-8, so the walk names a file that it keeps as
    // unreadable whatever its language, also one that would hold no symbol.
    write(&file, [0xff])?;
    let walked = quire_rs::symbols::extract_tree_scoped(root.path(), &[], source_exclude);
    Ok(walked.lean_source_paths.contains(path)
        || walked
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.path == path))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use ix_trace_rs::trace;

    use super::{Outside, TraceScope};

    #[trace("FR-272-AC-13")]
    #[test]
    fn a_file_is_in_scope_only_when_the_walk_keeps_it() {
        let ignore_files = BTreeMap::from([
            (".gitignore", "build/\n"),
            ("src/.gitignore", "generated.*\n"),
            ("lib/.ignore", "pump.cpp\n"),
        ]);
        let excluded = ["fixtures/**".to_owned()];
        let mut scope = TraceScope::new(&excluded);
        let mut outside = |path: &str| {
            scope
                .outside(
                    path,
                    |_| false,
                    |name| Ok(ignore_files.get(name).map(|text| (*text).to_owned())),
                )
                .expect("a temporary tree")
        };
        for kept in [
            "src/pump.cpp",
            "src/pump.h",
            "src/lib.rs",
            "web/app.js",
            "generated.cpp",
        ] {
            assert_eq!(outside(kept), None, "{kept}");
        }
        for left_out in [
            "fixtures/pump.cpp",
            ".tools/pump.cpp",
            "src/.pump.cpp",
            "build/pump.cpp",
            "src/generated.cpp",
            "lib/pump.cpp",
            "vendor/pump.go",
            "../pump.cpp",
        ] {
            assert_eq!(outside(left_out), Some(Outside::Excluded), "{left_out}");
        }
    }
}
