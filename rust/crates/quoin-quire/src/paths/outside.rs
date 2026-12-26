// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! References into repositories that no member of a corpus names (FR-268).
//!
//! Quire's path query passes over such a reference (FR-103), as its answer
//! covers the named members only. Here they are found, so that a search whose
//! answer depends on one of them can say so.

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;
use serde_json::Value;

use super::{Address, Corpus, Direction, Record, Search, Step};

/// The repositories outside the members, by declaring record and verb.
#[derive(Debug, Default)]
pub(super) struct Outside(BTreeMap<Address, BTreeMap<String, BTreeSet<String>>>);

/// A record in front of a step of a search.
pub(super) type State<'a> = (&'a Address, usize);

/// Declarations whose target the search would need, by step.
pub(super) type Needed<'a> = BTreeMap<usize, BTreeSet<&'a Address>>;

impl Outside {
    pub(super) fn read(
        records: &BTreeMap<Address, Option<Record>>,
        is_member: impl Fn(&str) -> bool,
    ) -> Self {
        let mut found = Self::default();
        for (address, record) in records {
            let relations = record
                .iter()
                .filter_map(|record| record.fields.get("relationships")?.as_array())
                .flatten();
            for relation in relations {
                let verb = relation.get("type").and_then(Value::as_str);
                let repo = relation
                    .get("target")
                    .and_then(Value::as_str)
                    .and_then(repo);
                if let Some((verb, repo)) = verb.zip(repo)
                    && !is_member(&repo)
                {
                    found
                        .0
                        .entry(address.clone())
                        .or_default()
                        .entry(verb.to_owned())
                        .or_default()
                        .insert(repo);
                }
            }
        }
        found
    }

    pub(super) fn repos(&self, source: &Address, verb: &str) -> impl Iterator<Item = &String> {
        self.0
            .get(source)
            .and_then(|verbs| verbs.get(verb))
            .into_iter()
            .flatten()
    }

    fn names(&self, source: &Address, verb: &str) -> bool {
        self.repos(source, verb).next().is_some()
    }
}

/// The repository of a qualified reference, by the rule of Quire's resolver:
/// an `ix://` reference with at least three segments.
pub(super) fn repo(reference: &str) -> Option<String> {
    let mut segments = reference
        .strip_prefix("ix://")?
        .split('/')
        .filter(|segment| !segment.is_empty());
    let (org, repo) = (segments.next()?, segments.next()?);
    segments.next()?;
    let address = Address::new(&format!("{org}/{repo}"), "identity")?;
    Some(address.repo().to_owned())
}

/// The position after a hop: a repeated step can go on or end.
pub(super) fn after(position: usize, step: &Step) -> usize {
    if step.repeat.max > 1 {
        position
    } else {
        position + 1
    }
}

impl Corpus {
    /// The declarations that name a record in an unnamed repository where the
    /// search would need that record.
    ///
    /// Walked forward, the search needs the target of every declaration that it
    /// reaches. Walked in reverse, the unread target can lead to the declaring
    /// record: it could have been reached through a declaration of its own. That
    /// matters when the search then comes to an end or to another such
    /// declaration. A minimum repetition is taken as met, which can only find
    /// more.
    #[implements("FR-268-AC-10", "FR-268-AC-11")]
    pub(super) fn needed<'a>(&'a self, search: &'a Search<'_>) -> Needed<'a> {
        let mut needed = Needed::new();
        if self.outside.0.is_empty() {
            return needed;
        }
        let entries = self.entries(search);
        let mut before: BTreeMap<State<'a>, Vec<State<'a>>> = BTreeMap::new();
        let mut productive = Vec::new();
        self.explore(search, &entries, |state, next| {
            let (address, position) = state;
            match search.steps.get(position) {
                None => productive.push(state),
                Some(step) => {
                    if step.direction == Direction::Forward
                        && self.is_one_of(address, step.from_types)
                        && self.outside.names(address, self.verb(step))
                    {
                        productive.push(state);
                        needed.entry(position).or_default().insert(address);
                    }
                }
            }
            for reached in next {
                before.entry(*reached).or_default().push(state);
            }
        });

        let mut leads_on = BTreeSet::new();
        while let Some(state) = productive.pop() {
            if leads_on.insert(state) {
                productive.extend(before.get(&state).into_iter().flatten());
            }
        }
        for (state, position) in entries {
            if leads_on.contains(&state) {
                needed.entry(position).or_default().insert(state.0);
            }
        }
        needed
    }

    /// The records that the search comes to, also behind an unread record, each
    /// with the position of the step in front of which it stands.
    pub(super) fn reached<'a>(&'a self, search: &'a Search<'_>) -> BTreeSet<State<'a>> {
        self.explore(search, &self.entries(search), |_, _| {})
    }

    /// Walk the search over the resolved relations from its seeds and `entries`,
    /// and give each admitted state and the states behind it to `visit`.
    fn explore<'a>(
        &'a self,
        search: &'a Search<'_>,
        entries: &[(State<'a>, usize)],
        mut visit: impl FnMut(State<'a>, &[State<'a>]),
    ) -> BTreeSet<State<'a>> {
        let mut open: Vec<State<'a>> = search.seeds.iter().map(|seed| (seed, 0)).collect();
        open.extend(entries.iter().map(|(state, _)| *state));
        let mut seen = BTreeSet::new();
        while let Some(state) = open.pop() {
            let (address, position) = state;
            if !seen.insert(state) || !self.admitted(search, address) {
                continue;
            }
            let next = search
                .steps
                .get(position)
                .map_or_default(|step| self.next(state, step));
            visit(state, &next);
            open.extend(next);
        }
        seen
    }

    /// Where the search could go on after an unread record, by a reverse step
    /// that such a record can stand in front of. The seed is known, so none can
    /// stand in front of a single first step.
    fn entries<'a>(&'a self, search: &Search<'_>) -> Vec<(State<'a>, usize)> {
        let mut entries = Vec::new();
        for (position, step) in search.steps.iter().enumerate() {
            let previous = position
                .checked_sub(1)
                .and_then(|before| search.steps.get(before));
            let after_unread = step.repeat.max > 1
                || previous.is_some_and(|step| step.direction == Direction::Reverse);
            if step.direction != Direction::Reverse || !after_unread {
                continue;
            }
            let sources = self.outside.0.keys().filter(|source| {
                self.outside.names(source, self.verb(step)) && self.is_one_of(source, step.to_types)
            });
            entries.extend(sources.map(|source| ((source, after(position, step)), position)));
        }
        entries
    }

    fn next<'a>(&'a self, (address, position): State<'a>, step: &Step) -> Vec<State<'a>> {
        let mut next = Vec::new();
        if step.repeat.min == 0 || step.repeat.max > 1 {
            next.push((address, position + 1));
        }
        if !self.is_one_of(address, step.from_types) {
            return next;
        }
        let hop = after(position, step);
        let mut reach = |reached: &'a Address| {
            if self.is_one_of(reached, step.to_types) {
                next.push((reached, hop));
            }
        };
        match step.direction {
            Direction::Forward => self
                .related_targets(address, self.verb(step))
                .for_each(&mut reach),
            Direction::Reverse => self
                .related_sources(address, self.verb(step))
                .for_each(&mut reach),
        }
        next
    }
}
