// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Relations to records that are not there, and what else the sources say that
//! an answer does not apply (FR-268).

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;
use serde::Serialize;
use serde_json::Value;

use super::declared::Declared;
use super::names::{Names, address};
use super::unread::Text;
use super::{Address, Corpus, Record, Relations, Search, outside};

/// Something that the sources say and the answer does not use.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct NotApplied {
    /// Why it is not used.
    pub kind: NotAppliedKind,
    /// The member that holds the record.
    pub repo: String,
    /// The file and the text in question.
    pub reference: String,
}

/// Why something that the sources say is not used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NotAppliedKind {
    /// A relation of a path to a record that no member holds.
    UnknownTarget,
    /// A key of a principal or an asset that its type does not declare.
    UnreadKey,
    /// The id of a record in the text of a body.
    UnreadBody,
}

/// A relation of a path whose target has no record in an available member.
#[derive(Debug)]
struct Missing {
    verb: String,
    /// The target as the author wrote it.
    target: String,
}

/// What the records say and no path follows.
#[derive(Debug, Default)]
pub(super) struct Unapplied {
    targets: BTreeMap<Address, Vec<Missing>>,
    keys: BTreeMap<Address, Vec<String>>,
    /// The records that a body names, each with the id as written there.
    body: BTreeMap<Address, BTreeSet<(String, Address)>>,
}

/// What [`Unapplied::read`] looks things up in.
pub(super) struct Loaded<'a> {
    pub(super) records: &'a BTreeMap<Address, Option<Record>>,
    pub(super) texts: &'a BTreeMap<Address, Text>,
    /// The relation verbs of the path families.
    pub(super) verbs: &'a BTreeSet<&'a str>,
    pub(super) declared: &'a Declared<'a>,
    pub(super) names: &'a Names<'a>,
    /// The relations that Quire resolved to a record.
    pub(super) outgoing: &'a Relations,
}

impl Unapplied {
    pub(super) fn read(loaded: &Loaded<'_>, is_available: impl Fn(&str) -> bool) -> Self {
        let mut ids: BTreeMap<String, Vec<&Address>> = BTreeMap::new();
        for address in loaded.records.keys() {
            if let Some(id) = id(address) {
                ids.entry(id.to_lowercase()).or_default().push(address);
            }
        }
        let mut found = Self::default();
        for (address, record) in loaded.records {
            let Some(record) = record else {
                continue;
            };
            let missing = missing(address, record, loaded, &is_available);
            if !missing.is_empty() {
                found.targets.insert(address.clone(), missing);
            }
            let keys = loaded
                .declared
                .unread_keys(address.repo(), record, loaded.names);
            if !keys.is_empty() {
                found.keys.insert(address.clone(), keys);
            }
            if !record
                .kind()
                .is_some_and(|kind| loaded.declared.is_access_type(kind))
            {
                continue;
            }
            let words = loaded.texts.get(address).into_iter();
            let named: BTreeSet<_> = words
                .flat_map(|text| &text.words)
                .flat_map(|word| {
                    let records = ids.get(&word.to_lowercase()).into_iter().flatten();
                    records.map(move |named| (word.clone(), (*named).clone()))
                })
                .filter(|(_, named)| named != address)
                .collect();
            if !named.is_empty() {
                found.body.insert(address.clone(), named);
            }
        }
        found
    }
}

fn missing(
    address: &Address,
    record: &Record,
    loaded: &Loaded<'_>,
    is_available: &impl Fn(&str) -> bool,
) -> Vec<Missing> {
    record
        .fields
        .get("relationships")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|relation| {
            let verb = relation.get("type")?.as_str()?;
            let target = relation.get("target")?.as_str()?;
            let named = outside::repo(target);
            let repo = named.as_deref().unwrap_or(address.repo());
            // Quire can resolve a reference that is no address of a record, by
            // its last part, and the query then applies the relation.
            let last = target.rsplit('/').next();
            let is_resolved = loaded
                .outgoing
                .get(address)
                .and_then(|verbs| verbs.get(verb))
                .is_some_and(|reached| reached.iter().any(|reached| id(reached) == last));
            let is_missing = loaded.verbs.contains(verb)
                && !is_resolved
                && is_available(repo)
                && !self::address(address.repo(), target)
                    .is_some_and(|target| loaded.records.contains_key(&target));
            is_missing.then(|| Missing {
                verb: verb.to_owned(),
                target: target.to_owned(),
            })
        })
        .collect()
}

fn id(address: &Address) -> Option<&str> {
    Some(address.as_str().rsplit_once('/')?.1)
}

impl Corpus {
    /// What the sources say and an answer from this search does not use: every
    /// relation to a record that is not there, and what stands unread at the
    /// records that the search reaches.
    #[must_use]
    #[implements("FR-268-AC-27", "FR-268-AC-28", "FR-268-AC-29")]
    pub fn not_applied(&self, search: &Search<'_>) -> BTreeSet<NotApplied> {
        let entry = |kind, address: &Address, reference| NotApplied {
            kind,
            repo: address.repo().to_owned(),
            reference,
        };
        let mut found = BTreeSet::new();
        for (address, missing) in &self.unapplied.targets {
            let Some(record) = self.record(address) else {
                continue;
            };
            found.extend(missing.iter().map(|missing| {
                let reference = reference(record, missing);
                entry(NotAppliedKind::UnknownTarget, address, reference)
            }));
        }
        let mut reached: BTreeSet<&Address> = self
            .reached(search)
            .into_iter()
            .map(|(address, _)| address)
            .collect();
        reached.extend(search.seeds);
        for (address, keys) in &self.unapplied.keys {
            let Some(record) = self.record(address).filter(|_| reached.contains(address)) else {
                continue;
            };
            found.extend(keys.iter().map(|key| {
                let reference = format!("{}: {key}", record.path.display());
                entry(NotAppliedKind::UnreadKey, address, reference)
            }));
        }
        for (address, named) in &self.unapplied.body {
            let Some(record) = self.record(address) else {
                continue;
            };
            let is_met = reached.contains(address);
            found.extend(
                named
                    .iter()
                    .filter(|(_, named)| is_met || reached.contains(named))
                    .map(|(word, _)| {
                        let reference = format!("{}: {word}", record.path.display());
                        entry(NotAppliedKind::UnreadBody, address, reference)
                    }),
            );
        }
        found
    }
}

fn reference(record: &Record, missing: &Missing) -> String {
    let path = record.path.display();
    format!("{path}: {}: {}", missing.verb, missing.target)
}
