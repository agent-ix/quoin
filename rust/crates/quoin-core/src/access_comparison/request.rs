// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The FR-293 request: who was allowed what and when, and which logs report.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use ix_trace_rs::implements;
use quoin_evidence::monitoring::Period;
use quoin_quire::paths::{Address, SnapshotRoot};
use serde::{Deserialize, Serialize};
use time::Duration;

use super::ComparisonError;
use super::wire::is_word;
use crate::effective_access::{ConditionInput, read_address};
use crate::field_lineage::LineageLimits;

/// The most seconds that a clock tolerance can have.
const MAX_TOLERANCE_SECONDS: u32 = 86_400;
/// The most approved periods in one request.
const MAX_APPROVED: usize = 64;
/// The most log files in one request.
const MAX_LOGS: usize = 1_024;

/// One maintenance window with its approved access and its logs.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComparisonRequest {
    /// Exact tenant identifier.
    pub scope: String,
    /// The period in question. It contains its start and excludes its end.
    pub window: Period,
    /// Bounds on each constituent query.
    pub limits: LineageLimits,
    /// The approved access by time.
    pub approved: Vec<ApprovedPeriod>,
    /// The meaning of the words in the logs.
    pub names: Names,
    /// The data that an action sends.
    #[serde(default)]
    pub flows: Vec<Flow>,
    /// Every source that is expected to report.
    pub sources: Vec<LogSource>,
}

/// Approved records and the period in which they were in force.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApprovedPeriod {
    /// The period, as the caller states it.
    pub in_force: Period,
    /// The approved snapshots.
    pub members: Vec<SnapshotRoot>,
    /// Evaluations of grant conditions for this period.
    #[serde(default)]
    pub conditions: Vec<ConditionInput>,
}

/// What the words in the logs mean, as the operator states it.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Names {
    /// Principals by account name.
    #[serde(deserialize_with = "read_names")]
    pub actors: BTreeMap<String, Address>,
    /// Permission verbs by action name.
    pub actions: BTreeMap<String, NamedAction>,
    /// Assets by item name.
    #[serde(deserialize_with = "read_names")]
    pub items: BTreeMap<String, Address>,
    /// Locations and data sinks by destination name.
    #[serde(default, deserialize_with = "read_names")]
    pub destinations: BTreeMap<String, Address>,
}

/// The permission that an action needs.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NamedAction {
    /// Exact operational permission verb.
    pub verb: String,
    /// Whether the action sends data to a place.
    pub sends_data: bool,
}

/// The data that one action on one asset sends.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Flow {
    /// Qualified Security asset.
    #[serde(deserialize_with = "read_address")]
    pub asset: Address,
    /// Exact operational permission verb.
    pub verb: String,
    /// The data field where the declared flow starts.
    #[serde(deserialize_with = "read_address")]
    pub field: Address,
}

/// One source of logs.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LogSource {
    /// The name that its logs state.
    pub name: String,
    /// The items that it must cover, in the words of the logs.
    pub items: BTreeSet<String>,
    /// How far its clock can be from the clock of the approvals.
    pub clock_tolerance_seconds: u32,
    /// Its log files. An empty list is a source that did not report.
    pub logs: Vec<PathBuf>,
    /// Whether the source numbers its rows without a hole, so that a number that no
    /// log has is a missing row.
    #[serde(default)]
    pub numbers_every_row: bool,
    /// The actions that begin and end a session.
    #[serde(default)]
    pub sessions: Vec<Session>,
}

/// The actions that begin and end a session, in the words of the log.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Session {
    /// The action that begins it, such as `login`.
    pub start: String,
    /// The action that ends it, such as `logout`.
    pub end: String,
}

impl LogSource {
    pub(super) fn tolerance(&self) -> Duration {
        Duration::seconds(i64::from(self.clock_tolerance_seconds))
    }
}

fn read_names<'de, D: serde::Deserializer<'de>>(
    input: D,
) -> Result<BTreeMap<String, Address>, D::Error> {
    BTreeMap::<String, String>::deserialize(input)?
        .into_iter()
        .map(|(word, text)| {
            Address::parse(&text)
                .map(|address| (word, address))
                .ok_or_else(|| serde::de::Error::custom("invalid Quire qualified address"))
        })
        .collect()
}

impl ComparisonRequest {
    /// Read and check a request.
    ///
    /// # Errors
    /// Refuses text that is not strict JSON, an unknown or repeated member and a
    /// request that contradicts itself.
    #[implements("FR-293-AC-12")]
    pub fn read(text: &str) -> Result<Self, ComparisonError> {
        quoin_store::parse_strict_json_str(text)
            .map_err(|error| ComparisonError::InvalidRequest(error.to_string()))?;
        let request: Self = serde_json::from_str(text)
            .map_err(|error| ComparisonError::InvalidRequest(error.to_string()))?;
        request.check()?;
        Ok(request)
    }

    /// Check the rules that the types cannot state.
    ///
    /// # Errors
    /// Names the first rule that the request breaks.
    #[implements("FR-293-AC-12")]
    pub(super) fn check(&self) -> Result<(), ComparisonError> {
        let limits = self.limits;
        let bounded = (1..=64).contains(&limits.max_depth)
            && (1..=10_000).contains(&limits.max_paths)
            && (1..=100_000).contains(&limits.max_work);
        let broken = if !is_word(&self.scope) {
            Some("the scope is empty, too long or has a control character")
        } else if self.window.start >= self.window.end {
            Some("the window does not end after its start")
        } else if !bounded {
            Some("the limits are out of range")
        } else {
            self.broken_approval()
                .or_else(|| self.broken_names())
                .or_else(|| self.broken_source())
        };
        broken.map_or(Ok(()), |rule| {
            Err(ComparisonError::InvalidRequest(rule.to_owned()))
        })
    }

    fn broken_approval(&self) -> Option<&'static str> {
        if !(1..=MAX_APPROVED).contains(&self.approved.len()) {
            return Some("approved needs 1 to 64 periods");
        }
        let mut periods: Vec<_> = self.approved.iter().map(|entry| &entry.in_force).collect();
        if periods.iter().any(|period| period.start >= period.end) {
            return Some("an approved period does not end after its start");
        }
        periods.sort_by_key(|period| period.start.instant());
        let overlap = periods
            .windows(2)
            .any(|pair| matches!(pair, [left, right] if right.start < left.end));
        if overlap {
            return Some("approved periods overlap");
        }
        let unusable = self.approved.iter().any(|entry| {
            let mut seen = BTreeSet::new();
            entry.conditions.iter().any(|input| {
                input.condition.trim().is_empty()
                    || !seen.insert((&input.grant, input.condition.as_str()))
            })
        });
        unusable.then_some("a condition input is empty or repeated")
    }

    fn broken_names(&self) -> Option<&'static str> {
        let names = &self.names;
        let mut words = (names.actors.keys())
            .chain(names.actions.keys())
            .chain(names.items.keys())
            .chain(names.destinations.keys())
            .chain(names.actions.values().map(|action| &action.verb))
            .chain(self.flows.iter().map(|flow| &flow.verb));
        if !words.all(|word| is_word(word)) {
            return Some("a name is empty, too long or has a control character");
        }
        let mut seen = BTreeSet::new();
        let repeated = self
            .flows
            .iter()
            .any(|flow| !seen.insert((&flow.asset, &flow.verb)));
        repeated.then_some("two flows have the same asset and verb")
    }

    fn broken_source(&self) -> Option<&'static str> {
        let mut names = BTreeSet::new();
        let mut logs = BTreeSet::new();
        if self.sources.is_empty() {
            return Some("no source is expected to report");
        }
        for source in &self.sources {
            if !is_word(&source.name) || !names.insert(&source.name) {
                return Some("a source has no usable name, or two have the same");
            }
            if source.items.is_empty()
                || !(source.items.iter()).all(|item| self.names.items.contains_key(item))
            {
                return Some("a source covers no item, or one that names.items leaves out");
            }
            if source.clock_tolerance_seconds > MAX_TOLERANCE_SECONDS {
                return Some("a clock tolerance is over 86400 seconds");
            }
            if (source.sessions.iter()).any(|session| {
                session.start == session.end
                    || !self.names.actions.contains_key(&session.start)
                    || !self.names.actions.contains_key(&session.end)
            }) {
                return Some("a session needs two different actions of names.actions");
            }
            if !source.logs.iter().all(|log| logs.insert(log)) {
                return Some("a log is listed twice");
            }
        }
        (logs.len() > MAX_LOGS).then_some("more than 1024 logs are listed")
    }
}
