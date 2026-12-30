// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Which clauses a signed recovery drill can be shown for (FR-306). It decides
//! what counts as evidence and never whether a clause is met.

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;
use quoin_quire::paths::{Address, Corpus};
use serde::Serialize;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use super::read::{amount, instant, table, text};
use super::signature::{Signer, verify};
use super::{Gap, Query, RecoveryError, SYSTEM, find, gap, prepare};

/// The evidence kind that a clause asks for.
pub const DRILL_KIND: &str = "recovery-drill";

/// The answer of a drill evidence query.
#[derive(Debug, Clone, Serialize)]
pub struct EvidenceReport {
    /// Version of this form.
    pub schema: &'static str,
    /// The system asked about.
    pub system: Address,
    /// The time of the question.
    pub as_of: String,
    /// The one drill that counts, if one does.
    pub counted: Option<Counted>,
    /// Every drill of the repositories, and why it counts or not.
    pub drills: Vec<DrillEvidence>,
    /// Every clause that asks for a drill. A person decides whether it is met.
    pub clauses: Vec<ClauseEvidence>,
    /// What is wrong that no single drill owns.
    pub gaps: Vec<Gap>,
}

/// The drill that counts for the system.
#[derive(Debug, Clone, Serialize)]
pub struct Counted {
    /// Its address.
    pub record: Address,
    /// Who signed it, as the signers file names the key.
    pub signed_by: String,
    /// `exercise`, or `imported` for a client's own restore result.
    pub record_source: Option<String>,
    /// End, as written.
    pub ended: String,
    /// The end of its validity, as written.
    pub valid_until: Option<String>,
    /// The parts of the record that it shows.
    pub parts: BTreeSet<String>,
    /// The records that the answer reads beside the drill. No signature covers
    /// them.
    pub unsigned_records: BTreeSet<Address>,
}

/// One drill and why it counts or not.
#[derive(Debug, Clone, Serialize)]
pub struct DrillEvidence {
    /// Its address.
    pub record: Address,
    /// The system that it names, if it names exactly one.
    pub system: Option<Address>,
    /// `exercise` or `imported`.
    pub record_source: Option<String>,
    /// `passed` or `failed`.
    pub result: Option<String>,
    /// End, as written.
    pub ended: Option<String>,
    /// Who signed it, when the signature holds.
    pub signed_by: Option<String>,
    /// Whether it counts as evidence for the system asked about.
    pub counts: bool,
    /// Why it does not count.
    pub reasons: Vec<Gap>,
}

/// One clause that asks for a drill.
#[derive(Debug, Clone, Serialize)]
pub struct ClauseEvidence {
    /// `authority/id@version` of the clause set.
    pub clause_set: String,
    /// The clause's id.
    pub clause: String,
    /// The expected output that the drill is evidence for.
    pub output: String,
    /// The parts of the record that the clause needs.
    pub needs: Vec<String>,
    /// The drill that counts, when it shows any of those parts.
    pub record: Option<Address>,
    /// The needed parts that no counted record shows.
    pub missing: Vec<String>,
    /// Always `for_a_person`: the tool never says that a clause is met.
    pub decision: &'static str,
}

/// Why the records as a whole can hide a later drill.
fn hides_a_drill(gaps: &BTreeSet<Gap>, drills: &BTreeSet<Address>) -> Vec<String> {
    gaps.iter()
        .filter(|found| {
            let of_a_drill = found
                .record
                .as_deref()
                .is_some_and(|record| drills.iter().any(|drill| drill.as_str() == record));
            matches!(found.code, "unread_file" | "duplicate_id")
                || (of_a_drill
                    && matches!(
                        found.code,
                        "unlinked_record" | "repeated_key" | "unread_content" | "unreadable_link"
                    ))
        })
        .map(|found| {
            format!(
                "{} {}",
                found.code,
                found.record.as_deref().unwrap_or_default()
            )
        })
        .collect()
}

/// The records that look like a drill and are not read as one: their type or
/// object is written like `recovery_drill`, or they name the system with
/// `drills`. Each can be a later drill.
#[implements("FR-306-AC-5")]
fn unread_as_drills(corpus: &Corpus, requested: &Address) -> Vec<String> {
    corpus
        .records()
        .filter(|(address, record)| {
            record.kind() != Some("recovery_drill")
                && (["type", "object"].iter().any(|key| {
                    text(&record.fields, key).is_some_and(|written| {
                        written
                            .replace('-', "_")
                            .eq_ignore_ascii_case("recovery_drill")
                    })
                }) || corpus.declared_links(address).iter().any(|(verb, target)| {
                    verb == "drills"
                        && corpus.resolve_link(address, target).as_ref() == Some(requested)
                }))
        })
        .map(|(address, _)| format!("unread_drill {}", address.as_str()))
        .collect()
}

/// A drill of the system asked about, as far as it was judged.
struct Judged {
    entry: DrillEvidence,
    ended: Option<OffsetDateTime>,
    valid_until: Option<String>,
    reasons: BTreeSet<Gap>,
}

/// The latest drill of the system that has run is the only one that can count:
/// an older pass does not outlive a later failure.
#[implements("FR-306-AC-5")]
fn only_the_latest(
    judged: &mut [Judged],
    requested: &Address,
    now: OffsetDateTime,
    hidden: &[String],
) {
    let ran = |found: &Judged| {
        (found.entry.system.as_ref() == Some(requested))
            .then_some(found.ended)
            .flatten()
            .filter(|ended| *ended <= now)
    };
    let latest = judged.iter().filter_map(ran).max();
    let at_latest = judged
        .iter()
        .filter(|found| ran(found).is_some() && ran(found) == latest)
        .count();
    let undated = judged
        .iter()
        .any(|found| found.entry.system.as_ref() == Some(requested) && found.ended.is_none());
    for found in judged {
        if found.entry.system.as_ref() != Some(requested) {
            continue;
        }
        let address = found.entry.record.clone();
        let mut add = |code, detail: String| {
            found.reasons.insert(gap(code, Some(&address), detail));
        };
        if ran_before(found.ended, latest) {
            add(
                "superseded",
                "a later drill of this system has run".to_owned(),
            );
        } else if at_latest > 1 && found.ended == latest {
            add(
                "tied_drills",
                "more than one drill ended at the same time".to_owned(),
            );
        }
        if undated && found.ended.is_some() {
            add(
                "later_drill_unknown",
                "a drill of this system has no readable end, and it can be the later one"
                    .to_owned(),
            );
        }
        if !hidden.is_empty() {
            add(
                "records_hidden",
                format!("a later drill can be hidden: {}", hidden.join("; ")),
            );
        }
    }
}

/// Say which drill of `system` counts as evidence at `as_of`, signed by one of
/// `signers`, and which clauses it can be shown for.
///
/// # Errors
/// As [`super::recover`].
#[implements("FR-306-AC-1", "FR-306-AC-7")]
pub fn drill_evidence(
    corpus: &Corpus,
    system: &str,
    as_of: &str,
    signers: &[Signer],
) -> Result<EvidenceReport, RecoveryError> {
    let now = instant(as_of).ok_or_else(|| RecoveryError::InvalidTime(as_of.to_owned()))?;
    let requested = find(corpus, system, SYSTEM)?;
    let mut gaps = BTreeSet::new();
    let (query, _) = prepare(corpus, now, &mut gaps);

    let system_of: BTreeMap<&Address, &Address> = query
        .drills
        .iter()
        .flat_map(|(system, drills)| drills.iter().map(move |drill| (drill, system)))
        .collect();
    let all: BTreeSet<Address> = corpus
        .of_kind("recovery_drill")
        .map(|(address, _)| address.clone())
        .collect();
    let mut hidden = hides_a_drill(&gaps, &all);
    hidden.extend(unread_as_drills(corpus, &requested));

    let mut judged: Vec<Judged> = all
        .iter()
        .filter_map(|address| {
            query.judge(
                address,
                system_of.get(address).copied(),
                &requested,
                signers,
                &gaps,
            )
        })
        .collect();

    only_the_latest(&mut judged, &requested, now, &hidden);

    let counted = judged.iter_mut().find_map(|found| {
        let counts = found.entry.system.as_ref() == Some(&requested) && found.reasons.is_empty();
        found.entry.counts = counts;
        counts.then(|| Counted {
            record: found.entry.record.clone(),
            signed_by: found.entry.signed_by.clone().unwrap_or_default(),
            record_source: found.entry.record_source.clone(),
            ended: found.entry.ended.clone().unwrap_or_default(),
            valid_until: found.valid_until.clone(),
            parts: query.parts(&found.entry.record, &requested),
            unsigned_records: query.unsigned_records(&found.entry.record, &requested),
        })
    });
    if counted.is_none()
        && !judged
            .iter()
            .any(|d| d.entry.system.as_ref() == Some(&requested))
    {
        gaps.insert(gap(
            "no_drill",
            Some(&requested),
            "no recovery_drill names this system",
        ));
    }

    let clauses = clause_evidence(corpus, counted.as_ref(), &mut gaps);
    let drills = judged
        .into_iter()
        .map(|found| DrillEvidence {
            reasons: found.reasons.into_iter().collect(),
            ..found.entry
        })
        .collect();
    Ok(EvidenceReport {
        schema: "quoin.recovery-evidence/v1",
        system: requested,
        as_of: now.format(&Rfc3339).unwrap_or_else(|_| as_of.to_owned()),
        counted,
        drills,
        clauses,
        gaps: gaps.into_iter().collect(),
    })
}

fn ran_before(ended: Option<OffsetDateTime>, latest: Option<OffsetDateTime>) -> bool {
    matches!((ended, latest), (Some(ended), Some(latest)) if ended < latest)
}

#[implements("FR-306-AC-6", "FR-306-AC-8")]
fn clause_evidence(
    corpus: &Corpus,
    counted: Option<&Counted>,
    gaps: &mut BTreeSet<Gap>,
) -> Vec<ClauseEvidence> {
    let clauses: Vec<_> = corpus
        .clause_needs(DRILL_KIND)
        .map(|need| {
            let shown = |part: &&String| counted.is_some_and(|c| c.parts.contains(*part));
            ClauseEvidence {
                clause_set: need.clause_set.clone(),
                clause: need.clause.clone(),
                output: need.output.clone(),
                needs: need.facts.clone(),
                record: counted
                    .filter(|_| need.facts.iter().any(|part| shown(&part)))
                    .map(|c| c.record.clone()),
                missing: need
                    .facts
                    .iter()
                    .filter(|part| !shown(part))
                    .cloned()
                    .collect(),
                decision: "for_a_person",
            }
        })
        .collect();
    if clauses.is_empty() {
        gaps.insert(Gap {
            code: "no_clause_needs_a_drill",
            record: None,
            detail: format!("no loaded clause set asks for `{DRILL_KIND}` evidence"),
        });
    }
    clauses
}

impl Query<'_> {
    /// Everything that speaks against one drill, its signature included.
    #[implements("FR-306-AC-2", "FR-306-AC-5")]
    fn judge(
        &self,
        address: &Address,
        system: Option<&Address>,
        requested: &Address,
        signers: &[Signer],
        corpus_gaps: &BTreeSet<Gap>,
    ) -> Option<Judged> {
        let record = self.corpus.record(address)?;
        let written = text(&record.fields, "ended");
        let ended = written.as_deref().and_then(instant);
        let mut entry = DrillEvidence {
            record: address.clone(),
            system: system.cloned(),
            record_source: text(&record.fields, "record_source"),
            result: text(&record.fields, "result"),
            ended: written,
            signed_by: None,
            counts: false,
            reasons: Vec::new(),
        };
        let mut reasons = BTreeSet::new();
        let mut valid_until = None;
        match system {
            Some(system) => {
                let source = self.corpus.source_text(address).unwrap_or_default();
                match verify(source, system.as_str(), signers) {
                    Ok(signer) => entry.signed_by = Some(signer),
                    Err((code, detail)) => {
                        reasons.insert(gap(code, Some(address), detail));
                    }
                }
            }
            None => {
                reasons.insert(gap(
                    "unlinked_record",
                    Some(address),
                    "it does not name exactly one system with drills",
                ));
            }
        }
        if system.is_some_and(|system| system != requested) {
            reasons.insert(gap(
                "drill_of_another_system",
                Some(address),
                "it is a drill of another system",
            ));
        }
        if system == Some(requested) {
            reasons.extend(
                corpus_gaps
                    .iter()
                    .filter(|found| found.record.as_deref() == Some(address.as_str()))
                    .cloned(),
            );
            match ended {
                Some(ended) if ended <= self.now => {
                    let (drill, _) = self.drill(requested, address, ended, &mut reasons);
                    reasons.retain(|found| found.code != "no_drill_in_effect");
                    if let Some(drill) = drill {
                        if !drill.in_effect && reasons.is_empty() {
                            reasons.insert(gap(
                                "drill_not_in_effect",
                                Some(address),
                                "its validity_interval has not started",
                            ));
                        }
                        valid_until = drill.valid_until;
                    }
                }
                Some(_) => {
                    reasons.insert(gap(
                        "drill_in_future",
                        Some(address),
                        "it ends after the time of the question",
                    ));
                }
                None => {
                    reasons.insert(gap(
                        "unreadable_value",
                        Some(address),
                        "`ended` is missing or cannot be read",
                    ));
                }
            }
        }
        Some(Judged {
            entry,
            ended,
            valid_until,
            reasons,
        })
    }

    /// The parts that a counted drill shows: what its type places, less what the
    /// records that it links to do not bear out.
    #[implements("FR-306-AC-6")]
    fn parts(&self, drill: &Address, system: &Address) -> BTreeSet<String> {
        let mut parts = self
            .corpus
            .shown_facts(drill, DRILL_KIND)
            .cloned()
            .unwrap_or_default();
        if !self.backup_was_checked(drill) {
            parts.remove("backup_check");
        }
        let mut found = BTreeSet::new();
        let (runbook, _) = self.drill_links(system, drill, &mut found);
        for order in &self.restore_orders {
            if Some(&order.runbook) == runbook.as_ref() {
                self.order_gaps(system, order, &mut found);
            }
        }
        if runbook.is_none() || !found.is_empty() {
            parts.remove("plan");
        }
        let lessons = table(
            self.corpus.source_text(drill).unwrap_or_default(),
            "Corrective Actions",
            &["Action"],
        );
        if lessons.stray
            || !lessons.rows.is_some_and(|rows| {
                rows.iter()
                    .any(|cells| cells.first().is_some_and(|cell| !cell.is_empty()))
            })
        {
            parts.remove("lessons");
        }
        parts
    }

    /// The records that the drill links to, and the system with all it needs:
    /// what the answer about a counted drill reads and nobody signed.
    #[implements("FR-306-AC-6")]
    fn unsigned_records(&self, drill: &Address, system: &Address) -> BTreeSet<Address> {
        let mut read: BTreeSet<Address> = self
            .corpus
            .declared_links(drill)
            .iter()
            .filter_map(|(_, target)| self.corpus.resolve_link(drill, target))
            .collect();
        let mut pending = vec![system.clone()];
        let mut seen = BTreeSet::new();
        while let Some(next) = pending.pop() {
            if seen.insert(next.clone())
                && let Some(needs) = self.needs.get(&next)
            {
                pending.extend(needs.all().cloned());
            }
        }
        read.extend(seen);
        read
    }

    /// Whether the backup that the drill restored from passed a check by the day
    /// the drill started, and not longer before it than copies are kept.
    fn backup_was_checked(&self, drill: &Address) -> bool {
        let Some(backup) = self.one(drill, "restores_from", "backup", &mut BTreeSet::new()) else {
            return false;
        };
        let Some(record) = self.corpus.record(&backup) else {
            return false;
        };
        let started = self
            .corpus
            .record(drill)
            .and_then(|drill| text(&drill.fields, "started"))
            .as_deref()
            .and_then(instant)
            .map(OffsetDateTime::date);
        let (Some(started), Some(kept)) = (started, amount(&record.fields, "retention_days"))
        else {
            return false;
        };
        text(&record.fields, "check_result").as_deref() == Some("passed")
            && text(&record.fields, "checked_on")
                .filter(|written| written.len() == 10)
                .as_deref()
                .and_then(instant)
                .is_some_and(|checked| {
                    u64::try_from((started - checked.date()).whole_days())
                        .is_ok_and(|age| age <= kept)
                })
            && self.corpus.repeated_keys(&backup).next().is_none()
    }
}
