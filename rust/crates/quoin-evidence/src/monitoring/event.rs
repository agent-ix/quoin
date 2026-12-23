// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! One line of a stream, read as an FR-061 numbered event or refused.

use ix_trace_rs::implements;
use serde_json::Value;

use super::contracts::Contracts;
use super::moment::Moment;

/// Why a line is no event of the session. The list is closed and holds nothing
/// of the line, because a line can hold a person or a record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// The line is longer than the limit.
    TooLong,
    /// The line is not UTF-8.
    NotText,
    /// The line is not exactly one JSON value, repeats a member or holds an
    /// unpaired surrogate.
    Damaged,
    /// The event schema refuses the value.
    AgainstSchema,
    /// An integer is written with a fraction or an exponent, or as `-0`.
    NotWhole,
    /// A time names no real instant.
    NoSuchTime,
    /// The event names another source.
    OtherSource,
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::TooLong => "the line is over the length limit",
            Self::NotText => "the line is not UTF-8",
            Self::Damaged => {
                "the line is not one JSON object without a repeated member or an unpaired surrogate"
            }
            Self::AgainstSchema => "the line is no numbered-monitor-event/v1",
            Self::NotWhole => "an integer is written with a fraction or an exponent, or as -0",
            Self::NoSuchTime => "a time names no real instant",
            Self::OtherSource => "the event names another source",
        })
    }
}

/// The kind of an observation, which the FR-055 record states as a number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    /// The kind a rule is about.
    Subject,
    /// Any other observation.
    Other,
    /// The end of a window.
    Close,
}

/// The source's own count of a window.
#[derive(Debug, Clone)]
pub(super) struct Stated {
    pub(super) opened: Moment,
    pub(super) events: u64,
    pub(super) subjects: u64,
}

/// An event that the schema accepts, from the source of the session.
#[derive(Debug)]
pub(super) struct Event {
    pub(super) number: u64,
    pub(super) time: Moment,
    pub(super) kind: Kind,
    /// On a window close, what the source counted.
    pub(super) stated: Option<Stated>,
    /// What the monitor gets. Nothing here reads it.
    pub(super) observation: Value,
    /// Equal for two events exactly when all their members are equal, times
    /// compared as instants.
    pub(super) identity: String,
}

/// Read one line.
#[implements("FR-280-AC-8")]
pub(super) fn read(contracts: &Contracts, source: &str, line: &[u8]) -> Result<Event, Refusal> {
    let text = std::str::from_utf8(line).map_err(|_| Refusal::NotText)?;
    let strict = quoin_store::parse_strict_json_str(text).map_err(|_| Refusal::Damaged)?;
    // Not `parse_external`, which drops the sign of `-0`: here it is refused.
    let event: Value = serde_json::from_slice(line).map_err(|_| Refusal::Damaged)?;
    if !contracts.event.is_valid(&event) {
        return Err(Refusal::AgainstSchema);
    }
    let number = whole(&event, "/sequence")?;
    let time = moment(&event, "/time")?;
    let kind = match event
        .pointer("/observation/sample/kind/integer")
        .and_then(Value::as_str)
    {
        Some("0") => Kind::Subject,
        Some("1") => Kind::Other,
        Some("2") => Kind::Close,
        _ => return Err(Refusal::AgainstSchema),
    };
    let stated = match kind {
        Kind::Close => Some(Stated {
            opened: moment(&event, "/window/opened")?,
            events: whole(&event, "/window/events")?,
            subjects: whole(&event, "/window/accesses")?,
        }),
        Kind::Subject | Kind::Other => None,
    };
    if event.get("source").and_then(Value::as_str) != Some(source) {
        return Err(Refusal::OtherSource);
    }
    let observation = strict
        .as_object()
        .ok()
        .and_then(|event| event.get("observation"))
        .and_then(|observation| quoin_store::canonicalize_jcs(observation).ok())
        .ok_or(Refusal::Damaged)?;
    let identity = identity(number, &time, stated.as_ref(), &observation);
    let observation = event
        .get("observation")
        .cloned()
        .ok_or(Refusal::AgainstSchema)?;
    Ok(Event {
        number,
        time,
        kind,
        stated,
        observation,
        identity,
    })
}

/// `schema` and `source` are the same in every event read, so they are left out.
fn identity(number: u64, time: &Moment, stated: Option<&Stated>, observation: &str) -> String {
    let instant = |moment: &Moment| moment.instant().unix_timestamp_nanos();
    let window = stated.map(|stated| (instant(&stated.opened), stated.events, stated.subjects));
    let members = format!("{number} {} {window:?} {observation}", instant(time));
    quoin_store::attachment::sha256_hex(members.as_bytes())
}

/// The schema accepts `41.0` and `-0` as integers. Neither is a `u64` here.
fn whole(event: &Value, pointer: &str) -> Result<u64, Refusal> {
    event
        .pointer(pointer)
        .and_then(Value::as_u64)
        .ok_or(Refusal::NotWhole)
}

fn moment(event: &Value, pointer: &str) -> Result<Moment, Refusal> {
    event
        .pointer(pointer)
        .and_then(Value::as_str)
        .and_then(Moment::parse)
        .ok_or(Refusal::NoSuchTime)
}
