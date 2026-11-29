// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Whether the commit an analysis run was made on is still current in the
//! checkout (FR-184). Its record can only be committed afterwards, so the
//! selected HEAD is normally a later commit than the performed one.

use std::path::Path;

use ix_trace_rs::implements;
use quoin_evidence::paths::{
    ANALYSIS_REPORTS_DIR, CUSTOMER_ARTIFACTS_DIR, EXPERIMENTS_DIR, MOCK_INSPECTIONS_DIR,
    OPERATIONAL_EVIDENCE_DIR, RUNS_DIR, SCANS_DIR, SCENARIOS_DIR, TRUST_DIR, bindings_path,
};

use crate::analysis_evidence::{git, valid_object_id};
use crate::manual_acts::complete_history;

/// The record families of the store. Everything else in the checkout, the
/// authored `suites.md` and `inspections.md` among it, is analysed material.
const RECORD_DIRS: [&str; 11] = [
    RUNS_DIR,
    ANALYSIS_REPORTS_DIR,
    SCANS_DIR,
    MOCK_INSPECTIONS_DIR,
    TRUST_DIR,
    EXPERIMENTS_DIR,
    OPERATIONAL_EVIDENCE_DIR,
    SCENARIOS_DIR,
    CUSTOMER_ARTIFACTS_DIR,
    "inspections",
    "waivers",
];

/// The whole work tree except the evidence records and the signed bundles the
/// host admitted. A caller cannot name any other exclusion.
fn material(repo: &Path, bundles: &[&str]) -> Vec<String> {
    let exclude = |path: &str| format!(":(exclude,literal){path}");
    let mut pathspecs = vec![":/".to_owned()];
    pathspecs.extend(
        RECORD_DIRS
            .iter()
            .map(|directory| exclude(&format!("spec/evidence/{directory}"))),
    );
    pathspecs.push(exclude(&format!("spec/evidence/{}", bindings_path())));
    pathspecs.extend(
        bundles
            .iter()
            .filter_map(|bundle| Path::new(bundle).canonicalize().ok())
            .filter_map(|bundle| {
                bundle
                    .strip_prefix(repo)
                    .ok()
                    .and_then(Path::to_str)
                    .map(exclude)
            }),
    );
    pathspecs
}

/// `Some(true)` when `performed` is `head` or an ancestor of it and the material
/// is the same at `performed`, at `head` and in the work tree; `None` when that
/// cannot be established, as in a shallow checkout.
#[implements("FR-184-AC-27", "FR-116-AC-7")]
pub(crate) fn revision_current(
    repo: &str,
    performed: &str,
    head: &str,
    bundles: &[&str],
) -> Option<bool> {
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
    let pathspecs = material(Path::new(repo), bundles);
    let compare = |arguments: &[&str]| {
        let mut arguments = arguments.to_vec();
        arguments.push("--");
        arguments.extend(pathspecs.iter().map(String::as_str));
        git(repo, &arguments).ok()
    };
    let committed = compare(&[
        "diff",
        "--quiet",
        "--no-ext-diff",
        "--no-textconv",
        "--ignore-submodules=none",
        performed,
        head,
    ])?;
    match committed.status.code() {
        Some(0) => {}
        Some(1) => return Some(false),
        _ => return None,
    }
    let uncommitted = compare(&[
        "status",
        "--porcelain",
        "--untracked-files=all",
        "--ignore-submodules=none",
    ])?;
    uncommitted
        .status
        .success()
        .then_some(uncommitted.stdout.is_empty())
}
