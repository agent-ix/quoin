// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Source-state attestation for `quoin measurement record` (PLAT-1049).
//!
//! A collection's `verificationStack.sources.<name>` carries a `revision` and
//! a `sourceState` the producer wrote about itself. The measurement crate
//! treats `sources` as opaque, and only this binary has git, so the claim is
//! checked here, before the collection is published:
//!
//! - at a git work tree root, a source whose `revision` resolves to a commit
//!   there is checkable: a `clean` claim must match a work tree with no
//!   uncommitted change outside the measurement store, or the record is
//!   refused;
//! - a source whose `revision` does not resolve in `--repo` (it may belong to
//!   another repository), and every source where `--repo` is not a work tree
//!   root or the index hides files, cannot be checked, so its `sourceState`
//!   is rewritten to `unverified`. A claim of `clean` is never stored when it
//!   could not be checked.
//!
//! `revision` and `sourceState` come from the collection file and are
//! attacker-controlled: a revision reaches git only after `--end-of-options`.

use std::path::Path;

use quoin_store::trusted_git::{self, Content, Untracked, matches_head};
use serde_json::Value;

use crate::intake_order::MEASUREMENTS_DIRECTORY;

/// The `sourceState` stored when the claim could not be checked.
pub(super) const UNVERIFIED: &str = "unverified";

fn revision_exists(repo: &str, revision: &str) -> bool {
    trusted_git::read(
        Path::new(repo),
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            "--end-of-options",
            &format!("{revision}^{{commit}}"),
        ],
    )
    .is_some()
}

/// Whether the work tree holds what HEAD holds outside the measurement store
/// (recording a collection must not make the next one look dirty). Converted
/// line endings are not a change. `None` when that cannot be established.
fn is_clean(repo: &str) -> Option<bool> {
    let exclude = format!(":(exclude){MEASUREMENTS_DIRECTORY}");
    matches_head(
        Path::new(repo),
        &[".", &exclude],
        Untracked::MustBeIgnored,
        Content::AnyLineEnding,
    )
}

/// Check or downgrade the sources `record` attests, in place.
///
/// # Errors
///
/// A `clean` claim, on a source whose revision resolves in the repository,
/// while the work tree is not clean.
pub(super) fn attest(repo: &str, record: &mut Value) -> Result<(), String> {
    let Some(sources) = record
        .get_mut("verificationStack")
        .and_then(|stack| stack.get_mut("sources"))
        .and_then(Value::as_object_mut)
    else {
        return Ok(());
    };
    let clean = is_clean(repo);
    for (name, source) in sources {
        let Some(source) = source.as_object_mut() else {
            continue;
        };
        let resolves = clean.is_some()
            && source
                .get("revision")
                .and_then(Value::as_str)
                .is_some_and(|revision| revision_exists(repo, revision));
        if !resolves {
            source.insert(
                "sourceState".to_owned(),
                Value::String(UNVERIFIED.to_owned()),
            );
            continue;
        }
        if clean == Some(false)
            && source.get("sourceState").and_then(Value::as_str) == Some("clean")
        {
            return Err(format!(
                "verificationStack.sources.{name}.sourceState: claims clean but {repo} has \
                 uncommitted changes"
            ));
        }
    }
    Ok(())
}
