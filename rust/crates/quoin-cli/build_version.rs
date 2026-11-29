// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Resolve the version baked into the CLI, shared by `build.rs` and its
//! regression test.

use std::path::Path;
use std::process::Command;

use ix_trace_rs::implements;

/// Describe `dir` from its release tags only, so a `plugin-v*` tag never names
/// the CLI build.
#[implements("FR-002-AC-4")]
pub(crate) fn resolve_version(dir: &Path, package_version: &str) -> String {
    let described = Command::new("git")
        .current_dir(dir)
        .args(["describe", "--tags", "--match", "v[0-9]*"])
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| String::from_utf8(output.stdout).ok());
    normalize_version(described.as_deref(), package_version)
}

/// The commit `dir` is built from, when that build is a release: `dir` holds
/// tracked files, the tree has no modified or untracked file and `HEAD` is
/// exactly at a release tag. `None` when it is not, or Git cannot say, as in a
/// source archive or a checkout without tags (FR-237).
#[implements("FR-237-CON-3")]
pub(crate) fn release_revision(dir: &Path) -> Option<String> {
    git_output(dir, &["ls-files", "--error-unmatch", "--", "."])?;
    release_tag(dir)?;
    let changes = git_output(dir, &["status", "--porcelain", "--untracked-files=normal"])?;
    if !changes.trim().is_empty() {
        return None;
    }
    let head = git_output(dir, &["rev-parse", "HEAD"])?;
    Some(head.trim().to_owned()).filter(|head| !head.is_empty())
}

/// The release tag `HEAD` of `dir` is exactly at.
pub(crate) fn release_tag(dir: &Path) -> Option<String> {
    git_output(
        dir,
        &["describe", "--exact-match", "--tags", "--match", "v[0-9]*"],
    )
}

/// The standard output of a Git command that succeeded in `dir`.
fn git_output(dir: &Path, args: &[&str]) -> Option<String> {
    Command::new("git")
        .current_dir(dir)
        .args(args)
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| String::from_utf8(output.stdout).ok())
}

/// Strip the leading `v` from a description, or fall back to the package
/// version when there is none.
#[implements("FR-002-AC-3")]
#[implements("FR-002-AC-4")]
pub(crate) fn normalize_version(described: Option<&str>, package_version: &str) -> String {
    described
        .map(|version| version.trim().trim_start_matches('v'))
        .filter(|version| !version.is_empty())
        .unwrap_or(package_version)
        .to_owned()
}
