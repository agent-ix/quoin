// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Whether the commit an analysis run was made on is still current in the
//! checkout (FR-184). Its record can only be committed afterwards, so the
//! selected HEAD is normally a later commit than the performed one.

use std::collections::BTreeSet;
use std::io::{Seek, Write};
use std::path::{Component, Path};
use std::process::{Command, Output, Stdio};

use ix_trace_rs::implements;
use quoin_evidence::observation::Invocation;
use quoin_evidence::paths::{
    ANALYSIS_REPORTS_DIR, CUSTOMER_ARTIFACTS_DIR, EXPERIMENTS_DIR, MOCK_INSPECTIONS_DIR,
    OPERATIONAL_EVIDENCE_DIR, RUNS_DIR, SCANS_DIR, SCENARIOS_DIR, TRUST_DIR, bindings_path,
};

use crate::analysis_evidence::valid_object_id;
use crate::manual_acts::{INSPECTIONS_DIR, WAIVERS_DIR, complete_history};

/// The record families of the store, relative to the store root.
const RECORD_FAMILIES: [&str; 9] = [
    RUNS_DIR,
    ANALYSIS_REPORTS_DIR,
    SCANS_DIR,
    MOCK_INSPECTIONS_DIR,
    TRUST_DIR,
    EXPERIMENTS_DIR,
    OPERATIONAL_EVIDENCE_DIR,
    SCENARIOS_DIR,
    CUSTOMER_ARTIFACTS_DIR,
];
/// Where a signed observation bundle kept in the checkout lives.
const OBSERVATIONS_DIR: &str = "spec/evidence/observations";
/// The checkout of this repository on a GitHub-hosted runner, where the
/// analysis act runs (FR-184).
const RUNNER_WORKSPACE: &str = "/home/runner/work/quoin/quoin/";

/// The evidence records, relative to the repository. Everything else in the
/// checkout, the authored `suites.md` and `inspections.md` among it, is
/// analysed material. The set is fixed: no caller input extends it.
fn records() -> Vec<String> {
    let mut records = RECORD_FAMILIES
        .iter()
        .map(|family| format!("spec/evidence/{family}"))
        .collect::<Vec<_>>();
    records.extend([
        INSPECTIONS_DIR.to_owned(),
        WAIVERS_DIR.to_owned(),
        OBSERVATIONS_DIR.to_owned(),
        format!("spec/evidence/{}", bindings_path()),
    ]);
    records
}

/// Git reading the objects and files as they are: no replacement refs, and no
/// monitor or cache that answers for the work tree.
fn command(repo: &str, arguments: &[&str]) -> Command {
    let mut command = Command::new("git");
    command
        .env("GIT_NO_REPLACE_OBJECTS", "1")
        .args(["-C", repo])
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
fn read(repo: &str, arguments: &[&str]) -> Option<Vec<u8>> {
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
fn index_is_compared(repo: &str) -> Option<bool> {
    let listed = read(repo, &["ls-files", "-v", "-z", "--", ":/"])?;
    Some(!entries(&listed).any(|entry| {
        entry
            .first()
            .is_some_and(|tag| *tag == b'S' || tag.is_ascii_lowercase())
    }))
}

/// Whether every untracked entry of the material is ignored by a committed
/// `.gitignore`. A rule from `.git/info/exclude`, the user's excludes file or an
/// uncommitted `.gitignore` hides nothing.
fn untracked_are_ignored(repo: &str, pathspecs: &[&str]) -> Option<bool> {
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

/// `Some(true)` when `performed` is `head` or an ancestor of it and the material
/// is the same at `performed`, at `head` and in the work tree; `None` when that
/// cannot be established, as in a shallow checkout or with an index that hides
/// files.
#[implements("FR-184-AC-27", "FR-116-AC-7")]
pub(crate) fn revision_current(repo: &str, performed: &str, head: &str) -> Option<bool> {
    if !valid_object_id(performed) || !complete_history(repo) {
        return None;
    }
    // The history is whole, so a commit it does not hold is no ancestor.
    let present = run(
        repo,
        &["cat-file", "-e", &format!("{performed}^{{commit}}")],
    )?;
    if !present.status.success() {
        return Some(false);
    }
    match run(repo, &["merge-base", "--is-ancestor", performed, head])?
        .status
        .code()
    {
        Some(0) => {}
        Some(1) => return Some(false),
        _ => return None,
    }
    if !index_is_compared(repo)? {
        return None;
    }
    let excluded = records()
        .iter()
        .map(|record| format!(":(exclude,literal){record}"))
        .collect::<Vec<_>>();
    let mut pathspecs = vec![":/"];
    pathspecs.extend(excluded.iter().map(String::as_str));

    let mut diff = vec![
        "diff",
        "--quiet",
        "--no-ext-diff",
        "--no-textconv",
        "--ignore-submodules=none",
        performed,
        head,
        "--",
    ];
    diff.extend_from_slice(&pathspecs);
    match run(repo, &diff)?.status.code() {
        Some(0) => {}
        Some(1) => return Some(false),
        _ => return None,
    }
    let mut status = vec![
        "status",
        "--porcelain",
        "--untracked-files=no",
        "--ignore-submodules=none",
        "--",
    ];
    status.extend_from_slice(&pathspecs);
    if !read(repo, &status)?.is_empty() {
        return Some(false);
    }
    untracked_are_ignored(repo, &pathspecs)
}

/// Why the package a `run-package` invocation analysed is not covered by the
/// currency of `performed`: it must be one regular file of that commit, in the
/// checkout and outside the evidence records.
#[implements("FR-184-AC-27")]
pub(crate) fn package_refusal(
    repo: &str,
    performed: &str,
    invocation: &Invocation,
) -> Option<String> {
    let mut arguments = invocation.argv.iter();
    let mut packages = Vec::new();
    while let Some(argument) = arguments.next() {
        if argument == "--package" {
            packages.extend(arguments.next().map(String::as_str));
        } else if let Some(value) = argument.strip_prefix("--package=") {
            packages.push(value);
        }
    }
    let [package] = packages.as_slice() else {
        return Some("the invocation does not name exactly one --package".to_owned());
    };
    let relative = package.strip_prefix(RUNNER_WORKSPACE).unwrap_or(package);
    let inside = !relative.is_empty()
        && Path::new(relative)
            .components()
            .all(|component| matches!(component, Component::Normal(_)));
    if !inside {
        return Some(format!(
            "the analysed package {package} is outside the checkout"
        ));
    }
    if records()
        .iter()
        .any(|record| Path::new(relative).starts_with(record))
    {
        return Some(format!(
            "the analysed package {package} lies in the evidence records, which currency does not compare"
        ));
    }
    // A symbolic link, or a path through one, is no regular file of the tree.
    let listed = read(
        repo,
        &["ls-tree", "-z", performed, "--", &format!("./{relative}")],
    );
    let regular = listed.is_some_and(|listed| {
        let mut found = entries(&listed);
        matches!((found.next(), found.next()), (Some(entry), None)
            if entry.starts_with(b"100644 ") || entry.starts_with(b"100755 "))
    });
    (!regular).then(|| {
        format!("the analysed package {package} is not a regular file of the performed revision")
    })
}
