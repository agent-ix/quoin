// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! FR-272 two-revision comparison and reverse contract dependency reach.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use ix_trace_rs::implements;
use serde::Serialize;

use super::inventory::{GapCode, Id, Inventory, Record, gap};
use super::{LocatedGap, Side, Site};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Change {
    Added,
    Modified,
    Removed,
    Affected,
}

impl Change {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Added => "added",
            Self::Modified => "modified",
            Self::Removed => "removed",
            Self::Affected => "affected",
        }
    }
}

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub(super) struct Hit {
    pub(super) id: Id,
    pub(super) change: Change,
    pub(super) site: Site,
    pub(super) service: Option<String>,
    pub(super) reason: String,
}

pub(super) struct Comparison<'a> {
    pub(super) base: &'a Inventory,
    pub(super) head: &'a Inventory,
    pub(super) base_revision: &'a str,
    pub(super) head_revision: &'a str,
}

#[implements("FR-272-AC-1", "FR-272-AC-2")]
pub(super) fn compare(input: &Comparison<'_>, gaps: &mut Vec<LocatedGap>) -> BTreeSet<Hit> {
    let keys: BTreeSet<_> = input
        .base
        .records
        .keys()
        .chain(input.head.records.keys())
        .collect();
    let mut hits = BTreeSet::new();
    for id in keys {
        let before = input.base.records.get(id);
        let after = input.head.records.get(id);
        match (before, after) {
            (Some(before), Some(after))
                if before.definition != after.definition
                    || before.service != after.service
                    || before.declared != after.declared =>
            {
                hits.insert(hit(
                    before,
                    Change::Modified,
                    Side::Base,
                    input.base_revision,
                    "definition changed",
                ));
                hits.insert(hit(
                    after,
                    Change::Modified,
                    Side::Head,
                    input.head_revision,
                    "definition changed",
                ));
            }
            (Some(before), None) => {
                if comparable(input.head, id, Side::Head, input.head_revision, gaps) {
                    hits.insert(hit(
                        before,
                        Change::Removed,
                        Side::Base,
                        input.base_revision,
                        "definition removed",
                    ));
                }
            }
            (None, Some(after)) => {
                if comparable(input.base, id, Side::Base, input.base_revision, gaps) {
                    hits.insert(hit(
                        after,
                        Change::Added,
                        Side::Head,
                        input.head_revision,
                        "definition added",
                    ));
                }
            }
            _ => (),
        }
    }
    for (side, revision, inventory) in [
        (Side::Base, input.base_revision, input.base),
        (Side::Head, input.head_revision, input.head),
    ] {
        walk(inventory, side, revision, &mut hits);
    }
    hits
}

fn comparable(
    inventory: &Inventory,
    id: &Id,
    side: Side,
    revision: &str,
    gaps: &mut Vec<LocatedGap>,
) -> bool {
    if inventory.parsed_paths.contains(&id.path) {
        true
    } else if inventory.unavailable.contains(&id.path) {
        if !inventory
            .gaps
            .iter()
            .any(|gap| gap.path == id.path && gap.code == GapCode::SourceUnavailable)
        {
            gaps.push(LocatedGap::new(
                side,
                revision,
                gap(
                    GapCode::SourceUnavailable,
                    &id.path,
                    "source could not be recognized on this side",
                ),
            ));
        }
        false
    } else {
        inventory.tree_available
    }
}

pub(super) fn linked(
    inventory: &Inventory,
    side: Side,
    revision: &str,
    native: super::written::NativeLinks,
    hits: &mut BTreeSet<Hit>,
) {
    for (id, reasons) in native {
        if let Some(record) = inventory.records.get(&id) {
            hits.extend(
                reasons
                    .iter()
                    .map(|reason| hit(record, Change::Affected, side, revision, reason)),
            );
        }
    }
    walk(inventory, side, revision, hits);
}

fn hit(record: &Record, change: Change, side: Side, revision: &str, reason: &str) -> Hit {
    Hit {
        id: record.id.clone(),
        change,
        site: Site::at(side, revision, &record.id.path),
        service: record.service.clone(),
        reason: reason.to_owned(),
    }
}

fn walk(inventory: &Inventory, side: Side, revision: &str, hits: &mut BTreeSet<Hit>) {
    let mut reverse: BTreeMap<&Id, BTreeSet<&Id>> = BTreeMap::new();
    for record in inventory.records.values() {
        for reference in &record.references {
            for target in &reference.targets {
                reverse.entry(target).or_default().insert(&record.id);
            }
        }
    }
    let start: BTreeSet<_> = hits
        .iter()
        .filter(|hit| hit.site.side == side)
        .map(|hit| hit.id.clone())
        .collect();
    let mut queue: VecDeque<_> = start.iter().cloned().collect();
    let mut visited = start;
    while let Some(id) = queue.pop_front() {
        for dependent in reverse.get(&id).into_iter().flatten() {
            if visited.insert((*dependent).clone())
                && let Some(record) = inventory.records.get(*dependent)
            {
                hits.insert(hit(
                    record,
                    Change::Affected,
                    side,
                    revision,
                    &format!("references {}{}", id.path, id.locator),
                ));
                queue.push_back((*dependent).clone());
            }
        }
    }
}
