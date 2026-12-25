// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;
use quoin_quire::paths::{Address, Direction::Reverse, PathGap, Record};

use super::in_force::is_in_force;
use super::types::{Declaration, LineageError, LineageGapCode};
use super::walk::{
    APPROVED_CHANGE, Branch, CLASSIFICATION, CROSSES, DELIVERS, LOCATION_OF, RECLASSIFIES_FROM,
    RECLASSIFIES_TO, VIA, Walk, declared_count, reached,
};

const SCOPE: &str = "scopes_field_lineage";
const PROTECTS: &str = "protects";

/// Every field and every mapping the branches pass through.
fn branch_members(branches: &[Branch]) -> (BTreeSet<Address>, BTreeSet<Address>) {
    let mut fields = BTreeSet::new();
    let mut mappings = BTreeSet::new();
    for branch in branches {
        fields.insert(branch.start.clone());
        for mapping in &branch.mappings {
            fields.extend([mapping.from.clone(), mapping.to.clone()]);
            mappings.insert(mapping.address.clone());
        }
    }
    (fields, mappings)
}

/// The connections that scope one of the fields. The relation belongs to no path
/// family, so the gaps that a search would report come with the answer.
#[implements("FR-269-AC-3", "FR-269-AC-10")]
fn scoping_connections(walk: &mut Walk<'_>, fields: &BTreeSet<Address>) -> BTreeSet<Address> {
    let (connections, gaps) = walk.corpus.declared_sources("connection", SCOPE, fields);
    walk.path_gaps.extend(gaps);
    connections
}

#[implements("FR-269-AC-1", "FR-269-AC-3", "FR-269-AC-5", "FR-269-AC-8")]
pub(super) fn enrich(
    walk: &mut Walk<'_>,
    branches: &[Branch],
) -> Result<BTreeSet<Address>, LineageError> {
    let (fields, mappings) = branch_members(branches);
    let mut destinations = BTreeSet::new();
    let mut scoped_connections = scoping_connections(walk, &fields);
    for field in fields {
        let locations = walk.links(&field, &LOCATION_OF)?;
        if locations.len() != 1 || declared_count(walk.corpus.record(&field), LOCATION_OF.name) != 1
        {
            walk.gap(LineageGapCode::MissingLocation, &field);
        }
        destinations.extend(locations.iter().filter_map(reached).cloned());
        walk.links(&field, &CLASSIFICATION)?;
    }

    let seed_connections: BTreeSet<_> = walk
        .context
        .get(&walk.request.seed)
        .into_iter()
        .flatten()
        .filter(|path| {
            path.hops
                .first()
                .is_some_and(|hop| hop.step == DELIVERS.name && hop.direction == Reverse)
        })
        .filter_map(reached)
        .filter(|address| kind(walk, address) == Some("connection"))
        .cloned()
        .collect();
    scoped_connections.extend(
        seed_connections
            .iter()
            .filter(|connection| {
                walk.corpus.names_outside(connection, SCOPE)
                    || walk
                        .corpus
                        .related_targets(connection, SCOPE)
                        .any(|address| kind(walk, address) == Some("data_field"))
            })
            .cloned(),
    );
    walk.unattached_mappings();
    let connections = mapping_context(walk, mappings)?;
    for connection in scoped_connections {
        let (candidates, truncated) = walk.links_with_truncation(&connection, &VIA.reversed())?;
        if candidates.is_empty() && !truncated {
            walk.gap(LineageGapCode::MissingConnectionMapping, &connection);
        }
        if seed_connections.contains(&connection) {
            // A connection can reach a mapping whose missing endpoint prevents seed discovery.
            for mapping in candidates.iter().filter_map(reached) {
                walk.check_mapping_endpoints(mapping)?;
            }
        }
    }
    for connection in connections.union(&seed_connections) {
        walk.links(connection, &CROSSES)?;
        walk.links(connection, &CLASSIFICATION)?;
        if connections.contains(connection) {
            destinations.extend(
                walk.links(connection, &DELIVERS)?
                    .iter()
                    .filter_map(reached)
                    .cloned(),
            );
        }
    }

    let parts: Vec<_> = destinations
        .iter()
        .filter(|address| kind(walk, address) == Some("part"))
        .cloned()
        .collect();
    for part in parts {
        destinations.extend(
            walk.links(&part, &DELIVERS)?
                .iter()
                .filter_map(reached)
                .cloned(),
        );
    }
    for target in &destinations {
        if kind(walk, target) == Some("data_sink") {
            walk.links(target, &CLASSIFICATION)?;
        }
    }
    if !branches.is_empty()
        && walk
            .corpus
            .record(&walk.request.seed)
            .is_some_and(|record| record.kind() != Some("data_field"))
    {
        destinations.insert(walk.request.seed.clone());
    }
    Ok(destinations)
}

fn mapping_context(
    walk: &mut Walk<'_>,
    mappings: BTreeSet<Address>,
) -> Result<BTreeSet<Address>, LineageError> {
    let mut connections = BTreeSet::new();
    let mut decisions = BTreeSet::new();
    for mapping in mappings {
        connections.extend(
            walk.links(&mapping, &VIA)?
                .iter()
                .filter_map(reached)
                .cloned(),
        );
        decisions.extend(
            walk.links(&mapping, &APPROVED_CHANGE)?
                .iter()
                .filter_map(reached)
                .cloned(),
        );
    }
    for decision in decisions {
        walk.links(&decision, &RECLASSIFIES_FROM)?;
        walk.links(&decision, &RECLASSIFIES_TO)?;
    }
    Ok(connections)
}

pub(super) fn kind<'a>(walk: &'a Walk<'_>, address: &Address) -> Option<&'a str> {
    walk.corpus.record(address).and_then(Record::kind)
}

/// The controls in force that protect what the trace reached, and what can hide
/// a control.
/// A control adds no flow, so its gaps change no destination.
#[implements("FR-269-AC-13", "FR-269-AC-14")]
pub(super) fn controls(
    walk: &Walk<'_>,
    destinations: &BTreeSet<Address>,
) -> (BTreeMap<Address, Vec<Address>>, Vec<PathGap>) {
    let assets = walk
        .request
        .destinations
        .iter()
        .map(|binding| &binding.asset);
    let targets: BTreeSet<Address> = walk
        .context
        .keys()
        .chain(destinations.iter())
        .chain(assets)
        .cloned()
        .collect();
    let (_, gaps) = walk.corpus.declared_sources("control", PROTECTS, &targets);
    let found = targets
        .iter()
        .filter_map(|target| {
            let controls: Vec<_> = walk
                .corpus
                .related_sources(target, PROTECTS)
                .filter(|address| {
                    walk.corpus.record(address).is_some_and(|record| {
                        record.kind() == Some("control")
                            && is_in_force(&record.fields, walk.request.as_of.as_str())
                    })
                })
                .cloned()
                .collect();
            (!controls.is_empty()).then(|| (target.clone(), controls))
        })
        .collect();
    (found, gaps)
}

pub(super) fn records(
    walk: &Walk<'_>,
    seed_paths: &[quoin_quire::paths::PathWitness],
    destinations: &BTreeSet<Address>,
    controls: &BTreeMap<Address, Vec<Address>>,
) -> BTreeMap<Address, Declaration> {
    let premises = walk
        .context
        .keys()
        .chain(
            walk.context
                .values()
                .flatten()
                .chain(seed_paths)
                .flat_map(|path| path.hops.iter().map(|hop| &hop.reached)),
        )
        .chain(std::iter::once(&walk.request.seed))
        .chain(destinations)
        .chain(controls.values().flatten())
        .chain(
            walk.request
                .destinations
                .iter()
                .flat_map(|binding| [&binding.destination, &binding.asset]),
        )
        .collect::<BTreeSet<_>>();
    premises
        .into_iter()
        .filter_map(|address| {
            let record = walk.corpus.record(address)?;
            let kind = record.kind()?;
            let names: &[&str] = match kind {
                "data_field" => &["field_path"],
                "field_mapping" => &["kind", "operation"],
                "data_sink" => &[
                    "kind",
                    "processor",
                    "processor_agreement",
                    "purpose",
                    "region",
                    "audience_roles",
                ],
                "data_classification" => &["level", "regulated_categories", "characteristics"],
                "class_reclassification" => &["status", "owner", "rationale", "evidence"],
                "trust_boundary" => &["trust_level"],
                "connection" => &["category", "protocol", "direction"],
                "asset" => &["tenant", "asset_type"],
                "control" => &["option_type", "safeguards"],
                _ => &[],
            };
            let fields = std::iter::once(&"title")
                .chain(names)
                .filter_map(|&name| Some((name.to_owned(), record.fields.get(name)?.clone())))
                .collect();
            Some((
                address.clone(),
                Declaration {
                    path: record.path.clone(),
                    revision: record.revision.clone(),
                    kind: kind.to_owned(),
                    fields,
                },
            ))
        })
        .collect()
}
