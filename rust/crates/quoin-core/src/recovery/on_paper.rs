// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! What is wrong with a recovery plan that nobody needs a drill to find
//! (FR-309).

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;
use quoin_quire::paths::{Address, Corpus, Record};

use super::{
    Gap, Needs, PEOPLE_AND_UNITS, Query, RestoreOrder, SYSTEM, amount, closure, gap, line, stray,
    table, text, unreadable,
};

const PLAN_FORM: &str = "recovery_plan";
const STEPS: (&str, &[&str]) = (
    "Recovery Steps",
    &["Order", "System", "Owner", "Stand-in", "Expected Minutes"],
);
const COPIES: (&str, &[&str]) = ("Plan Copies", &["Copy", "Kept At"]);
const CONTACTS: (&str, &[&str]) = (
    "Contacts",
    &["Process", "Contact", "Reason", "List Kept At"],
);

/// One step that brings a system back.
struct Step {
    order: u64,
    system: Address,
    /// The person, when one person does it. A team can do two steps at once.
    person: Option<Address>,
    minutes: Option<u64>,
}

/// Where a copy is kept, for the question whether it can be read.
enum Place {
    /// On a system that a record describes.
    System(Address),
    /// Somewhere else, as written.
    Elsewhere,
}

fn is_kind(corpus: &Corpus, address: &Address, kinds: &[&str]) -> bool {
    corpus
        .record(address)
        .and_then(Record::kind)
        .is_some_and(|kind| kinds.contains(&kind))
}

/// The system that `written` names, or that it is a place of its own. None when
/// it is meant as a link and names no system.
fn place(corpus: &Corpus, source: &Address, written: &str) -> Option<Place> {
    match corpus.resolve_link(source, written) {
        Some(found) if is_kind(corpus, &found, &[SYSTEM]) => Some(Place::System(found)),
        _ if written.contains("ix://") => None,
        _ => Some(Place::Elsewhere),
    }
}

impl Query<'_> {
    /// `systems` and every system that needs one of them.
    pub(super) fn down_with<'b>(
        &'b self,
        systems: impl IntoIterator<Item = &'b Address>,
    ) -> BTreeSet<&'b Address> {
        closure(systems, |system| {
            self.needs
                .iter()
                .filter(|(_, needs)| Needs::all(needs).any(|need| need == system))
                .map(|(other, _)| other)
                .collect()
        })
    }

    /// `system` and every system that it needs.
    fn needed_by<'b>(&'b self, system: &'b Address) -> BTreeSet<&'b Address> {
        closure([system], |system| {
            self.needs
                .get(system)
                .into_iter()
                .flat_map(Needs::all)
                .collect()
        })
    }

    /// Whether the backups of a system can keep its target for lost data, and
    /// whether the key of each can be had when it is needed.
    #[implements("FR-309-AC-3", "FR-309-AC-4")]
    pub(super) fn backups_on_paper(&self, system: &Address, gaps: &mut BTreeSet<Gap>) {
        let backups = self.backups.get(system).map_or(&[][..], Vec::as_slice);
        let mut shortest: Option<(u64, &Address)> = None;
        let mut all_read = true;
        for backup in backups {
            let Some(record) = self.corpus.record(backup) else {
                continue;
            };
            if let Some(minutes) = amount(&record.fields, "interval_minutes") {
                shortest = Some(shortest.map_or((minutes, backup), |s| s.min((minutes, backup))));
            } else {
                all_read = false;
                gaps.insert(unreadable(backup, "interval_minutes"));
            }
            self.key_on_paper(system, backup, gaps);
        }
        let limit = self
            .targets
            .get(system)
            .into_iter()
            .flatten()
            .filter_map(|target| self.corpus.record(target))
            .filter_map(|target| amount(&target.fields, "max_data_loss_minutes"))
            .min();
        if let (Some((minutes, backup)), Some(limit), true) = (shortest, limit, all_read)
            && minutes > limit
        {
            gaps.insert(gap(
                "backup_interval_over_target",
                Some(backup),
                format!("it is made every {minutes} minutes, and the target allows {limit} minutes of lost data"),
            ));
        }
    }

    /// Whether the key of a backup is held only on a system that is still down
    /// when `system` is restored.
    #[implements("FR-309-AC-4")]
    fn key_on_paper(&self, system: &Address, backup: &Address, gaps: &mut BTreeSet<Gap>) {
        let source = self.corpus.source_text(backup).unwrap_or_default();
        let (Some(written), _) = line(source, "Key Held At") else {
            // `last_good_backup` reports a value that is missing.
            return;
        };
        let holder = match place(self.corpus, backup, &written) {
            Some(Place::System(holder)) => holder,
            Some(Place::Elsewhere) => return,
            None => {
                gaps.insert(gap(
                    "unresolved_key_place",
                    Some(backup),
                    format!("`{written}` names no system, so the place of the key was not checked"),
                ));
                return;
            }
        };
        let restored_later = self.restore_orders.iter().any(|order| {
            matches!(
                (order.rows.get(&holder), order.rows.get(system)),
                (Some(holder), Some(own)) if holder >= own
            )
        });
        if self.down_with([system]).contains(&holder) || restored_later {
            gaps.insert(gap(
                "key_on_system_not_back",
                Some(backup),
                format!(
                    "its key is held only on {}, which is not back when {} is restored",
                    holder.as_str(),
                    system.as_str()
                ),
            ));
        }
    }

    /// What is wrong with the complete plans that restore one of `systems`.
    #[implements("FR-309-AC-1", "FR-309-AC-7")]
    pub(super) fn plans_on_paper(&self, systems: &BTreeSet<Address>, gaps: &mut BTreeSet<Gap>) {
        for order in &self.restore_orders {
            let plan = &order.runbook;
            let is_plan = self
                .corpus
                .record(plan)
                .and_then(|record| text(&record.fields, "plan_form"))
                .is_some_and(|form| form == PLAN_FORM);
            if !is_plan || !order.rows.keys().any(|system| systems.contains(system)) {
                continue;
            }
            if let Some(steps) = self.steps_on_paper(plan, gaps) {
                self.steps_in_time(plan, order, &steps, gaps);
            }
            let down = self.down_with(order.rows.keys());
            self.copies_on_paper(plan, &down, gaps);
            self.contacts_on_paper(plan, &down, gaps);
        }
    }

    /// The steps of a plan in order, or none when a row cannot be placed: what
    /// was not read is not checked.
    #[implements("FR-309-AC-1", "FR-309-AC-7")]
    fn steps_on_paper(&self, plan: &Address, gaps: &mut BTreeSet<Gap>) -> Option<Vec<Step>> {
        let (heading, columns) = STEPS;
        let source = self.corpus.source_text(plan).unwrap_or_default();
        let read = table(source, heading, columns);
        if read.stray {
            gaps.insert(stray(plan, heading));
        }
        let Some(rows) = read.rows.filter(|rows| !rows.is_empty()) else {
            gaps.insert(gap(
                "unreadable_recovery_steps",
                Some(plan),
                "`## Recovery Steps` holds no step that can be read, so the steps were not checked",
            ));
            return None;
        };
        let mut steps: BTreeMap<u64, Step> = BTreeMap::new();
        let mut is_whole = !read.stray;
        for cells in rows {
            let [order, system, owner, stand_in, minutes] = cells.as_slice() else {
                continue;
            };
            let number = order.parse::<u64>().ok();
            let named = self
                .corpus
                .resolve_link(plan, system)
                .filter(|found| is_kind(self.corpus, found, &[SYSTEM]));
            let owner = self.actor(plan, order, owner, "step_without_owner", gaps);
            let stand_in = self.actor(plan, order, stand_in, "step_without_stand_in", gaps);
            if owner.is_some() && owner == stand_in {
                gaps.insert(gap(
                    "step_without_stand_in",
                    Some(plan),
                    format!("step {order}: the owner and the stand-in are the same"),
                ));
            }
            let minutes = minutes.parse::<u64>().ok().filter(|&minutes| minutes > 0);
            if minutes.is_none() {
                is_whole = false;
                gaps.insert(gap(
                    "unreadable_recovery_steps",
                    Some(plan),
                    format!("step {order}: its expected minutes cannot be read"),
                ));
            }
            let placed = number.zip(named).map(|(order, system)| Step {
                order,
                system,
                person: owner.filter(|owner| is_kind(self.corpus, owner, &["principal"])),
                minutes,
            });
            match placed {
                Some(step) if !steps.contains_key(&step.order) => {
                    steps.insert(step.order, step);
                }
                _ => {
                    is_whole = false;
                    gaps.insert(gap(
                        "unreadable_recovery_steps",
                        Some(plan),
                        format!(
                            "step `{order} | {system}` is no order number of its own and system"
                        ),
                    ));
                }
            }
        }
        is_whole.then(|| steps.into_values().collect())
    }

    /// Who does a step, or a gap with `code` when nobody does.
    #[implements("FR-309-AC-1")]
    fn actor(
        &self,
        plan: &Address,
        order: &str,
        written: &str,
        code: &'static str,
        gaps: &mut BTreeSet<Gap>,
    ) -> Option<Address> {
        let found = self
            .corpus
            .resolve_link(plan, written)
            .filter(|found| is_kind(self.corpus, found, &PEOPLE_AND_UNITS));
        if found.is_none() {
            gaps.insert(gap(
                code,
                Some(plan),
                if written.is_empty() {
                    format!("step {order} names nobody")
                } else {
                    format!("step {order} names `{written}`, which is no person or unit")
                },
            ));
        }
        found
    }

    /// Go through the plan one step at a time: what a step needs has to be back
    /// before it starts, and each system has to be back within its target. A
    /// step waits for the steps of what its system needs, for the earlier steps
    /// of its own system and for the earlier steps of the same person. Steps
    /// that wait for nothing of each other run side by side.
    #[implements("FR-309-AC-2", "FR-309-AC-6")]
    fn steps_in_time(
        &self,
        plan: &Address,
        order: &RestoreOrder,
        steps: &[Step],
        gaps: &mut BTreeSet<Gap>,
    ) {
        for system in order.rows.keys() {
            if !steps.iter().any(|step| step.system == *system) {
                gaps.insert(gap(
                    "system_without_a_step",
                    Some(plan),
                    format!("no step brings back {}", system.as_str()),
                ));
            }
        }
        // When each step ends, counted from the start of the plan.
        let mut ends: Vec<(&Step, u64)> = Vec::new();
        for (index, step) in steps.iter().enumerate() {
            let needed = self.needed_by(&step.system);
            for later in steps.iter().skip(index + 1) {
                if later.system != step.system && needed.contains(&later.system) {
                    gaps.insert(gap(
                        "step_before_its_needs",
                        Some(plan),
                        format!(
                            "step {} starts on {} before step {} has brought back {}",
                            step.order,
                            step.system.as_str(),
                            later.order,
                            later.system.as_str()
                        ),
                    ));
                }
            }
            let start = ends
                .iter()
                .filter(|(earlier, _)| {
                    needed.contains(&earlier.system)
                        || (step.person.is_some() && earlier.person == step.person)
                })
                .map(|(_, end)| *end)
                .max()
                .unwrap_or(0);
            ends.push((step, start.saturating_add(step.minutes.unwrap_or(0))));
        }
        let mut back: BTreeMap<&Address, (u64, u64)> = BTreeMap::new();
        for (step, end) in ends {
            let last = back.entry(&step.system).or_insert((end, step.order));
            *last = (*last).max((end, step.order));
        }
        for (system, (minutes, step)) in back {
            let limit = self
                .targets
                .get(system)
                .into_iter()
                .flatten()
                .filter_map(|target| self.corpus.record(target))
                .filter_map(|target| amount(&target.fields, "max_downtime_minutes"))
                .min();
            if let Some(limit) = limit
                && minutes > limit
            {
                gaps.insert(gap(
                    "expected_time_over_target",
                    Some(plan),
                    format!(
                        "{} is back after step {step}, at {minutes} minutes, and its target allows {limit}",
                        system.as_str()
                    ),
                ));
            }
        }
    }

    /// Whether anybody can read the plan while its systems are down.
    #[implements("FR-309-AC-5", "FR-309-AC-7")]
    fn copies_on_paper(&self, plan: &Address, down: &BTreeSet<&Address>, gaps: &mut BTreeSet<Gap>) {
        let (heading, columns) = COPIES;
        let source = self.corpus.source_text(plan).unwrap_or_default();
        let read = table(source, heading, columns);
        if read.stray || (read.rows.is_none() && line(source, heading).0.is_some()) {
            gaps.insert(stray(plan, heading));
        }
        let rows = read.rows.unwrap_or_default();
        if rows.is_empty() {
            gaps.insert(gap(
                "plan_place_not_stated",
                Some(plan),
                "it does not say where its copies are kept, so that was not checked",
            ));
            return;
        }
        let mut can_be_read = false;
        for cells in rows {
            let [_, kept] = cells.as_slice() else {
                continue;
            };
            match place(self.corpus, plan, kept) {
                Some(Place::System(system)) => can_be_read |= !down.contains(&system),
                Some(Place::Elsewhere) => can_be_read |= !kept.is_empty(),
                None => {
                    gaps.insert(gap(
                        "unresolved_plan_place",
                        Some(plan),
                        format!("`{kept}` names no system"),
                    ));
                }
            }
        }
        if !can_be_read {
            gaps.insert(gap(
                "plan_kept_on_system_it_restores",
                Some(plan),
                "every copy is kept on a system that is down when the plan is needed",
            ));
        }
    }

    /// Whether each contact has a list that can be read while the systems are
    /// down.
    #[implements("FR-309-AC-5")]
    fn contacts_on_paper(
        &self,
        plan: &Address,
        down: &BTreeSet<&Address>,
        gaps: &mut BTreeSet<Gap>,
    ) {
        let (heading, columns) = CONTACTS;
        let source = self.corpus.source_text(plan).unwrap_or_default();
        let mut reachable: BTreeMap<String, bool> = BTreeMap::new();
        for cells in table(source, heading, columns).rows.unwrap_or_default() {
            let [_, contact, _, kept] = cells.as_slice() else {
                continue;
            };
            let readable = match place(self.corpus, plan, kept) {
                Some(Place::System(system)) => !down.contains(&system),
                Some(Place::Elsewhere) => !kept.is_empty(),
                None => false,
            };
            *reachable.entry(contact.clone()).or_default() |= readable;
        }
        for (contact, _) in reachable.into_iter().filter(|(_, readable)| !readable) {
            gaps.insert(gap(
                "contact_list_down",
                Some(plan),
                format!("no list with `{contact}` can be read while the systems are down"),
            ));
        }
    }
}
