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
    CapabilityStatus, ClockStatus, ExerciseClock, ExerciseOutcome, OperationalEvidenceRecord,
    OperationalRecordShape,
};

/// The control kind, control id, service, environment and subject id of a
/// record. Records decide about the claims of each other only when all five are
/// the same.
type Place<'a> = [&'a str; 5];

/// What each member of a [`Place`] is called in the report.
const NAMES: [&str; 5] = [
    "control kind",
    "control id",
    "service",
    "environment",
    "subject",
];

/// How much later than its pull a record can say that it was observed. The
/// clocks of two systems can differ by this much.
const CLOCK_TOLERANCE_MILLIS: i64 = 5 * 60 * 1000;

/// Every record that can be compared with others.
pub(super) struct Observations<'a> {
    /// The records of each place.
    places: BTreeMap<Place<'a>, Vec<Observation<'a>>>,
    /// The places whose names differ only in letter case or in spaces at the
    /// ends, by the names without these differences.
    alike: BTreeMap<[String; 5], Vec<Place<'a>>>,
}

/// One record and the instant when its event happened, in epoch milliseconds.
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
            if incomparable(record).is_some() {
                continue;
            }
            if let Some(at) = instant(happened_at(record)) {
                places
                    .entry(place(record))
                    .or_default()
                    .push(Observation { at, checked });
            }
        }
        let mut alike: BTreeMap<[String; 5], Vec<Place<'a>>> = BTreeMap::new();
        for place in places.keys() {
            alike.entry(plain(place)).or_default().push(*place);
        }
        Self { places, alike }
    }

    fn at<'b>(&'b self, place: &Place<'b>) -> &'b [Observation<'a>] {
        self.places.get(place).map_or_default(Vec::as_slice)
    }

    /// Whether no record of the same shape and place is newer, or ended the
    /// clock that this one left open. A record that cannot be compared is
    /// current too: nothing else speaks for it.
    pub(super) fn is_current(&self, record: &OperationalEvidenceRecord) -> bool {
        let peers = self.at(&place(record));
        let newest = newest_of(peers, record.record_shape());
        incomparable(record).is_some()
            || newest
                .iter()
                .any(|peer| std::ptr::eq(peer.checked.record(), record))
    }

    /// One line for each current record whose place is spelled almost like the
    /// place of `record`. The two can be the same place, and then the claim of
    /// `record` leaves out what the other one says.
    #[implements("FR-060-AC-28")]
    pub(super) fn near_spellings(&self, record: &OperationalEvidenceRecord) -> Vec<String> {
        let own = place(record);
        let places = self.alike.get(&plain(&own)).map_or_default(Vec::as_slice);
        places
            .iter()
            .filter(|other| **other != own)
            .flat_map(|other| self.at(other))
            .map(|peer| peer.checked.record())
            .filter(|other| self.is_current(other))
            .map(|other| {
                format!(
                    "{}, is not compared with this record, because it spells {}; if both mean \
                     the same, spell the name the same way in every record",
                    named(other),
                    differences(&place(other), &own)
                )
            })
            .collect()
    }

    /// Whether `checked`, which would make a claim, may make it.
    #[implements(
        "FR-060-AC-19",
        "FR-060-AC-20",
        "FR-060-AC-21",
        "FR-060-AC-22",
        "FR-060-AC-23",
        "FR-060-AC-25",
        "FR-060-AC-26",
        "FR-060-AC-27"
    )]
    pub(super) fn standing(&self, checked: &CheckedOperationalRecord) -> Standing {
        let record = checked.record();
        if !checked.raw_evidence_confirmed() {
            return Standing::Stopped("its raw evidence is not confirmed".to_owned());
        }
        let peers = self.at(&place(record));
        let Some(own) = peers
            .iter()
            .find(|peer| std::ptr::eq(peer.checked, checked))
        else {
            return Standing::Stopped("it cannot be compared with the other records".to_owned());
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
            return Standing::Stopped(stated(against.checked));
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
            None => Standing::Stopped(stated(first.checked)),
        }
    }
}

/// The records of `shape` with the newest time among `peers`, without those
/// whose open clock another of them ended.
fn newest_of<'a>(peers: &[Observation<'a>], shape: OperationalRecordShape) -> Vec<Observation<'a>> {
    let of_shape = || {
        peers
            .iter()
            .filter(|peer| peer.checked.record().record_shape() == shape)
    };
    let last = of_shape().map(|peer| peer.at).max();
    let newest: Vec<Observation<'a>> = of_shape()
        .filter(|peer| Some(peer.at) == last)
        .copied()
        .collect();
    newest
        .iter()
        .filter(|peer| !newest.iter().any(|other| ended_clock(peer, other)))
        .copied()
        .collect()
}

/// Whether `later` says the same as `open` and also how its clock ended. Both
/// are records of one completion. A record with another outcome or another
/// clock contradicts the open one, and does not replace it.
#[implements("FR-060-AC-31")]
fn ended_clock(open: &Observation<'_>, later: &Observation<'_>) -> bool {
    let (OperationalEvidenceRecord::Exercise(open), OperationalEvidenceRecord::Exercise(later)) =
        (open.checked.record(), later.checked.record())
    else {
        return false;
    };
    let (
        ExerciseClock::WithClock {
            started_at: open_start,
            deadline_at: open_deadline,
            status: ClockStatus::Open,
            ..
        },
        ExerciseClock::WithClock {
            started_at: later_start,
            deadline_at: later_deadline,
            status: ClockStatus::Met | ClockStatus::Missed,
            ..
        },
    ) = (&open.exercise.clock, &later.exercise.clock)
    else {
        return false;
    };
    open.exercise.outcome == later.exercise.outcome
        && same_instant(open_start, later_start)
        && same_instant(open_deadline, later_deadline)
        && instant(&later.base.observed_at) > instant(&open.base.observed_at)
}

/// Whether both times can be read and are the same.
fn same_instant(left: &WireInstant, right: &WireInstant) -> bool {
    instant(left).is_some_and(|left| instant(right) == Some(left))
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

/// Why the record cannot say what it is about, or when. Such a record makes no
/// claim and says nothing about the claims of others.
///
/// Intake refuses an empty subject and a time that cannot be read, but the typed
/// record can hold them. It accepts a time after the pull.
#[implements("FR-060-AC-24", "FR-060-AC-32")]
pub(super) fn incomparable(record: &OperationalEvidenceRecord) -> Option<String> {
    let base = record.base();
    if base.subject.id.as_str().trim().is_empty() {
        return Some("its subject is empty".to_owned());
    }
    let times = [&base.observed_at, happened_at(record)];
    if let Some(time) = times.into_iter().find(|time| instant(time).is_none()) {
        return Some(format!("its time \"{time}\" cannot be read"));
    }
    let pulled_at = &base.source.as_ref()?.pulled_at;
    let Some(pulled) = instant(pulled_at) else {
        return Some(format!("its pull time \"{pulled_at}\" cannot be read"));
    };
    let latest = pulled.saturating_add(CLOCK_TOLERANCE_MILLIS);
    let time = times
        .into_iter()
        .find(|time| instant(time).is_some_and(|at| at > latest))?;
    Some(format!(
        "its time \"{time}\" is more than 5 minutes after \"{pulled_at}\", when it was pulled \
         from its source system; what to do: check both times, and import the evidence again from \
         its source system"
    ))
}

fn place(record: &OperationalEvidenceRecord) -> Place<'_> {
    let base = record.base();
    [
        base.control_kind.as_str(),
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

/// The names of a place without letter case and spaces at the ends.
fn plain(place: &Place<'_>) -> [String; 5] {
    place.map(|name| name.trim().to_lowercase())
}

/// The names that `other` spells in another way than `own`.
fn differences(other: &Place<'_>, own: &Place<'_>) -> String {
    let differing: Vec<String> = NAMES
        .iter()
        .zip(other.iter().zip(own))
        .filter(|(_, (other, own))| other != own)
        .map(|(name, (other, own))| format!("the {name} \"{other}\" and not \"{own}\""))
        .collect();
    differing.join(", ")
}

/// A record and the time that orders it.
fn named(record: &OperationalEvidenceRecord) -> String {
    let event = match record {
        OperationalEvidenceRecord::StandingCapability(_) => "observed",
        OperationalEvidenceRecord::Exercise(_) => "completed",
    };
    format!(
        "record {}, {event} at {}",
        record.base().record_id,
        happened_at(record)
    )
}

/// What a record that stops a claim states, and whether that is confirmed.
fn stated(checked: &CheckedOperationalRecord) -> String {
    let record = checked.record();
    let doubt = if checked.raw_evidence_confirmed() {
        ""
    } else {
        ", and its raw evidence is not confirmed"
    };
    format!("{}, states {}{doubt}", named(record), state(record))
}
