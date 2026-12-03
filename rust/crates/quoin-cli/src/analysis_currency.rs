// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Whether the commit an analysis run was made on is still current in the
//! checkout (FR-184). Its record can only be committed afterwards, so the
//! selected HEAD is normally a later commit than the performed one.

use std::path::{Component, Path};

use ix_trace_rs::implements;
use quoin_evidence::observation::Invocation;
use quoin_evidence::paths::{
    ANALYSIS_REPORTS_DIR, CUSTOMER_ARTIFACTS_DIR, EXPERIMENTS_DIR, MOCK_INSPECTIONS_DIR,
    OPERATIONAL_EVIDENCE_DIR, RUNS_DIR, SCANS_DIR, SCENARIOS_DIR, TRUST_DIR, bindings_path,
};
use quoin_store::trusted_git::{Content, Untracked, matches_head};

use crate::analysis_evidence::{git, valid_object_id};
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

/// `Some(true)` when `performed` is `head` or an ancestor of it and the material
/// is the same at `performed`, at `head` and in the work tree; `None` when that
/// cannot be established, as in a shallow checkout or with an index that hides
/// files. The checkout is compared as FR-116-AC-22 states: by the bytes on disk.
#[implements("FR-184-AC-27", "FR-116-AC-7")]
pub(crate) fn revision_current(repo: &str, performed: &str, head: &str) -> Option<bool> {
    if !valid_object_id(performed) || !complete_history(repo) {
        return None;
    }
    // The history is whole, so a commit it does not hold is no ancestor.
    let present = git(
        repo,
        &["cat-file", "-e", &format!("{performed}^{{commit}}")],
    )
    .ok()?;
    if !present.status.success() {
        return Some(false);
    }
    let ancestor = git(repo, &["merge-base", "--is-ancestor", performed, head]).ok()?;
    match ancestor.status.code() {
        Some(0) => {}
        Some(1) => return Some(false),
        _ => return None,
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
    let committed = match git(repo, &diff).ok()?.status.code() {
        Some(0) => true,
        Some(1) => false,
        _ => return None,
    };
    let checked_out = matches_head(
        Path::new(repo),
        &pathspecs,
        Untracked::MustBeIgnored,
        Content::Exact,
    )?;
    Some(committed && checked_out)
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
    let listed = git(
        repo,
        &["ls-tree", "-z", performed, "--", &format!("./{relative}")],
    )
    .ok()
    .filter(|output| output.status.success());
    let regular = listed.is_some_and(|output| {
        let mut found = output
            .stdout
            .split(|byte| *byte == 0)
            .filter(|entry| !entry.is_empty());
        matches!((found.next(), found.next()), (Some(entry), None)
            if entry.starts_with(b"100644 ") || entry.starts_with(b"100755 "))
    });
    (!regular).then(|| {
        format!("the analysed package {package} is not a regular file of the performed revision")
    })
}
