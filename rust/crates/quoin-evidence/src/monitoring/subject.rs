// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! What the events of a session state (FR-280, The record of a session): the
//! event schema, the events the rule is about, and where a close counts them.

use agent_ix_flow_monitor::{CATEGORIES, KINDS, Watches, kinds};
use ix_trace_rs::implements;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::event::Kind;

/// The schema of the events that a session reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EventSchema {
    /// `numbered-monitor-event/v1`: accesses and their audits.
    #[serde(rename = "numbered-monitor-event/v1")]
    Access,
    /// `numbered-sink-event/v1`: writes to data sinks.
    #[serde(rename = "numbered-sink-event/v1")]
    SinkWrite,
    /// `numbered-reading-event/v1`: readings of a source, and its faults.
    #[serde(rename = "numbered-reading-event/v1")]
    Reading,
}

impl std::fmt::Display for EventSchema {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Access => "numbered-monitor-event/v1",
            Self::SinkWrite => "numbered-sink-event/v1",
            Self::Reading => "numbered-reading-event/v1",
        })
    }
}

/// The code of a fault of a source of readings.
const FAULT: &str = "2";

/// A kind of event of which a window close states the number.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Counted {
    /// The kind as an event states it.
    code: String,
    name: &'static str,
    /// The JSON pointer of its number in a window close.
    count: String,
    /// Whether the rule is about it.
    is_subject: bool,
}

/// The one record that a session reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    schema: EventSchema,
    /// The code of a window close.
    close: &'static str,
    counted: Vec<Counted>,
}

impl Record {
    /// Accesses. A rule about them is about every access.
    #[must_use]
    pub fn access() -> Self {
        Self {
            schema: EventSchema::Access,
            close: "2",
            counted: vec![Counted {
                code: "0".to_owned(),
                name: "access",
                count: "/window/accesses".to_owned(),
                is_subject: true,
            }],
        }
    }

    /// Writes to data sinks, for a rule about the kinds of sink that the name of
    /// its clause states. `None` when the name states none.
    #[implements("FR-280-AC-36")]
    #[must_use]
    pub fn sink_write(clause: &str) -> Option<Self> {
        let of_rule = kinds(clause)?;
        Some(Self {
            schema: EventSchema::SinkWrite,
            close: "0",
            counted: (1_u8..)
                .zip(KINDS)
                .map(|(code, name)| Counted {
                    code: code.to_string(),
                    name,
                    count: format!("/window/writes/{name}"),
                    is_subject: of_rule.contains(&code),
                })
                .collect(),
        })
    }

    /// Readings. A rule about them is about the readings that its `watches`
    /// lines name.
    #[implements("FR-292-AC-1")]
    #[must_use]
    pub fn reading() -> Self {
        Self {
            schema: EventSchema::Reading,
            close: "0",
            counted: vec![Counted {
                code: "1".to_owned(),
                name: "reading",
                count: "/window/readings".to_owned(),
                is_subject: true,
            }],
        }
    }

    pub(super) const fn schema(&self) -> EventSchema {
        self.schema
    }

    /// The kind with this code. The event schema refuses a code that no kind has.
    pub(super) fn kind(&self, code: &str) -> Kind {
        if code == self.close {
            return Kind::Close;
        }
        if self.schema == EventSchema::Reading && code == FAULT {
            return Kind::Fault;
        }
        self.counted
            .iter()
            .position(|counted| counted.is_subject && counted.code == code)
            .map_or(Kind::Other, Kind::Subject)
    }

    /// The data categories that an event states. `None` for an access that states
    /// an empty one: nobody can tell whether it was about regulated data.
    #[implements("FR-280-AC-48")]
    pub(super) fn categories<'e>(&self, observation: &'e Value) -> Option<Vec<&'e str>> {
        match self.schema {
            EventSchema::Access => observation
                .pointer("/sample/classification/text")
                .and_then(Value::as_str)
                .filter(|category| !category.is_empty())
                .map(|category| vec![category]),
            EventSchema::SinkWrite => {
                let stated = observation
                    .pointer("/sample/categories/set")
                    .and_then(Value::as_array);
                let named = stated.into_iter().flatten().filter_map(|category| {
                    let place = category.get("integer")?.as_str()?.parse::<usize>().ok()?;
                    CATEGORIES.get(place).copied()
                });
                Some(named.collect())
            }
            // A reading has no category.
            EventSchema::Reading => Some(Vec::new()),
        }
    }

    /// Whether the rule has to check a subject event with this observation, and
    /// whether nobody can tell that for want of a category.
    #[implements("FR-280-AC-48", "FR-292-AC-1")]
    pub(super) fn watched(&self, watches: &Watches, observation: &Value) -> (bool, bool) {
        if self.schema == EventSchema::Reading {
            let integer = |name: &str| {
                observation
                    .get("sample")?
                    .get(name)?
                    .get("integer")?
                    .as_str()?
                    .parse()
                    .ok()
            };
            return (watches.is_reading_watched(integer), false);
        }
        let stated = self.categories(observation);
        let is_unclassified = stated.is_none();
        (
            watches.is_watched(&stated.unwrap_or_default()),
            is_unclassified,
        )
    }

    /// Where a window close states each of its numbers.
    pub(super) fn counts(&self) -> impl Iterator<Item = &str> {
        self.counted.iter().map(|counted| counted.count.as_str())
    }

    /// The kinds that the rule is about: the place of each in [`Self::counts`],
    /// and its name.
    pub(super) fn subjects(&self) -> impl Iterator<Item = (usize, &'static str)> {
        self.counted
            .iter()
            .enumerate()
            .filter(|(_, counted)| counted.is_subject)
            .map(|(index, counted)| (index, counted.name))
    }
}
