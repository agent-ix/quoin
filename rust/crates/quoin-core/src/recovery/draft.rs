// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! A source-backed starting point for a recovery plan.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use ix_trace_rs::implements;
use quoin_quire::paths::{Address, Corpus, Record};
use serde::Serialize;
use serde_json::Value;

use super::read::{instant, is_unclosed, line, sections, table, text, visible};
use super::{
    Gap, Query, RECORD_KINDS, RecoveryError, SYSTEM, corpus_gaps, find, levels, record_gaps,
    subjects,
};

/// Draft facts and proposed restore order, with the evidence used to write them.
#[derive(Debug, Serialize)]
pub struct RecoveryDraft {
    /// Wire format of the draft.
    pub schema: &'static str,
    /// Drafts cannot express approval.
    pub status: &'static str,
    /// The selected service.
    pub service: Address,
    /// Typed fields and relationships read from the supplied records.
    pub facts: Vec<Fact>,
    /// Ordered system addresses, empty if the dependency graph cannot be ordered.
    pub restore_order: Vec<Address>,
    /// Source issues and unanswered parts of the draft.
    pub questions: Vec<Question>,
    /// A runbook for human review.
    pub markdown: String,
}

/// A value and the place it was read.
#[derive(Debug, Serialize)]
pub struct Fact {
    /// The record that supplied the value.
    pub record: Address,
    /// The file relative to its source repository.
    pub file: String,
    /// The snapshot that supplied the file.
    pub revision: String,
    /// The field, section or relationship that supplied the value.
    pub field: String,
    /// The parsed value, with relationship targets resolved to record addresses.
    pub value: Value,
    /// The originating document locator or inventory item, when supplied.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub origin: Option<String>,
    /// The retained revision of an imported item, separate from this working copy.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub origin_revision: Option<String>,
}

/// A question that the draft leaves to the responsible role.
#[derive(Debug, Serialize)]
pub struct Question {
    /// The role that can answer the question.
    pub role: String,
    /// The record in question, if one is known.
    pub record: Option<String>,
    /// What was missing or could not be verified.
    pub detail: String,
    /// The place in a supplied document that gave rise to the question.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub origin: Option<String>,
}

struct Draft<'a> {
    corpus: &'a Corpus,
    facts: Vec<Fact>,
    questions: Vec<Question>,
    ledgers: BTreeMap<Address, SourceLedger>,
}

enum SourceLedger {
    Direct {
        origin: Option<String>,
        revision: Option<String>,
    },
    Located(BTreeMap<String, Option<String>>),
}

impl SourceLedger {
    fn read(corpus: &Corpus, address: &Address, record: &Record) -> Self {
        let source = corpus.source_text(address).unwrap_or_default();
        let rows = table(source, "Draft Sources", &["Field", "Source"]);
        if rows.stray {
            return Self::Located(BTreeMap::new());
        }
        let Some(rows) = rows.rows else {
            if !sections(source, "Draft Sources").is_empty() {
                return Self::Located(BTreeMap::new());
            }
            match import_origin(source) {
                Ok(Some((origin, revision))) => {
                    return Self::Direct {
                        origin: Some(origin),
                        revision: Some(revision),
                    };
                }
                Err(()) => return Self::Located(BTreeMap::new()),
                Ok(None) => {}
            }
            let origin = if corpus
                .repeated_keys(address)
                .any(|key| key.is_empty() || key == "source_of_record")
            {
                None
            } else {
                text(&record.fields, "source_of_record")
            };
            return Self::Direct {
                origin,
                revision: None,
            };
        };
        let mut sources = BTreeMap::new();
        for cells in rows {
            let [field, locator] = cells.as_slice() else {
                continue;
            };
            let key = field.trim_matches('`').to_owned();
            let locator = (!locator.is_empty()).then(|| locator.clone());
            sources
                .entry(key)
                .and_modify(|found| *found = None)
                .or_insert(locator);
        }
        Self::Located(sources)
    }

    fn origin(&self, field: &str) -> Result<(Option<String>, Option<String>), ()> {
        match self {
            Self::Direct { origin, revision } => Ok((origin.clone(), revision.clone())),
            Self::Located(sources) => sources
                .get(field)
                .and_then(Clone::clone)
                .map(|locator| (Some(locator), None))
                .ok_or(()),
        }
    }
}

/// The source metadata emitted by the governed-asset inventory imports.
#[implements("FR-305-AC-11")]
fn import_origin(source: &str) -> Result<Option<(String, String)>, ()> {
    let (body, _) = visible(source);
    let data = sections(source, "Source data").join("\n");
    let intro = body.lines().take_while(|line| !line.starts_with("## "));
    let metadata = |prefix: &str, lines: Vec<&str>| {
        lines
            .into_iter()
            .filter_map(|line| line.trim().strip_prefix(prefix))
            .map(|value| value.trim().to_owned())
            .collect::<Vec<_>>()
    };
    let mut urls = metadata("Source item:", intro.clone().collect());
    urls.extend(metadata("- **source URL:**", data.lines().collect()));
    let mut revisions = metadata("Source snapshot revision:", intro.collect());
    revisions.extend(metadata("- **snapshot revision:**", data.lines().collect()));
    match (urls.as_slice(), revisions.as_slice()) {
        ([], []) => Ok(None),
        ([url], [revision]) if import_link(url) && !revision.is_empty() => {
            Ok(Some((url.clone(), revision.clone())))
        }
        _ => Err(()),
    }
}

fn import_link(link: &str) -> bool {
    link.strip_prefix("https://")
        .is_some_and(|rest| !rest.is_empty())
        && !link
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || "<>|\\".contains(c))
}

/// Draft a plan for a governed service and the systems in its recovery scope.
///
/// # Errors
/// Refuses an ambiguous service, a record of the wrong kind or an invalid date.
#[implements("FR-305-AC-9", "FR-305-AC-10")]
pub fn draft_recovery(
    corpus: &Corpus,
    service: &str,
    as_of: &str,
) -> Result<RecoveryDraft, RecoveryError> {
    let now = instant(as_of).ok_or_else(|| RecoveryError::InvalidTime(as_of.to_owned()))?;
    let service = find(corpus, service, SYSTEM)?;
    let mut gaps = BTreeSet::new();
    corpus_gaps(corpus, &mut gaps);
    let records_are_visible = gaps.is_empty();
    record_gaps(corpus, &RECORD_KINDS, &mut gaps);
    let mut query = Query {
        corpus,
        now,
        targets: subjects(corpus, "recovery_target", "target_for", &mut gaps),
        backups: subjects(corpus, "backup", "backs_up", &mut gaps),
        drills: BTreeMap::new(),
        restore_orders: Vec::new(),
        needs: BTreeMap::new(),
    };
    let mut broken = query.read_needs();
    // An unresolved edge outside the visible scope can hide a system that belongs in it.
    let mut scope_gaps = BTreeSet::new();
    let scope = query.scope(&service, &mut broken, &mut scope_gaps);
    let scope_is_readable = scope_gaps.is_empty();
    gaps.extend(scope_gaps);
    let systems: BTreeSet<_> = scope
        .restored
        .into_iter()
        .chain(scope.prerequisites)
        .collect();
    let graph = systems
        .iter()
        .map(|system| {
            let needs = query
                .needs
                .get(system)
                .into_iter()
                .flat_map(super::Needs::all);
            (system.clone(), needs.cloned().collect())
        })
        .collect();
    let ordered = levels(&graph);
    let order_is_known = records_are_visible
        && scope_is_readable
        && ordered.len() == systems.len()
        && systems.iter().all(|system| {
            broken.get(system).is_none_or(Vec::is_empty)
                && !corpus
                    .repeated_keys(system)
                    .any(|key| key.is_empty() || key == "relationships")
                && !corpus.source_text(system).is_some_and(is_unclosed)
        });

    let mut draft = Draft {
        corpus,
        facts: Vec::new(),
        questions: Vec::new(),
        ledgers: BTreeMap::new(),
    };
    for gap in gaps {
        draft.from_gap("Architecture owner", gap);
    }
    for system in &systems {
        for gap in broken.remove(system).into_iter().flatten() {
            draft.from_gap("Architecture owner", gap);
        }
        if !ordered.contains_key(system) {
            draft.ask(
                "Architecture owner",
                system,
                "Resolve the cycle before proposing a restore order.",
            );
        }
        draft.system(system, &query);
    }
    let sourced_dependencies: BTreeSet<_> = draft
        .facts
        .iter()
        .filter_map(|fact| {
            (fact.field.starts_with("relationships / depends_on / ")
                || fact.field.starts_with("relationships / runs_on / "))
            .then(|| fact.value.as_str().map(|need| (fact.record.as_str(), need)))
            .flatten()
        })
        .collect();
    let sourced_order = graph
        .iter()
        .all(|(system, needs): (&Address, &BTreeSet<Address>)| {
            needs
                .iter()
                .all(|need| sourced_dependencies.contains(&(system.as_str(), need.as_str())))
        });
    let mut restore_order: Vec<_> = if order_is_known && sourced_order {
        ordered
            .into_iter()
            .map(|(system, level)| (level, system))
            .collect()
    } else {
        Vec::new()
    };
    restore_order.sort();
    let restore_order: Vec<_> = restore_order
        .into_iter()
        .map(|(_, system)| system.clone())
        .collect();
    draft.ask(
        "Service owner",
        &service,
        "Who may start this plan, and under which conditions?",
    );
    draft.ask(
        "Architecture owner",
        &service,
        "Confirm the proposed recovery scope and whether any systems or dependencies are missing.",
    );
    let markdown = draft.markdown(&service, &restore_order, &query.targets);
    Ok(RecoveryDraft {
        schema: "quoin.recovery-draft/v1",
        status: "draft",
        service,
        facts: draft.facts,
        restore_order,
        questions: draft.questions,
        markdown,
    })
}

impl Draft<'_> {
    fn ask(&mut self, role: &'static str, record: &Address, detail: impl Into<String>) {
        self.questions.push(Question {
            role: role.to_owned(),
            record: Some(record.as_str().to_owned()),
            detail: detail.into(),
            origin: None,
        });
    }

    fn from_gap(&mut self, role: &'static str, gap: Gap) {
        self.questions.push(Question {
            role: role.to_owned(),
            record: gap.record,
            detail: gap.detail,
            origin: None,
        });
    }

    #[implements("FR-305-AC-11")]
    fn fact(&mut self, address: &Address, record: &Record, field: &str, value: Value) {
        let source = self
            .ledgers
            .entry(address.clone())
            .or_insert_with(|| SourceLedger::read(self.corpus, address, record));
        let Ok((origin, origin_revision)) = source.origin(field) else {
            self.ask(
                "Record owner",
                address,
                format!("Identify one source for {field}."),
            );
            return;
        };
        self.facts.push(Fact {
            record: address.clone(),
            file: record.path.to_string_lossy().into_owned(),
            revision: record.revision.clone(),
            field: field.to_owned(),
            value,
            origin,
            origin_revision,
        });
    }

    fn fields(
        &mut self,
        address: &Address,
        record: &Record,
        fields: &[(&str, fn(&Value) -> bool)],
    ) {
        let repeated: BTreeSet<_> = self.corpus.repeated_keys(address).collect();
        for (field, valid) in fields {
            if let Some(value) = record.fields.get(*field).filter(|value| valid(value))
                && !repeated.contains("")
                && !repeated.contains(field)
            {
                self.fact(address, record, field, value.clone());
            } else {
                self.ask("Record owner", address, format!("Confirm {field}."));
            }
        }
    }

    fn links(&mut self, address: &Address, record: &Record, verbs: &[&str]) {
        if self
            .corpus
            .repeated_keys(address)
            .any(|key| key.is_empty() || key == "relationships")
        {
            return;
        }
        for (verb, written) in self.corpus.declared_links(address) {
            if !verbs.contains(&verb.as_str()) {
                continue;
            }
            if let Some(target) = self.link_target(address, &verb, &written) {
                self.fact(
                    address,
                    record,
                    &format!("relationships / {verb} / {written}"),
                    Value::String(target.as_str().to_owned()),
                );
            } else if !["depends_on", "runs_on"].contains(&verb.as_str()) {
                self.ask(
                    "Record owner",
                    address,
                    format!("{verb} names an unresolved record: {written}"),
                );
            }
        }
    }

    fn link_target(&self, source: &Address, verb: &str, written: &str) -> Option<Address> {
        let kinds: &[&str] = match verb {
            "depends_on" | "calls" | "contains" | "target_for" | "backs_up" => &[SYSTEM],
            "runs_on" => &[SYSTEM, "infrastructure_resource"],
            "owned_by_unit" => &super::OWNERS,
            "set_by" => &super::PEOPLE_AND_UNITS,
            "sits_in" => &["place", "location"],
            _ => return None,
        };
        self.corpus.resolve_link(source, written).filter(|target| {
            self.corpus
                .record(target)
                .and_then(Record::kind)
                .is_some_and(|kind| kinds.contains(&kind))
        })
    }

    fn system(&mut self, system: &Address, query: &Query<'_>) {
        let Some(record) = self.corpus.record(system) else {
            return;
        };
        self.intake_questions(system);
        self.fields(
            system,
            record,
            &[
                ("title", nonempty),
                ("asset_kind", nonempty),
                ("criticality", nonempty),
            ],
        );
        let has_layout = ["placement", "location"].iter().any(|field| {
            record.fields.get(*field).is_some_and(present)
                && !self
                    .corpus
                    .repeated_keys(system)
                    .any(|key| key.is_empty() || key == *field)
        });
        let infrastructure = query
            .links(system, "runs_on", &["infrastructure_resource"])
            .0;
        let sites = query.links(system, "sits_in", &["place", "location"]).0;
        for host in &infrastructure {
            self.ask(
                "Architecture owner",
                system,
                format!(
                    "Which governed recovery system represents hosting resource {}?",
                    host.as_str()
                ),
            );
        }
        if has_layout {
            let fields = [
                ("placement", present as fn(&Value) -> bool),
                ("location", present),
            ];
            let found: Vec<_> = fields
                .into_iter()
                .filter(|(field, valid)| record.fields.get(*field).is_some_and(valid))
                .collect();
            self.fields(system, record, &found);
        } else if infrastructure.is_empty()
            && sites.is_empty()
            && query
                .needs
                .get(system)
                .is_none_or(|needs| needs.runs_on.is_empty())
        {
            self.ask(
                "Architecture owner",
                system,
                "Where is this system deployed?",
            );
        }
        self.links(
            system,
            record,
            &[
                "owned_by_unit",
                "depends_on",
                "runs_on",
                "calls",
                "sits_in",
                "contains",
            ],
        );
        if query
            .needs
            .get(system)
            .is_none_or(|needs| needs.all().next().is_none())
        {
            self.ask(
                "Architecture owner",
                system,
                "Confirm whether this system has any dependencies.",
            );
        }
        if query
            .links(system, "owned_by_unit", &super::OWNERS)
            .0
            .is_empty()
        {
            self.ask("Service owner", system, "Which unit owns this system?");
        }
        for (index, verb) in [(&query.targets, "target_for"), (&query.backups, "backs_up")] {
            if let Some(records) = index.get(system) {
                for address in records {
                    self.related(address, verb);
                }
                if verb == "target_for" && records.len() > 1 {
                    self.ask(
                        "Service owner",
                        system,
                        "Which of the sourced recovery targets applies?",
                    );
                }
            } else {
                let (role, message) = if verb == "target_for" {
                    (
                        "Service owner",
                        "What are the recovery-time limit, data-loss limit and drill interval?",
                    )
                } else {
                    (
                        "Backup owner",
                        "Which backup covers this system, and when was it last checked?",
                    )
                };
                self.ask(role, system, message);
            }
        }
        self.ask("Recovery lead", system, "Who restores this system, who stands in for them, how long is the step expected to take, and how is it checked?");
    }

    fn related(&mut self, address: &Address, verb: &str) {
        let Some(record) = self.corpus.record(address) else {
            return;
        };
        self.intake_questions(address);
        if verb == "target_for" {
            self.fields(
                address,
                record,
                &[
                    ("max_downtime_minutes", whole),
                    ("max_data_loss_minutes", whole),
                    ("test_interval_days", positive),
                ],
            );
            self.links(address, record, &["target_for", "set_by"]);
            if !self
                .corpus
                .declared_links(address)
                .iter()
                .any(|(verb, written)| {
                    verb == "set_by" && self.link_target(address, verb, written).is_some()
                })
            {
                self.ask("Service owner", address, "Who set this target?");
            }
        } else {
            self.fields(
                address,
                record,
                &[
                    ("interval_minutes", positive),
                    ("retention_days", positive),
                    ("checked_on", date),
                    ("check_result", check_result),
                ],
            );
            self.links(address, record, &["backs_up"]);
            for section in ["Location", "Key", "Key Held At"] {
                let (value, repeated) = line(
                    self.corpus.source_text(address).unwrap_or_default(),
                    section,
                );
                if let Some(value) = value.filter(|_| !repeated) {
                    self.fact(
                        address,
                        record,
                        &format!("## {section}"),
                        Value::String(value),
                    );
                } else {
                    self.ask("Backup owner", address, format!("Confirm {section}."));
                }
            }
        }
    }

    #[implements("FR-305-AC-11")]
    fn intake_questions(&mut self, address: &Address) {
        let source = self.corpus.source_text(address).unwrap_or_default();
        let rows = table(
            source,
            "Recovery Intake Questions",
            &["Role", "Question", "Source"],
        );
        if rows.stray {
            self.ask(
                "Record owner",
                address,
                "Repair the Recovery Intake Questions table.",
            );
        }
        for cells in rows.rows.into_iter().flatten() {
            let [role, detail, origin] = cells.as_slice() else {
                continue;
            };
            if role.is_empty() || detail.is_empty() || origin.is_empty() {
                self.ask(
                    "Record owner",
                    address,
                    "Complete the role, question and source of the intake row.",
                );
                continue;
            }
            self.questions.push(Question {
                role: role.clone(),
                record: Some(address.as_str().to_owned()),
                detail: detail.clone(),
                origin: Some(origin.clone()),
            });
        }
    }

    fn markdown(
        &self,
        service: &Address,
        order: &[Address],
        targets: &BTreeMap<Address, Vec<Address>>,
    ) -> String {
        let mut out = String::from(
            "---\nid: RUN-RECOVERY-DRAFT\ntitle: Recovery plan draft\ntype: runbook\nobject: runbook\n",
        );
        let _ = writeln!(
            out,
            "plan_form: {}\nversion: \"draft-1\"",
            super::DRAFT_FORM
        );
        let sourced_targets: BTreeSet<&Address> = self
            .facts
            .iter()
            .filter(|fact| fact.field.starts_with("relationships / target_for / "))
            .map(|fact| &fact.record)
            .collect();
        let mut linked_targets = targets
            .values()
            .filter_map(|records| match records.as_slice() {
                [target] if sourced_targets.contains(target) => Some(target),
                _ => None,
            })
            .peekable();
        if linked_targets.peek().is_some() {
            out.push_str("relationships:\n");
        }
        for target in linked_targets {
            let _ = writeln!(
                out,
                "  - {{type: plans_for, target: \"{}\"}}",
                target.as_str()
            );
        }
        out.push_str("---\n\n# Recovery plan draft\n\nDraft for owner review. Approval and permission to execute are pending.\n\n");
        let _ = writeln!(out, "Service: [{0}]({0}).", service.as_str());
        out.push_str("\n## Operations\n\n### review_draft\n\nConfirm the sources, proposed order and open questions with the named roles.\n");
        out.push_str(
            "\n## Steps\n\n1. Review the draft with the service owner using `review_draft`.\n",
        );
        if !order.is_empty() {
            out.push_str("\n## Restore Order\n\n| Order | System |\n|---|---|\n");
            for (index, system) in order.iter().enumerate() {
                let _ = writeln!(out, "| {} | {} |", index + 1, system.as_str());
            }
        }
        out.push_str(
            "\n## Source Values\n\n| Record | Source field | Value | Source | Original input |\n|---|---|---|---|---|\n",
        );
        for fact in &self.facts {
            let value = fact
                .value
                .as_str()
                .map_or_else(|| fact.value.to_string(), str::to_owned);
            let origin = fact.origin.as_deref().unwrap_or("");
            let original = if let Some(revision) = &fact.origin_revision {
                format!(
                    "[inventory item](<{origin}>) at revision {}",
                    cell(revision)
                )
            } else {
                cell(origin)
            };
            let _ = writeln!(
                out,
                "| {} | {} | {} | [source]({}) in {} | {} |",
                cell(fact.record.as_str()),
                cell(&fact.field),
                cell(&value),
                fact.record.as_str(),
                cell(&fact.file),
                original
            );
        }
        out.push_str(
            "\n## Open Questions\n\n| Role | Record | Question | Source |\n|---|---|---|---|\n",
        );
        for question in &self.questions {
            let _ = writeln!(
                out,
                "| {} | {} | {} | {} |",
                cell(&question.role),
                cell(question.record.as_deref().unwrap_or("")),
                cell(&question.detail),
                cell(question.origin.as_deref().unwrap_or(""))
            );
        }
        out
    }
}

fn nonempty(value: &Value) -> bool {
    value.as_str().is_some_and(|text| !text.trim().is_empty())
}

fn present(value: &Value) -> bool {
    nonempty(value)
        || value.as_object().is_some_and(|fields| !fields.is_empty())
        || value.as_array().is_some_and(|list| !list.is_empty())
}

fn whole(value: &Value) -> bool {
    value.as_u64().is_some()
}

fn positive(value: &Value) -> bool {
    value.as_u64().is_some_and(|num| num > 0)
}

fn date(value: &Value) -> bool {
    value
        .as_str()
        .is_some_and(|text| text.len() == 10 && instant(text).is_some())
}

fn check_result(value: &Value) -> bool {
    matches!(value.as_str(), Some("passed" | "failed"))
}

fn cell(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('|', "&#124;")
        .replace(['\r', '\n'], " ")
        .replace('[', "&#91;")
        .replace(']', "&#93;")
        .replace('`', "&#96;")
}
