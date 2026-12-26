// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! What an address or an id names on one revision (FR-272).
//!
//! Links, trace marks and FR-062 rows are all read here. Separate readings once
//! let one form lead to a record as a link and to nothing as a gap.

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;

use super::inventory::{Id, Inventory};
use super::written::Catalog;

/// What a text names.
pub(super) enum Named<'a> {
    /// An analysed record, by its id. An id that a record declares names that record.
    Record(&'a str),
    /// A contract record of the FR-271 inventory.
    Contract(&'a Id),
    /// A record of this type outside the analysis, or an id that one declares.
    NotAnalysed(&'a str),
    /// Something in another repository.
    Elsewhere,
    /// An id that each of these files holds.
    Repeated(BTreeSet<&'a str>),
    Nothing,
}

impl Named<'_> {
    /// Why the text leads to no record, as the end of a sentence about it.
    fn problem(&self) -> Option<String> {
        match self {
            Self::Record(_) => None,
            Self::Contract(id) => Some(format!(
                "which is a contract in {} and no written record",
                id.path
            )),
            Self::NotAnalysed(kind) => {
                Some(format!("which is of the record type {kind}, not analysed"))
            }
            Self::Elsewhere => Some("which is in another repository".to_owned()),
            Self::Repeated(paths) => Some(held_by(paths)),
            Self::Nothing => Some("which no record of this revision holds as written".to_owned()),
        }
    }
}

/// The part of a gap that names the files with the same id.
pub(super) fn held_by(paths: &BTreeSet<&str>) -> String {
    let paths: Vec<&str> = paths.iter().copied().collect();
    format!("which {} hold", paths.join(" and "))
}

/// Where a trace mark leads.
#[derive(Default)]
pub(super) struct Lead<'a> {
    /// Each analysed record, with the ids of a test case that lead to it. The mark
    /// names a record without such ids itself.
    pub(super) records: BTreeMap<&'a str, BTreeSet<String>>,
    /// Each part that leads nowhere, as the end of a sentence about the mark.
    pub(super) problems: BTreeSet<String>,
}

/// The names of one revision.
pub(super) struct Names<'a> {
    catalog: &'a Catalog,
    namespace: &'a str,
    /// The contract records by their address below the repository.
    contracts: BTreeMap<String, &'a Id>,
}

impl<'a> Names<'a> {
    pub(super) fn new(catalog: &'a Catalog, inventory: &'a Inventory, namespace: &'a str) -> Self {
        Self {
            catalog,
            namespace,
            contracts: inventory
                .records
                .keys()
                .map(|id| (contract_address(id), id))
                .collect(),
        }
    }

    /// Read a link target, the id of a mark or an FR-062 requirement.
    ///
    /// An address that states no record as written names one by the last segment of
    /// its path, as Quire resolves `ix://<org>/<repo>/spec/<class>/<ID>` (Quire
    /// FR-026, which Quire does not expose as a function).
    #[implements("FR-272-AC-12", "FR-272-AC-15")]
    pub(super) fn resolve(&self, text: &str) -> Named<'a> {
        let address = unqualify(self.namespace, text);
        if address.is_none() && text.starts_with("ix://") {
            return Named::Elsewhere;
        }
        if let Some(id) = address.and_then(|address| self.contracts.get(address)) {
            return Named::Contract(id);
        }
        let stated = without_fragment(address.unwrap_or(text));
        match (self.stated(stated), stated.rsplit_once('/')) {
            (Named::Nothing, Some((_, last))) if address.is_some() => self.stated(last),
            (named, _) => named,
        }
    }

    /// What an id, or else a path, names.
    fn stated(&self, name: &str) -> Named<'a> {
        let catalog = self.catalog;
        let held = catalog.records.get(name);
        let declared = catalog.declared.get(name);
        let files: BTreeSet<&'a str> = held
            .into_iter()
            .chain(declared)
            .flatten()
            .map(String::as_str)
            .collect();
        let mut one_by_one = files.iter();
        match (one_by_one.next(), one_by_one.next()) {
            (None, _) => self.at(name),
            (Some(path), None) => self.at(path),
            // The record of a test case and its row in a Test Matrix are one test case.
            _ if held.is_some_and(|paths| {
                paths.len() == 1 && paths.iter().all(|path| catalog.verifies.contains_key(path))
            }) && declared.is_some_and(|paths| {
                paths.len() == 1 && catalog.test_cases.get(name) == Some(paths)
            }) =>
            {
                held.and_then(BTreeSet::first)
                    .map_or(Named::Nothing, |path| self.at(path))
            }
            _ => Named::Repeated(files),
        }
    }

    /// The typed record in the file at `path`.
    fn at(&self, path: &str) -> Named<'a> {
        let catalog = self.catalog;
        if let Some(id) = catalog.path_ids.get(path) {
            Named::Record(id)
        } else if let Some(kind) = catalog.not_analysed.get(path) {
            Named::NotAnalysed(kind)
        } else if let Some(files) = catalog
            .repeated
            .get(path)
            .and_then(|id| catalog.records.get(id))
        {
            Named::Repeated(files.iter().map(String::as_str).collect())
        } else {
            Named::Nothing
        }
    }

    /// Where a mark with this id leads: to the record that holds or declares the id,
    /// or, for a test case, to what the test case verifies.
    #[implements("FR-272-AC-16")]
    pub(super) fn lead(&self, id: &str) -> Lead<'a> {
        let mut lead = Lead::default();
        let named = self.resolve(id);
        match named {
            Named::Record(record) => {
                lead.records.insert(record, BTreeSet::new());
            }
            Named::NotAnalysed(_) | Named::Nothing => {
                let stated = without_fragment(unqualify(self.namespace, id).unwrap_or(id));
                let case = self.case_id(stated);
                if let Named::Repeated(paths) = self.stated(case) {
                    lead.problems.insert(held_by(&paths));
                } else {
                    self.verified(case, &named, &mut lead);
                }
            }
            Named::Contract(_) | Named::Elsewhere | Named::Repeated(_) => {
                lead.problems.extend(named.problem());
            }
        }
        lead
    }

    /// A path names the test case by its declared ID, even when the filename
    /// differs from the ID referenced by matrix rows and verification cells.
    fn case_id<'b>(&'b self, stated: &'b str) -> &'b str {
        let catalog = self.catalog;
        if catalog.not_analysed.contains_key(stated)
            && let Some((id, _)) = catalog
                .records
                .iter()
                .find(|(_, paths)| paths.contains(stated))
        {
            return id;
        }
        stated.rsplit('/').next().unwrap_or(stated)
    }

    /// Follow what the test case `id` verifies, one step.
    fn verified(&self, id: &str, named: &Named<'a>, lead: &mut Lead<'a>) {
        let mut outside = BTreeSet::new();
        for target in self.verified_ids(id) {
            let found = self.resolve(target);
            if let Named::Record(record) = found {
                let through = lead.records.entry(record).or_default();
                through.insert(target.to_owned());
                continue;
            }
            let Some(problem) = found.problem() else {
                continue;
            };
            let problem = format!("which verifies {target}, {problem}");
            if matches!(found, Named::NotAnalysed(_)) {
                outside.insert(problem);
            } else {
                lead.problems.insert(problem);
            }
        }
        if !lead.records.is_empty() || !lead.problems.is_empty() {
            return;
        }
        if outside.is_empty() {
            let states = matches!(named, Named::NotAnalysed(_))
                .then_some(" and states nothing that it verifies");
            lead.problems.extend(
                named
                    .problem()
                    .map(|why| format!("{why}{}", states.unwrap_or_default())),
            );
        } else {
            lead.problems = outside;
        }
    }

    /// What the record of a test case, its table row and the criteria that name it
    /// state. The caller has checked that no two records hold the id.
    fn verified_ids(&self, case: &str) -> BTreeSet<&'a str> {
        let catalog = self.catalog;
        let records = catalog.records.get(case).into_iter().flatten();
        let relations = records.filter_map(|path| catalog.verifies.get(path));
        let is_analysed =
            |path: &str| catalog.path_ids.contains_key(path) || catalog.repeated.contains_key(path);
        let own_rows = catalog
            .case_rows
            .iter()
            .filter(|row| row.id == case && catalog.not_analysed.contains_key(&row.document))
            .flat_map(|row| &row.names);
        let criteria = catalog
            .verification_rows
            .iter()
            .filter(|row| row.names.contains(case) && is_analysed(&row.document))
            .map(|row| &row.id);
        relations
            .flatten()
            .chain(own_rows)
            .chain(criteria)
            .map(String::as_str)
            .collect()
    }
}

/// The address of a contract record below its repository.
fn contract_address(id: &Id) -> String {
    let locator = id.locator.strip_prefix('#').unwrap_or(&id.locator);
    format!("{}#{locator}", id.path)
}

fn without_fragment(address: &str) -> &str {
    address
        .split_once('#')
        .map_or(address, |(stated, _)| stated)
}

pub(super) fn qualify(namespace: &str, id: &str) -> String {
    format!("ix://{namespace}/{id}")
}

/// What follows the namespace in an address of this repository. The owner and the
/// repository compare without ASCII letter case, as Quire FR-085 has it.
#[implements("FR-272-AC-15")]
fn unqualify<'a>(namespace: &str, address: &'a str) -> Option<&'a str> {
    let rest = address.strip_prefix("ix://")?;
    let (own, rest) = rest.split_at_checked(namespace.len())?;
    own.eq_ignore_ascii_case(namespace)
        .then(|| rest.strip_prefix('/'))?
}
