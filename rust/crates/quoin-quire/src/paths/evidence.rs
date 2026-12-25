// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! What the clause sets ask a record to show and what each record shows
//! (FR-306; quire-rs FR-106).

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;
use quire_rs::Registry;

use super::{Address, Corpus, Record};

/// The facts that one clause of one clause set asks for, for one of its outputs.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct ClauseNeed {
    /// `authority/id@version` of the clause set.
    pub clause_set: String,
    /// The clause's id.
    pub clause: String,
    /// The expected output that a record counts for.
    pub output: String,
    /// The evidence kind.
    pub kind: String,
    /// The facts that the record has to show.
    pub facts: Vec<String>,
}

/// The facts that each record shows, by kind.
type Shown = BTreeMap<Address, BTreeMap<String, BTreeSet<String>>>;

/// What the clause sets ask records to show, and what the records show.
pub(super) struct Evidence {
    needs: Vec<ClauseNeed>,
    shown: Shown,
}

impl Evidence {
    pub(super) fn read(
        registry: &Registry,
        records: &BTreeMap<Address, Option<Record>>,
        sources: &BTreeMap<Address, String>,
    ) -> Self {
        Self {
            needs: needs(registry),
            shown: shown(registry, records, sources),
        }
    }
}

fn needs(registry: &Registry) -> Vec<ClauseNeed> {
    let mut found: Vec<_> = registry
        .clause_sets()
        .flat_map(|set| {
            let key = format!("{}/{}@{}", set.authority, set.id, set.version);
            set.clauses.iter().flat_map(move |clause| {
                let key = key.clone();
                clause.needs.iter().flat_map(move |(output, kinds)| {
                    let key = key.clone();
                    kinds.iter().map(move |(kind, facts)| ClauseNeed {
                        clause_set: key.clone(),
                        clause: clause.id.clone(),
                        output: output.clone(),
                        kind: kind.clone(),
                        facts: facts.clone(),
                    })
                })
            })
        })
        .collect();
    found.sort();
    found
}

fn shown(
    registry: &Registry,
    records: &BTreeMap<Address, Option<Record>>,
    sources: &BTreeMap<Address, String>,
) -> Shown {
    sources
        .iter()
        .filter_map(|(address, source)| {
            let record = records.get(address)?.as_ref()?;
            let archetype = registry.archetype(record.kind()?)?;
            let facts = quire_rs::shown_facts(archetype, &quire_rs::parser::parse_document(source));
            (!facts.is_empty()).then(|| (address.clone(), facts))
        })
        .collect()
}

impl Corpus {
    /// What the loaded clause sets ask for of one evidence kind.
    #[implements("FR-306-AC-6")]
    pub fn clause_needs<'a>(&'a self, kind: &'a str) -> impl Iterator<Item = &'a ClauseNeed> {
        self.evidence
            .needs
            .iter()
            .filter(move |need| need.kind == kind)
    }

    /// The facts of one kind that a record shows, as its type places them.
    #[must_use]
    #[implements("FR-306-AC-6")]
    pub fn shown_facts(&self, address: &Address, kind: &str) -> Option<&BTreeSet<String>> {
        self.evidence.shown.get(address)?.get(kind)
    }
}
