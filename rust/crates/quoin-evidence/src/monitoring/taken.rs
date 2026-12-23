// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! What a session knows of its events beside the counts (FR-280): which lines it
//! took, where it stands among the other sessions of its suite, and what its rule had
//! to check. Version 2 of the result document says it.

use std::collections::BTreeSet;

use ix_trace_rs::implements;
use quoin_store::attachment::hex;
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use super::moment::Moment;
use super::subject::EventSchema;

/// The numbers and times between which a session received its windows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Span {
    /// The first number of the session, as FR-061 defines it.
    #[serde(rename = "first_sequence")]
    pub first: u64,
    /// The number of the last window close received.
    #[serde(rename = "last_sequence")]
    pub last: u64,
    /// When the first window opened.
    pub opened: Moment,
    /// The time of the last window close.
    pub closed: Moment,
}

/// Why a source of readings says it could not state them all, in alphabetical order.
/// No cause decides an outcome.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum Cause {
    /// The recording was cancelled.
    Cancelled,
    /// The recording was killed, or had not ended.
    Killed,
    /// A reading came later than the source allows.
    Late,
    /// The recording was stopped at a limit.
    Limit,
    /// A check of the source was stopped before its end.
    MonitorStopped,
    /// The recording has no end mark.
    NoEnd,
    /// A reading came after a later one.
    OutOfOrder,
    /// Something arrived that is no usable reading.
    Refused,
    /// A reading came more than once.
    Repeated,
    /// What is known about the recording contradicts itself or cannot be read.
    Unclear,
}

impl Cause {
    /// The spelling of the result document.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Cancelled => "cancelled",
            Self::Killed => "killed",
            Self::Late => "late",
            Self::Limit => "limit",
            Self::MonitorStopped => "monitor_stopped",
            Self::NoEnd => "no_end",
            Self::OutOfOrder => "out_of_order",
            Self::Refused => "refused",
            Self::Repeated => "repeated",
            Self::Unclear => "unclear",
        }
    }
}

/// What the rule had to check.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Watched {
    /// The subject events that the rule had to check.
    pub count: u64,
    /// The accesses that state no category.
    pub unclassified: u64,
    /// The earliest time of a watched event. `None` when there is none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first: Option<Moment>,
    /// The latest time of one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last: Option<Moment>,
}

impl Watched {
    /// Count a watched event with this time.
    pub(super) fn add(&mut self, time: &Moment) {
        self.count += 1;
        if self.first.as_ref().is_none_or(|first| time < first) {
            self.first = Some(time.clone());
        }
        if self.last.as_ref().is_none_or(|last| time > last) {
            self.last = Some(time.clone());
        }
    }
}

/// The lines that a session took. Two sessions with the same digest and number judged
/// the same lines, apart from the content of a line that was too long to be read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lines {
    /// Their number.
    pub count: u64,
    /// `sha256:<hex>` over the lines, each followed by one line feed.
    pub digest: String,
}

/// What a session followed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Followed {
    /// The contract of its events.
    pub record: EventSchema,
    /// The numbers and times of its windows. `None` without a window close.
    pub span: Option<Span>,
    /// What its rule had to check.
    pub watched: Watched,
    /// The lines that it took.
    pub lines: Lines,
    /// The causes of the faults received. Empty unless the record is of readings.
    pub faults: BTreeSet<Cause>,
    /// `false` in the record of a session that has not ended.
    pub ended: bool,
}

/// What version 2 of the result document adds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Track {
    /// The one criterion that the session was recorded for.
    pub criterion: String,
    /// The digests of rule files and requests that a person said this rule replaces.
    pub replaces_rule: BTreeSet<String>,
    /// What it followed.
    pub followed: Followed,
}

/// The lines taken so far.
#[derive(Debug, Default)]
pub(super) struct Taken {
    hash: Sha256,
    count: u64,
}

impl Taken {
    /// Take a line that was read.
    pub(super) fn line(&mut self, bytes: &[u8]) {
        self.hash.update(bytes);
        self.end();
    }

    /// Take a line that is longer than `limit` and was not read: one zero byte
    /// more than any line that was read can have.
    pub(super) fn too_long(&mut self, limit: usize) {
        self.hash.update(vec![0; limit.saturating_add(1)]);
        self.end();
    }

    fn end(&mut self) {
        self.hash.update(b"\n");
        self.count += 1;
    }

    /// What was taken so far. More lines can follow.
    #[implements("FR-280-AC-43")]
    pub(super) fn lines(&self) -> Lines {
        Lines {
            count: self.count,
            digest: format!("sha256:{}", hex(&self.hash.clone().finalize())),
        }
    }
}
