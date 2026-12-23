// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! Whether a record still makes its claim beside the other records.
//!
//! A record tells what was observed at one time. The report once projected each
//! record alone, so a claim outlived a later record of the same control that
//! said the control had stopped. Here the records of one control in one place
//! are compared before one of them makes a claim (FR-060).

use std::collections::BTreeMap;

use ix_trace_rs::implements;

use crate::common::identity::{ControlId, WireInstant};
use crate::date_time::Rfc3339DateTime;
use crate::operational::integrity::CheckedOperationalRecord;
use crate::operational::record::{
    CapabilityStatus, ExerciseOutcome, OperationalEvidenceRecord, OperationalRecordShape,
};

/// The control id, service, environment and subject id of a record. Records
/// decide about the claims of each other only when all four are the same.
type Place<'a> = [&'a str; 4];

/// Every record with a readable subject and time, by its place.
pub(super) struct Observations<'a>(BTreeMap<Place<'a>, Vec<Observation<'a>>>);

/// One record and the instant of its `observed_at`, in epoch milliseconds.
#[derive(Clone, Copy)]
struct Observation<'a> {
    at: i64,
    checked: &'a CheckedOperationalRecord,
}

/// What the other records leave of the claim of one record.
pub(super) enum Standing {
    /// The record makes its claim.
    Claims,
    /// A newer record makes the claim. The text names that record.
    History(String),
    /// Nothing supports the claim now. The text gives the reason.
    Stopped(String),
}

impl<'a> Observations<'a> {
    /// Index `records` by place, in the order given.
    pub(super) fn of(records: &[&'a CheckedOperationalRecord]) -> Self {
        let mut places: BTreeMap<Place<'a>, Vec<Observation<'a>>> = BTreeMap::new();
        for &checked in records {
            let record = checked.record();
            if unreadable(record).is_some() {
                continue;
            }
            if let Some(at) = instant(&record.base().observed_at) {
                places
                    .entry(place(record))
                    .or_default()
                    .push(Observation { at, checked });
            }
        }
        Self(places)
    }

    /// Whether `checked`, which would make a claim, may make it.
    #[implements(
        "FR-060-AC-19",
        "FR-060-AC-20",
        "FR-060-AC-21",
        "FR-060-AC-22",
        "FR-060-AC-23",
        "FR-060-AC-25"
    )]
    pub(super) fn standing(&self, checked: &CheckedOperationalRecord) -> Standing {
        let record = checked.record();
        if !checked.raw_evidence_confirmed() {
            return Standing::Stopped("its raw evidence is not confirmed".to_owned());
        }
        let peers = self
            .0
            .get(&place(record))
            .map(Vec::as_slice)
            .unwrap_or_default();
        let Some(own) = peers
            .iter()
            .find(|peer| std::ptr::eq(peer.checked, checked))
        else {
            return Standing::Claims;
        };

        let newest = newest_of(peers, record.record_shape());
        // An exercise needs its control, but not the other way round: a failed
        // exercise does not show that the control is not there.
        let capabilities = match record {
            OperationalEvidenceRecord::StandingCapability(_) => Vec::new(),
            OperationalEvidenceRecord::Exercise(_) => {
                newest_of(peers, OperationalRecordShape::StandingCapability)
            }
        };
        let against = newest
            .iter()
            .chain(&capabilities)
            .find(|peer| peer.at >= own.at && !affirms(peer.checked.record()));
        if let Some(against) = against {
            let record = against.checked.record();
            return Standing::Stopped(format!("{}, states {}", named(record), state(record)));
        }

        let Some(first) = newest.first().filter(|peer| peer.at > own.at) else {
            return Standing::Claims;
        };
        let confirmed = newest
            .iter()
            .find(|peer| peer.checked.raw_evidence_confirmed());
        match confirmed {
            Some(newer) => {
                Standing::History(format!("{}, is newer", named(newer.checked.record())))
            }
            None => {
                let record = first.checked.record();
                Standing::Stopped(format!(
                    "{}, states {}, and its raw evidence is not confirmed",
                    named(record),
                    state(record)
                ))
            }
        }
    }
}

/// The records of `shape` with the newest time among `peers`.
fn newest_of<'a>(peers: &[Observation<'a>], shape: OperationalRecordShape) -> Vec<Observation<'a>> {
    let of_shape = || {
        peers
            .iter()
            .filter(|peer| peer.checked.record().record_shape() == shape)
    };
    let newest = of_shape().map(|peer| peer.at).max();
    of_shape()
        .filter(|peer| Some(peer.at) == newest)
        .copied()
        .collect()
}

/// Whether the record states what a claim says: the control was available, or
/// the exercise succeeded within its clock.
pub(super) fn affirms(record: &OperationalEvidenceRecord) -> bool {
    match record {
        OperationalEvidenceRecord::StandingCapability(record) => {
            record.capability.status == CapabilityStatus::Available
        }
        OperationalEvidenceRecord::Exercise(record) => {
            let clock = &record.exercise.clock;
            record.exercise.outcome == ExerciseOutcome::Succeeded
                && (clock.is_not_applicable() || clock.status_str() == "met")
        }
    }
}

/// The state that the record gives, in the spelling of the record.
pub(super) fn state(record: &OperationalEvidenceRecord) -> String {
    match record {
        OperationalEvidenceRecord::StandingCapability(record) => {
            record.capability.status.to_string()
        }
        OperationalEvidenceRecord::Exercise(record) => format!(
            "outcome {}; clock {}",
            record.exercise.outcome,
            record.exercise.clock.status_str()
        ),
    }
}

/// The control that the record is about.
pub(super) fn control(record: &OperationalEvidenceRecord) -> &ControlId {
    match record {
        OperationalEvidenceRecord::StandingCapability(record) => &record.capability.control_id,
        OperationalEvidenceRecord::Exercise(record) => &record.exercise.control_id,
    }
}

/// When the event happened that the record tells about: the observation of a
/// capability, or the completion of an exercise.
pub(super) fn happened_at(record: &OperationalEvidenceRecord) -> &WireInstant {
    match record {
        OperationalEvidenceRecord::StandingCapability(record) => &record.base.observed_at,
        OperationalEvidenceRecord::Exercise(record) => &record.exercise.completed_at,
    }
}

/// Why the record cannot say what it is about, or when. Intake refuses such a
/// record, but the typed record can hold one.
#[implements("FR-060-AC-24")]
pub(super) fn unreadable(record: &OperationalEvidenceRecord) -> Option<String> {
    let base = record.base();
    if base.subject.id.as_str().trim().is_empty() {
        return Some("its subject is empty".to_owned());
    }
    [&base.observed_at, happened_at(record)]
        .into_iter()
        .find(|time| instant(time).is_none())
        .map(|time| format!("its time \"{time}\" cannot be read"))
}

fn place(record: &OperationalEvidenceRecord) -> Place<'_> {
    let base = record.base();
    [
        control(record).as_str(),
        base.scope.service.as_str(),
        base.scope.environment.as_str(),
        base.subject.id.as_str(),
    ]
}

fn instant(time: &WireInstant) -> Option<i64> {
    Rfc3339DateTime::parse(time.as_str())
        .ok()
        .map(|parsed| parsed.epoch_millis())
}

fn named(record: &OperationalEvidenceRecord) -> String {
    let base = record.base();
    format!(
        "record {}, observed at {}",
        base.record_id, base.observed_at
    )
}
