// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Which part of the window the logs of a source cover.

use std::collections::BTreeSet;

use ix_trace_rs::implements;
use quoin_evidence::monitoring::Period;
use serde::Serialize;
use time::{Duration, OffsetDateTime};

use super::clock::utc;
use super::log::ReadLog;
use super::request::ComparisonRequest;

/// What the logs state about a period, from the strongest to nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CoverageState {
    /// An undamaged log states complete coverage, and no log an incomplete export.
    Covered,
    /// Covered, but nearer to the edge than the clock tolerance.
    ClockUncertain,
    /// An export is incomplete here, whatever another statement says.
    Partial,
    /// Only a damaged log states coverage or an incomplete export here.
    Damaged,
    /// No log states coverage here.
    NotCovered,
}

impl CoverageState {
    /// The spelling in a report.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Covered => "covered",
            Self::ClockUncertain => "clock_uncertain",
            Self::Partial => "partial",
            Self::Damaged => "damaged",
            Self::NotCovered => "not_covered",
        }
    }
}

/// A part of the window with one state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CoveredPeriod {
    /// Its start in UTC.
    pub start: String,
    /// Its end in UTC.
    pub end: String,
    /// What the logs state about it.
    pub state: CoverageState,
}

/// The whole window for one source and one item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CoveredItem {
    /// The source.
    pub source: String,
    /// The item, in the words of the source.
    pub item: String,
    /// How far the clock of the source can be off.
    pub clock_tolerance_seconds: u32,
    /// The parts of the window in order. They leave no part out.
    pub periods: Vec<CoveredPeriod>,
}

type Span = (OffsetDateTime, OffsetDateTime);

/// The stated periods of one source for one item, by what they are worth.
#[derive(Default)]
struct Stated {
    covered: Vec<Span>,
    /// Complete, and nowhere stated as incomplete.
    complete: Vec<Span>,
    partial: Vec<Span>,
    damaged: Vec<Span>,
}

/// Divide the window for each expected source and item.
#[implements("FR-293-AC-9")]
pub(super) fn coverage(request: &ComparisonRequest, logs: &[ReadLog]) -> Vec<CoveredItem> {
    let mut found = Vec::new();
    for (index, source) in request.sources.iter().enumerate() {
        for item in &source.items {
            let own = logs.iter().filter(|log| log.source == index);
            let stated = Stated::read(own, item, source.tolerance());
            found.push(CoveredItem {
                source: source.name.clone(),
                item: item.clone(),
                clock_tolerance_seconds: source.clock_tolerance_seconds,
                periods: stated.divide(&request.window),
            });
        }
    }
    found
}

impl Stated {
    fn read<'a>(logs: impl Iterator<Item = &'a ReadLog>, item: &str, tolerance: Duration) -> Self {
        let mut stated = Self::default();
        let mut incomplete = Vec::new();
        for log in logs {
            let Some(header) = (log.header.as_ref()).filter(|header| header.items.contains(item))
            else {
                continue;
            };
            let Some(coverage) = &header.coverage else {
                continue;
            };
            let exported = header.exported_at.instant();
            let spans = |periods: &[Period]| -> Vec<Span> {
                periods
                    .iter()
                    .map(|period| (period.start.instant(), period.end.instant().min(exported)))
                    .filter(|(start, end)| start < end)
                    .collect()
            };
            let (complete, partial) = (spans(&coverage.complete), spans(&coverage.partial));
            incomplete.extend_from_slice(&partial);
            if log.is_damaged {
                stated.damaged.extend(complete.into_iter().chain(partial));
            } else {
                stated.complete.extend(complete);
                stated.partial.extend(partial);
            }
        }
        // Rows that one statement leaves open are open, whatever another one says.
        stated.complete = without(merged(stated.complete), &merged(incomplete));
        // Where an edge cannot be moved, the period is left as uncertain.
        stated.covered = (stated.complete.iter())
            .filter_map(|(start, end)| {
                Some((start.checked_add(tolerance)?, end.checked_sub(tolerance)?))
            })
            .collect();
        stated
    }

    fn at(&self, instant: OffsetDateTime) -> CoverageState {
        let holds = |spans: &[Span]| {
            spans
                .iter()
                .any(|(start, end)| *start <= instant && instant < *end)
        };
        if holds(&self.covered) {
            CoverageState::Covered
        } else if holds(&self.complete) {
            CoverageState::ClockUncertain
        } else if holds(&self.partial) {
            CoverageState::Partial
        } else if holds(&self.damaged) {
            CoverageState::Damaged
        } else {
            CoverageState::NotCovered
        }
    }

    fn divide(&self, window: &Period) -> Vec<CoveredPeriod> {
        let (start, end) = (window.start.instant(), window.end.instant());
        let mut edges: BTreeSet<_> = [&self.covered, &self.complete, &self.partial, &self.damaged]
            .into_iter()
            .flatten()
            .flat_map(|(from, until)| [*from, *until])
            .filter(|edge| start < *edge && *edge < end)
            .collect();
        edges.insert(start);
        let ends = edges.iter().skip(1).chain(std::iter::once(&end));
        let mut periods: Vec<CoveredPeriod> = Vec::new();
        for (from, until) in edges.iter().zip(ends) {
            let state = self.at(*from);
            match periods.last_mut() {
                Some(last) if last.state == state => last.end = utc(*until),
                _ => periods.push(CoveredPeriod {
                    start: utc(*from),
                    end: utc(*until),
                    state,
                }),
            }
        }
        periods
    }
}

/// The parts of `spans` that none of `holes` holds.
fn without(spans: Vec<Span>, holes: &[Span]) -> Vec<Span> {
    holes.iter().fold(spans, |spans, (from, until)| {
        (spans.into_iter())
            .flat_map(|(start, end)| [(start, end.min(*from)), (start.max(*until), end)])
            .filter(|(start, end)| start < end)
            .collect()
    })
}

/// Join periods that touch, so that no edge remains between two exports.
fn merged(mut spans: Vec<Span>) -> Vec<Span> {
    spans.sort_unstable();
    let mut joined: Vec<Span> = Vec::new();
    for (start, end) in spans {
        match joined.last_mut() {
            Some(last) if start <= last.1 => last.1 = last.1.max(end),
            _ => joined.push((start, end)),
        }
    }
    joined
}
