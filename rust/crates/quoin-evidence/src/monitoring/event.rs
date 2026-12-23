// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! One line of a stream, read as a numbered event of the session's record or
//! refused.

use ix_trace_rs::implements;
use serde::Deserialize as _;
use serde_json::Value;

use super::contracts::Contracts;
use super::moment::Moment;
use super::subject::{EventSchema, Record};
use super::taken::Cause;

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
    /// The event schema of the session refuses the value.
    AgainstSchema(EventSchema),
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
            Self::AgainstSchema(schema) => return write!(formatter, "the line is no {schema}"),
            Self::TooLong => "the line is over the length limit",
            Self::NotText => "the line is not UTF-8",
            Self::Damaged => {
                "the line is not one JSON object without a repeated member or an unpaired surrogate"
            }
            Self::NotWhole => "an integer is written with a fraction or an exponent, or as -0",
            Self::NoSuchTime => "a time names no real instant",
            Self::OtherSource => "the event names another source",
        })
    }
}

/// The kind of an observation, which its record states as a number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    /// One that the rule is about, by its place in [`Record::counts`].
    Subject(usize),
    /// Any other observation.
    Other,
    /// The end of a window.
    Close,
    /// A fault of a source of readings. It is in no window.
    Fault,
}

/// The source's own count of a window.
#[derive(Debug, Clone)]
pub(super) struct Stated {
    pub(super) opened: Moment,
    pub(super) events: u64,
    /// The number at each place of [`Record::counts`].
    pub(super) counts: Vec<u64>,
}

/// An event that the schema accepts, from the source of the session.
#[derive(Debug)]
pub(super) struct Event {
    pub(super) number: u64,
    pub(super) time: Moment,
    pub(super) kind: Kind,
    /// On a window close, what the source counted.
    pub(super) stated: Option<Stated>,
    /// On a fault, why the source says it could not state all.
    pub(super) cause: Option<Cause>,
    /// What the monitor gets. Nothing here reads it.
    pub(super) observation: Value,
    /// Equal for two events exactly when all their members are equal, times as they
    /// are written.
    pub(super) identity: String,
}

/// Read one line.
#[implements("FR-280-AC-8")]
pub(super) fn read(
    contracts: &Contracts,
    record: &Record,
    source: &str,
    line: &[u8],
) -> Result<Event, Refusal> {
    let against_schema = Refusal::AgainstSchema(record.schema());
    let text = std::str::from_utf8(line).map_err(|_| Refusal::NotText)?;
    let strict = quoin_store::parse_strict_json_str(text).map_err(|_| Refusal::Damaged)?;
    // Not `parse_external`, which drops the sign of `-0`: here it is refused.
    let event: Value = serde_json::from_slice(line).map_err(|_| Refusal::Damaged)?;
    if !contracts.event(record.schema()).is_valid(&event) {
        return Err(against_schema);
    }
    let number = whole(&event, "/sequence")?;
    let time = moment(&event, "/time")?;
    let kind = event
        .pointer("/observation/sample/kind/integer")
        .and_then(Value::as_str)
        .map(|code| record.kind(code))
        .ok_or(against_schema)?;
    let stated = match kind {
        Kind::Close => Some(Stated {
            opened: moment(&event, "/window/opened")?,
            events: whole(&event, "/window/events")?,
            counts: record
                .counts()
                .map(|count| whole(&event, count))
                .collect::<Result<_, _>>()?,
        }),
        Kind::Subject(_) | Kind::Other | Kind::Fault => None,
    };
    let cause = match kind {
        Kind::Fault => Some(
            event
                .pointer("/fault/cause")
                .and_then(|cause| Cause::deserialize(cause).ok())
                .ok_or(against_schema)?,
        ),
        Kind::Subject(_) | Kind::Other | Kind::Close => None,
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
    let identity = identity(number, &time, stated.as_ref(), cause, &observation);
    let observation = event.get("observation").cloned().ok_or(against_schema)?;
    Ok(Event {
        number,
        time,
        kind,
        stated,
        cause,
        observation,
        identity,
    })
}

/// `schema` and `source` are the same in every event read, so they are left out.
#[implements("FR-280-AC-68")]
fn identity(
    number: u64,
    time: &Moment,
    stated: Option<&Stated>,
    cause: Option<Cause>,
    observation: &str,
) -> String {
    let window = stated.map(|stated| (stated.opened.as_str(), stated.events, &stated.counts));
    let members = format!("{number} {time} {window:?} {cause:?} {observation}");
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
