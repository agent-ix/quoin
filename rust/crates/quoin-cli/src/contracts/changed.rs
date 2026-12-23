// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! FR-272 account of every changed file: analysed, named in a gap or set aside.

use std::collections::BTreeSet;

use ix_trace_rs::implements;

use super::inventory::{GapCode, Inventory, candidate, gap};
use super::written::{Catalog, code_path, spec_path};
use super::{LocatedGap, Side, git};

/// Extensions of files that can carry neither a contract nor a trace marker.
const SET_ASIDE: &[&str] = &[
    // Images, fonts, audio and video.
    "png",
    "jpg",
    "jpeg",
    "gif",
    "svg",
    "webp",
    "avif",
    "ico",
    "bmp",
    "tif",
    "tiff",
    "woff",
    "woff2",
    "ttf",
    "otf",
    "eot",
    "mp3",
    "wav",
    "ogg",
    "flac",
    "mp4",
    "webm",
    "mov",
    // Style sheets, prose, lock files and settings.
    "css",
    "scss",
    "sass",
    "less",
    "md",
    "markdown",
    "rst",
    "adoc",
    "lock",
    "toml",
    "ini",
    "cfg",
    "properties",
];

/// The same for files that are known by their whole name.
const SET_ASIDE_NAMES: &[&str] = &[
    "package-lock.json",
    "npm-shrinkwrap.json",
    "pnpm-lock.yaml",
    "go.sum",
    "bun.lockb",
    ".gitattributes",
    ".gitkeep",
    ".gitmodules",
    ".editorconfig",
];

/// One side of the comparison with what was read from it.
pub(super) struct Snapshot<'a> {
    pub(super) side: Side,
    pub(super) tree: &'a git::Tree,
    pub(super) inventory: &'a Inventory,
    pub(super) catalog: &'a Catalog,
}

#[derive(Default)]
pub(super) struct Account {
    pub(super) gaps: Vec<LocatedGap>,
    pub(super) set_aside: BTreeSet<String>,
}

enum Reading {
    /// Compared, or named in a gap by the reader of its kind.
    Accounted,
    SetAside,
    NotAnalysed(String),
}

/// The paths whose content or kind differs between the two sides.
pub(super) fn paths<'a>(base: &'a git::Entries, head: &'a git::Entries) -> BTreeSet<&'a String> {
    base.keys()
        .chain(head.keys())
        .filter(|path| base.get(*path) != head.get(*path))
        .collect()
}

/// Account for every changed file. A file is set aside only when each side
/// that has it sets it aside.
#[implements("FR-272-AC-7", "FR-272-AC-8")]
pub(super) fn account(base: &Snapshot<'_>, head: &Snapshot<'_>) -> Account {
    let mut account = Account::default();
    let (Ok(before), Ok(after)) = (&base.tree.entries, &head.tree.entries) else {
        return account;
    };
    for path in paths(before, after) {
        let mut set_aside = true;
        for (snapshot, entries) in [(base, before), (head, after)] {
            let Some(entry) = entries.get(path) else {
                continue;
            };
            match reading(path, entry, snapshot) {
                Reading::SetAside => {}
                Reading::Accounted => set_aside = false,
                Reading::NotAnalysed(detail) => {
                    set_aside = false;
                    account.gaps.push(LocatedGap::new(
                        snapshot.side,
                        &snapshot.tree.revision,
                        gap(GapCode::SourceNotAnalysed, path, detail),
                    ));
                }
            }
        }
        if set_aside {
            account.set_aside.insert(path.clone());
        }
    }
    account
}

fn reading(path: &str, entry: &git::Entry, snapshot: &Snapshot<'_>) -> Reading {
    if !entry.is_regular() {
        // `written::seeds` names these under `spec/`.
        return if path.starts_with("spec/") {
            Reading::Accounted
        } else {
            Reading::NotAnalysed("symbolic link or submodule is not analysed".to_owned())
        };
    }
    if spec_path(path) {
        return snapshot.catalog.reading(path);
    }
    if code_path(path) {
        return Reading::Accounted;
    }
    if set_aside(path) {
        return Reading::SetAside;
    }
    if candidate(path) {
        let inventory = snapshot.inventory;
        return if inventory.parsed_paths.contains(path) {
            Reading::Accounted
        } else if inventory.without_contract.contains(path) {
            Reading::SetAside
        } else if let Some(reason) = inventory.unread.get(path) {
            Reading::NotAnalysed(format!("the file could not be read: {reason}"))
        } else if inventory.unavailable.contains(path) {
            Reading::Accounted
        } else {
            Reading::NotAnalysed("the file was not read, an input limit was reached".to_owned())
        };
    }
    Reading::NotAnalysed("no analysis reads this kind of file".to_owned())
}

impl Catalog {
    fn reading(&self, path: &str) -> Reading {
        if self.untyped.contains(path) {
            Reading::SetAside
        } else if self.path_ids.contains_key(path)
            || self.not_analysed.contains_key(path)
            || self.gaps.iter().any(|gap| gap.path == path)
        {
            Reading::Accounted
        } else {
            Reading::NotAnalysed("the written artifact was not used".to_owned())
        }
    }
}

fn set_aside(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    let stem = name.split('.').next().unwrap_or(name);
    SET_ASIDE_NAMES.contains(&name)
        || (name.starts_with('.') && name.ends_with("ignore"))
        || matches!(
            stem,
            "LICENSE" | "LICENCE" | "NOTICE" | "COPYING" | "COPYRIGHT"
        ) && !code_path(path)
            && !candidate(path)
        || name.rsplit_once('.').is_some_and(|(stem, extension)| {
            !stem.is_empty()
                && SET_ASIDE
                    .iter()
                    .any(|known| known.eq_ignore_ascii_case(extension))
        })
}
