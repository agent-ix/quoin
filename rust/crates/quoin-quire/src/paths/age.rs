// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The time for which the records of a snapshot count.

use ix_trace_rs::implements;
use serde::{Deserialize, Serialize};

use super::{Coverage, GapCode, PathGap, QueryMember, UtcTime, gap};

/// When the source of a snapshot was in the state that its records show, and how
/// long its producer lets them count.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Observation {
    /// The time of the observation, which is covered.
    #[serde(deserialize_with = "read_time")]
    pub observed_at: UtcTime,
    /// The end of the covered time, which is no longer covered.
    #[serde(deserialize_with = "read_time")]
    pub fresh_until: UtcTime,
}

/// Read a time of a request, which Quire's type does not do itself.
///
/// # Errors
/// Refuses text that is no Quire UTC time.
pub fn read_time<'de, D: serde::Deserializer<'de>>(input: D) -> Result<UtcTime, D::Error> {
    let text = String::deserialize(input)?;
    UtcTime::parse(&text).ok_or_else(|| serde::de::Error::custom("invalid Quire UTC time"))
}

impl Observation {
    /// Whether the records can answer for this time.
    #[must_use]
    pub fn covers(&self, time: &UtcTime) -> bool {
        self.observed_at <= *time && *time < self.fresh_until
    }

    pub(super) fn is_valid(&self) -> bool {
        self.observed_at < self.fresh_until
    }
}

/// What the supplier of documents says about their age.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Dating {
    /// Nothing. No answer from these documents is complete.
    NotStated,
    /// The documents show an observed source.
    Observed(Observation),
    /// The caller made the documents for the time that it asks about.
    MadeForTheQuery,
}

impl Dating {
    /// The stated observation.
    #[must_use]
    pub fn observation(&self) -> Option<&Observation> {
        match self {
            Self::Observed(observation) => Some(observation),
            Self::NotStated | Self::MadeForTheQuery => None,
        }
    }

    pub(super) fn covers(&self, time: &UtcTime) -> bool {
        match self {
            Self::NotStated => false,
            Self::Observed(observation) => observation.covers(time),
            Self::MadeForTheQuery => true,
        }
    }

    /// Lower the coverage of a member that does not cover `time`, and name the
    /// reason why it cannot answer.
    #[implements("FR-268-AC-22", "FR-268-AC-23")]
    pub(super) fn judge(&self, member: &mut QueryMember, time: &UtcTime) -> Option<PathGap> {
        if self.covers(time) {
            return None;
        }
        let revision = &member.revision;
        let Some(observation) = self.observation() else {
            let reference =
                format!("{revision}: no observation is stated, so its age was not checked");
            return Some(gap(GapCode::MissingField, &member.repo, reference));
        };
        let reference = format!(
            "{revision}: observed at {}, fresh until {}, asked for {}",
            observation.observed_at.as_str(),
            observation.fresh_until.as_str(),
            time.as_str()
        );
        member.coverage = member.coverage.max(Coverage::Stale);
        Some(gap(GapCode::StaleSource, &member.repo, reference))
    }
}

impl From<Option<Observation>> for Dating {
    fn from(observation: Option<Observation>) -> Self {
        observation.map_or(Self::NotStated, Self::Observed)
    }
}
