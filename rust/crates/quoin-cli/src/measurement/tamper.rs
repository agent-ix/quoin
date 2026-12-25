// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Git-derived tamper facts for `quoin measurement verify` (PLAT-985).
//!
//! `quoin-measurement`'s checker is pure and reads no git; [`crate::intake_order`]
//! already crosses that line once, for the intake order itself, because only
//! this binary has git. These three checks are the same kind of fact,
//! gathered the same way, and handed to `measurement.verify` alongside the
//! order:
//!
//! - a collection once added to the store and later removed — by a commit,
//!   or in the uncommitted work tree ([`deleted_and_edited`]'s `deleted`);
//! - a collection's stored file changed after intake added it — by a later
//!   commit, by a delete and re-add under the same id, or in the uncommitted
//!   work tree ([`deleted_and_edited`]'s `edited`);
//! - the plan's own document changed its objective, estimator, decision rule
//!   or protected apparatus across two revisions — committed, or the work
//!   tree against the last commit — that share a `definition_version`
//!   ([`definition_changed`]), or a revision of it that cannot be read, which
//!   leaves that question open.
//!
//! Every check degrades to "nothing found" rather than an error when git
//! cannot answer — outside a work tree, or a path git does not track — the
//! same posture [`crate::intake_order`] takes for the order itself: a caller
//! with no git access attests nothing, rather than manufacturing a false
//! tamper finding. A shallow clone shows only the history it holds, and a
//! removed collection whose content lies beyond its boundary yields no plan
//! id, so it is reported as unattributed.
//!
//! Every check attests the history this clone presents. A history rewritten
//! and force-pushed so the tampering commits never existed is out of reach of
//! anything reading that history; branch protection on the store's branch is
//! what closes that, not this module.
//!
//! Any value read from a collection file is attacker-controlled: it reaches
//! git only after `--end-of-options`, so a revision spelled like
//! `--output=<file>` is a revision git cannot resolve, never an option.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use ix_trace_rs::implements;
use quoin_measurement::MeasurementPlan;
use quoin_measurement::plans::{PlanLoadOptions, definition_changed_without_version_bump};
use quoin_measurement::source::{DiskMeasurement, MeasurementSource as _};
use quoin_store::trusted_git::{self, Change, head_changes};

use crate::intake_order::MEASUREMENTS_DIRECTORY;

/// One collection the store's git history shows was tampered with — removed,
/// or changed after intake added it — and the plan ids its observations
/// named in any content read for it.
pub(super) struct TamperedCollection {
    id: String,
    plan_ids: BTreeSet<String>,
    /// The commit that removed it; `None` for a present collection and for an
    /// uncommitted removal.
    removed_in: Option<String>,
}

/// Drop each removed collection that names no plan and was removed before the
/// plan's id was first committed: it cannot have been a run of that plan.
/// Returns the ids of the removed ones that still name no plan.
#[implements("FR-108-AC-29")]
pub(super) fn drop_removed_before_the_plan(
    repo: &str,
    deleted: &mut Vec<TamperedCollection>,
    definition: &DefinitionHistory,
) -> Vec<String> {
    deleted.retain(|collection| {
        !(collection.plan_ids.is_empty()
            && collection
                .removed_in
                .as_deref()
                .is_some_and(|removal| all_after(repo, removal, &definition.commits)))
    });
    deleted
        .iter()
        .filter(|collection| collection.plan_ids.is_empty())
        .map(|collection| collection.id.clone())
        .collect()
}

/// Whether there are `commits` and every one descends from `earlier` without
/// being it. `false` when git cannot say.
fn all_after(repo: &str, earlier: &str, commits: &[String]) -> bool {
    !commits.is_empty()
        && commits.iter().all(|commit| {
            commit != earlier
                && git(repo, &["merge-base", "--is-ancestor", earlier, commit])
                    .is_ok_and(|output| output.status.success())
        })
}

/// `collections` in `measurement.verify`'s `TamperedCollectionRequest` shape.
pub(super) fn to_wire(collections: Vec<TamperedCollection>) -> serde_json::Value {
    collections
        .into_iter()
        .map(|collection| {
            serde_json::json!({ "id": collection.id, "plan_ids": collection.plan_ids })
        })
        .collect()
}

fn git(repo: &str, arguments: &[&str]) -> Result<std::process::Output, String> {
    trusted_git::command(repo, arguments)
        .output()
        .map_err(|error| format!("cannot run git: {error}"))
}

/// Whether a failed history read means there is no history: `repo` is in no
/// checkout, or its repository holds no commit. Any other failure (a checkout
/// git refuses to read) says nothing about tampering.
#[implements("FR-108-AC-9")]
fn has_no_history(repo: &str) -> bool {
    let repo = Path::new(repo);
    !trusted_git::is_in_checkout(repo)
        || trusted_git::read(repo, &["rev-list", "--max-count=1", "--all"])
            .is_some_and(|commits| commits.is_empty())
}

/// A `git log`'s output, `None` when there is no history to read, and an
/// error when there is one that git cannot read.
fn history_log(repo: &str, arguments: &[&str]) -> Result<Option<Vec<u8>>, String> {
    let log = git(repo, arguments)?;
    if log.status.success() {
        return Ok(Some(log.stdout));
    }
    if has_no_history(repo) {
        return Ok(None);
    }
    Err(format!(
        "cannot read the git history of {repo}: {}",
        String::from_utf8_lossy(&log.stderr).trim()
    ))
}

/// `git show <revision>:<path>`'s bytes, or `None` when git cannot answer.
/// `revision` may be attacker-controlled, so it is passed after
/// `--end-of-options` and can never be read as an option.
fn show(repo: &str, revision: &str, path: &str) -> Option<Vec<u8>> {
    let output = git(
        repo,
        &["show", "--end-of-options", &format!("{revision}:{path}")],
    )
    .ok()?;
    output.status.success().then_some(output.stdout)
}

/// What the store's history says happened to one collection id.
#[derive(Default)]
struct History {
    /// The commit that first added it, when the history reaches that far.
    first_added: Option<String>,
    /// The revision holding its content just before its most recent removal,
    /// while it is still removed.
    removed_from: Option<String>,
    /// Whether anything changed it after it was first added.
    edited: bool,
}

/// Every collection id the store's git history added and later removed
/// (`deleted`, PLAT-985), and every id changed after intake first added it
/// (`edited`, PLAT-985) — each with the plan ids its observations named.
///
/// One `git log` walks `--diff-filter=AMD` over the measurements directory,
/// oldest first. A `M` after the first `A`, or a second `A` (a delete and
/// re-add under the same id, which `--no-renames` would otherwise let pass as
/// a fresh intake), marks the id edited; a `D` marks it removed until a later
/// `A` puts it back. The uncommitted work tree is then compared with `HEAD`,
/// since `measurement.verify` reads the work tree: a modified file is
/// edited, a removed one is deleted. A path this crate cannot key to a
/// collection id (nested, or not `.json`) is ignored, matching
/// [`crate::intake_order`].
///
/// Plan ids are read from the content intake first added *and* the content
/// last seen (before removal, or on disk now), so neither an edit that
/// re-targets the observations nor one that corrupts the file before
/// deleting it can leave the tampering unattributed to the plan it hid from.
#[implements("FR-108-AC-9")]
pub(super) fn deleted_and_edited(
    repo: &str,
) -> Result<(Vec<TamperedCollection>, Vec<TamperedCollection>), String> {
    let Some(log) = history_log(
        repo,
        &[
            "log",
            "--first-parent",
            "--reverse",
            "--topo-order",
            "--no-renames",
            "--diff-filter=AMD",
            "--relative",
            "--format=commit %H",
            "--name-status",
            "--",
            MEASUREMENTS_DIRECTORY,
        ],
    )?
    else {
        return Ok((Vec::new(), Vec::new()));
    };
    let mut histories: BTreeMap<String, History> = BTreeMap::new();
    let mut commit = String::new();
    for line in String::from_utf8_lossy(&log).lines() {
        if let Some(hash) = line.strip_prefix("commit ") {
            hash.clone_into(&mut commit);
            continue;
        }
        let Some((status, id)) = status_line(line) else {
            continue;
        };
        let history = histories.entry(id).or_default();
        match status {
            'A' if history.first_added.is_none() && history.removed_from.is_none() => {
                history.first_added = Some(commit.clone());
            }
            'A' => {
                history.edited = true;
                history.removed_from = None;
            }
            'M' => history.edited = true,
            'D' => history.removed_from = Some(format!("{commit}^")),
            _ => {}
        }
    }
    // The work tree against `HEAD`: `measurement.verify` reads the work
    // tree, so an uncommitted edit or removal is as much tampering as a
    // committed one. A new, uncommitted collection is an intake not yet
    // committed, not a change to one. The bytes are compared, so no index
    // flag or filter hides one.
    let changes = head_changes(Path::new(repo), MEASUREMENTS_DIRECTORY)
        .ok_or_else(|| format!("cannot compare the measurement store of {repo} with HEAD"))?;
    for (path, change) in changes {
        let Some(id) = id_of(&path) else {
            continue;
        };
        let history = histories.entry(id).or_default();
        match change {
            Change::Different => history.edited = true,
            Change::Missing => history.removed_from = Some("HEAD".to_owned()),
        }
    }
    let mut deleted = Vec::new();
    let mut edited = Vec::new();
    for (id, history) in histories {
        let first = history
            .first_added
            .as_deref()
            .map_or_default(|commit| plan_ids_at(repo, commit, &id));
        if let Some(before) = &history.removed_from {
            let mut plan_ids = first.clone();
            plan_ids.extend(plan_ids_at(repo, before, &id));
            deleted.push(TamperedCollection {
                id: id.clone(),
                plan_ids,
                removed_in: before.strip_suffix('^').map(str::to_owned),
            });
        }
        if history.edited && history.removed_from.is_none() {
            let mut plan_ids = first;
            let path = Path::new(repo)
                .join(MEASUREMENTS_DIRECTORY)
                .join(format!("{id}.json"));
            if let Ok(bytes) = std::fs::read(path) {
                plan_ids.extend(plan_ids_of(&bytes));
            }
            edited.push(TamperedCollection {
                id,
                plan_ids,
                removed_in: None,
            });
        }
    }
    Ok((deleted, edited))
}

/// A `--name-status` line's status letter and the collection id its path
/// names, or `None` for anything else.
fn status_line(line: &str) -> Option<(char, String)> {
    let (status, path) = line.split_once('\t')?;
    Some((status.chars().next()?, id_of(path)?))
}

/// The `MeasurementPlan` ids collection `id`'s observations named at
/// `revision`. Empty when that content cannot be read or parsed, which leaves
/// the collection unattributed unless other content of it names a plan.
fn plan_ids_at(repo: &str, revision: &str, id: &str) -> BTreeSet<String> {
    show(
        repo,
        revision,
        &format!("{MEASUREMENTS_DIRECTORY}/{id}.json"),
    )
    .map_or_default(|bytes| plan_ids_of(&bytes))
}

/// The `planId` of every observation in a collection document's bytes.
fn plan_ids_of(bytes: &[u8]) -> BTreeSet<String> {
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(bytes) else {
        return BTreeSet::new();
    };
    value
        .get("observations")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|observation| observation.get("planId"))
        .filter_map(serde_json::Value::as_str)
        .map(str::to_owned)
        .collect()
}

/// Whether `plan_id`'s document changed its objective, estimator, decision
/// rule or protected apparatus between two revisions that share a
/// `definition_version` (engineering-assurance's
/// `definition_change_without_version_bump`, PLAT-985).
///
/// The plan's current document is located through `quoin-measurement`'s own
/// assurance-document walk (the same one `measurement.verify` loads plans
/// from). Its revisions, and those of every other document path whose history
/// states a plan with this id, are read at the path each had *in that commit*,
/// so neither a rename nor a delete and re-add under another name hides the
/// earlier ones. Each is compared with the one before it, oldest first;
/// the work-tree document `measurement.verify` will actually use is compared
/// with the last committed one. A revision that states a plan with another
/// id is not compared. `changed` is `false` when the plan cannot be found,
/// there is no history, or every adjacent pair agrees — including a plan never
/// committed, or committed once and never changed. A revision that cannot be
/// read is in `unreadable`, and its neighbours are compared with each other. A
/// history git cannot read is an error.
#[implements("FR-108-AC-9", "FR-108-AC-26", "FR-108-AC-28")]
pub(super) fn definition_changed(repo: &str, plan_id: &str) -> Result<DefinitionHistory, String> {
    let mut history = DefinitionHistory::default();
    let Some((path, current)) = plan_document(repo, plan_id) else {
        return Ok(history);
    };
    let mut found: BTreeMap<(String, String), Revision> = BTreeMap::new();
    let mut others = paths_naming(repo, plan_id)?;
    others.remove(&path);
    for (candidate, is_current) in
        std::iter::once((path, true)).chain(others.into_iter().map(|other| (other, false)))
    {
        let revisions: Vec<_> = every_revision(repo, &candidate)?
            .into_iter()
            .map(|(commit, path_then)| {
                let revision = revision_at(repo, &commit, &path_then, plan_id);
                ((commit, path_then), revision)
            })
            .collect();
        // A document that never stated this plan only mentions its id.
        if is_current
            || revisions
                .iter()
                .any(|(_, revision)| matches!(revision, Revision::Plan(_)))
        {
            found.extend(revisions);
        }
    }
    let mut previous: Option<MeasurementPlan> = None;
    for ((commit, path_then), revision) in oldest_first(repo, found)? {
        match revision {
            Revision::Plan(revision) => {
                history.changed |= changed_without_bump(previous.as_ref(), &revision);
                previous = Some(*revision);
            }
            Revision::Unreadable(reason) => history
                .unreadable
                .push(format!("{path_then} at commit {commit}: {reason}")),
            Revision::NotThisPlan => continue,
        }
        history.commits.push(commit);
    }
    history.changed |= changed_without_bump(previous.as_ref(), &current);
    Ok(history)
}

/// The assurance-document paths of every commit that changed how often
/// `plan_id` occurs in them, deleted documents included.
fn paths_naming(repo: &str, plan_id: &str) -> Result<BTreeSet<String>, String> {
    let log = history_log(
        repo,
        &[
            "-c",
            "core.quotePath=false",
            "log",
            "--full-history",
            "--diff-merges=first-parent",
            "--no-renames",
            "--format=",
            "--name-only",
            &format!("-S{plan_id}"),
            "HEAD",
            "--",
            "spec/assurance",
            "assurance",
        ],
    )?
    .unwrap_or_default();
    Ok(String::from_utf8_lossy(&log)
        .lines()
        .filter(|line| {
            Path::new(line)
                .extension()
                .is_some_and(|extension| extension == "md")
        })
        .map(str::to_owned)
        .collect())
}

/// A commit and the path the plan document had in it.
type Place = (String, String);

/// `revisions` in the order of the history.
fn oldest_first(
    repo: &str,
    revisions: BTreeMap<Place, Revision>,
) -> Result<Vec<(Place, Revision)>, String> {
    if revisions.is_empty() {
        return Ok(Vec::new());
    }
    let order =
        history_log(repo, &["rev-list", "--topo-order", "--reverse", "HEAD"])?.unwrap_or_default();
    let position: BTreeMap<String, usize> = String::from_utf8_lossy(&order)
        .lines()
        .enumerate()
        .map(|(index, commit)| (commit.to_owned(), index))
        .collect();
    let mut revisions: Vec<_> = revisions.into_iter().collect();
    revisions.sort_by_key(|((commit, _), _)| position.get(commit).copied());
    Ok(revisions)
}

/// What the plan document's history says about the plan's definition.
#[derive(Default)]
pub(super) struct DefinitionHistory {
    /// Whether it changed between two readable revisions that share a
    /// `definition_version`.
    pub(super) changed: bool,
    /// The revisions that could not be read as a plan, each with its place and
    /// reason, oldest first.
    pub(super) unreadable: Vec<String>,
    /// The commits holding a revision of the plan, readable or not.
    commits: Vec<String>,
}

/// One commit's version of the plan document.
enum Revision {
    /// It states a plan.
    Plan(Box<MeasurementPlan>),
    /// It is a revision of the plan, and its definition cannot be read.
    Unreadable(String),
    /// The commit removed the document, or the document states another plan, or
    /// it does not name this one, such as the template that
    /// git follows a copied document into.
    NotThisPlan,
}

/// The plan document as `commit` has it at `path`.
fn revision_at(repo: &str, commit: &str, path: &str, plan_id: &str) -> Revision {
    let Some(bytes) = show(repo, commit, path) else {
        return if removed_at(repo, commit, path) {
            Revision::NotThisPlan
        } else {
            Revision::Unreadable("git cannot read it".to_owned())
        };
    };
    // Text in another encoding does not show the name of the plan either.
    let text = match String::from_utf8(bytes) {
        Ok(text) if !text.contains('\0') => text,
        Ok(_) => return Revision::Unreadable("it is not text: it holds a zero byte".to_owned()),
        Err(error) => return Revision::Unreadable(format!("it is not UTF-8 text: {error}")),
    };
    match quoin_measurement::plans::plan_from_text(path, &text, PlanLoadOptions::default()) {
        Ok(Some(plan)) if plan.id.as_str() == plan_id => Revision::Plan(Box::new(plan)),
        Ok(Some(_)) => Revision::NotThisPlan,
        _ if !names(&text, plan_id) => Revision::NotThisPlan,
        Ok(None) => Revision::Unreadable("it holds no MeasurementPlan".to_owned()),
        Err(error) => Revision::Unreadable(error.to_string()),
    }
}

/// Whether `commit` has no file at `path`. `false` when git cannot say, or when
/// git printed the path in quotes and so did not give its name.
fn removed_at(repo: &str, commit: &str, path: &str) -> bool {
    let listing = [
        "ls-tree",
        "--full-tree",
        "--name-only",
        "-z",
        commit,
        "--",
        path,
    ];
    !path.starts_with('"')
        && trusted_git::read(Path::new(repo), &listing).is_some_and(|found| found.is_empty())
}

/// Whether `text` holds `plan_id` as a whole word.
fn names(text: &str, plan_id: &str) -> bool {
    text.split(|character: char| !(character.is_alphanumeric() || "-_".contains(character)))
        .any(|word| word == plan_id)
}

fn changed_without_bump(before: Option<&MeasurementPlan>, after: &MeasurementPlan) -> bool {
    before.is_some_and(|before| definition_changed_without_version_bump(before, after))
}

/// Every revision of the document at `path` and of the paths it was renamed
/// from, each with the path it had in that commit, in no order. Empty when
/// there is no history.
///
/// `git log --follow` goes on in a similar file at a commit that added the
/// document again after a deletion, so the history below each deletion is
/// followed separately, from the commit before it.
#[implements("FR-108-AC-28")]
fn every_revision(repo: &str, path: &str) -> Result<BTreeSet<(String, String)>, String> {
    let mut found: BTreeSet<(String, String)> = BTreeSet::new();
    let mut walked: BTreeSet<(String, String)> = BTreeSet::new();
    let mut pending = vec![("HEAD".to_owned(), path.to_owned())];
    while let Some((tip, name)) = pending.pop() {
        if !walked.insert((tip.clone(), name.clone())) {
            continue;
        }
        let followed = followed_revisions(repo, &tip, &name)?;
        // The newest commit under each earlier name, where its deletions are
        // looked for.
        let earlier: BTreeMap<&str, &str> = followed
            .iter()
            .filter(|(_, then)| *then != name)
            .map(|(commit, then)| (then.as_str(), commit.as_str()))
            .collect();
        pending.extend(
            earlier
                .into_iter()
                .map(|(then, commit)| (commit.to_owned(), then.to_owned())),
        );
        let deletions = history_log(
            repo,
            &[
                "log",
                "--no-renames",
                "--diff-filter=D",
                "--format=%H",
                &tip,
                "--",
                &name,
            ],
        )?
        .unwrap_or_default();
        pending.extend(
            String::from_utf8_lossy(&deletions)
                .lines()
                .map(|commit| (format!("{commit}^"), name.clone())),
        );
        found.extend(followed);
    }
    Ok(found)
}

/// The commits `git log --follow` finds from `tip` for the document at `path`,
/// oldest first, with the path it had in each.
fn followed_revisions(repo: &str, tip: &str, path: &str) -> Result<Vec<(String, String)>, String> {
    let Some(log) = history_log(
        repo,
        &[
            "-c",
            "core.quotePath=false",
            "log",
            "--follow",
            "--format=commit %H",
            "--name-only",
            tip,
            "--",
            path,
        ],
    )?
    else {
        return Ok(Vec::new());
    };
    // Newest first as git walks it; a commit with no name line (a merge
    // git shows no diff for) keeps the path of the commit after it.
    let mut newest_first: Vec<(String, Option<String>)> = Vec::new();
    for line in String::from_utf8_lossy(&log).lines() {
        if let Some(hash) = line.strip_prefix("commit ") {
            newest_first.push((hash.to_owned(), None));
        } else if !line.is_empty()
            && let Some((_, name @ None)) = newest_first.last_mut()
        {
            *name = Some(line.to_owned());
        }
    }
    let mut known = path.to_owned();
    let mut revisions: Vec<(String, String)> = newest_first
        .into_iter()
        .map(|(commit, name)| {
            if let Some(name) = name {
                known = name;
            }
            (commit, known.clone())
        })
        .collect();
    revisions.reverse();
    Ok(revisions)
}

/// The repository-relative document path of the `MeasurementPlan` named
/// `plan_id`, and that plan as the work tree states it — read the same way
/// `measurement.verify` will load it — or `None` when no such plan exists.
fn plan_document(repo: &str, plan_id: &str) -> Option<(String, MeasurementPlan)> {
    let source = DiskMeasurement::new(Path::new(repo));
    let paths = source.assurance_documents().ok()?;
    for path in paths {
        let Ok(text) = source.document_text(&path) else {
            continue;
        };
        let Ok(Some(plan)) =
            quoin_measurement::plans::plan_from_text(&path, &text, PlanLoadOptions::default())
        else {
            continue;
        };
        if plan.id.as_str() == plan_id {
            return Some((path, plan));
        }
    }
    None
}

/// The collection id a `spec/evidence/measurements/<id>.json` path names, or
/// `None` for anything else — the same key `super::intake_order` reads.
fn id_of(path: &str) -> Option<String> {
    path.strip_prefix(MEASUREMENTS_DIRECTORY)
        .and_then(|rest| rest.strip_prefix('/'))
        .and_then(|name| name.strip_suffix(".json"))
        .filter(|id| !id.contains('/'))
        .map(str::to_owned)
}
