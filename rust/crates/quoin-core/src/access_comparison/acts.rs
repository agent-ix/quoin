// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Join the rows of one attempt and put each reported action in its lists.

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;
use quoin_quire::paths::Address;

use super::ComparisonError;
use super::clock::Interval;
use super::judge::{Judge, Place, Subject};
use super::log::ReadRow;
use super::report::{Entry, List, Reason, RowRef};
use super::request::ComparisonRequest;
use super::wire::{Event, Row};
use crate::effective_access::Decision;

/// The most rows that can share one attempt id.
const MAX_ATTEMPT_ROWS: usize = 100;

/// The judged row of an entry with the others of its attempt.
struct Act<'a> {
    judged: &'a ReadRow,
    rows: Vec<&'a ReadRow>,
    /// Whether the judged row is an execution.
    has_execution: bool,
}

/// The entries in the window by time, and the rows outside it.
pub(super) fn entries(
    request: &ComparisonRequest,
    rows: &[ReadRow],
    judge: &mut Judge<'_>,
) -> Result<(Vec<Entry>, BTreeSet<RowRef>), ComparisonError> {
    let acts = acts(rows)?;
    let unlinked = unlinked(request, &acts);
    let mut entries = Vec::new();
    let mut outside = BTreeSet::new();
    for (index, act) in acts.iter().enumerate() {
        if (act.rows.iter()).all(|row| is_outside(request, row)) {
            outside.extend(act.rows.iter().map(|row| reference(request, row)));
            continue;
        }
        entries.push(entry(request, act, unlinked.contains(&index), judge)?);
    }
    Ok((entries, outside))
}

/// One act for each execution, and one for each attempt without an execution, in
/// an order that does not depend on the logs.
#[implements("FR-293-AC-1", "FR-293-AC-11")]
fn acts(rows: &[ReadRow]) -> Result<Vec<Act<'_>>, ComparisonError> {
    let mut attempts: BTreeMap<(usize, &str), Vec<&ReadRow>> = BTreeMap::new();
    let mut groups = Vec::new();
    for row in rows {
        match row.row.attempt.as_deref() {
            Some(attempt) => attempts.entry((row.source, attempt)).or_default().push(row),
            None => groups.push(vec![row]),
        }
    }
    groups.extend(attempts.into_values());
    if groups.iter().any(|group| group.len() > MAX_ATTEMPT_ROWS) {
        return Err(ComparisonError::Refused(format!(
            "more than {MAX_ATTEMPT_ROWS} rows have the same attempt id"
        )));
    }
    let mut acts = Vec::new();
    for mut group in groups {
        group.sort_by(|left, right| order(left).cmp(&order(right)));
        let of = |event: Event| (group.iter()).filter(move |row| row.row.event == event);
        let has_execution = of(Event::Executed).next().is_some();
        let judged: Vec<&ReadRow> = if has_execution {
            of(Event::Executed).copied().collect()
        } else {
            of(Event::Denied)
                .next_back()
                .or_else(|| group.last())
                .copied()
                .into_iter()
                .collect()
        };
        acts.extend(judged.into_iter().map(|judged| Act {
            judged,
            rows: group.clone(),
            has_execution,
        }));
    }
    acts.sort_by(|left, right| order(left.judged).cmp(&order(right.judged)));
    Ok(acts)
}

/// By time, with the rows of an unknown time last.
fn order(row: &ReadRow) -> (bool, Option<time::OffsetDateTime>, usize, &Row) {
    (row.time.is_err(), row.time.ok(), row.source, &row.row)
}

#[implements("FR-293-AC-1", "FR-293-AC-5", "FR-293-AC-8")]
fn entry(
    request: &ComparisonRequest,
    act: &Act<'_>,
    is_unlinked: bool,
    judge: &mut Judge<'_>,
) -> Result<Entry, ComparisonError> {
    let words = Words::read(act);
    let subject = words.subject(request);
    let interval = interval(request, act.judged);
    let access = judge.access(subject, interval)?;
    let is_denied = act.rows.iter().any(|row| row.row.event == Event::Denied);
    let mut reasons = access.reasons;
    let mut lists = BTreeSet::new();
    let own = act.judged.row.destination.as_deref();
    // Where data went, only the execution can say. An action that sends none must
    // have no destination in any row.
    let sends_none = subject.action.is_some_and(|action| !action.sends_data);
    let destination = own.or_else(|| words.asked_destination.filter(|_| sends_none));
    if act.has_execution {
        let place = judge.place(subject, destination, interval.ok())?;
        if access.decision == Decision::Deny {
            lists.insert(List::DoneWithoutPermission);
        }
        match place {
            Some(Place::Unexpected) => {
                lists.insert(List::SentToUnexpectedPlace);
            }
            // Where the action was not allowed at all, its flow is no open question.
            Some(Place::Undecided(reason)) if access.decision != Decision::Deny => {
                reasons.insert(reason);
            }
            Some(Place::Undecided(_) | Place::Declared) | None => {}
        }
        if is_denied {
            lists.insert(List::DeniedButDone);
        }
    } else {
        reasons.retain(|reason| !reason.is_about_permission());
        if !is_denied {
            reasons.insert(Reason::NoOutcomeReported);
        }
    }
    if is_unlinked {
        reasons.insert(Reason::DenialNotLinked);
    }
    if words.disagree || act.rows.iter().any(|row| row.is_contradicted) {
        reasons.insert(Reason::RowsDisagree);
    }
    if !reasons.is_empty() {
        lists.insert(List::Undecided);
    } else if lists.is_empty() {
        lists.insert(if act.has_execution {
            List::AllowedAndDone
        } else {
            List::DeniedNotReportedDone
        });
    }
    let others = (act.rows.iter()).filter(|row| !std::ptr::eq(**row, act.judged));
    Ok(Entry {
        lists,
        reasons,
        rows: std::iter::once(&act.judged)
            .chain(others)
            .map(|row| reference(request, row))
            .collect(),
        actor: words.actor.map(str::to_owned),
        action: words.action.map(str::to_owned),
        item: words.item.map(str::to_owned),
        destination: (destination.map(str::to_owned)).filter(|_| act.has_execution),
        access: access.decision,
        grants: access.grants,
        conditional_grants: access.conditional_grants,
    })
}

/// What the rows of an act say about it.
struct Words<'a> {
    actor: Option<&'a str>,
    action: Option<&'a str>,
    item: Option<&'a str>,
    /// The first destination that a row without an execution states.
    asked_destination: Option<&'a str>,
    disagree: bool,
}

impl<'a> Words<'a> {
    /// The judged row decides. Where it says nothing, the one word of the other
    /// rows counts.
    fn read(act: &Act<'a>) -> Self {
        let mut disagree = false;
        let mut word = |of: fn(&Row) -> Option<&str>| {
            let stated: BTreeSet<_> = act.rows.iter().filter_map(|row| of(&row.row)).collect();
            disagree |= stated.len() > 1;
            of(&act.judged.row).or_else(|| stated.first().copied().filter(|_| stated.len() == 1))
        };
        let actor = word(|row| row.actor.as_deref());
        let action = word(|row| row.action.as_deref());
        let item = word(|row| row.item.as_deref());
        // Another execution of the attempt has an entry and a destination of its own.
        let mut stated: BTreeSet<_> = (act.rows.iter())
            .filter(|row| row.row.event != Event::Executed)
            .filter_map(|row| row.row.destination.as_deref())
            .collect();
        let asked_destination = stated.first().copied();
        stated.extend(act.judged.row.destination.as_deref());
        disagree |= stated.len() > 1;
        Self {
            actor,
            action,
            item,
            asked_destination,
            disagree,
        }
    }

    fn subject<'r>(&self, request: &'r ComparisonRequest) -> Subject<'r> {
        let names = &request.names;
        Subject {
            actor: self.actor.and_then(|word| names.actors.get(word)),
            action: self.action.and_then(|word| names.actions.get(word)),
            item: self.item.and_then(|word| names.items.get(word)),
        }
    }
}

/// An actor, a verb and an item, by address where the request names them.
type Key<'a> = (&'a str, &'a str, &'a str);

/// The denials that can belong to an execution, and those executions. An attempt
/// id of the same source on both sides answers the question.
#[implements("FR-293-AC-8")]
fn unlinked(request: &ComparisonRequest, acts: &[Act<'_>]) -> BTreeSet<usize> {
    let mut executions: BTreeMap<Key<'_>, Vec<(usize, &ReadRow)>> = BTreeMap::new();
    let mut denials = Vec::new();
    for (index, act) in acts.iter().enumerate() {
        let Some(key) = key(request, act) else {
            continue;
        };
        if act.has_execution {
            let same = executions.entry(key).or_default();
            same.push((index, act.judged));
        } else {
            // An execution between two denials can be the one that the first refused.
            let denied = act.rows.iter().filter(|row| row.row.event == Event::Denied);
            denials.extend(denied.map(|row| (index, key, *row)));
        }
    }
    let mut found = BTreeSet::new();
    for (index, key, denial) in denials {
        for (other, execution) in executions.get(&key).into_iter().flatten() {
            let is_told_apart = denial.source == execution.source
                && denial.row.attempt.is_some()
                && execution.row.attempt.is_some();
            let is_earlier = match (interval(request, denial), interval(request, execution)) {
                (Ok(denial), Ok(execution)) => execution.end < denial.start,
                _ => false,
            };
            if !is_told_apart && !is_earlier {
                found.extend([index, *other]);
            }
        }
    }
    found
}

fn key<'a>(request: &'a ComparisonRequest, act: &Act<'a>) -> Option<Key<'a>> {
    let words = Words::read(act);
    let subject = words.subject(request);
    Some((
        subject.actor.map(Address::as_str).or(words.actor)?,
        subject
            .action
            .map(|action| action.verb.as_str())
            .or(words.action)?,
        subject.item.map(Address::as_str).or(words.item)?,
    ))
}

/// When the row can have happened by the clock of the approvals.
fn interval(request: &ComparisonRequest, row: &ReadRow) -> Result<Interval, Reason> {
    let source = (request.sources.get(row.source)).ok_or(Reason::TimeUnreadable)?;
    Ok(Interval::around(row.time?, source.tolerance()))
}

fn is_outside(request: &ComparisonRequest, row: &ReadRow) -> bool {
    let window = &request.window;
    interval(request, row).is_ok_and(|interval| {
        interval.end < window.start.instant() || window.end.instant() <= interval.start
    })
}

fn reference(request: &ComparisonRequest, row: &ReadRow) -> RowRef {
    RowRef {
        source: (request.sources.get(row.source)).map_or_default(|source| source.name.clone()),
        id: row.row.id.clone(),
        event: row.row.event,
        time: row.row.time.clone(),
        destination: row.row.destination.clone(),
    }
}
