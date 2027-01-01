// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! What is needed to recover a system and the systems it depends on (FR-305).

mod continuity;
mod draft;
mod evidence;
mod on_paper;
mod read;
mod signature;
mod types;

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;
use quoin_quire::paths::{Address, Corpus, Record};
use time::{Date, Duration, OffsetDateTime, format_description::well_known::Rfc3339};

pub use self::continuity::{
    Contact, ContinuityPlan, ContinuityReport, StaffNeed, WorkSite, Workaround, WorkaroundStep,
    keep_going,
};
pub use self::draft::{RecoveryDraft, draft_recovery};
pub use self::evidence::{
    ClauseEvidence, Counted, DRILL_KIND, DrillEvidence, EvidenceReport, drill_evidence,
};
use self::read::{amount, instant, is_unclosed, items, line, table, text};
pub use self::signature::{NAMESPACE_PREFIX, Signer, SignersError, read_signers};
pub use self::types::{
    Backup, Drill, Gap, RecoveryError, RecoveryReport, Runbook, SystemPlan, Target,
};

const SYSTEM: &str = "governed_asset";
const PEOPLE_AND_UNITS: [&str; 4] = ["principal", "position", "team", "organizational_unit"];
const OWNERS: [&str; 2] = ["team", "organizational_unit"];
const RECORD_KINDS: [&str; 5] = [
    SYSTEM,
    "recovery_target",
    "backup",
    "recovery_drill",
    "runbook",
];

fn gap(code: &'static str, record: Option<&Address>, detail: impl Into<String>) -> Gap {
    Gap {
        code,
        record: record.map(|address| address.as_str().to_owned()),
        detail: detail.into(),
    }
}

/// Answer what is needed to restore `system`, an `ix://` address or an id, at
/// `as_of`: that system and every system that needs it, in restore order.
///
/// # Errors
/// Refuses a time that cannot be read and a name that is not exactly one system.
#[implements("FR-305-AC-1", "FR-305-AC-2", "FR-305-AC-7")]
pub fn recover(
    corpus: &Corpus,
    system: &str,
    as_of: &str,
) -> Result<RecoveryReport, RecoveryError> {
    let now = instant(as_of).ok_or_else(|| RecoveryError::InvalidTime(as_of.to_owned()))?;
    let requested = find(corpus, system, SYSTEM)?;
    let mut gaps = BTreeSet::new();
    let (query, mut broken) = prepare(corpus, now, &mut gaps);
    let Scope {
        restored,
        prerequisites,
        order,
    } = query.scope(&requested, &mut broken, &mut gaps);

    let mut systems: Vec<_> = restored.iter().collect();
    systems.sort_by_key(|&address| (order.get(address).copied().unwrap_or(usize::MAX), address));
    let mut plans = Vec::new();
    for address in systems {
        let Some(record) = corpus.record(address) else {
            continue;
        };
        let mut plan_gaps: BTreeSet<_> = broken.remove(address).into_iter().flatten().collect();
        let level = order.get(address).copied();
        if level.is_none() {
            plan_gaps.insert(cycle(address));
        }
        let mut plan = query.system(address, record, &mut plan_gaps);
        query.backups_on_paper(address, &mut plan_gaps);
        plan.order = level;
        plan.requested = *address == requested;
        if let Some(needs) = query.needs.get(address) {
            plan.depends_on = needs.depends_on.iter().cloned().collect();
            plan.runs_on = needs.runs_on.iter().cloned().collect();
        }
        plan.gaps = plan_gaps.into_iter().collect();
        plans.push(plan);
    }

    query.plans_on_paper(&restored, &mut gaps);

    let complete = gaps.is_empty() && plans.iter().all(|plan| plan.gaps.is_empty());
    Ok(RecoveryReport {
        schema: "quoin.recovery/v1",
        system: requested,
        as_of: now.format(&Rfc3339).unwrap_or_else(|_| as_of.to_owned()),
        complete,
        restore_order: plans,
        prerequisites,
        gaps: gaps.into_iter().collect(),
    })
}

/// Read the records that every answer about a system stands on, and return
/// with them what each system says that it needs and that names no system.
fn prepare<'a>(
    corpus: &'a Corpus,
    now: OffsetDateTime,
    gaps: &mut BTreeSet<Gap>,
) -> (Query<'a>, BTreeMap<Address, Vec<Gap>>) {
    corpus_gaps(corpus, gaps);
    record_gaps(corpus, &RECORD_KINDS, gaps);
    let mut query = Query {
        corpus,
        now,
        targets: subjects(corpus, "recovery_target", "target_for", gaps),
        backups: subjects(corpus, "backup", "backs_up", gaps),
        drills: subjects(corpus, "recovery_drill", "drills", gaps),
        restore_orders: restore_orders(corpus, gaps),
        needs: BTreeMap::new(),
    };
    let broken = query.read_needs();
    (query, broken)
}

/// The one record of `kind`, a system or a process, that `name` names.
fn find(corpus: &Corpus, name: &str, kind: &'static str) -> Result<Address, RecoveryError> {
    let subject = if kind == SYSTEM { "system" } else { kind };
    let name = name.trim();
    let matches = |address: &Address| match name.strip_prefix("ix://") {
        Some(_) => address.as_str() == name,
        None => address
            .as_str()
            .rsplit_once('/')
            .is_some_and(|(_, id)| id == name),
    };
    let shared: Vec<_> = corpus.shared_addresses().filter(|a| matches(a)).collect();
    let found: Vec<_> = corpus
        .records()
        .map(|(address, _)| address)
        .filter(|address| matches(address))
        .collect();
    match (found.as_slice(), shared.as_slice()) {
        ([one], []) => {
            if corpus.record(one).and_then(Record::kind) == Some(kind) {
                Ok((*one).clone())
            } else {
                Err(RecoveryError::NotOfKind {
                    subject,
                    kind,
                    found: one.as_str().to_owned(),
                })
            }
        }
        ([], []) => {
            let unread = corpus.unread_files().count();
            Err(RecoveryError::Unknown {
                subject,
                name: name.to_owned(),
                unread: if unread == 0 {
                    String::new()
                } else {
                    format!("; {unread} file(s) could not be read and could hold it")
                },
            })
        }
        _ => Err(RecoveryError::Ambiguous {
            subject,
            name: name.to_owned(),
            found: found
                .iter()
                .map(|address| address.as_str().to_owned())
                .chain(
                    shared
                        .iter()
                        .map(|address| format!("{}, which two records have", address.as_str())),
                )
                .collect::<Vec<_>>()
                .join(", "),
        }),
    }
}

/// What can hide a record from any system.
#[implements("FR-305-AC-7")]
fn corpus_gaps(corpus: &Corpus, gaps: &mut BTreeSet<Gap>) {
    for (repo, file) in corpus.unread_files() {
        gaps.insert(Gap {
            code: "unread_file",
            record: Some(format!("{repo}: {}", file.display())),
            detail: "the file was not read, and it can hold a record".to_owned(),
        });
    }
    for address in corpus.shared_addresses() {
        gaps.insert(gap(
            "duplicate_id",
            Some(address),
            "two or more records have this id, so none of them is used",
        ));
    }
}

/// `start` and all that `next` leads to from it.
fn closure<'a>(
    start: impl IntoIterator<Item = &'a Address>,
    next: impl Fn(&'a Address) -> Vec<&'a Address>,
) -> BTreeSet<&'a Address> {
    let mut found = BTreeSet::new();
    let mut pending: Vec<_> = start.into_iter().collect();
    while let Some(system) = pending.pop() {
        if found.insert(system) {
            pending.extend(next(system));
        }
    }
    found
}

fn cycle(address: &Address) -> Gap {
    gap(
        "dependency_cycle",
        Some(address),
        "on or behind a cycle of depends_on and runs_on, so it has no place in the restore order",
    )
}

/// What can change which record belongs to which system: a key given twice, a
/// link row without a verb and hidden text.
#[implements("FR-305-AC-7")]
fn record_gaps(corpus: &Corpus, kinds: &[&str], gaps: &mut BTreeSet<Gap>) {
    for &kind in kinds {
        for (address, _) in corpus.of_kind(kind) {
            for key in corpus.repeated_keys(address) {
                let detail = if key.is_empty() {
                    "its keys cannot be checked for repeats".to_owned()
                } else {
                    format!("`{key}` is given more than once")
                };
                gaps.insert(gap("repeated_key", Some(address), detail));
            }
            if corpus
                .declared_links(address)
                .iter()
                .any(|(verb, _)| verb.is_empty())
            {
                gaps.insert(gap(
                    "unreadable_link",
                    Some(address),
                    "a relationship has no verb, as a row after a blank line has",
                ));
            }
            if corpus.source_text(address).is_some_and(is_unclosed) {
                gaps.insert(gap(
                    "unread_content",
                    Some(address),
                    "a comment or code block is never closed, so what follows it is not read",
                ));
            }
        }
    }
}

fn stray(address: &Address, heading: &str) -> Gap {
    gap(
        "unread_content",
        Some(address),
        format!("`## {heading}` is given twice, or has a row or table that is not read"),
    )
}

/// The records of `kind` by the one system that each names with `verb`.
#[implements("FR-305-AC-5", "FR-305-AC-7")]
fn subjects(
    corpus: &Corpus,
    kind: &str,
    verb: &str,
    gaps: &mut BTreeSet<Gap>,
) -> BTreeMap<Address, Vec<Address>> {
    let mut found: BTreeMap<Address, Vec<Address>> = BTreeMap::new();
    for (address, _) in corpus.of_kind(kind) {
        let written: BTreeSet<_> = corpus
            .declared_links(address)
            .into_iter()
            .filter(|(name, _)| name == verb)
            .map(|(_, target)| corpus.resolve_link(address, &target).ok_or(target))
            .collect();
        let system = match (written.len(), written.first()) {
            (1, Some(Ok(system)))
                if corpus.record(system).and_then(Record::kind) == Some(SYSTEM) =>
            {
                system.clone()
            }
            _ => {
                gaps.insert(gap(
                    "unlinked_record",
                    Some(address),
                    format!("this {kind} does not name exactly one system with {verb}"),
                ));
                continue;
            }
        };
        found.entry(system).or_default().push(address.clone());
    }
    found
}

/// A runbook's `## Restore Order`: the order number of each system.
struct RestoreOrder {
    runbook: Address,
    rows: BTreeMap<Address, u64>,
}

const DRAFT_FORM: &str = "recovery_draft";

#[implements("FR-305-AC-8", "FR-305-AC-10")]
fn restore_orders(corpus: &Corpus, gaps: &mut BTreeSet<Gap>) -> Vec<RestoreOrder> {
    let mut orders = Vec::new();
    for (address, record) in corpus.of_kind("runbook") {
        if corpus.repeated_keys(address).any(|key| key == "plan_form") {
            continue;
        }
        match record.fields.get("plan_form") {
            None => {}
            Some(value) if value.as_str() == Some("recovery_plan") => {}
            Some(value) if value.as_str() == Some(DRAFT_FORM) => continue,
            Some(_) => {
                gaps.insert(gap(
                    "unreadable_runbook_form",
                    Some(address),
                    "plan_form must name recovery_plan or recovery_draft",
                ));
                continue;
            }
        }
        let Some(source) = corpus.source_text(address) else {
            continue;
        };
        let read = table(source, "Restore Order", &["Order", "System"]);
        if read.stray {
            gaps.insert(stray(address, "Restore Order"));
        }
        let Some(table) = read.rows else {
            if line(source, "Restore Order").0.is_some() {
                gaps.insert(gap(
                    "unreadable_restore_order",
                    Some(address),
                    "`## Restore Order` holds no Order | System table",
                ));
            }
            continue;
        };
        let mut rows = BTreeMap::new();
        for cells in table {
            let [number, named] = cells.as_slice() else {
                continue;
            };
            match (number.parse::<u64>(), corpus.resolve_link(address, named)) {
                (Ok(number), Some(system))
                    if corpus.record(&system).and_then(Record::kind) == Some(SYSTEM) =>
                {
                    if rows.insert(system, number).is_some() {
                        gaps.insert(gap(
                            "unreadable_restore_order",
                            Some(address),
                            format!("`{named}` stands twice in the restore order"),
                        ));
                    }
                }
                _ => {
                    gaps.insert(gap(
                        "unreadable_restore_order",
                        Some(address),
                        format!("row `{number} | {named}` is no order number and system"),
                    ));
                }
            }
        }
        orders.push(RestoreOrder {
            runbook: address.clone(),
            rows,
        });
    }
    orders
}

/// 1 for a system without dependencies, else one more than the last of them.
/// A system on or behind a cycle gets none. Every need must be a key.
#[implements("FR-305-AC-2")]
fn levels(dependencies: &BTreeMap<Address, BTreeSet<Address>>) -> BTreeMap<&Address, usize> {
    let mut waiting: BTreeMap<&Address, usize> = BTreeMap::new();
    let mut dependants: BTreeMap<&Address, Vec<&Address>> = BTreeMap::new();
    let mut ready = Vec::new();
    for (system, needs) in dependencies {
        waiting.insert(system, needs.len());
        if needs.is_empty() {
            ready.push((system, 1));
        }
        for need in needs {
            dependants.entry(need).or_default().push(system);
        }
    }
    // Each system is taken once, after all of its dependencies.
    let mut levels = BTreeMap::new();
    let mut highest: BTreeMap<&Address, usize> = BTreeMap::new();
    while let Some((system, level)) = ready.pop() {
        levels.insert(system, level);
        for &dependant in dependants.get(system).into_iter().flatten() {
            let last = highest.entry(dependant).or_default();
            *last = level.max(*last);
            if let Some(left) = waiting.get_mut(dependant) {
                *left = left.saturating_sub(1);
                if *left == 0 {
                    ready.push((dependant, *last + 1));
                }
            }
        }
    }
    levels
}

/// What one system needs.
#[derive(Default)]
struct Needs {
    depends_on: BTreeSet<Address>,
    runs_on: BTreeSet<Address>,
}

impl Needs {
    fn all(&self) -> impl Iterator<Item = &Address> {
        self.depends_on.union(&self.runs_on)
    }
}

struct Query<'a> {
    corpus: &'a Corpus,
    now: OffsetDateTime,
    targets: BTreeMap<Address, Vec<Address>>,
    backups: BTreeMap<Address, Vec<Address>>,
    drills: BTreeMap<Address, Vec<Address>>,
    restore_orders: Vec<RestoreOrder>,
    needs: BTreeMap<Address, Needs>,
}

/// The systems of an answer.
struct Scope {
    restored: BTreeSet<Address>,
    prerequisites: Vec<Address>,
    /// The place of each restored system that has one.
    order: BTreeMap<Address, usize>,
}

impl Query<'_> {
    /// Read what every system needs, and return what of that names no system.
    fn read_needs(&mut self) -> BTreeMap<Address, Vec<Gap>> {
        let mut broken = BTreeMap::new();
        for (address, _) in self.corpus.of_kind(SYSTEM) {
            let (depends_on, mut faults) = self.links(address, "depends_on", &[SYSTEM]);
            let (runs_on, more) = self.links(address, "runs_on", &[SYSTEM]);
            faults.extend(more);
            faults.extend(self.misplaced(address));
            self.needs.insert(
                address.clone(),
                Needs {
                    depends_on,
                    runs_on,
                },
            );
            broken.insert(address.clone(), faults);
        }
        broken
    }

    /// A gap for each need of `source` that is written where no link is read.
    #[implements("FR-305-AC-7")]
    fn misplaced(&self, source: &Address) -> Vec<Gap> {
        let written = |text: &str| {
            text.to_ascii_lowercase()
                .replace(['-', ' '], "_")
                .trim_matches('`')
                .to_owned()
        };
        let keys: Vec<_> = self
            .corpus
            .record(source)
            .into_iter()
            .flat_map(|record| record.fields.keys())
            .map(|key| written(key))
            .collect();
        let items: Vec<_> = self
            .corpus
            .source_text(source)
            .into_iter()
            .flat_map(|text| items(text, "Relationships"))
            .map(|item| written(&item))
            .collect();
        let mut faults = Vec::new();
        for verb in ["depends_on", "runs_on"] {
            for (found, place) in [
                (keys.iter().any(|key| key == verb), "a frontmatter key"),
                (
                    items.iter().any(|item| item.contains(verb)),
                    "a list item under `## Relationships`",
                ),
            ] {
                if found {
                    faults.push(gap(
                        "unreadable_link",
                        Some(source),
                        format!("{verb} is written as {place}, which is no link"),
                    ));
                }
            }
        }
        faults
    }

    /// `requested` with every system that needs it, and what those need.
    #[implements("FR-305-AC-2")]
    fn scope(
        &self,
        requested: &Address,
        broken: &mut BTreeMap<Address, Vec<Gap>>,
        gaps: &mut BTreeSet<Gap>,
    ) -> Scope {
        let mut needed_by: BTreeMap<&Address, Vec<&Address>> = BTreeMap::new();
        for (system, needs) in &self.needs {
            for need in needs.all() {
                needed_by.entry(need).or_default().push(system);
            }
        }
        let restored = closure([requested], |system| {
            needed_by.get(system).cloned().unwrap_or_default()
        });
        // What those need, and what that needs, stands before the restore.
        let needed = closure(restored.iter().copied(), |system| {
            self.needs
                .get(system)
                .into_iter()
                .flat_map(Needs::all)
                .collect()
        });
        let graph = |systems: &BTreeSet<&Address>| {
            systems
                .iter()
                .map(|&system| {
                    let needs = self.needs.get(system).into_iter().flat_map(Needs::all);
                    let within = needs.filter(|need| systems.contains(need)).cloned();
                    (system.clone(), within.collect())
                })
                .collect::<BTreeMap<Address, BTreeSet<Address>>>()
        };
        let (everything, within) = (graph(&needed), graph(&restored));
        let all_levels = levels(&everything);
        let order = levels(&within)
            .into_iter()
            .map(|(system, level)| (system.clone(), level))
            .collect();
        let mut prerequisites: Vec<Address> = needed
            .difference(&restored)
            .map(|&system| system.clone())
            .collect();
        prerequisites.sort_by_key(|system| {
            (
                all_levels.get(system).copied().unwrap_or(usize::MAX),
                system.clone(),
            )
        });
        // A system outside the answer whose need cannot be read can belong to it.
        for (system, faults) in broken {
            if !restored.contains(system) {
                gaps.append(&mut faults.drain(..).collect());
            }
        }
        for system in &prerequisites {
            if !all_levels.contains_key(system) {
                gaps.insert(cycle(system));
            }
        }
        Scope {
            restored: restored.into_iter().cloned().collect(),
            prerequisites,
            order,
        }
    }

    /// The records of one of `kinds` that `source` names with `verb`, and a gap
    /// for each target that is none.
    fn links(&self, source: &Address, verb: &str, kinds: &[&str]) -> (BTreeSet<Address>, Vec<Gap>) {
        let mut found = BTreeSet::new();
        let mut broken = BTreeSet::new();
        for (name, written) in self.corpus.declared_links(source) {
            if name != verb {
                // `Depends-On` is meant as the verb and states nothing.
                let meant = name.trim_matches('`').replace(['-', ' '], "_");
                if meant.eq_ignore_ascii_case(verb) {
                    broken.insert(gap(
                        "unreadable_link",
                        Some(source),
                        format!("`{name}` is not the verb {verb}"),
                    ));
                }
                continue;
            }
            let target = self.corpus.resolve_link(source, &written).filter(|target| {
                self.corpus
                    .record(target)
                    .and_then(Record::kind)
                    .is_some_and(|kind| kinds.contains(&kind))
            });
            match target {
                Some(target) => {
                    found.insert(target);
                }
                None => {
                    broken.insert(gap(
                        "unresolved_link",
                        Some(source),
                        format!("{verb} `{written}` names no {}", kinds.join(" or ")),
                    ));
                }
            }
        }
        (found, broken.into_iter().collect())
    }

    /// As [`Self::links`], for a link of which the record needs exactly one.
    fn one(
        &self,
        source: &Address,
        verb: &str,
        kind: &str,
        gaps: &mut BTreeSet<Gap>,
    ) -> Option<Address> {
        let (found, broken) = self.links(source, verb, &[kind]);
        gaps.extend(broken);
        if found.len() != 1 {
            gaps.insert(gap(
                "missing_link",
                Some(source),
                format!("it does not name exactly one {kind} with {verb}"),
            ));
            return None;
        }
        found.into_iter().next()
    }

    #[implements("FR-305-AC-1", "FR-305-AC-3")]
    fn system(&self, address: &Address, record: &Record, gaps: &mut BTreeSet<Gap>) -> SystemPlan {
        let (owners, broken) = self.links(address, "owned_by_unit", &OWNERS);
        gaps.extend(broken);
        if owners.is_empty() {
            gaps.insert(gap("no_owner", Some(address), "no owned_by_unit"));
        }
        let recovery_targets = self.recovery_targets(address, gaps);
        let last_good_backup = self.last_good_backup(address, gaps);
        let (last_drill, followed) = self.last_drill(address, gaps);
        let runbooks = self.runbooks(address, followed.as_ref(), gaps);
        SystemPlan {
            system: address.clone(),
            title: text(&record.fields, "title"),
            file: record.path.display().to_string(),
            criticality: text(&record.fields, "criticality"),
            order: None,
            requested: false,
            depends_on: Vec::new(),
            runs_on: Vec::new(),
            owners: owners.into_iter().collect(),
            recovery_targets,
            last_good_backup,
            runbooks,
            last_drill,
            gaps: Vec::new(),
        }
    }

    fn recovery_targets(&self, system: &Address, gaps: &mut BTreeSet<Gap>) -> Vec<Target> {
        let found = self.targets.get(system).map_or(&[][..], Vec::as_slice);
        match found.len() {
            0 => {
                gaps.insert(gap(
                    "no_recovery_target",
                    Some(system),
                    "no recovery_target names it with target_for",
                ));
            }
            1 => {}
            _ => {
                gaps.insert(gap(
                    "several_recovery_targets",
                    Some(system),
                    "more than one recovery_target names it",
                ));
            }
        }
        found
            .iter()
            .filter_map(|address| {
                let record = self.corpus.record(address)?;
                let target = Target {
                    record: address.clone(),
                    max_downtime_minutes: amount(&record.fields, "max_downtime_minutes"),
                    max_data_loss_minutes: amount(&record.fields, "max_data_loss_minutes"),
                    test_interval_days: amount(&record.fields, "test_interval_days"),
                    set_by: {
                        let (set_by, broken) = self.links(address, "set_by", &PEOPLE_AND_UNITS);
                        gaps.extend(broken);
                        set_by.into_iter().collect()
                    },
                };
                for (key, value) in [
                    ("max_downtime_minutes", target.max_downtime_minutes),
                    ("max_data_loss_minutes", target.max_data_loss_minutes),
                    ("test_interval_days", target.test_interval_days),
                ] {
                    if value.is_none() {
                        gaps.insert(unreadable(address, key));
                    }
                }
                if target.set_by.is_empty() {
                    gaps.insert(gap("missing_link", Some(address), "no set_by"));
                }
                Some(target)
            })
            .collect()
    }

    #[implements("FR-305-AC-3", "FR-305-AC-4")]
    fn last_good_backup(&self, system: &Address, gaps: &mut BTreeSet<Gap>) -> Option<Backup> {
        let found = self.backups.get(system).map_or(&[][..], Vec::as_slice);
        if found.is_empty() {
            gaps.insert(gap(
                "no_backup",
                Some(system),
                "no backup names it with backs_up",
            ));
            return None;
        }
        let today = self.now.to_offset(time::UtcOffset::UTC).date();
        let mut good: Vec<(Date, &Address)> = Vec::new();
        for address in found {
            let Some(record) = self.corpus.record(address) else {
                continue;
            };
            let written = text(&record.fields, "checked_on");
            let checked = written
                .as_deref()
                .filter(|text| text.len() == 10)
                .and_then(instant)
                .map(OffsetDateTime::date);
            let result = text(&record.fields, "check_result");
            match (checked, result.as_deref()) {
                _ if written.is_none() && result.is_none() => {
                    gaps.insert(gap(
                        "backup_never_checked",
                        Some(address),
                        "no check is recorded",
                    ));
                }
                (Some(date), Some("passed")) if date <= today => good.push((date, address)),
                (Some(date), Some("passed" | "failed")) if date > today => {
                    gaps.insert(gap(
                        "backup_check_in_future",
                        Some(address),
                        format!("checked_on {date} is after the time of the question"),
                    ));
                }
                (Some(date), Some("failed")) => {
                    gaps.insert(gap(
                        "backup_check_failed",
                        Some(address),
                        format!("the check of {date} failed"),
                    ));
                }
                _ => {
                    gaps.insert(unreadable(address, "checked_on with check_result"));
                }
            }
        }
        // The latest check; of equal dates, the lowest address.
        good.sort_by(|left, right| right.0.cmp(&left.0).then(left.1.cmp(right.1)));
        let Some(&(date, address)) = good.first() else {
            gaps.insert(gap(
                "no_good_backup",
                Some(system),
                "no backup of it has a passed check",
            ));
            return None;
        };
        if good.get(1).is_some_and(|next| next.0 == date) {
            gaps.insert(gap(
                "tied_backups",
                Some(system),
                format!("more than one backup was last checked on {date}; one is shown"),
            ));
        }
        let record = self.corpus.record(address)?;
        match amount(&record.fields, "retention_days") {
            Some(days) => {
                if u64::try_from((today - date).whole_days()).is_ok_and(|age| age > days) {
                    gaps.insert(gap(
                        "backup_check_older_than_retention",
                        Some(address),
                        format!("checked {date}, and copies are kept {days} days"),
                    ));
                }
            }
            None => {
                gaps.insert(unreadable(address, "retention_days"));
            }
        }
        let source = self.corpus.source_text(address).unwrap_or_default();
        let mut section = |heading: &str| {
            let (value, twice) = line(source, heading);
            if twice {
                gaps.insert(stray(address, heading));
            }
            if value.is_none() {
                gaps.insert(unreadable(address, heading));
            }
            value
        };
        Some(Backup {
            record: address.clone(),
            checked_on: date.to_string(),
            location: section("Location"),
            key: section("Key"),
            key_held_at: section("Key Held At"),
        })
    }

    /// The latest drill, and the runbook that it followed.
    #[implements("FR-305-AC-5")]
    fn last_drill(
        &self,
        system: &Address,
        gaps: &mut BTreeSet<Gap>,
    ) -> (Option<Drill>, Option<Address>) {
        let mut ran: Vec<(OffsetDateTime, bool, &Address)> = Vec::new();
        for address in self.drills.get(system).into_iter().flatten() {
            let Some(record) = self.corpus.record(address) else {
                continue;
            };
            match text(&record.fields, "ended").as_deref().and_then(instant) {
                Some(ended) if ended <= self.now => {
                    let passed = text(&record.fields, "result").as_deref() == Some("passed");
                    ran.push((ended, passed, address));
                }
                Some(_) => {
                    gaps.insert(gap(
                        "drill_in_future",
                        Some(address),
                        "it ends after the time of the question",
                    ));
                }
                None => {
                    gaps.insert(unreadable(address, "ended"));
                }
            }
        }
        // The latest end; of equal ends, one that did not pass.
        ran.sort_by(|left, right| {
            right
                .0
                .cmp(&left.0)
                .then(left.1.cmp(&right.1))
                .then(left.2.cmp(right.2))
        });
        let Some(&(ended, _, address)) = ran.first() else {
            gaps.insert(gap(
                "no_drill",
                Some(system),
                "no recovery_drill of it has run",
            ));
            return (None, None);
        };
        if ran.get(1).is_some_and(|next| next.0 == ended) {
            gaps.insert(gap(
                "tied_drills",
                Some(system),
                "more than one drill ended at the same time; one is shown",
            ));
        }
        self.drill(system, address, ended, gaps)
    }

    #[implements("FR-305-AC-6")]
    fn drill(
        &self,
        system: &Address,
        address: &Address,
        ended: OffsetDateTime,
        gaps: &mut BTreeSet<Gap>,
    ) -> (Option<Drill>, Option<Address>) {
        let Some(record) = self.corpus.record(address) else {
            return (None, None);
        };
        let fields = &record.fields;
        let mut found = BTreeSet::new();
        let (runbook, target) = self.drill_links(system, address, &mut found);
        // A key given twice leaves one of its values unused.
        let edited = self.corpus.repeated_keys(address).next().is_some()
            || self.corpus.source_text(address).is_some_and(is_unclosed);
        let result = text(fields, "result");
        let passed = result.as_deref() == Some("passed");
        self.result_gaps(address, result.as_deref(), &mut found);

        let downtime = amount(fields, "measured_downtime_minutes");
        let data_loss = amount(fields, "measured_data_loss_minutes");
        let started = text(fields, "started");
        let validity = fields.get("validity_interval").and_then(|v| v.as_object());
        let day = |key: &str| {
            validity
                .and_then(|interval| text(interval, key))
                .as_deref()
                .and_then(instant)
        };
        let (from, until) = (day("start"), day("end"));
        let start = started.as_deref().and_then(instant);
        for (key, is_read) in [
            ("measured_downtime_minutes", downtime.is_some()),
            ("measured_data_loss_minutes", data_loss.is_some()),
            ("started", start.is_some()),
            ("validity_interval", from.is_some() && until.is_some()),
        ] {
            if !is_read {
                found.insert(unreadable(address, key));
            }
        }
        if start.is_some_and(|start| start > ended) {
            found.insert(gap(
                "drill_clock_order",
                Some(address),
                "it starts after it ends",
            ));
        }
        if let Some(target) = &target {
            self.against_target(system, address, target, &mut found);
        }

        let today = self.now.to_offset(time::UtcOffset::UTC).date();
        let ran_out = until.is_some_and(|until| until.date() < today);
        if ran_out {
            found.insert(gap(
                "drill_expired",
                Some(address),
                "its validity_interval has ended, so a test is due",
            ));
        }
        let holds = from.is_some_and(|from| from.date() <= today);
        let in_effect = passed && holds && !ran_out && !edited && found.is_empty();
        gaps.extend(found);
        if !in_effect {
            gaps.insert(gap(
                "no_drill_in_effect",
                Some(system),
                "its last drill does not show that it can be restored today",
            ));
        }
        let drill = Drill {
            record: address.clone(),
            record_source: text(fields, "record_source"),
            environment: text(fields, "environment"),
            started,
            ended: text(fields, "ended").unwrap_or_default(),
            result,
            measured_downtime_minutes: downtime,
            measured_data_loss_minutes: data_loss,
            valid_until: validity.and_then(|interval| text(interval, "end")),
            in_effect,
        };
        (Some(drill), runbook)
    }

    /// The links of a drill: the runbook it followed and the target it was
    /// measured against.
    fn drill_links(
        &self,
        system: &Address,
        address: &Address,
        found: &mut BTreeSet<Gap>,
    ) -> (Option<Address>, Option<Address>) {
        let mut runbook = self.one(address, "follows", "runbook", found);
        if let Some(followed) = &runbook
            && !self
                .restore_orders
                .iter()
                .any(|order| order.runbook == *followed && order.rows.contains_key(system))
        {
            found.insert(gap(
                "drill_of_other_runbook",
                Some(address),
                format!(
                    "the restore order of {} does not list this system",
                    followed.as_str()
                ),
            ));
            runbook = None;
        }
        let backup = self.one(address, "restores_from", "backup", found);
        let target = self.one(address, "measured_against", "recovery_target", found);
        let (ran_by, broken) = self.links(address, "performed_by", &PEOPLE_AND_UNITS);
        found.extend(broken);
        if ran_by.is_empty() {
            found.insert(gap("missing_link", Some(address), "no performed_by"));
        }
        if let Some(backup) = backup
            && !self
                .backups
                .get(system)
                .is_some_and(|of| of.contains(&backup))
        {
            found.insert(gap(
                "drill_of_other_backup",
                Some(address),
                format!("{} is no backup of this system", backup.as_str()),
            ));
        }
        (runbook, target)
    }

    /// What the result of a drill and its steps say against it.
    fn result_gaps(&self, address: &Address, result: Option<&str>, found: &mut BTreeSet<Gap>) {
        match result {
            Some("passed") => {
                let read = table(
                    self.corpus.source_text(address).unwrap_or_default(),
                    "Steps",
                    &["Result"],
                );
                if read.stray {
                    found.insert(stray(address, "Steps"));
                }
                let steps = read.rows.unwrap_or_default();
                if steps.is_empty()
                    || steps
                        .iter()
                        .any(|cells| cells.first().is_none_or(|cell| cell != "passed"))
                {
                    found.insert(gap(
                        "passed_drill_with_unpassed_step",
                        Some(address),
                        "it reads as passed, and not every step is recorded as passed",
                    ));
                }
            }
            Some("failed") => {
                found.insert(gap("last_drill_failed", Some(address), "it failed"));
            }
            _ => {
                found.insert(unreadable(address, "result"));
            }
        }
    }

    /// The checks of a drill against the target that it names.
    #[implements("FR-305-AC-6")]
    fn against_target(
        &self,
        system: &Address,
        drill: &Address,
        target: &Address,
        gaps: &mut BTreeSet<Gap>,
    ) {
        if !self
            .targets
            .get(system)
            .is_some_and(|of| of.contains(target))
        {
            gaps.insert(gap(
                "drill_against_other_target",
                Some(drill),
                format!("{} is no target of this system", target.as_str()),
            ));
            return;
        }
        let (Some(record), Some(limits)) = (self.corpus.record(drill), self.corpus.record(target))
        else {
            return;
        };
        // Which of two values of a limit is meant cannot be told.
        for key in self.corpus.repeated_keys(target) {
            if key.is_empty()
                || [
                    "max_downtime_minutes",
                    "max_data_loss_minutes",
                    "test_interval_days",
                ]
                .contains(&key)
            {
                gaps.insert(uncompared(
                    drill,
                    if key.is_empty() { "limits" } else { key },
                ));
            }
        }
        let passed = text(&record.fields, "result").as_deref() == Some("passed");
        for (measure, limit) in [
            ("measured_downtime_minutes", "max_downtime_minutes"),
            ("measured_data_loss_minutes", "max_data_loss_minutes"),
        ] {
            let (Some(measured), Some(allowed)) = (
                amount(&record.fields, measure),
                amount(&limits.fields, limit),
            ) else {
                if amount(&limits.fields, limit).is_none() {
                    gaps.insert(uncompared(drill, limit));
                }
                continue;
            };
            if passed && measured > allowed {
                gaps.insert(gap(
                    "drill_over_target",
                    Some(drill),
                    format!("{measure} {measured} exceeds {limit} {allowed}"),
                ));
            }
        }
        let validity = record
            .fields
            .get("validity_interval")
            .and_then(|value| value.as_object());
        let at = |key: &str| {
            validity
                .and_then(|interval| text(interval, key))
                .as_deref()
                .and_then(instant)
        };
        let ended = text(&record.fields, "ended").as_deref().and_then(instant);
        let interval =
            amount(&limits.fields, "test_interval_days").and_then(|days| i64::try_from(days).ok());
        if interval.is_none() {
            gaps.insert(uncompared(drill, "test_interval_days"));
        }
        let (Some(days), Some(until)) = (interval, at("end")) else {
            return;
        };
        let too_long = [ended, at("start")].into_iter().flatten().any(|from| {
            // A date out of range cannot be exceeded.
            days.checked_mul(86_400)
                .and_then(|seconds| from.checked_add(Duration::seconds(seconds)))
                .is_some_and(|last| until > last)
        });
        if too_long {
            gaps.insert(gap(
                "drill_valid_too_long",
                Some(drill),
                format!("its validity ends more than {days} days after it ran"),
            ));
        }
    }

    #[implements("FR-305-AC-3", "FR-305-AC-8")]
    fn runbooks(
        &self,
        system: &Address,
        followed: Option<&Address>,
        gaps: &mut BTreeSet<Gap>,
    ) -> Vec<Runbook> {
        let mut via: BTreeMap<&Address, Vec<&'static str>> = BTreeMap::new();
        for order in &self.restore_orders {
            if order.rows.contains_key(system) {
                via.entry(&order.runbook).or_default().push("restore_order");
                self.order_gaps(system, order, gaps);
            }
        }
        if let Some(followed) = followed {
            via.entry(followed).or_default().push("last_drill");
        }
        if via.is_empty() {
            gaps.insert(gap(
                "no_runbook",
                Some(system),
                "no runbook names it in `## Restore Order`, and no drill followed one",
            ));
        }
        via.into_iter()
            .filter_map(|(address, via)| {
                let record = self.corpus.record(address)?;
                Some(Runbook {
                    record: address.clone(),
                    title: text(&record.fields, "title"),
                    file: record.path.display().to_string(),
                    via,
                })
            })
            .collect()
    }

    /// Where a restore order does not restore the dependencies of `system`
    /// first.
    fn order_gaps(&self, system: &Address, order: &RestoreOrder, gaps: &mut BTreeSet<Gap>) {
        let Some(&own) = order.rows.get(system) else {
            return;
        };
        for need in self.needs.get(system).into_iter().flat_map(Needs::all) {
            let fault = match order.rows.get(need) {
                None => "does not list",
                Some(&number) if number >= own => "does not restore first",
                Some(_) => continue,
            };
            gaps.insert(gap(
                "restore_order_contradicts_dependencies",
                Some(&order.runbook),
                format!(
                    "it {fault} {}, which {} needs",
                    need.as_str(),
                    system.as_str()
                ),
            ));
        }
    }
}

fn uncompared(drill: &Address, limit: &str) -> Gap {
    gap(
        "drill_not_compared",
        Some(drill),
        format!("`{limit}` of its target cannot be read, so it was not compared"),
    )
}

fn unreadable(address: &Address, key: &str) -> Gap {
    gap(
        "unreadable_value",
        Some(address),
        format!("`{key}` is missing or cannot be read"),
    )
}
