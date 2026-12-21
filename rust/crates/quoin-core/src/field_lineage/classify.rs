// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;
use quoin_quire::paths::{Address, PathWitness, Record};
use serde_json::Value;

use super::types::{FieldState, LineageDirection, LineageGapCode, LineageHop, LineagePath};
use super::walk::{
    APPROVED_CHANGE, Branch, CLASSIFICATION, Mapping, RECLASSIFIES_FROM, RECLASSIFIES_TO, Walk,
    complete_operation, declared_count, reached, text,
};

#[implements("FR-269-AC-1", "FR-269-AC-2", "FR-269-AC-3")]
pub(super) fn classify(walk: &mut Walk<'_>, mut branch: Branch) -> LineagePath {
    let source = if walk.request.direction == LineageDirection::Upstream {
        branch.mappings.reverse();
        branch
            .mappings
            .first()
            .map_or(branch.start, |first| first.from.clone())
    } else {
        branch.start
    };
    let mut active = BTreeSet::new();
    let source = state(walk, source, &mut active);
    let mut hops = Vec::new();
    for mapping in branch.mappings {
        let changes = substitutions(walk, &mapping, &active);
        for from in changes.keys() {
            active.remove(from);
        }
        active.extend(changes.values().map(|(_, to)| to.clone()));
        let target = state(walk, mapping.to, &mut active);
        hops.push(LineageHop {
            mapping: mapping.address,
            maps_from: mapping.maps_from,
            maps_to: mapping.maps_to,
            substitutions: changes
                .into_iter()
                .map(|(from, (decision, _))| (from, decision))
                .collect(),
            target,
        });
    }
    LineagePath {
        source,
        hops,
        end: branch.end,
    }
}

fn state(walk: &mut Walk<'_>, field: Address, active: &mut BTreeSet<Address>) -> FieldState {
    active.extend(
        context(walk, &field, CLASSIFICATION.name)
            .filter_map(reached)
            .cloned(),
    );
    if active.is_empty() {
        walk.gap(LineageGapCode::UnclassifiedBranch, &field);
    }
    FieldState {
        field,
        classifications: active.clone(),
    }
}

fn substitutions(
    walk: &mut Walk<'_>,
    mapping: &Mapping,
    active: &BTreeSet<Address>,
) -> BTreeMap<Address, (Address, Address)> {
    let record = walk.corpus.record(&mapping.address);
    let authored = declared_count(record, APPROVED_CHANGE.name);
    let decisions: Vec<_> = context(walk, &mapping.address, APPROVED_CHANGE.name)
        .filter_map(reached)
        .cloned()
        .collect();
    if authored != decisions.len() {
        walk.gap(LineageGapCode::UnresolvedReclassification, &mapping.address);
        return BTreeMap::new();
    }
    if !complete_operation(record) {
        return BTreeMap::new();
    }
    let mut approved = BTreeMap::new();
    let mut ambiguous = BTreeSet::new();
    for decision in decisions {
        let record = walk.corpus.record(&decision);
        match text(record, "status") {
            Some("proposed" | "rejected") => continue,
            Some("approved") => {}
            _ => {
                walk.gap(LineageGapCode::UnresolvedReclassification, &decision);
                return BTreeMap::new();
            }
        }

        let Some((from, to)) = approved_classes(walk, &decision) else {
            walk.gap(LineageGapCode::UnresolvedReclassification, &decision);
            return BTreeMap::new();
        };
        if !active.contains(&from) {
            walk.gap(LineageGapCode::UnresolvedReclassification, &decision);
            continue;
        }
        if approved.insert(from.clone(), (decision, to)).is_some() {
            ambiguous.insert(from);
        }
    }
    if !ambiguous.is_empty() {
        walk.gap(LineageGapCode::UnresolvedReclassification, &mapping.address);
        approved.retain(|class, _| !ambiguous.contains(class));
    }
    approved
}

fn approved_classes(walk: &Walk<'_>, decision: &Address) -> Option<(Address, Address)> {
    let record = walk.corpus.record(decision)?;
    if !approved_premises(record)
        || declared_count(Some(record), RECLASSIFIES_FROM.name) != 1
        || declared_count(Some(record), RECLASSIFIES_TO.name) != 1
    {
        return None;
    }
    let from = unique_target(walk, decision, RECLASSIFIES_FROM.name)?;
    let to = unique_target(walk, decision, RECLASSIFIES_TO.name)?;
    Some((from.clone(), to.clone()))
}

fn approved_premises(record: &Record) -> bool {
    let mut seen = BTreeSet::new();
    text(Some(record), "owner").is_some()
        && text(Some(record), "rationale").is_some()
        && record
            .fields
            .get("evidence")
            .and_then(Value::as_array)
            .is_some_and(|entries| {
                !entries.is_empty()
                    && entries.iter().all(|entry| {
                        let reference = entry.get("reference").and_then(Value::as_str);
                        let revision = entry.get("revision").and_then(Value::as_str);
                        reference
                            .zip(revision)
                            .is_some_and(|(reference, revision)| {
                                !reference.trim().is_empty()
                                    && !revision.trim().is_empty()
                                    && seen.insert((reference, revision))
                            })
                    })
            })
}

fn unique_target<'a>(walk: &'a Walk<'_>, address: &Address, name: &str) -> Option<&'a Address> {
    let mut matches = context(walk, address, name);
    let first = reached(matches.next()?)?;
    matches.next().is_none().then_some(first)
}

pub(super) fn context<'a>(
    walk: &'a Walk<'_>,
    address: &Address,
    name: &str,
) -> impl Iterator<Item = &'a PathWitness> {
    walk.context
        .get(address)
        .into_iter()
        .flatten()
        .filter(move |path| path.hops.first().is_some_and(|hop| hop.step == name))
}
