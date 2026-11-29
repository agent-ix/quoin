// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The git reads behind an evidence trust decision (FR-093, FR-116). Local
//! repository state that rewrites an object or hides a work-tree file must not
//! change the answer.

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::io::{Seek, Write};
use std::process::{Command, Output, Stdio};

use ix_trace_rs::implements;

/// Git reading the objects and files as they are: no replacement refs or
/// grafts, and no monitor or cache that answers for the work tree.
#[implements("FR-116-AC-22")]
pub(crate) fn command(repo: impl AsRef<OsStr>, arguments: &[impl AsRef<OsStr>]) -> Command {
    let mut command = Command::new("git");
    command
        .env("GIT_NO_REPLACE_OBJECTS", "1")
        .env("GIT_GRAFT_FILE", "/dev/null")
        .arg("-C")
        .arg(repo)
        .args([
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.untrackedCache=false",
        ])
        .args(arguments);
    command
}

fn run(repo: &str, arguments: &[&str]) -> Option<Output> {
    command(repo, arguments).output().ok()
}

/// The standard output of a command that succeeded.
pub(crate) fn read(repo: &str, arguments: &[&str]) -> Option<Vec<u8>> {
    let output = run(repo, arguments)?;
    output.status.success().then_some(output.stdout)
}

fn entries(output: &[u8]) -> impl Iterator<Item = &[u8]> {
    output
        .split(|byte| *byte == 0)
        .filter(|entry| !entry.is_empty())
}

/// Whether the index hides no work-tree file: an assume-unchanged (lower-case
/// tag) or skip-worktree (`S`) entry is never compared.
#[implements("FR-116-AC-22")]
pub(crate) fn index_is_compared(repo: &str) -> Option<bool> {
    let listed = read(repo, &["ls-files", "-v", "-z", "--", ":/"])?;
    Some(!entries(&listed).any(|entry| {
        entry
            .first()
            .is_some_and(|tag| *tag == b'S' || tag.is_ascii_lowercase())
    }))
}

/// Whether every untracked entry of the material is ignored by a committed
/// `.gitignore`. A rule from `.git/info/exclude`, the user's excludes file or an
/// uncommitted `.gitignore` hides nothing. The caller refuses an edited tracked
/// `.gitignore`.
#[implements("FR-116-AC-22")]
pub(crate) fn untracked_are_ignored(repo: &str, pathspecs: &[&str]) -> Option<bool> {
    let mut listing = vec![
        "ls-files",
        "-z",
        "--others",
        "--directory",
        "--no-empty-directory",
        "--",
    ];
    listing.extend_from_slice(pathspecs);
    let untracked = read(repo, &listing)?;
    let count = entries(&untracked).count();
    if count == 0 {
        return Some(true);
    }
    let committed = read(
        repo,
        &[
            "ls-files",
            "-z",
            "--full-name",
            "--",
            ":(top,glob)**/.gitignore",
        ],
    )?;
    let committed = entries(&committed).collect::<BTreeSet<_>>();
    let mut input = tempfile::tempfile().ok()?;
    input.write_all(&untracked).ok()?;
    input.rewind().ok()?;
    let matched = command(repo, &["check-ignore", "-v", "-z", "--stdin"])
        .stdin(Stdio::from(input))
        .output()
        .ok()?;
    if !matches!(matched.status.code(), Some(0 | 1)) {
        return None;
    }
    // Four fields per matched path: source, line, pattern and path.
    let fields = matched.stdout.split(|byte| *byte == 0).collect::<Vec<_>>();
    let ignored = fields
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|[source, _, pattern, _]| committed.contains(source) && !pattern.starts_with(b"!"))
        .count();
    Some(ignored == count)
}
