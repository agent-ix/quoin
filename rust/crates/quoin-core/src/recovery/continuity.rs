// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! What is needed to keep a process going while its systems are down (FR-308).

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;
use quoin_quire::paths::{Address, Corpus, Record};
use serde::Serialize;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use super::{
    DRAFT_FORM, Gap, Needs, Query, RecoveryError, RestoreOrder, SYSTEM, amount, closure,
    corpus_gaps, find, gap, instant, line, record_gaps, restore_orders, stray, subjects, table,
    text, unreadable,
};

const PROCESS: &str = "process";
const PLAN: &str = "runbook";
const PLAN_FORM: &str = "recovery_plan";
const CONTINUES: &str = "continues";
/// The kinds whose repeated keys and hidden text can change the answer.
const KINDS: [&str; 4] = [PROCESS, PLAN, SYSTEM, "recovery_target"];

const WORKAROUNDS: (&str, &[&str]) = (
    "Manual Workarounds",
    &[
        "Process",
        "Workaround",
        "Lasts Minutes",
        "Last Tried",
        "Result",
    ],
);
const STEPS: (&str, &[&str]) = ("Workaround Steps", &["Process", "Order", "Step", "Role"]);
const SITES: (&str, &[&str]) = ("Work Sites", &["Process", "If Closed", "Work From"]);
const STAFF: (&str, &[&str]) = ("Minimum Staff", &["Process", "Role", "People"]);
const CONTACTS: (&str, &[&str]) = (
    "Contacts",
    &["Process", "Contact", "Reason", "List Kept At"],
);

/// What is needed to keep one process going.
#[derive(Debug, Clone, Serialize)]
pub struct ContinuityReport {
    /// Version of this form.
    pub schema: &'static str,
    /// The process asked about.
    pub process: Address,
    /// Its title.
    pub title: Option<String>,
    /// Its file below the member root.
    pub file: String,
    /// The criticality that its record states.
    pub criticality: Option<String>,
    /// The time of the question.
    pub as_of: String,
    /// Whether the answer has no gap.
    pub complete: bool,
    /// The complete recovery plans that keep the process going.
    pub plans: Vec<ContinuityPlan>,
    /// What is missing or cannot be trusted.
    pub gaps: Vec<Gap>,
}

/// What one recovery plan says about the process.
#[derive(Debug, Clone, Serialize)]
pub struct ContinuityPlan {
    /// The address of the plan.
    pub record: Address,
    /// Its title.
    pub title: Option<String>,
    /// Its file below the member root.
    pub file: String,
    /// The systems that are down while the plan runs: those that it restores and
    /// every system that needs one of them.
    pub systems_down: Vec<Address>,
    /// The longest time that a system of its restore order may be down.
    pub max_downtime_minutes: Option<u64>,
    /// How the work is done by hand.
    pub workarounds: Vec<Workaround>,
    /// The steps of the workaround, in order.
    pub steps: Vec<WorkaroundStep>,
    /// Where people work when a site is closed.
    pub work_sites: Vec<WorkSite>,
    /// The fewest people needed, by role.
    pub minimum_staff: Vec<StaffNeed>,
    /// Who to contact.
    pub contacts: Vec<Contact>,
}

/// A manual workaround.
#[derive(Debug, Clone, Serialize)]
pub struct Workaround {
    /// What is done.
    pub workaround: String,
    /// How long it can last.
    pub lasts_minutes: Option<u64>,
    /// The date it was last tried; none if it never was.
    pub last_tried: Option<String>,
    /// `passed`, `failed` or `not-tried`.
    pub result: Option<String>,
}

/// A step of a manual workaround.
#[derive(Debug, Clone, Serialize)]
pub struct WorkaroundStep {
    /// Its place.
    pub order: Option<u64>,
    /// What to do.
    pub step: String,
    /// The role that does it.
    pub role: Option<Address>,
}

/// Where people work when a site is closed.
#[derive(Debug, Clone, Serialize)]
pub struct WorkSite {
    /// The closed site.
    pub if_closed: String,
    /// Where they work then.
    pub work_from: String,
}

/// The fewest people of a role.
#[derive(Debug, Clone, Serialize)]
pub struct StaffNeed {
    /// The role.
    pub role: Option<Address>,
    /// The number of people.
    pub people: Option<u64>,
}

/// Who to contact and where the list is.
#[derive(Debug, Clone, Serialize)]
pub struct Contact {
    /// Who.
    pub contact: String,
    /// Why.
    pub reason: String,
    /// Where the list is kept, as written.
    pub list_kept_at: String,
    /// Whether the list can be read while the systems of the plan are down.
    pub readable_during_outage: bool,
}

/// Answer what is needed to keep `process`, an `ix://` address or an id, going at
/// `as_of` while the systems of its recovery plans are down.
///
/// # Errors
/// Refuses a time that cannot be read and a name that is not exactly one process.
#[implements("FR-308-AC-1", "FR-308-AC-2", "FR-308-AC-7")]
pub fn keep_going(
    corpus: &Corpus,
    process: &str,
    as_of: &str,
) -> Result<ContinuityReport, RecoveryError> {
    let now = instant(as_of).ok_or_else(|| RecoveryError::InvalidTime(as_of.to_owned()))?;
    let process = find(corpus, process, PROCESS)?;
    let mut gaps = BTreeSet::new();
    corpus_gaps(corpus, &mut gaps);
    record_gaps(corpus, &KINDS, &mut gaps);

    let mut target_gaps = BTreeSet::new();
    let mut order_gaps = BTreeSet::new();
    let mut query = Query {
        corpus,
        now,
        targets: subjects(corpus, "recovery_target", "target_for", &mut target_gaps),
        backups: BTreeMap::new(),
        drills: BTreeMap::new(),
        restore_orders: restore_orders(corpus, &mut order_gaps),
        needs: BTreeMap::new(),
    };
    let broken = query.read_needs();
    let reader = Reader {
        query,
        broken,
        process: &process,
    };
    let (plans, drafts) = reader.plans(&mut gaps);
    if !plans.is_empty() {
        gaps.extend(target_gaps);
    }
    let of_plans: BTreeSet<_> = plans.iter().map(|plan| plan.record.as_str()).collect();
    gaps.extend(order_gaps.into_iter().filter(|gap| {
        gap.record
            .as_deref()
            .is_some_and(|record| of_plans.contains(record))
    }));
    if plans.iter().all(|plan| plan.workarounds.is_empty()) {
        let detail = if drafts > 0 {
            "no complete recovery plan states a manual workaround for it, only a draft names it"
        } else {
            "no complete recovery plan states a manual workaround for it"
        };
        gaps.insert(gap("no_workaround", Some(&process), detail));
    }

    let record = corpus.record(&process);
    let field = |key: &str| record.and_then(|record| text(&record.fields, key));
    Ok(ContinuityReport {
        schema: "quoin.continuity/v1",
        title: field("title"),
        file: record.map_or_else(String::new, |record| record.path.display().to_string()),
        criticality: field("criticality"),
        as_of: now.format(&Rfc3339).unwrap_or_else(|_| as_of.to_owned()),
        complete: gaps.is_empty(),
        plans,
        gaps: gaps.into_iter().collect(),
        process,
    })
}

struct Reader<'a> {
    query: Query<'a>,
    /// What each system says that it needs and that names no system.
    broken: BTreeMap<Address, Vec<Gap>>,
    process: &'a Address,
}

impl Reader<'_> {
    fn corpus(&self) -> &Corpus {
        self.query.corpus
    }

    /// What every complete plan says about the process, and the number of drafts
    /// that name it.
    #[implements("FR-308-AC-2")]
    fn plans(&self, gaps: &mut BTreeSet<Gap>) -> (Vec<ContinuityPlan>, usize) {
        let mut plans = Vec::new();
        let mut drafts = 0;
        for (address, record) in self.corpus().of_kind(PLAN) {
            let (linked, broken) = self.query.links(address, CONTINUES, &[PROCESS]);
            let linked = linked.contains(self.process);
            // A form given twice says nothing; `record_gaps` reports the repeat.
            let twice = self
                .corpus()
                .repeated_keys(address)
                .any(|key| key == "plan_form");
            match text(&record.fields, "plan_form").as_deref() {
                Some(PLAN_FORM) if !twice => {}
                Some(DRAFT_FORM) if !twice => {
                    drafts += usize::from(linked);
                    continue;
                }
                _ => {
                    if linked {
                        gaps.insert(gap(
                            "unreadable_runbook_form",
                            Some(address),
                            "it continues the process and its plan_form is not recovery_plan",
                        ));
                    }
                    continue;
                }
            }
            // A target that names no process can be meant as this one.
            gaps.extend(broken);
            let mut plan_gaps = BTreeSet::new();
            let plan = self.plan(address, record, &mut plan_gaps);
            let named = !(plan.workarounds.is_empty()
                && plan.steps.is_empty()
                && plan.work_sites.is_empty()
                && plan.minimum_staff.is_empty()
                && plan.contacts.is_empty());
            if !linked && !named {
                // Only what may hide a row of the process matters here.
                gaps.extend(
                    plan_gaps
                        .into_iter()
                        .filter(|gap| matches!(gap.code, "unresolved_process" | "unread_content")),
                );
                continue;
            }
            if linked != named {
                let detail = if linked {
                    "it continues the process and none of its tables names it"
                } else {
                    "its tables name the process and no continues link does"
                };
                plan_gaps.insert(gap("link_and_rows_differ", Some(address), detail));
            }
            gaps.append(&mut plan_gaps);
            plans.push(plan);
        }
        (plans, drafts)
    }

    #[implements("FR-308-AC-1", "FR-308-AC-3")]
    fn plan(&self, address: &Address, record: &Record, gaps: &mut BTreeSet<Gap>) -> ContinuityPlan {
        let down = self.systems_down(address, gaps);
        let max_downtime_minutes = self.max_downtime(address, gaps);
        let workarounds = self.workarounds(address, max_downtime_minutes, gaps);
        let steps = self.steps(address, gaps);
        let work_sites: Vec<_> = self
            .rows(address, SITES, gaps)
            .into_iter()
            .map(|[_, if_closed, work_from, ..]| WorkSite {
                if_closed,
                work_from,
            })
            .collect();
        let minimum_staff = self.staff(address, gaps);
        let contacts = self.contacts(address, &down, gaps);
        for (missing, code, what) in [
            (steps.is_empty(), "no_workaround_steps", "steps by hand"),
            (work_sites.is_empty(), "no_work_site", "place to work"),
            (minimum_staff.is_empty(), "no_minimum_staff", "staff"),
            (contacts.is_empty(), "no_contacts", "contacts"),
        ] {
            if missing {
                let detail = format!("it states no {what} for {}", self.process.as_str());
                gaps.insert(gap(code, Some(address), detail));
            }
        }
        let staffed: BTreeSet<_> = minimum_staff
            .iter()
            .filter_map(|need| need.role.as_ref())
            .collect();
        for role in steps.iter().filter_map(|step| step.role.as_ref()) {
            if !minimum_staff.is_empty() && !staffed.contains(role) {
                gaps.insert(gap(
                    "step_role_without_staff",
                    Some(address),
                    format!("a step needs {}, which has no minimum staff", role.as_str()),
                ));
            }
        }
        ContinuityPlan {
            record: address.clone(),
            title: text(&record.fields, "title"),
            file: record.path.display().to_string(),
            systems_down: down.into_iter().collect(),
            max_downtime_minutes,
            workarounds,
            steps,
            work_sites,
            minimum_staff,
            contacts,
        }
    }

    fn restore_order(&self, plan: &Address) -> Option<&RestoreOrder> {
        self.query
            .restore_orders
            .iter()
            .find(|order| order.runbook == *plan && !order.rows.is_empty())
    }

    /// What the plan restores, and every system that needs one of those.
    #[implements("FR-308-AC-5")]
    fn systems_down(&self, plan: &Address, gaps: &mut BTreeSet<Gap>) -> BTreeSet<Address> {
        let Some(order) = self.restore_order(plan) else {
            gaps.insert(gap(
                "no_restore_order",
                Some(plan),
                "it names no system that it restores, so what is down is not known",
            ));
            return BTreeSet::new();
        };
        closure(order.rows.keys(), |system| {
            self.query
                .needs
                .iter()
                .filter(|(_, needs)| Needs::all(needs).any(|need| need == system))
                .map(|(other, _)| other)
                .collect()
        })
        .into_iter()
        .cloned()
        .collect()
    }

    /// The longest time that a system of the restore order may be down.
    #[implements("FR-308-AC-4")]
    fn max_downtime(&self, plan: &Address, gaps: &mut BTreeSet<Gap>) -> Option<u64> {
        let mut longest = None;
        for system in self.restore_order(plan)?.rows.keys() {
            let limits: Vec<_> = self
                .query
                .targets
                .get(system)
                .into_iter()
                .flatten()
                .filter_map(|target| self.corpus().record(target))
                .filter_map(|target| amount(&target.fields, "max_downtime_minutes"))
                .collect();
            if limits.is_empty() {
                gaps.insert(gap(
                    "no_recovery_target",
                    Some(system),
                    "no recovery_target says how long it may be down",
                ));
            }
            longest = longest.max(limits.into_iter().max());
        }
        longest
    }

    /// The rows of a section that name the process, padded to five cells.
    #[implements("FR-308-AC-3", "FR-308-AC-7")]
    fn rows(
        &self,
        plan: &Address,
        (heading, columns): (&str, &[&str]),
        gaps: &mut BTreeSet<Gap>,
    ) -> Vec<[String; 5]> {
        let source = self.corpus().source_text(plan).unwrap_or_default();
        let read = table(source, heading, columns);
        if read.stray || (read.rows.is_none() && line(source, heading).0.is_some()) {
            gaps.insert(stray(plan, heading));
        }
        let mut found = Vec::new();
        for cells in read.rows.unwrap_or_default() {
            let named = cells.first().map_or_default(String::as_str);
            let process = self.resolve(plan, named, |kind| kind == PROCESS);
            match process {
                Some(process) if process == *self.process => {}
                Some(_) => continue,
                None => {
                    gaps.insert(gap(
                        "unresolved_process",
                        Some(plan),
                        format!("`## {heading}` names `{named}`, which is no process"),
                    ));
                    continue;
                }
            }
            if cells.iter().any(String::is_empty) {
                gaps.insert(gap(
                    "empty_value",
                    Some(plan),
                    format!("a row of `## {heading}` has an empty cell"),
                ));
            }
            let mut cells = cells.into_iter();
            found.push(std::array::from_fn(|_| cells.next().unwrap_or_default()));
        }
        found
    }

    fn resolve(
        &self,
        source: &Address,
        written: &str,
        is_meant: impl Fn(&str) -> bool,
    ) -> Option<Address> {
        self.corpus().resolve_link(source, written).filter(|found| {
            self.corpus()
                .record(found)
                .and_then(Record::kind)
                .is_some_and(is_meant)
        })
    }

    /// A role is any record that says who does the work: neither a system, a
    /// process nor a plan.
    #[implements("FR-308-AC-3")]
    fn role(&self, plan: &Address, written: &str, gaps: &mut BTreeSet<Gap>) -> Option<Address> {
        let role = self.resolve(plan, written, |kind| !KINDS.contains(&kind));
        if role.is_none() {
            gaps.insert(gap(
                "unresolved_role",
                Some(plan),
                format!("`{written}` names no role"),
            ));
        }
        role
    }

    #[implements("FR-308-AC-4")]
    fn workarounds(
        &self,
        plan: &Address,
        max_downtime: Option<u64>,
        gaps: &mut BTreeSet<Gap>,
    ) -> Vec<Workaround> {
        let rows = self.rows(plan, WORKAROUNDS, gaps);
        if rows.len() > 1 {
            gaps.insert(gap(
                "several_workarounds",
                Some(plan),
                "it states more than one workaround, and a step does not say which it belongs to",
            ));
        }
        rows.into_iter()
            .map(|[_, workaround, lasts, tried, result]| {
                let lasts_minutes = positive(&lasts);
                match (lasts_minutes, max_downtime) {
                    (None, _) => {
                        gaps.insert(unreadable(plan, "Lasts Minutes"));
                    }
                    (Some(lasts), Some(down)) if lasts < down => {
                        gaps.insert(gap(
                            "workaround_shorter_than_outage",
                            Some(plan),
                            format!("it lasts {lasts} minutes and the systems may be down {down}"),
                        ));
                    }
                    _ => {}
                }
                gaps.extend(self.last_try(plan, &tried, &result));
                Workaround {
                    workaround,
                    lasts_minutes,
                    last_tried: (tried != "never" && !tried.is_empty()).then_some(tried),
                    result: (!result.is_empty()).then_some(result),
                }
            })
            .collect()
    }

    /// What is wrong with the last try.
    fn last_try(&self, plan: &Address, tried: &str, result: &str) -> Option<Gap> {
        let date = (tried.len() == 10).then(|| instant(tried)).flatten();
        let (code, detail) = match (tried, date, result) {
            ("never", _, "not-tried") => {
                ("workaround_never_tried", "no try is recorded".to_owned())
            }
            (_, Some(date), "passed" | "failed") if is_later_day(date, self.query.now) => (
                "workaround_try_in_future",
                format!("the try of {tried} is after the time of the question"),
            ),
            (_, Some(_), "passed") => return None,
            (_, Some(_), "failed") => (
                "workaround_failed",
                format!("the last try, of {tried}, failed"),
            ),
            _ => return Some(unreadable(plan, "Last Tried with Result")),
        };
        Some(gap(code, Some(plan), detail))
    }

    #[implements("FR-308-AC-1")]
    fn steps(&self, plan: &Address, gaps: &mut BTreeSet<Gap>) -> Vec<WorkaroundStep> {
        let mut places = BTreeSet::new();
        let mut steps: Vec<_> = self
            .rows(plan, STEPS, gaps)
            .into_iter()
            .map(|[_, order, step, role, _]| {
                let place = positive(&order);
                if place.is_none_or(|place| !places.insert(place)) {
                    gaps.insert(gap(
                        "unreadable_step_order",
                        Some(plan),
                        format!("`{order}` is no order number, or two steps have it"),
                    ));
                }
                WorkaroundStep {
                    order: place,
                    step,
                    role: self.role(plan, &role, gaps),
                }
            })
            .collect();
        steps.sort_by_key(|step| step.order.unwrap_or(u64::MAX));
        steps
    }

    fn staff(&self, plan: &Address, gaps: &mut BTreeSet<Gap>) -> Vec<StaffNeed> {
        self.rows(plan, STAFF, gaps)
            .into_iter()
            .map(|[_, role, people, ..]| {
                let people = positive(&people);
                if people.is_none() {
                    gaps.insert(unreadable(plan, "People"));
                }
                StaffNeed {
                    role: self.role(plan, &role, gaps),
                    people,
                }
            })
            .collect()
    }

    /// A list on a system that is down cannot be read. A contact needs one list
    /// that can.
    #[implements("FR-308-AC-5")]
    fn contacts(
        &self,
        plan: &Address,
        down: &BTreeSet<Address>,
        gaps: &mut BTreeSet<Gap>,
    ) -> Vec<Contact> {
        let contacts: Vec<_> = self
            .rows(plan, CONTACTS, gaps)
            .into_iter()
            .map(|[_, contact, reason, kept, _]| {
                let system = self.resolve(plan, &kept, |kind| kind == SYSTEM);
                let readable = match &system {
                    Some(system) => {
                        let unknown = self.broken_needs(system);
                        let trusted = unknown.is_empty() && !down.is_empty();
                        gaps.extend(unknown);
                        trusted && !down.contains(system)
                    }
                    None if kept.contains("ix://") => {
                        gaps.insert(gap(
                            "unresolved_list_place",
                            Some(plan),
                            format!("`{kept}` names no system"),
                        ));
                        false
                    }
                    None => !kept.is_empty(),
                };
                Contact {
                    contact,
                    reason,
                    list_kept_at: kept,
                    readable_during_outage: readable,
                }
            })
            .collect();
        let reachable: BTreeSet<_> = contacts
            .iter()
            .filter(|contact| contact.readable_during_outage)
            .map(|contact| contact.contact.as_str())
            .collect();
        for contact in &contacts {
            if !reachable.contains(contact.contact.as_str()) {
                gaps.insert(gap(
                    "contact_list_down",
                    Some(plan),
                    format!(
                        "the list with `{}` is kept only at `{}`, which cannot be read while the systems are down",
                        contact.contact, contact.list_kept_at
                    ),
                ));
            }
        }
        contacts
    }

    /// The needs that cannot be read, of a system and of all that it needs.
    fn broken_needs(&self, system: &Address) -> Vec<Gap> {
        closure([system], |system| {
            self.query
                .needs
                .get(system)
                .into_iter()
                .flat_map(Needs::all)
                .collect()
        })
        .into_iter()
        .filter_map(|system| self.broken.get(system))
        .flatten()
        .cloned()
        .collect()
    }
}

fn is_later_day(date: OffsetDateTime, now: OffsetDateTime) -> bool {
    date.date() > now.date()
}

/// A whole number above zero.
fn positive(text: &str) -> Option<u64> {
    text.parse().ok().filter(|&number| number > 0)
}
