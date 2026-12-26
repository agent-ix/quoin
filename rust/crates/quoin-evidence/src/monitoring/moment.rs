// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! A time as FR-061 writes it: compared as an instant, kept as it was written.

use std::cmp::Ordering;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

/// An RFC 3339 time that names a real instant.
#[derive(Debug, Clone)]
pub struct Moment {
    at: OffsetDateTime,
    text: String,
}

impl Moment {
    /// Read a time. `None` when the text is no RFC 3339 time with an offset, or
    /// names a day that does not exist or the second 60.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        // A leap second has no place between the instants that are compared.
        if text.get(17..19) == Some("60") {
            return None;
        }
        let at = OffsetDateTime::parse(text, &Rfc3339).ok()?;
        Some(Self {
            at,
            text: text.to_owned(),
        })
    }

    /// The time as it was written.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// The instant.
    #[must_use]
    pub const fn instant(&self) -> OffsetDateTime {
        self.at
    }

    /// Supply an already parsed instant for proofs of the ordering and elapsed time.
    #[cfg(kani)]
    pub(super) const fn for_proof(at: OffsetDateTime) -> Self {
        Self {
            at,
            text: String::new(),
        }
    }

    pub(super) fn later(self, other: Self) -> Self {
        if other > self { other } else { self }
    }
}

impl PartialEq for Moment {
    fn eq(&self, other: &Self) -> bool {
        self.at == other.at
    }
}

impl Eq for Moment {}

impl PartialOrd for Moment {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Moment {
    fn cmp(&self, other: &Self) -> Ordering {
        self.at.cmp(&other.at)
    }
}

impl std::fmt::Display for Moment {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.text)
    }
}

impl Serialize for Moment {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.text)
    }
}

impl<'de> Deserialize<'de> for Moment {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text).ok_or_else(|| serde::de::Error::custom("a time names no real instant"))
    }
}

/// The period a session covers, or was asked to cover.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Period {
    /// Its start.
    pub start: Moment,
    /// Its end.
    pub end: Moment,
}
