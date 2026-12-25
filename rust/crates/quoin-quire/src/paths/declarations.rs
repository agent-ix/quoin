// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! What the records of a corpus declare, for queries that read records rather
//! than path families (FR-305).

use std::path::{Component, Path, PathBuf};

use ix_trace_rs::implements;
use serde_json::Value;

use super::names::address;
use super::{Address, Corpus};

/// The record types whose sections a query reads.
pub(super) const SECTIONED: [&str; 3] = ["backup", "recovery_drill", "runbook"];

impl Corpus {
    /// The links that a record declares, each a verb and the target as written:
    /// the frontmatter `relationships` entries, then the rows of its
    /// `## Relationships` table.
    #[must_use]
    #[implements("FR-305-AC-7")]
    pub fn declared_links(&self, source: &Address) -> Vec<(String, String)> {
        let entries = self
            .record(source)
            .and_then(|record| record.fields.get("relationships"))
            .and_then(Value::as_array);
        let text = |entry: &Value, key: &str| {
            entry
                .get(key)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned()
        };
        let mut links: Vec<_> = entries
            .into_iter()
            .flatten()
            .map(|entry| (text(entry, "type"), text(entry, "target")))
            .collect();
        if let Some(record_text) = self.texts.get(source) {
            links.extend(record_text.rows.iter().cloned());
        }
        links
    }

    /// The one record that `written` names in a record at `source`: an `ix://`
    /// address, an id of the same member, or a Markdown link to either or to a
    /// relative `.md` file.
    #[must_use]
    #[implements("FR-305-AC-7")]
    pub fn resolve_link(&self, source: &Address, written: &str) -> Option<Address> {
        let written = written.trim().trim_matches('`');
        let target = written
            .strip_prefix('[')
            .and_then(|link| link.split_once("]("))
            .and_then(|(_, rest)| rest.strip_suffix(')'))
            .unwrap_or(written)
            .trim();
        let found = if target.ends_with(".md") && !target.starts_with("ix://") {
            let from = &self.record(source)?.path;
            let path = joined(from.parent()?, Path::new(target))?;
            self.records()
                .find(|(other, record)| other.repo() == source.repo() && record.path == path)
                .map(|(other, _)| other.clone())
        } else if target.is_empty() {
            None
        } else {
            address(source.repo(), target)
        };
        found.filter(|found| self.record(found).is_some())
    }

    /// The text of a backup, drill or runbook.
    #[must_use]
    pub fn source_text(&self, address: &Address) -> Option<&str> {
        self.sources.get(address).map(String::as_str)
    }

    /// The keys that a record gives more than once.
    pub fn repeated_keys(&self, address: &Address) -> impl Iterator<Item = &str> {
        self.texts
            .get(address)
            .into_iter()
            .flat_map(|text| text.repeated.iter().map(String::as_str))
    }

    /// The addresses that no record has alone, because two or more share it.
    pub fn shared_addresses(&self) -> impl Iterator<Item = &Address> {
        self.records
            .iter()
            .filter_map(|(address, record)| record.is_none().then_some(address))
    }

    /// The files that were not read as records, each with its member.
    pub fn unread_files(&self) -> impl Iterator<Item = (&str, &PathBuf)> {
        self.unread
            .iter()
            .flat_map(|(repo, files)| files.iter().map(move |file| (repo.as_str(), file)))
    }
}

/// `target` taken from `folder`, both below the member root. `None` where it
/// leaves the root.
fn joined(folder: &Path, target: &Path) -> Option<PathBuf> {
    let mut path = folder.to_path_buf();
    for part in target.components() {
        match part {
            Component::Normal(name) => path.push(name),
            Component::CurDir => {}
            Component::ParentDir => {
                if !path.pop() {
                    return None;
                }
            }
            Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    Some(path)
}
