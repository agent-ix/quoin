// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The tests that run changed shared test code: a fixture class, a suite or a hook
//! (FR-272-AC-17). Such code carries no mark of its own, so a change of a fixture
//! once left a report complete that named none of the requirements it tests.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use ix_trace_rs::implements;
use quoin_quire::contract_impact::{
    ImpactFinding, ImpactReason, ImpactReport, RevisionSide, SourceSnapshot,
};

use super::git;
use super::written::code_path;

/// How many files a gap names.
const NAMED_FILES: usize = 5;

/// Path and qualified name of a symbol.
type Symbol<'a> = (&'a str, &'a str);

/// The tests that Quire finds for each piece of changed shared code.
#[implements("FR-272-AC-17")]
pub(super) fn runs(report: &ImpactReport) -> BTreeMap<Symbol<'_>, BTreeSet<Symbol<'_>>> {
    let mut runs: BTreeMap<_, BTreeSet<_>> = BTreeMap::new();
    for test in &report.selected_tests {
        for reason in &test.reasons {
            if let ImpactReason::SharedTestCode {
                changed_path,
                shared_symbol,
                ..
            } = reason
            {
                runs.entry((changed_path.as_str(), shared_symbol.as_str()))
                    .or_default()
                    .insert((test.path.as_str(), test.name.as_str()));
            }
        }
    }
    runs
}

/// The changed shared code with tests that the report cannot name: the side, the
/// path and the reason. Quire reports each piece of shared code for which it cannot
/// prove that it found every test. For a class that is always so, because another
/// file can extend it, and here the other files of the revision are known.
#[implements("FR-272-AC-17")]
pub(super) fn gaps(
    repo: &Path,
    report: &ImpactReport,
    sides: [&SourceSnapshot; 2],
    is_outside: &mut impl FnMut(RevisionSide, &str) -> bool,
) -> BTreeSet<(RevisionSide, String, String)> {
    let runs = runs(report);
    let [base, head] = sides;
    let mut gaps = BTreeSet::new();
    for finding in &report.findings {
        let ImpactFinding::SharedTestCodeChanged {
            path, side, symbol, ..
        } = finding
        else {
            continue;
        };
        let kind = report
            .changed_symbols
            .iter()
            .find(|changed| {
                changed.side == *side && changed.path == *path && changed.name == *symbol
            })
            .map(|changed| changed.kind.as_str());
        // The marks of a changed test are read, also when other classes inherit it.
        if kind == Some("test_function") {
            continue;
        }
        let why = if !runs.contains_key(&(path.as_str(), symbol.as_str())) {
            Some("no test that runs it is in the changed files".to_owned())
        } else if kind != Some("container") {
            // A hook runs with the tests of its own program, which Quire lists.
            None
        } else if is_script(path) {
            Some("it can hold tests that Quire does not read".to_owned())
        } else {
            let snapshot = match side {
                RevisionSide::Base => base,
                RevisionSide::Head => head,
            };
            let class = symbol.rsplit('.').next().unwrap_or(symbol);
            unread_users(repo, snapshot, class, |file| is_outside(*side, file))
        };
        if let Some(why) = why {
            let detail = format!(
                "changed shared test code {symbol}: {why}, so the report can miss requirements \
                 that its tests verify"
            );
            gaps.insert((*side, path.clone(), detail));
        }
    }
    gaps
}

fn is_script(path: &str) -> bool {
    [".ts", ".tsx", ".js"].iter().any(|end| path.ends_with(end))
}

/// Which source files outside the change name the class, as part of a gap.
fn unread_users(
    repo: &Path,
    snapshot: &SourceSnapshot,
    class: &str,
    mut is_outside: impl FnMut(&str) -> bool,
) -> Option<String> {
    let with = |word: &str| git::files_with_word(repo, &snapshot.revision, word);
    let found = with(class).and_then(|files| {
        // A file that declares a class of this name uses its own.
        let mut own = with(&format!("class {class}"))?;
        own.extend(with(&format!("struct {class}"))?);
        Ok((files, own))
    });
    let (files, own) = match found {
        Ok(found) => found,
        Err(error) => return Some(format!("the other files that name it are unknown: {error}")),
    };
    let users: Vec<String> = files
        .into_iter()
        .filter(|file| {
            code_path(file)
                && !snapshot.files.contains_key(file)
                && !own.contains(file)
                && !is_outside(file.as_str())
        })
        .collect();
    let named = users.get(..NAMED_FILES).unwrap_or(&users).join(", ");
    match users.len() {
        0 => None,
        count if count > NAMED_FILES => Some(format!(
            "{count} files outside the change name it, such as {named}"
        )),
        _ => Some(format!("these files outside the change name it: {named}")),
    }
}
