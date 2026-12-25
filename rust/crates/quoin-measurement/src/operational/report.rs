// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! The operational report: a pure projection, and its markdown rendering.
//!
//! The projection makes a claim only from a record whose raw evidence
//! [`crate::operational::integrity`] confirmed, and which no other record of the
//! same control replaces or contradicts. Every claim is a dated observation: the
//! report has no evaluation time, so it cannot say what is so now.
//!
//! A port of `src/measurement/operational-report.ts`. The ordering note in
//! [`crate::intervention::report`] applies here unchanged — same comparator,
//! same UTF-16-versus-UTF-8 divergence, recorded once in `DIVERGENCE.md`.

use ix_trace_rs::implements;
use serde::{Deserialize, Serialize};

use crate::common::identity::{RecordId, WireInstant};
use crate::common::recorded_evidence::RecordedEvidenceReference;
use crate::operational::integrity::CheckedOperationalRecord;
use crate::operational::observation::{
    Observations, Standing, affirms, control, doubt, happened_at, state,
};
use crate::operational::record::{
    CapabilityStatus, OperationalBase, OperationalControlKind, OperationalEvidenceRecord,
    OperationalRecordShape,
};

/// One record, projected for reporting. `operational-report.ts:3-15`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OperationalReportEntry {
    /// The record's identity.
    pub record_id: RecordId,
    /// When the evidence was observed.
    pub observed_at: WireInstant,
    /// Which shape the record is.
    pub record_shape: OperationalRecordShape,
    /// The kind of control.
    pub control_kind: OperationalControlKind,
    /// What the record claims.
    pub claims: Vec<String>,
    /// What the claim rests on, other than the retained files.
    pub evidence: Vec<String>,
    /// What argues against it.
    pub counterevidence: Vec<String>,
    /// What is unsettled — the record's own gaps, plus any the projection adds.
    pub gaps: Vec<String>,
    /// Who owns the record.
    pub owner: String,
    /// What the record asks for next.
    pub actions: Vec<String>,
    /// The retained files, ordered by path.
    pub raw_evidence: Vec<RecordedEvidenceReference>,
}

/// The entries, and what the summary of a report has to say about them.
pub(crate) struct OperationalProjection {
    /// One entry for each record.
    pub(crate) entries: Vec<OperationalReportEntry>,
    /// One attention item for each current record whose entry has
    /// counterevidence or a gap. Those with counterevidence come first.
    pub(crate) attention: Vec<String>,
}

/// Projects records into report entries.
///
/// `buildOperationalReport` (`operational-report.ts:17-85`).
///
/// A record whose raw evidence is not confirmed makes no claim, and its gaps
/// say why (FR-060-AC-13, FR-060-AC-14). The same holds for a record that a later
/// one of the same control contradicts (FR-060-AC-20).
///
/// The projection is a three-way verdict per record: a claim, a gap, or
/// counterevidence.
#[implements("FR-252-AC-4")]
#[must_use]
pub fn build_operational_report(
    records: &[CheckedOperationalRecord],
) -> Vec<OperationalReportEntry> {
    project_operational_records(records).entries
}

/// [`build_operational_report`], with the attention items for the summary.
///
/// The items are made here and not from the entries, because an entry does not
/// say whether a newer record of the same control exists.
#[implements("FR-060-AC-29")]
pub(crate) fn project_operational_records(
    records: &[CheckedOperationalRecord],
) -> OperationalProjection {
    let mut ordered: Vec<&CheckedOperationalRecord> = records.iter().collect();
    ordered.sort_by(|left, right| {
        let (left, right) = (left.record().base(), right.record().base());
        left.observed_at
            .as_str()
            .cmp(right.observed_at.as_str())
            .then_with(|| left.record_id.as_str().cmp(right.record_id.as_str()))
    });
    let observations = Observations::of(&ordered);
    let mut entries = Vec::with_capacity(ordered.len());
    let mut attention = Vec::new();
    let mut gaps_only = Vec::new();
    for checked in ordered {
        let entry = entry_for(checked, &observations);
        if observations.is_current(checked.record()) {
            if !entry.counterevidence.is_empty() {
                attention.push(attention_item(checked.record(), &entry));
            } else if !entry.gaps.is_empty() {
                gaps_only.push(attention_item(checked.record(), &entry));
            }
        }
        entries.push(entry);
    }
    attention.append(&mut gaps_only);
    OperationalProjection { entries, attention }
}

/// The line of the summary about one entry.
fn attention_item(record: &OperationalEvidenceRecord, entry: &OperationalReportEntry) -> String {
    let counterevidence = match entry.counterevidence.len() {
        1 => "1 item".to_owned(),
        count => format!("{count} items"),
    };
    let gaps = match entry.gaps.len() {
        1 => "1 gap".to_owned(),
        count => format!("{count} gaps"),
    };
    single_line_text(&format!(
        "{} {}: record {} has {counterevidence} of counterevidence and {gaps}; see \
         \"Operational evidence\".",
        control_of(record),
        place_of(record),
        entry.record_id
    ))
}

/// One record's entry.
#[implements(
    "FR-060-AC-12",
    "FR-060-AC-13",
    "FR-060-AC-14",
    "FR-060-AC-15",
    "FR-060-AC-16",
    "FR-060-AC-18",
    "FR-060-AC-24"
)]
fn entry_for(
    checked: &CheckedOperationalRecord,
    observations: &Observations<'_>,
) -> OperationalReportEntry {
    let record = checked.record();
    let base = record.base();
    let mut claims: Vec<String> = Vec::new();
    let mut evidence: Vec<String> = Vec::new();
    let mut counterevidence: Vec<String> = Vec::new();
    let mut gaps = base.gaps.clone();

    if let Some(reason) = doubt(record) {
        gaps.push(single_line_text(&format!(
            "record {} makes no claim: {reason}",
            base.record_id
        )));
    } else if affirms(record) {
        let (claim, support) = claim_of(record);
        match observations.standing(checked) {
            Standing::Claims => {
                claims.push(single_line_text(&claim));
                evidence.push(support);
                let near = observations.near_spellings(record);
                gaps.extend(near.iter().map(|line| single_line_text(line)));
            }
            Standing::History(newer) => {
                evidence.push(single_line_text(&format!("history: {claim}; {newer}")));
            }
            Standing::Stopped(reason) => gaps.push(single_line_text(&format!(
                "record {} makes no claim that {claim}: {reason}",
                base.record_id
            ))),
        }
    }
    if !affirms(record) {
        let (line, unsettled) = other_state(record);
        let line = single_line_text(&line);
        if unsettled {
            gaps.push(line);
        } else {
            counterevidence.push(line);
        }
    }

    gaps.extend(checked.raw_evidence_gaps().iter().cloned());

    evidence.extend(origin_lines(base));

    let mut raw_evidence = base.raw_evidence.clone();
    raw_evidence.sort_by(|left, right| left.path.as_str().cmp(right.path.as_str()));

    OperationalReportEntry {
        record_id: base.record_id.clone(),
        observed_at: base.observed_at.clone(),
        record_shape: record.record_shape(),
        control_kind: base.control_kind,
        claims,
        evidence,
        counterevidence,
        gaps,
        owner: base.owner.clone(),
        actions: base.actions.clone(),
        raw_evidence,
    }
}

/// Where a version-2 or version-3 record's evidence was pulled from and what it
/// supports.
/// These are evidence lines; neither is a claim that a control works (FR-252).
fn origin_lines(base: &OperationalBase) -> Vec<String> {
    let mut lines = Vec::new();
    if let Some(source) = &base.source {
        let revision = source
            .item_revision
            .as_deref()
            .map_or_else(String::new, |revision| {
                format!(" revision {}", single_line_text(revision))
            });
        let digest = source
            .digest
            .as_ref()
            .map_or_else(String::new, |digest| {
                format!("; {} {}", digest.algorithm, digest.value)
            });
        lines.push(format!(
            "pulled from {} item {}{revision} at {}{digest}",
            single_line_text(&source.system),
            single_line_text(&source.item_id),
            source.pulled_at,
        ));
        if let Some(coverage) = source.coverage {
            lines.push(format!("reading coverage {coverage}"));
        }
        if let Some(approval) = &source.approval {
            let effective = approval
                .effective_on
                .as_deref()
                .map_or_else(String::new, |day| {
                    format!(", effective on {}", single_line_text(day))
                });
            lines.push(format!(
                "source approval {} (stated as {}){effective}",
                approval.state,
                single_line_text(&approval.stated_value)
            ));
        }
    }
    if let Some(supports) = &base.supports {
        let ids: Vec<&str> = supports.iter().map(RecordId::as_str).collect();
        lines.push(format!("supports {}", ids.join(", ")));
    }
    lines
}

/// The claim of a record that [`affirms`] its control, and the evidence line
/// that supports it.
fn claim_of(record: &OperationalEvidenceRecord) -> (String, String) {
    let subject = control_of(record);
    let when = when_and_where(record);
    match record {
        OperationalEvidenceRecord::StandingCapability(record) => (
            format!("{subject} was observed available {when}"),
            format!(
                "surface {}; coverage {}",
                record.capability.surface, record.capability.coverage
            ),
        ),
        OperationalEvidenceRecord::Exercise(record) => (
            format!("{subject} was exercised successfully {when}"),
            format!(
                "{} exercise completed {}; clock {}",
                record.exercise.mode,
                record.exercise.completed_at,
                record.exercise.clock.status_str()
            ),
        ),
    }
}

/// What a record says that does not affirm its control, and whether that is
/// unsettled: a gap, and not counterevidence.
///
/// `unavailable` and `not_applicable` both read as counterevidence, as in
/// `operational-report.ts:45-48`, and both name the status they carry.
fn other_state(record: &OperationalEvidenceRecord) -> (String, bool) {
    let subject = control_of(record);
    let when = when_and_where(record);
    match record {
        OperationalEvidenceRecord::StandingCapability(capability) => {
            match capability.capability.status {
                CapabilityStatus::Unknown => {
                    (format!("the state of {subject} was unknown {when}"), true)
                }
                status @ (CapabilityStatus::Available
                | CapabilityStatus::Unavailable
                | CapabilityStatus::NotApplicable) => {
                    (format!("{subject} was observed {status} {when}"), false)
                }
            }
        }
        OperationalEvidenceRecord::Exercise(exercise) => (
            format!("{subject} was exercised {when}: {}", state(record)),
            exercise.exercise.clock.status_str() == "open",
        ),
    }
}

/// The control as every line of the report names it.
fn control_of(record: &OperationalEvidenceRecord) -> String {
    format!("{} control {}", record.base().control_kind, control(record))
}

/// The time, the subject, the service and the environment of a record. No line
/// about the state of a control goes without them (FR-060).
fn when_and_where(record: &OperationalEvidenceRecord) -> String {
    format!("at {} {}", happened_at(record), place_of(record))
}

fn place_of(record: &OperationalEvidenceRecord) -> String {
    let base = record.base();
    format!(
        "for subject {} (service {}, environment {})",
        base.subject.id, base.scope.service, base.scope.environment
    )
}

/// Render control characters in producer-authored text as visible escapes so a
/// value cannot split its line of the report (FR-252-AC-4).
#[implements("FR-252-AC-4")]
pub(super) fn single_line_text(value: &str) -> String {
    let mut rendered = String::with_capacity(value.len());
    for character in value.chars() {
        if character.is_control() || matches!(character, '\u{2028}' | '\u{2029}') {
            rendered.extend(character.escape_default());
        } else {
            rendered.push(character);
        }
    }
    rendered
}

/// Renders report entries as markdown.
///
/// `renderOperationalReport` (`operational-report.ts:87-127`). Byte-identical,
/// including the retained files being appended to the evidence section rather
/// than given one of their own, and `#### Actions` carrying no placeholder when
/// the list is empty.
#[must_use]
pub fn render_operational_report(entries: &[OperationalReportEntry]) -> String {
    if entries.is_empty() {
        return String::new();
    }
    let mut lines: Vec<String> = vec!["## Operational evidence".to_owned(), String::new()];
    for entry in entries {
        lines.push(format!("### {}", entry.record_id));
        lines.push(String::new());

        let rendered_evidence: Vec<String> = entry
            .evidence
            .iter()
            .cloned()
            .chain(entry.raw_evidence.iter().map(|raw| raw.path.to_string()))
            .collect();
        let sections: [(&str, &[String], &str); 4] = [
            ("Claims", &entry.claims, "No affirmative claim."),
            ("Evidence", &rendered_evidence, "No affirmative evidence."),
            (
                "Counterevidence",
                &entry.counterevidence,
                "No declared counterevidence.",
            ),
            ("Gaps", &entry.gaps, "No declared gaps."),
        ];
        for (heading, values, empty) in sections {
            lines.push(format!("#### {heading}"));
            lines.push(String::new());
            if values.is_empty() {
                lines.push(empty.to_owned());
            } else {
                lines.extend(values.iter().map(|item| format!("- {item}")));
            }
            lines.push(String::new());
        }

        lines.push("#### Owner".to_owned());
        lines.push(String::new());
        lines.push(entry.owner.clone());
        lines.push(String::new());
        lines.push("#### Actions".to_owned());
        lines.push(String::new());
        lines.extend(entry.actions.iter().map(|item| format!("- {item}")));
        lines.push(String::new());
    }
    lines.join("\n")
}
