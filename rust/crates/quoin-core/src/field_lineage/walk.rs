// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;
use quoin_quire::paths::{
    Address, Corpus, Direction::Forward, PathGap, PathWitness, PolicyIdentity, QueryMember, Record,
    Repeat, Search, Step, Truncation,
};
use serde_json::Value;

use super::types::{
    BranchEnd, LineageDirection, LineageError, LineageGap, LineageGapCode, LineageRequest,
};

pub(super) const FIELD: &[&str] = &["data_field"];
pub(super) const LOCATION: &[&str] = &["data_schema", "part", "data_sink"];
const SINK: &[&str] = &["data_sink"];
const DELIVERY: &[&str] = &["part", "connection"];
const CONNECTION: &[&str] = &["connection"];
const MAPPING: &[&str] = &["field_mapping"];
const CLASS: &[&str] = &["data_classification"];
const APPROVAL: &[&str] = &["class_reclassification"];
const BOUNDARY: &[&str] = &["trust_boundary"];

macro_rules! architecture_step {
    ($verb:literal, $from:expr, $to:expr) => {
        Step::new(
            $verb,
            concat!("agent-ix/spec-objects-architecture:", $verb),
            Forward,
            $from,
            $to,
            Repeat { min: 1, max: 1 },
        )
    };
}

pub(super) const LOCATION_OF: Step = architecture_step!("located_in", FIELD, LOCATION);
pub(super) const CLASSIFICATION: Step =
    architecture_step!("carries", &["data_field", "connection", "data_sink"], CLASS);
pub(super) const VIA: Step = architecture_step!("via_connection", MAPPING, CONNECTION);
pub(super) const DELIVERS: Step = architecture_step!("delivers_to", DELIVERY, SINK);
pub(super) const CROSSES: Step = architecture_step!("crosses", CONNECTION, BOUNDARY);
pub(super) const APPROVED_CHANGE: Step =
    architecture_step!("has_reclassification", MAPPING, APPROVAL);
const MAPS_FROM: Step = architecture_step!("maps_from", MAPPING, FIELD);
const MAPS_TO: Step = architecture_step!("maps_to", MAPPING, FIELD);

pub(super) const RECLASSIFIES_FROM: Step = Step::new(
    "reclassifies_from",
    "agent-ix/spec-objects-security:reclassifies_from",
    Forward,
    APPROVAL,
    CLASS,
    Repeat { min: 1, max: 1 },
);
pub(super) const RECLASSIFIES_TO: Step = Step::new(
    "reclassifies_to",
    "agent-ix/spec-objects-security:reclassifies_to",
    Forward,
    APPROVAL,
    CLASS,
    Repeat { min: 1, max: 1 },
);

/// A pair of validated field endpoints in the original direction.
#[derive(Clone)]
pub(super) struct Mapping {
    pub address: Address,
    pub from: Address,
    pub to: Address,
    pub maps_from: PathWitness,
    pub maps_to: PathWitness,
}

impl Mapping {
    fn next(&self, direction: LineageDirection) -> &Address {
        match direction {
            LineageDirection::Downstream => &self.to,
            LineageDirection::Upstream => &self.from,
        }
    }
}

pub(super) struct Branch {
    pub start: Address,
    pub mappings: Vec<Mapping>,
    pub end: BranchEnd,
}

pub(super) struct Walk<'a> {
    pub corpus: &'a Corpus,
    pub request: &'a LineageRequest,
    pub policy: PolicyIdentity,
    pub members: Vec<QueryMember>,
    pub path_gaps: BTreeSet<PathGap>,
    pub truncation: BTreeSet<Truncation>,
    pub gaps: BTreeSet<LineageGap>,
    pub context: BTreeMap<Address, Vec<PathWitness>>,
    adjacency: BTreeMap<Address, Vec<Mapping>>,
    checked_mappings: BTreeSet<Address>,
    work: usize,
}

impl<'a> Walk<'a> {
    pub(super) fn new(corpus: &'a Corpus, request: &'a LineageRequest) -> Self {
        Self {
            corpus,
            request,
            policy: PolicyIdentity {
                id: "regulated-assurance".into(),
                version: "1".into(),
            },
            members: Vec::new(),
            path_gaps: BTreeSet::new(),
            truncation: BTreeSet::new(),
            gaps: BTreeSet::new(),
            context: BTreeMap::new(),
            adjacency: BTreeMap::new(),
            checked_mappings: BTreeSet::new(),
            work: 0,
        }
    }

    pub(super) fn gap(&mut self, code: LineageGapCode, address: &Address) {
        self.gaps.insert(LineageGap {
            code,
            address: address.clone(),
        });
    }

    fn search(
        &mut self,
        seeds: &[Address],
        steps: &[Step],
    ) -> Result<Vec<PathWitness>, LineageError> {
        let (paths, _) = self.search_with_truncation(seeds, steps)?;
        Ok(paths)
    }

    #[implements("FR-269-AC-7", "FR-269-AC-8")]
    fn search_with_truncation(
        &mut self,
        seeds: &[Address],
        steps: &[Step],
    ) -> Result<(Vec<PathWitness>, bool), LineageError> {
        let report = self.corpus.search(&Search {
            policy: &self.policy,
            scope: &self.request.scope,
            as_of: &self.request.as_of,
            seeds,
            steps,
            limits: self.request.limits.quire(),
            admits: &|_, record| !changes_no_class(record),
        })?;
        let truncated = !report.truncation.is_empty();
        self.members = report.members;
        self.path_gaps.extend(report.gaps);
        self.truncation.extend(report.truncation);
        Ok((report.paths, truncated))
    }

    pub(super) fn links(
        &mut self,
        seed: &Address,
        step: &Step,
    ) -> Result<Vec<PathWitness>, LineageError> {
        let (paths, _) = self.links_with_truncation(seed, step)?;
        Ok(paths)
    }

    pub(super) fn links_with_truncation(
        &mut self,
        seed: &Address,
        step: &Step,
    ) -> Result<(Vec<PathWitness>, bool), LineageError> {
        // Keep per-seed lookups separate so incomplete context remains attributable.
        let (paths, truncated) =
            self.search_with_truncation(std::slice::from_ref(seed), std::slice::from_ref(step))?;
        self.context
            .entry(seed.clone())
            .or_default()
            .extend(paths.iter().cloned());
        Ok((paths, truncated))
    }

    #[implements("FR-269-AC-1", "FR-269-AC-2", "FR-269-AC-3")]
    pub(super) fn seeds(&mut self) -> Result<(BTreeSet<Address>, Vec<PathWitness>), LineageError> {
        let seed = &self.request.seed;
        let kind = self.corpus.record(seed).and_then(Record::kind);
        let mut attached = Vec::new();
        // Even a field seed runs a native query, to establish coverage and seed validity.
        if matches!(kind, None | Some("data_field")) {
            let found = self.search(std::slice::from_ref(seed), &[])?;
            if found.is_empty() {
                self.gap(LineageGapCode::MissingSeedField, seed);
            }
            return Ok((found.into_iter().map(|path| path.root).collect(), attached));
        }

        attached.extend(self.search(std::slice::from_ref(seed), &[LOCATION_OF.reversed()])?);
        if kind == Some("data_sink") {
            self.links(seed, &DELIVERS.reversed())?;
            attached.extend(self.search(
                std::slice::from_ref(seed),
                &[DELIVERS.reversed(), VIA.reversed(), MAPS_TO],
            )?);
            attached.extend(self.search(
                std::slice::from_ref(seed),
                &[DELIVERS.reversed(), LOCATION_OF.reversed()],
            )?);
        }
        let fields = attached
            .iter()
            .filter_map(reached)
            .cloned()
            .collect::<BTreeSet<_>>();
        if fields.is_empty() {
            self.gap(LineageGapCode::MissingSeedField, seed);
        }
        Ok((fields, attached))
    }

    #[implements("FR-269-AC-3", "FR-269-AC-4")]
    fn mappings(&mut self, field: &Address) -> Result<Vec<Mapping>, LineageError> {
        if let Some(known) = self.adjacency.get(field) {
            return Ok(known.clone());
        }
        let contact = match self.request.direction {
            LineageDirection::Downstream => MAPS_FROM,
            LineageDirection::Upstream => MAPS_TO,
        };
        let candidates = self.search(std::slice::from_ref(field), &[contact.reversed()])?;
        let mapping_ids: BTreeSet<_> = candidates.iter().filter_map(reached).cloned().collect();
        let mut mappings = Vec::new();
        for address in mapping_ids {
            if let Some(mapping) = self.mapping(&address)? {
                if !complete_operation(self.corpus.record(&address)) {
                    self.gap(LineageGapCode::IncompleteTransform, &address);
                }
                mappings.push(mapping);
            }
        }
        self.adjacency.insert(field.clone(), mappings.clone());
        Ok(mappings)
    }

    pub(super) fn check_mapping_endpoints(
        &mut self,
        address: &Address,
    ) -> Result<(), LineageError> {
        if !self.checked_mappings.contains(address) {
            let _ = self.mapping(address)?;
        }
        Ok(())
    }

    #[implements("FR-269-AC-3")]
    fn mapping(&mut self, address: &Address) -> Result<Option<Mapping>, LineageError> {
        let (sources, sources_truncated) = self.links_with_truncation(address, &MAPS_FROM)?;
        let (targets, targets_truncated) = self.links_with_truncation(address, &MAPS_TO)?;
        self.checked_mappings.insert(address.clone());
        let record = self.corpus.record(address);
        if declared_count(record, MAPS_FROM.name) != 1
            || declared_count(record, MAPS_TO.name) != 1
            || invalid_endpoints(&sources, sources_truncated)
            || invalid_endpoints(&targets, targets_truncated)
        {
            self.gap(LineageGapCode::IncompleteMapping, address);
            return Ok(None);
        }
        let ([maps_from], [maps_to]) = (sources.as_slice(), targets.as_slice()) else {
            return Ok(None);
        };
        let (Some(from), Some(to)) = (reached(maps_from), reached(maps_to)) else {
            return Ok(None);
        };
        Ok(Some(Mapping {
            address: address.clone(),
            from: from.clone(),
            to: to.clone(),
            maps_from: maps_from.clone(),
            maps_to: maps_to.clone(),
        }))
    }

    /// Name each mapping without a source or without a target. It can belong to
    /// any branch, and a search for the mappings of a field does not find it.
    #[implements("FR-269-AC-9")]
    pub(super) fn unattached_mappings(&mut self) {
        for (address, record) in self.corpus.of_kind("field_mapping") {
            if [MAPS_FROM.name, MAPS_TO.name]
                .iter()
                .any(|end| declared_count(Some(record), end) == 0)
            {
                self.gap(LineageGapCode::IncompleteMapping, address);
            }
        }
    }

    #[implements("FR-269-AC-4")]
    pub(super) fn branches(
        &mut self,
        seeds: BTreeSet<Address>,
    ) -> Result<Vec<Branch>, LineageError> {
        let mut paths = Vec::new();
        for seed in seeds {
            if !self.branch(
                &seed,
                &seed,
                &mut Vec::new(),
                &mut BTreeSet::from([seed.clone()]),
                &mut paths,
            )? {
                break;
            }
        }
        Ok(paths)
    }

    fn branch(
        &mut self,
        seed: &Address,
        field: &Address,
        prefix: &mut Vec<Mapping>,
        visited: &mut BTreeSet<Address>,
        paths: &mut Vec<Branch>,
    ) -> Result<bool, LineageError> {
        if paths.len() == self.request.limits.max_paths {
            self.truncation.insert(Truncation::MaxPaths);
            return Ok(false);
        }
        if self.work == self.request.limits.max_work {
            self.truncation.insert(Truncation::MaxWork);
            Self::emit(seed, prefix, BranchEnd::Bound, paths);
            return Ok(false);
        }
        self.work += 1;
        let mappings = self.mappings(field)?;
        if mappings.is_empty() {
            Self::emit(seed, prefix, BranchEnd::Terminal, paths);
        } else if prefix.len() == self.request.limits.max_depth {
            self.truncation.insert(Truncation::MaxDepth);
            Self::emit(seed, prefix, BranchEnd::Bound, paths);
        } else {
            for mapping in mappings {
                let next = mapping.next(self.request.direction).clone();
                prefix.push(mapping);
                let within_bounds = if visited.insert(next.clone()) {
                    let within_bounds = self.branch(seed, &next, prefix, visited, paths)?;
                    visited.remove(&next);
                    within_bounds
                } else if paths.len() == self.request.limits.max_paths {
                    self.truncation.insert(Truncation::MaxPaths);
                    false
                } else {
                    Self::emit(seed, prefix, BranchEnd::Cycle, paths);
                    true
                };
                prefix.pop();
                if !within_bounds {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    }

    fn emit(seed: &Address, prefix: &[Mapping], end: BranchEnd, paths: &mut Vec<Branch>) {
        paths.push(Branch {
            start: seed.clone(),
            mappings: prefix.to_vec(),
            end,
        });
    }
}

fn invalid_endpoints(paths: &[PathWitness], truncated: bool) -> bool {
    paths.len() > 1 || (paths.is_empty() && !truncated)
}

pub(super) fn reached(path: &PathWitness) -> Option<&Address> {
    path.hops.last().map(|hop| &hop.reached)
}

/// Whether a record is a decision that replaces no class.
#[implements("FR-269-AC-8")]
pub(super) fn changes_no_class(record: &Record) -> bool {
    record.kind() == Some("class_reclassification")
        && matches!(text(Some(record), "status"), Some("proposed" | "rejected"))
}

pub(super) fn complete_operation(record: Option<&Record>) -> bool {
    match text(record, "kind") {
        Some("copy" | "replicate" | "transfer") => true,
        Some("transform") => text(record, "operation").is_some(),
        _ => false,
    }
}

pub(super) fn text<'a>(record: Option<&'a Record>, key: &str) -> Option<&'a str> {
    record?
        .fields
        .get(key)?
        .as_str()
        .filter(|text| !text.trim().is_empty())
}

pub(super) fn declared_count(record: Option<&Record>, verb: &str) -> usize {
    record
        .and_then(|record| record.fields.get("relationships"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|relation| relation.get("type").and_then(Value::as_str) == Some(verb))
        .count()
}
