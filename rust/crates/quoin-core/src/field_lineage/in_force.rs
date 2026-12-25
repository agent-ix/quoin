// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Whether a control record is in force on the day of a request (FR-269), with
//! the reading of `status` and `validity_interval` of quire-rs FR-105.

use serde_json::{Map, Value};
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};

/// Not rejected, and valid for the whole of the UTC day of `as_of`. A record
/// that states neither field is in force; a value that cannot be read is not.
pub(super) fn is_in_force(fields: &Map<String, Value>, as_of: &str) -> bool {
    fields.get("status").is_none_or(is_accepted)
        && fields
            .get("validity_interval")
            .is_none_or(|interval| covers_day(interval, as_of))
}

fn is_accepted(status: &Value) -> bool {
    let accepted = |value: &Value| {
        value
            .as_str()
            .map(str::trim)
            .is_some_and(|text| !text.is_empty() && !text.eq_ignore_ascii_case("rejected"))
    };
    match status {
        Value::Array(items) => !items.is_empty() && items.iter().all(accepted),
        other => accepted(other),
    }
}

/// `start` is inclusive and `end` exclusive.
fn covers_day(interval: &Value, as_of: &str) -> bool {
    let Some(interval) = interval.as_object() else {
        return false;
    };
    if interval.keys().any(|key| key != "start" && key != "end") {
        return false;
    }
    let bound = |key: &str| {
        interval
            .get(key)
            .map(|value| value.as_str().and_then(instant))
    };
    let midnight = as_of.get(..10).and_then(instant);
    let (Some(Some(start)), Some(midnight)) = (bound("start"), midnight) else {
        return false;
    };
    start <= midnight
        && match bound("end") {
            None => true,
            Some(end) => end
                .zip(midnight.checked_add(Duration::DAY))
                .is_some_and(|(end, next_midnight)| end >= next_midnight),
        }
}

/// A date `YYYY-MM-DD`, read as its midnight in UTC, or an RFC 3339 date-time.
fn instant(text: &str) -> Option<OffsetDateTime> {
    match text.as_bytes().get(10) {
        None => OffsetDateTime::parse(&format!("{text}T00:00:00Z"), &Rfc3339).ok(),
        Some(b'T' | b't') => OffsetDateTime::parse(text, &Rfc3339).ok(),
        Some(_) => None,
    }
}
