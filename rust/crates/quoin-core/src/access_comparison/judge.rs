// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The approved access and the declared flows at the time of an action.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;
use quoin_quire::paths::{Address, Corpus, QueryLimits, Record, UtcTime};
use serde_json::Value;

use super::ComparisonError;
use super::clock::{Changes, Interval, Phase, Point};
use super::report::{ApprovedAccess, Reason};
use super::request::{ComparisonRequest, NamedAction};
use crate::effective_access::{
    AccessQuery, AccessRequest, Action, CandidateOutcome, Decision, ReviewedAccess, evaluate,
    review,
};
use crate::field_lineage::{LineageDirection, LineageRequest, trace};

/// What the rows of an entry name, by the names of the request.
#[derive(Clone, Copy)]
pub(super) struct Subject<'a> {
    pub actor: Option<&'a Address>,
    pub action: Option<&'a NamedAction>,
    pub item: Option<&'a Address>,
}

/// The access of a subject over the time of an entry.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Access {
    pub decision: Decision,
    pub reasons: BTreeSet<Reason>,
    pub grants: BTreeSet<Address>,
}

impl Access {
    pub(super) fn undecided(reason: Reason) -> Self {
        Self {
            decision: Decision::Unknown,
            reasons: BTreeSet::from([reason]),
            grants: BTreeSet::new(),
        }
    }
}

/// Where a destination stands in the declared flow of an action.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Place {
    Declared,
    Unexpected,
    Undecided(Reason),
}

/// The part of an access report that answers for one principal.
struct Answers {
    decisions: BTreeMap<(Address, Action), Access>,
    absence: Access,
}

/// The destinations of one field.
struct Reached {
    destinations: BTreeSet<Address>,
    is_complete: bool,
}

/// The answers of FR-268 and FR-269, each asked once for each phase.
pub(super) struct Judge<'a> {
    request: &'a ComparisonRequest,
    corpora: &'a [Corpus],
    changes: Changes,
    access: BTreeMap<(Phase, Address), Answers>,
    flows: BTreeMap<(Phase, Address), Reached>,
    approved: Vec<ApprovedAccess>,
}

impl<'a> Judge<'a> {
    pub(super) fn new(
        request: &'a ComparisonRequest,
        corpora: &'a [Corpus],
    ) -> Result<Self, ComparisonError> {
        if request.approved.len() != corpora.len() {
            return Err(ComparisonError::Refused(
                "the supplied snapshots are not those of the request".to_owned(),
            ));
        }
        let approved = (request.approved.iter().zip(corpora))
            .map(|(entry, corpus)| ApprovedAccess {
                in_force: entry.in_force.clone(),
                members: corpus.members().to_vec(),
                gaps: BTreeSet::new(),
                flow_gaps: BTreeSet::new(),
                truncation: BTreeSet::new(),
            })
            .collect();
        Ok(Self {
            request,
            corpora,
            changes: Changes::read(request, corpora),
            access: BTreeMap::new(),
            flows: BTreeMap::new(),
            approved,
        })
    }

    /// The approved periods with the gaps that the queries met.
    pub(super) fn into_approved(self) -> Vec<ApprovedAccess> {
        self.approved
    }

    /// The access of a subject. Every phase that the interval touches is asked.
    #[implements("FR-293-AC-2", "FR-293-AC-3")]
    pub(super) fn access(
        &mut self,
        subject: Subject<'_>,
        interval: Interval,
    ) -> Result<Access, ComparisonError> {
        let mut found: Option<Access> = None;
        for point in self.changes.points(interval) {
            let next = match point {
                Point::NothingInForce => Access::undecided(Reason::NoAccessInForce),
                Point::TooShort => Access::undecided(Reason::NearAChange),
                Point::Known(phase, as_of) => self.access_at(subject, phase, &as_of)?,
            };
            match &mut found {
                None => found = Some(next),
                Some(first) if first.decision == next.decision && first.reasons == next.reasons => {
                    first.grants.extend(next.grants);
                }
                Some(_) => return Ok(Access::undecided(Reason::NearAChange)),
            }
        }
        Ok(found.unwrap_or_else(|| Access::undecided(Reason::NoAccessInForce)))
    }

    #[implements("FR-293-AC-4", "FR-293-AC-7")]
    fn access_at(
        &mut self,
        subject: Subject<'_>,
        phase: Phase,
        as_of: &UtcTime,
    ) -> Result<Access, ComparisonError> {
        let corpus = self.corpus(phase)?;
        let actor = subject
            .actor
            .filter(|actor| is_one_of(corpus, actor, &["principal", "access_group"]));
        let item = (subject.item).filter(|item| is_one_of(corpus, item, &["asset"]));
        let action = subject.action.filter(|action| {
            corpus.of_kind("permission").any(|(_, record)| {
                record.fields.get("verb").and_then(Value::as_str) == Some(action.verb.as_str())
            })
        });
        let (Some(actor), Some(action), Some(item)) = (actor, action, item) else {
            let reasons = [
                (actor.is_none(), Reason::UnknownActor),
                (action.is_none(), Reason::UnknownAction),
                (item.is_none(), Reason::UnknownItem),
            ];
            return Ok(Access {
                decision: Decision::Unknown,
                reasons: (reasons.into_iter())
                    .filter_map(|(is_unknown, reason)| is_unknown.then_some(reason))
                    .collect(),
                grants: BTreeSet::new(),
            });
        };
        let answers = match self.access.entry((phase, actor.clone())) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => {
                let limits = self.request.limits;
                let conditions = (self.request.approved.get(phase.period))
                    .map(|period| period.conditions.clone())
                    .unwrap_or_default();
                let report = evaluate(
                    corpus,
                    &AccessRequest {
                        scope: self.request.scope.clone(),
                        as_of: as_of.clone(),
                        query: AccessQuery::FromPrincipal {
                            principal: actor.clone(),
                        },
                        limits: QueryLimits {
                            max_depth: limits.max_depth,
                            max_paths: limits.max_paths,
                            max_work: limits.max_work,
                        },
                        conditions,
                    },
                )?;
                if let Some(approved) = self.approved.get_mut(phase.period) {
                    approved.gaps.extend(report.gaps.iter().cloned());
                    approved
                        .truncation
                        .extend(report.truncation.iter().copied());
                }
                entry.insert(Answers::read(corpus, &review(corpus, report)))
            }
        };
        let key = (item.clone(), Action::Operational(action.verb.clone()));
        Ok(answers
            .decisions
            .get(&key)
            .unwrap_or(&answers.absence)
            .clone())
    }

    /// The place of the destination of an executed action. `None` for an action
    /// that rightly has none, and where another reason already leaves the flow
    /// open.
    #[implements("FR-293-AC-6")]
    pub(super) fn place(
        &mut self,
        subject: Subject<'_>,
        destination: Option<&str>,
        interval: Option<Interval>,
    ) -> Result<Option<Place>, ComparisonError> {
        let Some(action) = subject.action else {
            return Ok(None);
        };
        let Some(destination) = destination else {
            let missing = Place::Undecided(Reason::DestinationNotStated);
            return Ok(action.sends_data.then_some(missing));
        };
        if !action.sends_data {
            return Ok(Some(Place::Unexpected));
        }
        let (Some(item), Some(interval)) = (subject.item, interval) else {
            return Ok(None);
        };
        let flow = (self.request.flows.iter())
            .find(|flow| flow.asset == *item && flow.verb == action.verb);
        let Some(flow) = flow else {
            return Ok(Some(Place::Undecided(Reason::FlowNotNamed)));
        };
        let named = self.request.names.destinations.get(destination);
        let mut found: Option<Place> = None;
        for point in self.changes.points(interval) {
            let next = match point {
                Point::NothingInForce => Place::Undecided(Reason::NoAccessInForce),
                Point::TooShort => Place::Undecided(Reason::NearAChange),
                Point::Known(phase, as_of) => self.place_at(&flow.field, named, phase, &as_of)?,
            };
            if found.is_some_and(|first| first != next) {
                return Ok(Some(Place::Undecided(Reason::NearAChange)));
            }
            found = Some(next);
        }
        Ok(found)
    }

    fn place_at(
        &mut self,
        field: &Address,
        destination: Option<&Address>,
        phase: Phase,
        as_of: &UtcTime,
    ) -> Result<Place, ComparisonError> {
        let corpus = self.corpus(phase)?;
        let reached = match self.flows.entry((phase, field.clone())) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => {
                let report = trace(
                    corpus,
                    &LineageRequest {
                        scope: self.request.scope.clone(),
                        as_of: as_of.clone(),
                        seed: field.clone(),
                        direction: LineageDirection::Downstream,
                        limits: self.request.limits,
                        destinations: Vec::new(),
                        conditions: Vec::new(),
                    },
                )?;
                let is_complete = report.reaches_every_destination();
                if let Some(approved) = self.approved.get_mut(phase.period) {
                    approved.gaps.extend(report.path_gaps);
                    approved.truncation.extend(report.truncation);
                    let hiding = report.gaps.into_iter();
                    approved
                        .flow_gaps
                        .extend(hiding.filter(|gap| gap.code.hides_a_destination()));
                }
                entry.insert(Reached {
                    destinations: report.destinations.into_keys().collect(),
                    is_complete,
                })
            }
        };
        Ok(
            if destination.is_some_and(|named| reached.destinations.contains(named)) {
                Place::Declared
            } else if reached.is_complete {
                Place::Unexpected
            } else {
                Place::Undecided(Reason::FlowUnknown)
            },
        )
    }

    fn corpus(&self, phase: Phase) -> Result<&'a Corpus, ComparisonError> {
        self.corpora.get(phase.period).ok_or_else(|| {
            ComparisonError::Refused("an approved period has no snapshots".to_owned())
        })
    }
}

impl Answers {
    fn read(corpus: &Corpus, reviewed: &ReviewedAccess) -> Self {
        let unapproved: BTreeSet<_> = (reviewed.approval_findings.iter())
            .map(|finding| &finding.grant)
            .collect();
        let decisions = (reviewed.report.decisions.iter())
            .map(|entry| {
                let decisive = match entry.decision {
                    Decision::Allow => Some(CandidateOutcome::Allow),
                    Decision::Deny => Some(CandidateOutcome::Deny),
                    Decision::Unknown => None,
                };
                let grants: BTreeSet<_> = (entry.candidates.iter())
                    .filter(|candidate| Some(candidate.outcome) == decisive)
                    .filter_map(|candidate| {
                        let mut reached = candidate.path.hops.iter().map(|hop| &hop.reached);
                        reached.find(|address| {
                            is_one_of(corpus, address, &["grant", "role_assignment"])
                        })
                    })
                    .cloned()
                    .collect();
                let is_unapproved = entry.decision == Decision::Allow
                    && grants.iter().all(|grant| unapproved.contains(grant));
                let mut access = Access::plain(entry.decision);
                if is_unapproved {
                    access.reasons.insert(Reason::AccessNotApproved);
                }
                access.grants = grants;
                ((entry.target.clone(), entry.action.clone()), access)
            })
            .collect();
        Self {
            decisions,
            absence: Access::plain(reviewed.report.absence),
        }
    }
}

impl Access {
    fn plain(decision: Decision) -> Self {
        let mut access = Self::undecided(Reason::AccessUnknown);
        access.decision = decision;
        if decision != Decision::Unknown {
            access.reasons.clear();
        }
        access
    }
}

fn is_one_of(corpus: &Corpus, address: &Address, kinds: &[&str]) -> bool {
    corpus
        .record(address)
        .and_then(Record::kind)
        .is_some_and(|kind| kinds.contains(&kind))
}
