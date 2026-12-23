// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! What a session knows of its events and the result document has no member for
//! (FR-280): which lines it took, where it stands among the other sessions of its
//! suite, and what its rule had to check. The run of the session has it.

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;
use quoin_store::attachment::{hex, is_sha256_hex};
use serde::{Deserialize, Deserializer, Serialize};
use sha2::{Digest as _, Sha256};

use super::document::SessionResult;
use super::moment::Moment;
use super::{LARGEST, SessionOutcome};

/// Where the members are in a run.
pub(crate) const IN_RUN: &str = "/entries/0/config/";
const DIGEST: &str = "session_events_digest";
const LINES: &str = "session_events_lines";
const WATCHED: &str = "session_watched";
const UNCLASSIFIED: &str = "session_unclassified";
const FIRST_EVENT: &str = "session_first_event";
const LAST_CLOSE: &str = "session_last_close";
const OPENED: &str = "session_opened";
const CLOSED: &str = "session_closed";
const FIRST_WATCHED: &str = "session_first_watched";
const LAST_WATCHED: &str = "session_last_watched";
const REPLACES_RULE: &str = "session_replaces_rule";
const UNFINISHED: &str = "session_unfinished";

/// The members of `config` that say which lines a session took.
const OF_LINES: [&str; 2] = [DIGEST, LINES];
/// The others. A run has all of them that apply, or none.
const OF_TRACK: [&str; 10] = [
    WATCHED,
    UNCLASSIFIED,
    FIRST_EVENT,
    LAST_CLOSE,
    OPENED,
    CLOSED,
    FIRST_WATCHED,
    LAST_WATCHED,
    REPLACES_RULE,
    UNFINISHED,
];

/// The numbers and times between which a session received its windows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Span {
    /// The first number of the session, as FR-061 defines it.
    #[serde(deserialize_with = "number")]
    pub first: u64,
    /// The number of the last window close received.
    #[serde(deserialize_with = "number")]
    pub last: u64,
    /// When the first window opened.
    #[cfg_attr(feature = "schema", schemars(with = "String"))]
    pub opened: Moment,
    /// The time of the last window close.
    #[cfg_attr(feature = "schema", schemars(with = "String"))]
    pub closed: Moment,
}

/// The earliest and the latest time of a watched event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct WatchedBetween {
    /// The earliest.
    #[cfg_attr(feature = "schema", schemars(with = "String"))]
    pub first: Moment,
    /// The latest.
    #[cfg_attr(feature = "schema", schemars(with = "String"))]
    pub last: Moment,
}

/// What places a session among the others of its suite, and what its rule had to
/// check.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Track {
    /// The subject events that the rule had to check.
    #[serde(deserialize_with = "number")]
    pub watched: u64,
    /// The accesses that state no category.
    #[serde(deserialize_with = "number")]
    pub unclassified: u64,
    /// The numbers and times of its windows. `None` without a window close.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub span: Option<Span>,
    /// When the watched events were. `None` when there is none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub watched_between: Option<WatchedBetween>,
    /// The digests of rule files and requests that a person said this rule
    /// replaces.
    #[serde(
        default,
        skip_serializing_if = "BTreeSet::is_empty",
        deserialize_with = "digests"
    )]
    pub replaces: BTreeSet<String>,
    /// Whether the session had not ended when this was recorded.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_unfinished: bool,
}

/// What a session took. Two sessions with the same digest and number of lines
/// judged the same lines, apart from the content of a line that was too long to be
/// read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SessionEvents {
    #[serde(deserialize_with = "digest")]
    digest: String,
    #[serde(deserialize_with = "number")]
    lines: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    track: Option<Track>,
}

const NO_DIGEST: &str = "a SHA-256 digest has 64 lower-case hexadecimal digits";

fn digest<'de, D: Deserializer<'de>>(value: D) -> Result<String, D::Error> {
    let text = String::deserialize(value)?;
    is_sha256_hex(&text)
        .then_some(text)
        .ok_or_else(|| serde::de::Error::custom(NO_DIGEST))
}

fn digests<'de, D: Deserializer<'de>>(value: D) -> Result<BTreeSet<String>, D::Error> {
    let digests = BTreeSet::<String>::deserialize(value)?;
    if digests.iter().all(|digest| is_sha256_hex(digest)) {
        Ok(digests)
    } else {
        Err(serde::de::Error::custom(NO_DIGEST))
    }
}

fn number<'de, D: Deserializer<'de>>(value: D) -> Result<u64, D::Error> {
    let number = u64::deserialize(value)?;
    (number <= LARGEST)
        .then_some(number)
        .ok_or_else(|| serde::de::Error::custom("a number is over 2^53 - 1"))
}

/// The text of the first rule that is not kept.
fn first_broken<const N: usize>(rules: [(bool, String); N]) -> Option<String> {
    let broken = rules.into_iter().find(|(is_kept, _)| !is_kept);
    broken.map(|(_, text)| text)
}

impl SessionEvents {
    /// The SHA-256 digest of the lines, each followed by one line feed, as 64
    /// lower-case hexadecimal digits.
    #[must_use]
    pub fn digest(&self) -> &str {
        &self.digest
    }

    /// The number of the lines.
    #[must_use]
    pub const fn lines(&self) -> u64 {
        self.lines
    }

    /// Where the session stands among others. `None` when the run does not say it.
    #[must_use]
    pub const fn track(&self) -> Option<&Track> {
        self.track.as_ref()
    }

    /// The same, with the digests that a person said the rule replaces.
    #[must_use]
    pub fn replacing(mut self, digests: &BTreeSet<String>) -> Self {
        if let Some(track) = &mut self.track {
            track.replaces.clone_from(digests);
        }
        self
    }

    /// Why a session with this result cannot have taken these events: the first
    /// member of the run that breaks a rule, and the rule.
    #[implements("FR-280-AC-44", "FR-280-AC-47")]
    pub(crate) fn ruled_out_by(&self, result: &SessionResult) -> Option<String> {
        // Each window close and each event that was seen in a window is a line.
        let least = result.windows.saturating_add(result.events.seen);
        let fault = if self.lines < least {
            format!("{LINES} is less than the windows and events of the document")
        } else {
            self.track.as_ref()?.ruled_out_by(result)?
        };
        Some(format!("{IN_RUN}{fault}"))
    }

    /// The members of the `config` of a run.
    #[implements("FR-280-AC-46")]
    pub(super) fn members(&self) -> BTreeMap<String, String> {
        let mut members = vec![
            (DIGEST, self.digest.clone()),
            (LINES, self.lines.to_string()),
        ];
        members.extend(self.track.iter().flat_map(Track::members));
        members
            .into_iter()
            .map(|(name, value)| (name.to_owned(), value))
            .collect()
    }

    /// What the `config` of a run states, or the name of a member that is missing
    /// beside another one or malformed.
    #[implements("FR-280-AC-43", "FR-280-AC-47")]
    pub(crate) fn stated(
        config: Option<&BTreeMap<String, String>>,
    ) -> Result<Option<Self>, &'static str> {
        let member = |name: &str| config.and_then(|config| config.get(name));
        let is_stated = |names: &[&str]| names.iter().any(|name| member(name).is_some());
        let has_track = is_stated(&OF_TRACK);
        if !has_track && !is_stated(&OF_LINES) {
            return Ok(None);
        }
        let digest = member(DIGEST).filter(|digest| is_sha256_hex(digest));
        let events = Self {
            digest: digest.ok_or(DIGEST)?.clone(),
            lines: member(LINES).and_then(|text| whole(text)).ok_or(LINES)?,
            track: has_track.then(|| Track::stated(&member)).transpose()?,
        };
        // One spelling for each value: what was read has to be written the same.
        let written = events.members();
        let differs = |name: &&str| member(name) != written.get(*name);
        match OF_LINES.into_iter().chain(OF_TRACK).find(differs) {
            Some(name) => Err(name),
            None => Ok(Some(events)),
        }
    }
}

fn whole(text: &str) -> Option<u64> {
    text.parse::<u64>().ok().filter(|number| *number <= LARGEST)
}

impl Track {
    fn members(&self) -> Vec<(&'static str, String)> {
        let mut members = vec![
            (WATCHED, self.watched.to_string()),
            (UNCLASSIFIED, self.unclassified.to_string()),
        ];
        if let Some(span) = &self.span {
            members.extend([
                (FIRST_EVENT, span.first.to_string()),
                (LAST_CLOSE, span.last.to_string()),
                (OPENED, span.opened.to_string()),
                (CLOSED, span.closed.to_string()),
            ]);
        }
        if let Some(between) = &self.watched_between {
            members.extend([
                (FIRST_WATCHED, between.first.to_string()),
                (LAST_WATCHED, between.last.to_string()),
            ]);
        }
        if !self.replaces.is_empty() {
            let digests: Vec<&str> = self.replaces.iter().map(String::as_str).collect();
            members.push((REPLACES_RULE, digests.join(" ")));
        }
        if self.is_unfinished {
            members.push((UNFINISHED, true.to_string()));
        }
        members
    }

    fn stated<'c>(member: &impl Fn(&str) -> Option<&'c String>) -> Result<Self, &'static str> {
        let number = |name: &'static str| {
            let number = member(name).and_then(|text| whole(text));
            number.ok_or(name)
        };
        let time = |name: &'static str| {
            let time = member(name).and_then(|text| Moment::parse(text));
            time.ok_or(name)
        };
        let has_one = |names: &[&str]| names.iter().any(|name| member(name).is_some());
        let span = if has_one(&[FIRST_EVENT, LAST_CLOSE, OPENED, CLOSED]) {
            Some(Span {
                first: number(FIRST_EVENT)?,
                last: number(LAST_CLOSE)?,
                opened: time(OPENED)?,
                closed: time(CLOSED)?,
            })
        } else {
            None
        };
        let watched_between = if has_one(&[FIRST_WATCHED, LAST_WATCHED]) {
            Some(WatchedBetween {
                first: time(FIRST_WATCHED)?,
                last: time(LAST_WATCHED)?,
            })
        } else {
            None
        };
        let replaced = member(REPLACES_RULE).map(|text| text.split(' '));
        let replaces: BTreeSet<String> =
            replaced.into_iter().flatten().map(str::to_owned).collect();
        if !replaces.iter().all(|digest| is_sha256_hex(digest)) {
            return Err(REPLACES_RULE);
        }
        Ok(Self {
            watched: number(WATCHED)?,
            unclassified: number(UNCLASSIFIED)?,
            span,
            watched_between,
            replaces,
            is_unfinished: member(UNFINISHED).is_some(),
        })
    }

    fn ruled_out_by(&self, result: &SessionResult) -> Option<String> {
        let by_span = match &self.span {
            Some(span) => span.ruled_out_by(result),
            None if result.windows > 0 => Some(format!(
                "{FIRST_EVENT} is missing beside the windows of the document"
            )),
            None => None,
        };
        let subjects = result.subjects.seen;
        let is_ordered = |between: &WatchedBetween| between.first <= between.last;
        by_span.or_else(|| {
            first_broken([
                (
                    self.watched <= subjects,
                    format!("{WATCHED} is above the subject events of the document"),
                ),
                (
                    self.unclassified <= subjects,
                    format!("{UNCLASSIFIED} is above the subject events of the document"),
                ),
                (
                    self.watched_between.is_some() == (self.watched > 0),
                    format!("{FIRST_WATCHED} and {LAST_WATCHED} do not fit {WATCHED}"),
                ),
                (
                    self.watched_between.as_ref().is_none_or(is_ordered),
                    format!("{FIRST_WATCHED} is after {LAST_WATCHED}"),
                ),
                (
                    !self.is_unfinished || result.outcome == SessionOutcome::Violation,
                    format!("{UNFINISHED} goes only with a violation"),
                ),
            ])
        })
    }
}

impl Span {
    fn ruled_out_by(&self, result: &SessionResult) -> Option<String> {
        // Another outcome can break each rule about the whole session.
        let is_partial = matches!(
            result.outcome,
            SessionOutcome::Violation | SessionOutcome::Incomplete
        );
        let numbers = self.first..=self.last;
        let received = result.events.seen.saturating_add(result.windows);
        let distance = self.last.checked_sub(self.first);
        let is_whole = distance.is_some_and(|distance| distance.saturating_add(1) == received);
        first_broken([
            (
                result.windows > 0,
                format!("{FIRST_EVENT} is there, and the document has no window"),
            ),
            (
                self.first <= self.last,
                format!("{FIRST_EVENT} is above {LAST_CLOSE}"),
            ),
            (
                is_partial || is_whole,
                format!(
                    "{FIRST_EVENT} and {LAST_CLOSE} do not fit the events and windows of the document"
                ),
            ),
            (
                is_partial || self.opened <= self.closed,
                format!("{OPENED} is after {CLOSED}"),
            ),
            (
                is_partial || self.opened <= result.period.start,
                format!("{OPENED} is after the start of the period"),
            ),
            (
                is_partial || self.closed >= result.period.end,
                format!("{CLOSED} is before the end of the period"),
            ),
            (
                result.violations.positions.iter().all(|at| {
                    numbers.contains(&at.window_sequence) && numbers.contains(&at.event_sequence)
                }),
                format!("{FIRST_EVENT} and {LAST_CLOSE} leave out a violation of the document"),
            ),
        ])
    }
}

/// The lines taken so far.
#[derive(Debug, Default)]
pub(super) struct Taken {
    hash: Sha256,
    lines: u64,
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
        self.lines += 1;
    }

    /// What was taken so far. More lines can follow.
    pub(super) fn events(&self, track: Track) -> SessionEvents {
        SessionEvents {
            digest: hex(&self.hash.clone().finalize()),
            lines: self.lines,
            track: Some(track),
        }
    }
}
