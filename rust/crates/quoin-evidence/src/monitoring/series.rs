// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! What the sessions of one suite say together (FR-280): whether its criterion can
//! be healthy now, and what may be claimed for a period. Both are pure functions
//! over the same facts, for the audit, the matrix, the exports and every report.

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;
use serde::{Deserialize, Serialize};
use time::Duration;

use super::document::{GapRange, Rule};
use super::moment::{Moment, Period};
use super::taken::Span;

#[cfg(kani)]
mod proofs;

/// How far the period of a pass may reach past the time of its record.
const AHEAD: Duration = Duration::seconds(300);
/// How much of a digest a text shows.
const SHOWN: usize = 12;
/// So many sessions the text of a hole names at most.
const NAMED_SESSIONS: usize = 3;

/// What a suite of sessions is about. It does not change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Subject {
    /// The source.
    pub source: String,
    /// The authority of the rule.
    pub authority: String,
    /// The identity of the rule.
    pub identity: String,
}

/// One version of the rule.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct RuleVersion {
    /// The clause.
    pub clause: String,
    /// The digest of the rule file.
    pub digest: String,
    /// The digest of the request.
    pub request_digest: String,
}

/// The hexadecimal digits of a digest.
pub(super) fn digits(digest: &str) -> &str {
    digest.strip_prefix("sha256:").unwrap_or(digest)
}

impl RuleVersion {
    /// The version that a result document states.
    #[must_use]
    pub fn of(rule: &Rule) -> Self {
        Self {
            clause: rule.clause.clone(),
            digest: rule.digest.clone(),
            request_digest: rule.request_digest.clone(),
        }
    }

    /// The hexadecimal digits of both digests.
    pub fn digests(&self) -> impl Iterator<Item = &str> {
        [&self.digest, &self.request_digest]
            .map(|it| digits(it))
            .into_iter()
    }

    /// The digests that a session with the version `later` has to say it replaces.
    pub fn replaced_by<'a>(&'a self, later: &Self) -> impl Iterator<Item = &'a str> {
        let pairs = [
            (&self.digest, &later.digest),
            (&self.request_digest, &later.request_digest),
        ];
        pairs
            .map(|(old, new)| (digits(old), digits(new) != digits(old)))
            .into_iter()
            .filter_map(|(old, is_changed)| is_changed.then_some(old))
    }

    /// The options of `quoin evidence monitor` that say so.
    #[must_use]
    pub fn options(&self, later: &Self) -> String {
        let options = self.replaced_by(later);
        let options: Vec<String> = options.map(|it| format!("--replaces-rule {it}")).collect();
        options.join(" ")
    }
}

impl std::fmt::Display for RuleVersion {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let short = |digest| digits(digest).get(..SHOWN).unwrap_or(digest);
        write!(
            formatter,
            "clause {}, rule {}, request {}",
            self.clause,
            short(&self.digest),
            short(&self.request_digest)
        )
    }
}

/// The earliest and the latest time of a watched event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WatchedBetween {
    /// The earliest.
    pub first: Moment,
    /// The latest.
    pub last: Moment,
}

/// What a session received.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Received {
    /// No line.
    #[default]
    Nothing,
    /// Lines, and no window close.
    Lines,
    /// A window close.
    Windows,
}

/// What one session contributes to its suite.
#[allow(
    clippy::struct_excessive_bools,
    reason = "facts that vary independently of each other"
)]
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Standing {
    /// The timestamp of the record. `None` when nothing legible states it.
    pub recorded: Option<Moment>,
    /// The period. `None` when the document cannot be read.
    pub period: Option<Period>,
    /// The end of what it covers from the start of the period.
    pub covered_until: Option<Moment>,
    /// Whether a reader accepts the run with its document.
    pub accepted: bool,
    /// Whether it is an accepted `pass` whose rule had something to check.
    pub supports: bool,
    /// Whether its document or its entry says that it recorded a violation.
    pub violation: bool,
    /// Whether its document is missing.
    pub document_missing: bool,
    /// Whether a person closed the violation it recorded.
    pub closed: bool,
    /// What it received.
    pub received: Received,
    /// Whether it says that something in it was not judged.
    pub is_incomplete: bool,
    /// Whether an event was refused or in conflict, or its rule changed.
    pub is_doubtful: bool,
    /// Its source, which its run names too. `None` when nothing legible names it.
    pub source: Option<String>,
    /// What it is about. `None` when the document cannot be read.
    pub subject: Option<Subject>,
    /// The version of its rule. `None` when the document cannot be read.
    pub version: Option<RuleVersion>,
    /// The digests that a person said its rule replaces.
    pub replaces: BTreeSet<String>,
    /// The numbers and times of its windows. `None` when it does not say them.
    pub span: Option<Span>,
    /// The missing numbers that it states below its first number: the close of the
    /// window that had them was lost.
    pub lost_before: Option<GapRange>,
    /// When its watched events were.
    pub watched_between: Option<WatchedBetween>,
}

impl Standing {
    /// The end of the period, or the time of the record in its place.
    fn end(&self) -> Option<&Moment> {
        let period = self.period.as_ref().map(|period| &period.end);
        period.or(self.recorded.as_ref())
    }

    fn start(&self) -> Option<&Moment> {
        let period = self.period.as_ref().map(|period| &period.start);
        period.or(self.recorded.as_ref())
    }

    /// Whether the period reaches further than the clock did at the record.
    #[implements("FR-280-AC-26")]
    fn is_ahead(&self) -> bool {
        match (self.end(), &self.recorded) {
            (Some(end), Some(recorded)) => end.instant() - recorded.instant() > AHEAD,
            _ => false,
        }
    }

    /// Whether the number before its first event is one that `other` has, and the
    /// times agree.
    fn follows(&self, other: &Self) -> bool {
        let (Some(own), Some(before)) = (&self.span, &other.span) else {
            return false;
        };
        let Some(number) = own.first.checked_sub(1) else {
            return false;
        };
        if number == before.last {
            own.opened >= before.closed
        } else {
            (before.first..before.last).contains(&number)
                && before.opened <= own.opened
                && own.opened < before.closed
        }
    }

    /// Whether it comes before a session whose windows have this span, or can have
    /// received events from before it.
    fn is_before(&self, span: &Span) -> bool {
        let Some(period) = &self.period else {
            // Nobody can tell when it was.
            return true;
        };
        if let Some(own) = &self.span {
            return own.first < span.first || own.opened < span.opened;
        }
        match self.received {
            Received::Nothing => false,
            // Only a period that was asked for says when it can have received them.
            // Without one, the period is the instant at which it ended.
            Received::Lines => period.start >= period.end || period.start < span.closed,
            Received::Windows => period.start < span.opened,
        }
    }

    /// Whether it is about something else than `other`, whose document can be read. A
    /// source that nobody can tell counts as another one.
    fn is_other_than(&self, other: &Self) -> bool {
        self.source != other.source || self.subject.is_some() && self.subject != other.subject
    }

    /// Whether it was recorded later, and says that its rule replaces the version of
    /// `earlier` or has the same one.
    #[must_use]
    pub fn covers(&self, earlier: &Self) -> bool {
        let (Some(own), Some(version)) = (&self.version, &earlier.version) else {
            return false;
        };
        let mut replaced = version.replaced_by(own);
        self.recorded > earlier.recorded && replaced.all(|digest| self.replaces.contains(digest))
    }

    /// The first and the last of the times that it states.
    fn extent(&self) -> Option<Stretch> {
        let period = self.period.as_ref()?;
        let mut times = vec![&period.start, &period.end];
        if let Some(span) = &self.span {
            times.extend([&span.opened, &span.closed]);
        }
        Some(Stretch {
            from: times.iter().copied().min()?.clone(),
            to: times.iter().copied().max()?.clone(),
        })
    }

    /// The time in which it judged every event.
    fn covered(&self) -> Option<Stretch> {
        let (period, span) = (self.period.as_ref()?, self.span.as_ref()?);
        let covered_until = self.covered_until.as_ref()?;
        let is_covering = self.accepted
            && !self.is_doubtful
            && !self.is_ahead()
            && *covered_until > period.start
            && *covered_until > span.opened;
        is_covering.then(|| Stretch {
            from: span.opened.clone(),
            to: covered_until.clone(),
        })
    }
}

/// Why a session keeps a criterion from being healthy. The order is the order
/// in which the audit reports them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "kebab-case")]
pub enum Fault {
    /// It recorded a violation that nobody closed.
    OpenViolation,
    /// Its run and document cannot be accepted.
    NotAccepted,
    /// The criterion is bound to a suite, and no session in it names the
    /// criterion.
    NotNamed,
    /// It has another source or another rule than the newest session.
    OtherSubject,
    /// It has another version of the rule than the newest session, and no later
    /// session says that the rule was replaced.
    RuleNotStated,
    /// Its violation is closed, and no later period has passed.
    NoLaterPass,
    /// It is a newest session of its suite and does not support the criterion.
    NotAPass,
    /// It is a newest session, and a pass over a time that had not come yet.
    Ahead,
    /// It is a newest session, and what came before it is in no session.
    BehindHole,
}

/// What lies between a session and the ones before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum HoleKind {
    /// Events that no session received.
    EventsMissing,
    /// The source began to number again.
    NumberedAgain,
    /// Nothing says what came before.
    Unknown,
}

/// A loss between two sessions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Hole {
    /// What is known of it.
    pub kind: HoleKind,
    /// Where it begins.
    #[cfg_attr(feature = "schema", schemars(with = "String"))]
    pub from: Moment,
    /// Where it ends. The same time when only numbers are missing.
    #[cfg_attr(feature = "schema", schemars(with = "String"))]
    pub to: Moment,
    /// The missing numbers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "schema", schemars(with = "Option<serde_json::Value>"))]
    pub missing: Option<GapRange>,
    /// The timestamps of the sessions that can have received what came before, when
    /// nothing else is known of it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "schema", schemars(with = "Vec<String>"))]
    pub sessions: Vec<Moment>,
}

impl std::fmt::Display for Hole {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Self { from, to, .. } = self;
        match (self.kind, self.missing) {
            (HoleKind::EventsMissing, Some(GapRange { first, last })) => {
                write!(formatter, "events {first} to {last} are in no session, ")?;
                if from == to {
                    write!(formatter, "at {from}")
                } else {
                    write!(formatter, "{from} to {to}")
                }
            }
            (HoleKind::NumberedAgain, _) => write!(
                formatter,
                "the source began to number again, and nothing says what it sent from {from} to {to}"
            ),
            _ => {
                write!(formatter, "nothing says what came before {to}")?;
                let shown = self.sessions.iter().take(NAMED_SESSIONS);
                let mut named: Vec<String> = shown.map(ToString::to_string).collect();
                let more = self.sessions.len().saturating_sub(NAMED_SESSIONS);
                if more > 0 {
                    named.push(format!("{more} more"));
                }
                let named = match named.split_last() {
                    None => return Ok(()),
                    Some((only, [])) => format!("session {only}"),
                    Some((last, others)) => format!("sessions {} and {last}", others.join(", ")),
                };
                write!(
                    formatter,
                    ": the {named} can have received events from before that"
                )
            }
        }
    }
}

/// A time in which the source did not record. No event is missing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Stretch {
    /// Its beginning.
    #[cfg_attr(feature = "schema", schemars(with = "String"))]
    pub from: Moment,
    /// Its end.
    #[cfg_attr(feature = "schema", schemars(with = "String"))]
    pub to: Moment,
}

impl Stretch {
    /// The parts of `self` that lie outside `other`.
    fn without(self, other: &Self) -> impl Iterator<Item = Self> {
        let before = Self {
            from: self.from.clone(),
            to: self.to.clone().min(other.from.clone()),
        };
        let after = Self {
            from: self.from.max(other.to.clone()),
            to: self.to,
        };
        let parts = [before, after].into_iter();
        parts.filter(|part| part.from < part.to)
    }

    /// The part of `self` that lies in `other`.
    fn within(&self, other: &Self) -> Option<Self> {
        let part = Self {
            from: self.from.clone().max(other.from.clone()),
            to: self.to.clone().min(other.to.clone()),
        };
        (part.from < part.to).then_some(part)
    }
}

/// Two sessions, one after the other, with different versions of the rule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct RuleChange {
    /// The version before.
    pub from: RuleVersion,
    /// The version after.
    pub to: RuleVersion,
    /// The timestamp of the first session with the version after.
    #[cfg_attr(feature = "schema", schemars(with = "String"))]
    pub at: Moment,
    /// The timestamp of the session that states the change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "schema", schemars(with = "Option<String>"))]
    pub stated_by: Option<Moment>,
    /// Whether nothing states it, and the version before is in force again.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_taken_back: bool,
}

impl std::fmt::Display for RuleChange {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Self { from, to, at, .. } = self;
        write!(formatter, "at {at} from {from} to {to}, ")?;
        match &self.stated_by {
            Some(session) => write!(formatter, "stated by the session {session}"),
            None if self.is_taken_back => formatter.write_str("not stated, and taken back"),
            None => formatter.write_str("not stated"),
        }
    }
}

/// What the sessions of one suite say together about one criterion.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Series {
    /// The first fault of each session that has one, by its index. The criterion
    /// can be healthy only without one.
    pub faults: BTreeMap<usize, Fault>,
    /// The newest session by covered period.
    pub by_period: Option<usize>,
    /// The newest session by timestamp.
    pub by_timestamp: Option<usize>,
    /// The newest session by timestamp whose document can be read. Its rule is the
    /// one in force.
    pub in_force: Option<usize>,
    /// The sessions behind a hole, by index.
    pub behind: BTreeMap<usize, Hole>,
    /// The holes, each once, also those that a later session healed.
    pub holes: Vec<Hole>,
    /// When the source paused.
    pub pauses: Vec<Stretch>,
    /// The changes of the rule, in the order of the records.
    pub changes: Vec<RuleChange>,
}

fn newest<'a, K: Ord>(sessions: &'a [Standing], key: impl Fn(&'a Standing) -> K) -> Option<usize> {
    let sessions = sessions.iter().enumerate();
    let newest = sessions.max_by_key(|&(_, session)| key(session));
    newest.map(|(index, _)| index)
}

/// The latest end, among those the latest start, and among those the latest record.
#[implements("FR-280-AC-26")]
fn newest_by_period(sessions: &[Standing]) -> Option<usize> {
    newest(sessions, |session| {
        (session.end(), session.start(), &session.recorded)
    })
}

#[implements("FR-280-AC-26")]
fn newest_by_timestamp(sessions: &[Standing]) -> Option<usize> {
    newest(sessions, |session| &session.recorded)
}

/// The order in which holes are listed.
fn place(hole: &Hole) -> impl Ord {
    let missing = hole.missing.map(|missing| (missing.first, missing.last));
    (&hole.from, &hole.to, missing, hole.kind, &hole.sessions)
}

/// Judge the sessions of one suite that count for one criterion: those that name it
/// and those whose criterion nobody can read. A criterion can be healthy only when
/// no suite of its sessions has a fault.
#[implements(
    "FR-280-AC-18",
    "FR-280-AC-21",
    "FR-280-AC-23",
    "FR-280-AC-25",
    "FR-280-AC-26",
    "FR-280-AC-51",
    "FR-280-AC-52",
    "FR-280-AC-53"
)]
#[must_use]
pub fn series(sessions: &[Standing]) -> Series {
    let by_period = newest_by_period(sessions);
    let by_timestamp = newest_by_timestamp(sessions);
    let in_force = newest(sessions, |it| (it.version.is_some(), &it.recorded))
        .filter(|index| sessions.get(*index).is_some_and(|it| it.version.is_some()));
    let behind: BTreeMap<usize, Hole> = (0..sessions.len())
        .filter_map(|index| Some((index, hole_before(sessions, index)?)))
        .collect();
    let mut holes: Vec<Hole> = Vec::new();
    for hole in behind.values() {
        if !holes.contains(hole) {
            holes.push(hole.clone());
        }
    }
    holes.sort_by(|left, right| place(left).cmp(&place(right)));
    let mut series = Series {
        faults: BTreeMap::new(),
        by_period,
        by_timestamp,
        in_force,
        behind,
        holes,
        pauses: pauses(sessions),
        changes: changes(sessions, in_force),
    };
    for (index, session) in sessions.iter().enumerate() {
        if let Some(fault) = fault(sessions, &series, index, session) {
            series.faults.insert(index, fault);
        }
    }
    series
}

/// The first fault of a session, in the order of [`Fault`]. Whether a session names
/// the criterion is decided by the caller, who knows the bindings.
#[implements("FR-280-AC-18", "FR-280-AC-19", "FR-280-AC-25")]
fn fault(
    sessions: &[Standing],
    series: &Series,
    index: usize,
    session: &Standing,
) -> Option<Fault> {
    let at = |index: Option<usize>| index.and_then(|index| sessions.get(index));
    let is_newest = [series.by_period, series.by_timestamp].contains(&Some(index));
    let reached = at(series.by_period).and_then(Standing::end);
    // An end that is not known is never passed.
    let is_passed = matches!((reached, session.end()), (Some(reached), Some(end)) if reached > end);
    let in_force = at(series.in_force);
    let is_other_version =
        |in_force: &Standing| session.version.is_some() && session.version != in_force.version;
    if session.violation && !session.closed {
        Some(Fault::OpenViolation)
    } else if !(session.accepted || session.violation && session.document_missing) {
        Some(Fault::NotAccepted)
    } else if in_force.is_some_and(|in_force| session.is_other_than(in_force)) {
        Some(Fault::OtherSubject)
    } else if in_force.is_some_and(is_other_version)
        && !sessions.iter().any(|later| later.covers(session))
    {
        Some(Fault::RuleNotStated)
    } else if session.violation && !is_passed {
        Some(Fault::NoLaterPass)
    } else if is_newest && !session.supports {
        Some(Fault::NotAPass)
    } else if is_newest && session.is_ahead() {
        Some(Fault::Ahead)
    } else if is_newest && series.behind.contains_key(&index) {
        Some(Fault::BehindHole)
    } else {
        None
    }
}

/// The hole that the session at `index` is behind, when it is behind one: another
/// session comes before it, and it follows none.
fn hole_before(sessions: &[Standing], index: usize) -> Option<Hole> {
    let session = sessions.get(index)?;
    let span = session.span.as_ref()?;
    let others = || {
        let others = sessions.iter().enumerate();
        others
            .filter(move |(other, _)| *other != index)
            .map(|(_, other)| other)
    };
    let before: Vec<&Standing> = others().filter(|other| other.is_before(span)).collect();
    if others().any(|other| session.follows(other)) {
        return None;
    }
    if before.is_empty() {
        // Nothing came before it, and its own document says what it lost.
        return Some(Hole {
            kind: HoleKind::EventsMissing,
            from: span.opened.clone(),
            to: span.opened.clone(),
            missing: Some(session.lost_before?),
            sessions: Vec::new(),
        });
    }
    let spans = || before.iter().filter_map(|other| other.span.as_ref());
    let closed = |other: &&Span| (other.closed.clone(), other.last);
    let ended = spans().filter(|other| other.closed <= span.opened);
    let running = spans().filter(|other| other.opened <= span.opened);
    let Some(last) = ended
        .max_by_key(closed)
        .or_else(|| running.min_by_key(closed))
    else {
        let recorded = before.iter().filter_map(|other| other.recorded.clone());
        let mut recorded: Vec<Moment> = recorded.collect();
        recorded.sort();
        return Some(Hole {
            kind: HoleKind::Unknown,
            from: span.opened.clone(),
            to: span.opened.clone(),
            missing: None,
            sessions: recorded,
        });
    };
    let missing = (last.last < span.first.saturating_sub(1)).then(|| GapRange {
        first: last.last.saturating_add(1),
        last: span.first.saturating_sub(1),
    });
    Some(Hole {
        kind: if missing.is_some() {
            HoleKind::EventsMissing
        } else {
            HoleKind::NumberedAgain
        },
        from: last.closed.clone().min(span.opened.clone()),
        to: last.closed.clone().max(span.opened.clone()),
        missing,
        sessions: Vec::new(),
    })
}

/// The times between a session and the last one that it follows, where it opened
/// later than that one closed.
fn pauses(sessions: &[Standing]) -> Vec<Stretch> {
    let mut pauses: Vec<Stretch> = Vec::new();
    for session in sessions {
        let Some(span) = &session.span else { continue };
        let followed = sessions.iter().filter(|other| session.follows(other));
        let closed = followed.filter_map(|other| Some(&other.span.as_ref()?.closed));
        if let Some(from) = closed.max().filter(|closed| **closed < span.opened) {
            let pause = Stretch {
                from: from.clone(),
                to: span.opened.clone(),
            };
            if !pauses.contains(&pause) {
                pauses.push(pause);
            }
        }
    }
    pauses.sort_by(|left, right| (&left.from, &left.to).cmp(&(&right.from, &right.to)));
    pauses
}

fn changes(sessions: &[Standing], in_force: Option<usize>) -> Vec<RuleChange> {
    let mut stated: Vec<(&Standing, &RuleVersion, &Moment)> = sessions
        .iter()
        .filter_map(|it| Some((it, it.version.as_ref()?, it.recorded.as_ref()?)))
        .collect();
    stated.sort_by_key(|(_, _, recorded)| *recorded);
    let in_force = in_force.and_then(|index| sessions.get(index)?.version.as_ref());
    let pairs = stated.iter().zip(stated.iter().skip(1));
    let changed = pairs.filter(|((_, before, _), (_, after, _))| before != after);
    changed
        .map(|((session, before, _), (_, after, at))| {
            // A session with the same version again states nothing.
            let statement = stated
                .iter()
                .find(|(later, version, _)| version != before && later.covers(session));
            RuleChange {
                from: (*before).clone(),
                to: (*after).clone(),
                at: (*at).clone(),
                stated_by: statement.map(|(_, _, recorded)| (*recorded).clone()),
                is_taken_back: statement.is_none() && in_force == Some(*before),
            }
        })
        .collect()
}

/// What may be said about a period, from the least to the most. The first that
/// applies is the claim.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum Claim {
    /// The rule did not hold in it, whether or not a person closed that.
    Violation,
    /// Something in it was not judged.
    NotComplete,
    /// Everything was judged. Whether the rule had something to check is not known.
    CoveredOnly,
    /// Everything was judged, and the rule held.
    Held,
}

impl std::fmt::Display for Claim {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Violation => "a violation",
            Self::NotComplete => "not complete",
            Self::CoveredOnly => {
                "complete, and whether the rule had something to check is not known"
            }
            Self::Held => "complete, and the rule held",
        })
    }
}

/// What keeps a period from being complete.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lack {
    /// There is no session.
    NoSession,
    /// Something was lost between two sessions.
    Hole(Hole),
    /// The source did not record. No event number is missing.
    Pause {
        /// When.
        during: Stretch,
        /// Whether every session that is recorded supports the criterion.
        has_only_support: bool,
    },
    /// No session judged every event of this time.
    Uncovered(Stretch),
    /// A session is not accepted, so nobody can tell what it was about.
    NotAccepted(Option<Moment>),
    /// The suite is about two sources or two rules.
    TwoSubjects,
    /// Two versions of the rule reach into the period, and nothing states the change.
    RuleNotStated {
        /// The version that nothing says was replaced.
        from: RuleVersion,
        /// Another one.
        to: RuleVersion,
    },
}

impl std::fmt::Display for Lack {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoSession => formatter.write_str("there is no session"),
            Self::Hole(hole) => hole.fmt(formatter),
            Self::Pause {
                during: Stretch { from, to },
                has_only_support,
            } => {
                if *has_only_support {
                    formatter.write_str("Every recorded session held. ")?;
                }
                write!(
                    formatter,
                    "No event number is missing. The source did not record from {from} to {to}."
                )
            }
            Self::Uncovered(Stretch { from, to }) => {
                write!(
                    formatter,
                    "no session judged every event from {from} to {to}"
                )
            }
            Self::NotAccepted(Some(recorded)) => {
                write!(formatter, "the session {recorded} is not accepted")
            }
            Self::NotAccepted(None) => formatter.write_str("a session is not accepted"),
            Self::TwoSubjects => {
                formatter.write_str("the suite holds sessions about another source or rule")
            }
            Self::RuleNotStated { from, to } => write!(
                formatter,
                "the rule was not the same, and no session states the change: {from}; {to}"
            ),
        }
    }
}

/// What may be said about a period, and what it lacks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeriodClaim {
    /// The claim.
    pub claim: Claim,
    /// The sessions with a violation in the period, by index.
    pub violations: Vec<usize>,
    /// What keeps the period from being complete.
    pub lacks: Vec<Lack>,
}

/// A period of no length, or one that ends before it starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("a period has to end after it starts")]
pub struct NoPeriod;

/// The time that a claim is about.
struct Asked {
    time: Stretch,
    /// Whether it is the whole series, so that a time at its end is in it.
    is_whole: bool,
}

impl Asked {
    /// Whether something with this extent reaches into the period. Without a length
    /// nobody knows on which side of its time the events belong.
    fn touches(&self, extent: &Stretch) -> bool {
        let Stretch { from, to } = &self.time;
        if extent.from < extent.to {
            extent.from < *to && *from < extent.to
        } else {
            *from <= extent.from && extent.from <= *to
        }
    }

    fn holds(&self, time: &Moment) -> bool {
        let Stretch { from, to } = &self.time;
        from <= time && (time < to || self.is_whole && time == to)
    }
}

/// What may be claimed for a period, which is half-open. Without one it is the whole
/// series, over all the time that its sessions state. `series` is what [`series`]
/// says of the same sessions.
///
/// # Errors
///
/// [`NoPeriod`] for an empty or reversed period.
#[implements("FR-280-AC-57", "FR-280-AC-58")]
pub fn period_claim(
    sessions: &[Standing],
    series: &Series,
    asked: Option<&Period>,
) -> Result<PeriodClaim, NoPeriod> {
    let time = match asked {
        Some(period) if period.start < period.end => Some(Stretch {
            from: period.start.clone(),
            to: period.end.clone(),
        }),
        Some(_) => return Err(NoPeriod),
        None => whole(sessions),
    };
    let asked = time.map(|time| Asked {
        time,
        is_whole: asked.is_none(),
    });
    // Without its document, nobody can tell when a session was.
    let of_period: Vec<(usize, &Standing)> = sessions
        .iter()
        .enumerate()
        .filter(|(_, session)| match (&asked, session.extent()) {
            (Some(asked), Some(extent)) => asked.touches(&extent),
            _ => true,
        })
        .collect();
    let violations: Vec<usize> = of_period
        .iter()
        .filter_map(|(index, session)| session.violation.then_some(*index))
        .collect();
    let mut lacks = Vec::new();
    if sessions.is_empty() {
        lacks.push(Lack::NoSession);
    }
    let unaccepted = sessions.iter().filter(|session| !session.accepted);
    lacks.extend(unaccepted.map(|session| Lack::NotAccepted(session.recorded.clone())));
    let in_force = series.in_force.and_then(|index| sessions.get(index));
    if in_force.is_some_and(|in_force| sessions.iter().any(|it| it.is_other_than(in_force))) {
        lacks.push(Lack::TwoSubjects);
    }
    let of_period: Vec<&Standing> = of_period.into_iter().map(|(_, it)| it).collect();
    lacks.extend(unstated(sessions, series, &of_period));
    if let Some(asked) = &asked {
        lacks.extend(missing(sessions, series, asked));
    }
    let claim = if !violations.is_empty() {
        Claim::Violation
    } else if let (Some(asked), true) = (&asked, lacks.is_empty()) {
        if is_held(sessions, asked, &of_period) {
            Claim::Held
        } else {
            Claim::CoveredOnly
        }
    } else {
        Claim::NotComplete
    };
    Ok(PeriodClaim {
        claim,
        violations,
        lacks,
    })
}

/// From the first to the last time that a session states. `None` when that is no
/// time at all.
fn whole(sessions: &[Standing]) -> Option<Stretch> {
    let extents: Vec<Stretch> = sessions.iter().filter_map(Standing::extent).collect();
    let from = extents.iter().map(|extent| &extent.from).min()?.clone();
    let to = extents.iter().map(|extent| &extent.to).max()?.clone();
    (from < to).then_some(Stretch { from, to })
}

/// The versions of the rule in a period of which nothing says that they were
/// replaced, each beside every other version in it.
fn unstated(sessions: &[Standing], series: &Series, of_period: &[&Standing]) -> Vec<Lack> {
    let in_force = series.in_force.and_then(|index| sessions.get(index));
    let in_force = in_force.and_then(|session| session.version.as_ref());
    let mut lacks = Vec::new();
    for session in of_period {
        let Some(from) = &session.version else {
            continue;
        };
        if Some(from) == in_force || sessions.iter().any(|later| later.covers(session)) {
            continue;
        }
        let others = of_period.iter().filter_map(|other| other.version.as_ref());
        for to in others.filter(|other| *other != from) {
            let lack = Lack::RuleNotStated {
                from: from.clone(),
                to: to.clone(),
            };
            if !lacks.contains(&lack) {
                lacks.push(lack);
            }
        }
    }
    lacks
}

/// The holes, the pauses and the time that no session judged, in a period.
fn missing(sessions: &[Standing], series: &Series, asked: &Asked) -> Vec<Lack> {
    let extent = |hole: &Hole| Stretch {
        from: hole.from.clone(),
        to: hole.to.clone(),
    };
    let holes: Vec<&Hole> = series
        .holes
        .iter()
        .filter(|hole| asked.touches(&extent(hole)))
        .collect();
    let covered = sessions.iter().filter_map(Standing::covered);
    // A hole is named by itself. One without a length splits nothing.
    let named = holes.iter().map(|hole| extent(hole));
    let named = named.filter(|hole| hole.from < hole.to);
    let mut uncovered = vec![asked.time.clone()];
    for part in covered.chain(named) {
        let left = uncovered.into_iter().flat_map(|time| time.without(&part));
        uncovered = left.collect();
    }
    let has_only_support = sessions.iter().all(|session| session.supports);
    let mut lacks: Vec<Lack> = holes.into_iter().cloned().map(Lack::Hole).collect();
    for time in uncovered {
        let mut rest = vec![time.clone()];
        for pause in &series.pauses {
            if let Some(during) = time.within(pause) {
                rest = rest
                    .into_iter()
                    .flat_map(|it| it.without(&during))
                    .collect();
                lacks.push(Lack::Pause {
                    during,
                    has_only_support,
                });
            }
        }
        lacks.extend(rest.into_iter().map(Lack::Uncovered));
    }
    lacks
}

/// Whether each version of the rule that reaches into the period had something to
/// check in it.
fn is_held(sessions: &[Standing], asked: &Asked, of_period: &[&Standing]) -> bool {
    let had = |between: &WatchedBetween| asked.holds(&between.first) || asked.holds(&between.last);
    let witnessed: BTreeSet<&RuleVersion> = sessions
        .iter()
        .filter(|session| session.supports && !session.is_ahead())
        .filter(|session| session.watched_between.as_ref().is_some_and(had))
        .filter_map(|session| session.version.as_ref())
        .collect();
    let mut needed = of_period.iter().filter_map(|it| it.version.as_ref());
    !witnessed.is_empty() && needed.all(|it| witnessed.contains(it))
}

/// What was lost in the whole series: the holes, and the parts of incomplete
/// sessions that no other session covers. A pause is no loss.
#[implements("FR-280-AC-64")]
#[must_use]
pub fn lost(sessions: &[Standing], series: &Series) -> Vec<Lack> {
    let Some(time) = whole(sessions) else {
        return series.holes.iter().cloned().map(Lack::Hole).collect();
    };
    let asked = Asked {
        time,
        is_whole: true,
    };
    let incomplete: Vec<Stretch> = sessions
        .iter()
        .filter(|session| session.is_incomplete)
        .filter_map(Standing::extent)
        .collect();
    let mut lost = Vec::new();
    for lack in missing(sessions, series, &asked) {
        match lack {
            Lack::Hole(_) => lost.push(lack),
            Lack::Uncovered(time) => {
                for part in incomplete.iter().filter_map(|extent| time.within(extent)) {
                    let part = Lack::Uncovered(part);
                    if !lost.contains(&part) {
                        lost.push(part);
                    }
                }
            }
            _ => {}
        }
    }
    lost
}
