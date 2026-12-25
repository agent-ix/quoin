// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The suite registry of a test repository. A run of a suite that
//! `spec/evidence/suites.md` does not declare is refused (FR-030-AC-80).

#![allow(
    clippy::unwrap_used,
    reason = "a fixture that cannot be written fails the test"
)]

use std::fs;
use std::path::Path;

/// Declare `suites` in the suite registry of the repository at `root`, keeping
/// what it already declares.
pub(crate) fn declare_suites<S: AsRef<str>>(root: &Path, suites: &[S]) {
    let folder = root.join("spec/evidence");
    fs::create_dir_all(&folder).unwrap();
    let path = folder.join("suites.md");
    let mut registry =
        fs::read_to_string(&path).unwrap_or_else(|_| "## Suites\n\n| ID |\n|----|\n".to_owned());
    for suite in suites {
        registry.push_str("| ");
        registry.push_str(suite.as_ref());
        registry.push_str(" |\n");
    }
    fs::write(path, registry).unwrap();
}

/// Whether the store of the repository at `root` holds nothing but its registry,
/// which is what a refused recording leaves.
#[allow(dead_code, reason = "not every test target asks")]
pub(crate) fn holds_only_the_registry(root: &Path) -> bool {
    let entries = fs::read_dir(root.join("spec/evidence")).unwrap();
    entries
        .map(|entry| entry.unwrap().file_name())
        .eq(["suites.md"])
}
