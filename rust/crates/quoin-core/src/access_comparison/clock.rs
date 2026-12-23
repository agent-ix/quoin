// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Instants, and the changes of the approved access between them.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Bound::{Excluded, Included, Unbounded};

use quoin_quire::paths::{Corpus, UtcTime};
use serde_json::Value;
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime, UtcOffset};

use super::request::ComparisonRequest;

/// An instant in UTC, as a report writes it.
pub(super) fn utc(instant: OffsetDateTime) -> String {
    instant
        .checked_to_offset(UtcOffset::UTC)
        .and_then(|instant| instant.format(&Rfc3339).ok())
        .unwrap_or_else(|| instant.to_string())
}

/// The time at which something can have happened, both ends included.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Interval {
    pub start: OffsetDateTime,
    pub end: OffsetDateTime,
}

impl Interval {
    /// The stated time with the tolerance on both sides.
    pub(super) fn around(time: OffsetDateTime, tolerance: Duration) -> Self {
        Self {
            start: time.checked_sub(tolerance).unwrap_or(time),
            end: time.checked_add(tolerance).unwrap_or(time),
        }
    }
}

/// A time with constant approved access.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Phase {
    /// The approved period, by its place in the request.
    pub period: usize,
    /// The last change before or at the time.
    pub since: Option<OffsetDateTime>,
}

/// An instant for which access can be asked.
pub(super) enum Point {
    /// No approved period holds it.
    NothingInForce,
    /// A second of its phase.
    Known(Phase, UtcTime),
    /// The phase of this approved period holds no whole second, and the queries
    /// know only those.
    TooShort(usize),
}

impl Point {
    /// The approved period that holds it.
    pub(super) const fn period(&self) -> Option<usize> {
        match self {
            Self::NothingInForce => None,
            Self::Known(Phase { period, .. }, _) | Self::TooShort(period) => Some(*period),
        }
    }
}

/// Every instant at which the approved access can change.
pub(super) struct Changes {
    edges: BTreeSet<OffsetDateTime>,
    periods: BTreeMap<OffsetDateTime, (OffsetDateTime, usize)>,
}

impl Changes {
    /// Each time in the frontmatter of an approved record counts, and both ends
    /// of the observation of each member. One that changes nothing only gives a
    /// phase with the same answer.
    pub(super) fn read(request: &ComparisonRequest, approved: &[Corpus]) -> Self {
        let mut edges = BTreeSet::new();
        let mut periods = BTreeMap::new();
        for (index, entry) in request.approved.iter().enumerate() {
            let (start, end) = (entry.in_force.start.instant(), entry.in_force.end.instant());
            edges.extend([start, end]);
            periods.insert(start, (end, index));
        }
        for observation in approved
            .iter()
            .flat_map(|corpus| corpus.observations().into_values())
        {
            for time in [observation.observed_at, observation.fresh_until] {
                edges.extend(OffsetDateTime::parse(time.as_str(), &Rfc3339));
            }
        }
        for (_, record) in approved.iter().flat_map(Corpus::records) {
            for value in record.fields.values() {
                times(value, &mut edges);
            }
        }
        Self { edges, periods }
    }

    /// One point for each phase that the interval touches.
    pub(super) fn points(&self, interval: Interval) -> Vec<Point> {
        let later = self
            .edges
            .range((Excluded(interval.start), Included(interval.end)));
        std::iter::once(interval.start)
            .chain(later.copied())
            .map(|instant| self.point(instant))
            .collect()
    }

    fn point(&self, instant: OffsetDateTime) -> Point {
        let period = (self.periods.range(..=instant).next_back())
            .filter(|(_, (end, _))| instant < *end)
            .map(|(_, (_, index))| *index);
        let Some(period) = period else {
            return Point::NothingInForce;
        };
        let since = self.edges.range(..=instant).next_back().copied();
        let next = self.edges.range((Excluded(instant), Unbounded)).next();
        let second = Duration::nanoseconds(i64::from(instant.nanosecond()));
        let floor = instant.checked_sub(second);
        let whole = floor
            .filter(|floor| since.is_none_or(|since| since <= *floor))
            .or_else(|| {
                floor?
                    .checked_add(Duration::SECOND)
                    .filter(|ceiling| next.is_none_or(|next| ceiling < next))
            });
        whole
            .and_then(|whole| UtcTime::parse(&utc(whole)))
            .map_or(Point::TooShort(period), |as_of| {
                Point::Known(Phase { period, since }, as_of)
            })
    }
}

fn times(value: &Value, found: &mut BTreeSet<OffsetDateTime>) {
    match value {
        Value::String(text) => found.extend(OffsetDateTime::parse(text, &Rfc3339)),
        Value::Array(entries) => {
            for entry in entries {
                times(entry, found);
            }
        }
        Value::Object(members) => {
            for member in members.values() {
                times(member, found);
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}
