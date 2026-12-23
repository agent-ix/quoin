// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Relations to records that are not there, and what else the sources say that
//! an answer does not apply (FR-268).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use ix_trace_rs::implements;
use serde::Serialize;
use serde_json::Value;

use super::declared::Declared;
use super::names::{Names, address};
use super::unread::Text;
use super::{
    Address, Corpus, Direction, GapCode, PathGap, PathQueryReport, Record, ReportStatus, Search,
    Step, gap, outside,
};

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
    /// The id in the target.
    id: String,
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
            let id = match named {
                Some(_) => target.rsplit('/').next()?,
                None => target,
            };
            let repo = named.as_deref().unwrap_or(address.repo());
            let is_missing = loaded.verbs.contains(verb)
                && is_available(repo)
                && !self::address(address.repo(), target)
                    .is_some_and(|target| loaded.records.contains_key(&target));
            is_missing.then(|| Missing {
                verb: verb.to_owned(),
                target: target.to_owned(),
                id: id.to_owned(),
            })
        })
        .collect()
}

fn id(address: &Address) -> Option<&str> {
    Some(address.as_str().rsplit_once('/')?.1)
}

/// Whether a target without a record can be a misspelling of the record with
/// this id and title.
fn could_be(missing: &Missing, id: &str, title: Option<&str>) -> bool {
    let written = missing.id.trim().to_lowercase();
    let id = id.to_lowercase();
    written == id
        || (!(is_numbered(&written) && is_numbered(&id)) && is_one_apart(&written, &id))
        || title.is_some_and(|title| {
            title.trim().to_lowercase() == missing.target.trim().to_lowercase()
        })
}

/// Letters, a hyphen and digits, such as `p-17`. Two of these that differ name
/// two records.
fn is_numbered(id: &str) -> bool {
    id.rsplit_once('-').is_some_and(|(stem, number)| {
        !number.is_empty()
            && number.chars().all(|c| c.is_ascii_digit())
            && stem
                .split('-')
                .all(|part| !part.is_empty() && part.chars().all(char::is_alphabetic))
    })
}

/// Whether one inserted, deleted, replaced or swapped adjacent character turns
/// one text into the other.
fn is_one_apart(left: &str, right: &str) -> bool {
    let left: Vec<char> = left.chars().collect();
    let right: Vec<char> = right.chars().collect();
    let same = left.iter().zip(&right).take_while(|(a, b)| a == b).count();
    let (Some(left), Some(right)) = (left.get(same..), right.get(same..)) else {
        return false;
    };
    match (left, right) {
        ([], [_]) | ([_], []) => true,
        ([a, rest @ ..], [b, other @ ..]) => {
            rest == other
                || left.get(1..) == Some(right)
                || right.get(1..) == Some(left)
                || matches!((rest, other), ([c, tail @ ..], [d, end @ ..])
                    if a == d && b == c && tail == end)
        }
        _ => false,
    }
}

impl Corpus {
    /// Take out of a report the gaps for records that are not there that a
    /// reverse step found. Such a step looks over every declaration, so the gap
    /// says nothing about the asked record. [`Corpus::lookalike_gaps`] gives
    /// those that can matter. A gap that a forward step found stays.
    #[implements("FR-268-AC-28")]
    pub(super) fn set_aside_swept(&self, search: &Search<'_>, report: &mut PathQueryReport) {
        let reverse: BTreeSet<&str> = search
            .steps
            .iter()
            .filter(|step| step.direction == Direction::Reverse)
            .map(|step| step.name)
            .collect();
        report.gaps.retain(|gap| {
            gap.code != GapCode::DanglingTarget
                || !gap
                    .step
                    .as_deref()
                    .is_some_and(|step| reverse.contains(step))
                || !self.is_missing_target(gap)
        });
        if report.gaps.is_empty() && report.truncation.is_empty() {
            report.status = ReportStatus::Complete;
        }
    }

    /// Whether a gap names a declaration whose target has no record in an
    /// available member.
    fn is_missing_target(&self, gap: &PathGap) -> bool {
        let (Some(at), Some(reference)) = (&gap.occurrence, &gap.reference) else {
            return false;
        };
        self.unapplied.targets.iter().any(|(address, missing)| {
            address.repo() == at.repo
                && self
                    .record(address)
                    .is_some_and(|record| record.path == Path::new(&at.path))
                && missing.iter().any(|missing| missing.target == *reference)
        })
    }

    /// The relations to a record that is not there and that can be a misspelling
    /// of one that the search looks for, by a step that no path can take.
    ///
    /// A forward step needs no such look: Quire reports the target of each
    /// relation that it follows.
    #[implements("FR-268-AC-27", "FR-268-AC-28")]
    pub(super) fn lookalike_gaps(&self, search: &Search<'_>) -> Vec<PathGap> {
        if self.unapplied.targets.is_empty() {
            return Vec::new();
        }
        let reached = self.reached(search);
        let mut gaps = Vec::new();
        for (position, step) in search.steps.iter().enumerate() {
            if step.direction != Direction::Reverse {
                continue;
            }
            let sought = self.sought(search, &reached, position, step);
            for (source, missing) in &self.unapplied.targets {
                let Some(record) = self.record(source) else {
                    continue;
                };
                if !self.is_one_of(source, step.to_types) || !(search.admits)(source, record) {
                    continue;
                }
                let verb = self.verb(step);
                gaps.extend(
                    missing
                        .iter()
                        .filter(|missing| missing.verb == verb)
                        .filter(|missing| {
                            sought
                                .iter()
                                .any(|(id, title)| could_be(missing, id, *title))
                        })
                        .map(|missing| {
                            let reference = reference(record, missing);
                            gap(GapCode::DanglingTarget, source.repo(), reference)
                        }),
                );
            }
        }
        gaps
    }

    /// The ids and titles of the records that a reverse step starts from.
    fn sought<'a>(
        &'a self,
        search: &'a Search<'_>,
        reached: &BTreeSet<outside::State<'a>>,
        position: usize,
        step: &Step,
    ) -> Vec<(&'a str, Option<&'a str>)> {
        let asked = search
            .seeds
            .iter()
            .filter(|seed| self.record(seed).is_none() || self.is_one_of(seed, step.from_types));
        let standing = reached
            .iter()
            .filter(|(address, at)| *at == position && self.is_one_of(address, step.from_types))
            .map(|(address, _)| *address);
        asked
            .chain(standing)
            .filter_map(|address| {
                let title = self
                    .record(address)
                    .and_then(|record| record.fields.get("title")?.as_str());
                Some((id(address)?, title))
            })
            .collect()
    }

    /// What the sources say and an answer from this search does not use: every
    /// relation to a record that is not there, and what stands unread at the
    /// records that the search reaches.
    #[must_use]
    #[implements("FR-268-AC-29")]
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

#[cfg(test)]
mod tests {
    use ix_trace_rs::trace;

    use super::{Missing, could_be};

    #[trace("FR-268-AC-27", "FR-268-AC-28")]
    #[test]
    fn a_target_is_taken_for_a_record_only_if_it_looks_like_a_misspelling() {
        let like = |target: &str, id: &str, title: Option<&str>| {
            let missing = Missing {
                verb: "granted_to".to_owned(),
                target: target.to_owned(),
                id: target.to_owned(),
            };
            could_be(&missing, id, title)
        };
        for (target, id) in [
            ("vendor", "VENDOR"),
            ("VENDRO", "VENDOR"),
            ("VENDRS", "VENDORS"),
            ("VENDORSS", "VENDORS"),
            ("VENDIR", "VENDOR"),
            ("EVNDOR", "VENDOR"),
            ("p-17", "P-17"),
            ("P17", "P-17"),
        ] {
            assert!(like(target, id, None), "{target} {id}");
        }
        for (target, id) in [
            ("GONE", "VENDOR"),
            ("VEDNRO", "VENDOR"),
            ("P-18", "P-17"),
            ("P-71", "P-17"),
            ("P-1", "P-17"),
            ("G-17", "P-17"),
        ] {
            assert!(!like(target, id, None), "{target} {id}");
        }
        assert!(like("Turbine vendor", "P-17", Some("turbine Vendor")));
        assert!(!like("P-18", "P-17", Some("Vendor")));
    }
}
