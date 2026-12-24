// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! How a session is kept in the evidence store (FR-280, FR-030): the one entry
//! that its run has, and what a reader found of it.

use std::collections::BTreeMap;

use ix_trace_rs::implements;
use serde::{Deserialize, Serialize};

use super::document::{GapRange, SessionResult};
use super::moment::Moment;
use super::series::{Received, RuleVersion, Standing, Subject, WatchedBetween, digits};
use super::taken::Followed;
use super::{Reason, SessionOutcome};
use crate::ids::{SuiteId, SymbolId};
use crate::types::{Binding, Outcome, RunEntry, RunRecord, SESSION_RUN_VERSION};

/// The adapter name, and the first part of the symbol of every session.
pub const SESSION_ADAPTER: &str = "fsl-monitor-session";
/// The member of `config` with the outcome of the document.
const OUTCOME: &str = "session_outcome";
/// The member of `config` with the digest of the document.
const DIGEST: &str = "session_digest";

/// Whether a symbol is one that only a monitoring session has.
fn is_session_symbol(symbol: &SymbolId) -> bool {
    let rest = symbol.as_str().strip_prefix(SESSION_ADAPTER);
    rest.is_some_and(|rest| rest.starts_with(':'))
}

/// Whether a monitoring session made this binding, alone or among others.
#[must_use]
pub fn is_bound_by_session(binding: &Binding) -> bool {
    binding.symbols.iter().any(is_session_symbol)
}

/// Whether an entry is that of a monitoring session.
fn is_session_entry(entry: &RunEntry) -> bool {
    is_session_symbol(&entry.symbol)
        || entry
            .config
            .as_ref()
            .is_some_and(|config| config.contains_key(OUTCOME) || config.contains_key(DIGEST))
}

/// Whether a run says that it is a monitoring session.
#[must_use]
pub fn is_session_run(run: &RunRecord) -> bool {
    run.entries.iter().any(is_session_entry)
}

/// The symbol under which every session of one source and clause is recorded.
/// A violation has the timestamp after it.
#[must_use]
pub fn session_symbol(source: &str, clause: &str) -> String {
    format!("{SESSION_ADAPTER}:{source}:{clause}")
}

/// The source that a symbol of a session names.
pub(crate) fn source_of(symbol: &str) -> Option<&str> {
    let rest = symbol.strip_prefix(SESSION_ADAPTER)?.strip_prefix(':')?;
    // No name of a source has a colon.
    rest.split_once(':').map(|(source, _)| source)
}

/// The `--tool` of a session.
#[must_use]
pub fn session_tool(fsl_version: &str) -> String {
    format!("fsl monitor {fsl_version}")
}

/// Where a session belongs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionKey {
    /// The suite.
    pub suite: SuiteId,
    /// The time of the record, which is the end of the session.
    pub timestamp: String,
    /// The criterion the rule checks.
    pub criterion: String,
}

/// Whether a session with this result supports its criterion: it is a `pass`, and its
/// rule had something to check. A document of version 1 does not say that.
#[implements("FR-280-AC-49")]
#[must_use]
pub fn is_support(result: &SessionResult) -> bool {
    let followed = result.followed();
    result.outcome == SessionOutcome::Pass && followed.is_some_and(|it| it.watched.count > 0)
}

/// The run of a session. A reader makes it again from the document, so nothing in it
/// can be changed without being found.
#[implements("FR-280-AC-5", "FR-280-AC-6", "FR-280-AC-28")]
#[must_use]
pub fn session_run(key: &SessionKey, result: &SessionResult, digest: &str) -> RunRecord {
    let symbol = session_symbol(&result.source, &result.rule.clause);
    let (symbol, outcome) = match result.outcome {
        SessionOutcome::Pass if is_support(result) => (symbol, Outcome::Pass),
        SessionOutcome::Pass | SessionOutcome::NothingObserved | SessionOutcome::Incomplete => {
            (symbol, Outcome::Skip)
        }
        // Its own symbol, so that no later session passes it.
        SessionOutcome::Violation => (format!("{symbol}@{}", key.timestamp), Outcome::Fail),
    };
    let config = BTreeMap::from([
        (OUTCOME.to_owned(), result.outcome.as_str().to_owned()),
        (DIGEST.to_owned(), digest.to_owned()),
    ]);
    RunRecord {
        measured_suite: None,
        schema_version: SESSION_RUN_VERSION,
        suite: key.suite.clone(),
        tool: session_tool(&result.fsl_version),
        evidence_kind: None,
        timestamp: key.timestamp.clone(),
        entries: vec![RunEntry {
            trace_ids: Some(vec![key.criterion.clone()]),
            config: Some(config),
            ..RunEntry::new(symbol, outcome)
        }],
        source: None,
    }
}

/// The first member of a stored run that differs from the one its document
/// gives.
pub(crate) fn differing_member(expected: &RunRecord, stored: &RunRecord) -> Option<&'static str> {
    if expected == stored {
        return None;
    }
    if expected.tool != stored.tool {
        return Some("/tool");
    }
    if stored.evidence_kind.is_some() {
        return Some("/evidenceKind");
    }
    let (Some(expected), [stored]) = (expected.entries.first(), stored.entries.as_slice()) else {
        return Some("/entries");
    };
    let config = |entry: &RunEntry, name: &str| {
        entry
            .config
            .as_ref()
            .and_then(|config| config.get(name).cloned())
    };
    Some(if config(expected, DIGEST) != config(stored, DIGEST) {
        "/entries/0/config/session_digest"
    } else if config(expected, OUTCOME) != config(stored, OUTCOME) {
        "/entries/0/config/session_outcome"
    } else if expected.symbol != stored.symbol {
        "/entries/0/symbol"
    } else if expected.outcome != stored.outcome {
        "/entries/0/outcome"
    } else if expected.trace_ids != stored.trace_ids {
        "/entries/0/traceIds"
    } else {
        "/entries/0"
    })
}

/// Whether the entry of a run says that its session recorded a violation.
pub(crate) fn entry_says_violation(run: &RunRecord) -> bool {
    run.entries.iter().any(|entry| {
        matches!(entry.outcome, Outcome::Fail | Outcome::Error)
            || entry.symbol.as_str().contains('@')
            || entry
                .config
                .as_ref()
                .and_then(|config| config.get(OUTCOME))
                .is_some_and(|outcome| outcome == SessionOutcome::Violation.as_str())
    })
}

/// Whether a document says that its session recorded a violation, also when it
/// is no valid document.
pub(crate) fn document_says_violation(document: &serde_json::Value) -> bool {
    let is = |value: Option<&serde_json::Value>, text: &str| {
        value.and_then(serde_json::Value::as_str) == Some(text)
    };
    is(document.get("outcome"), SessionOutcome::Violation.as_str())
        || document
            .get("reasons")
            .and_then(serde_json::Value::as_array)
            .is_some_and(|reasons| {
                reasons
                    .iter()
                    .any(|reason| is(Some(reason), Reason::RuleViolated.as_str()))
            })
        || document
            .pointer("/violations/count")
            .is_some_and(|count| count.as_u64() != Some(0))
}

/// The criterion that a document names, also when it is no valid document.
pub(crate) fn criterion_of(document: &serde_json::Value) -> Option<&str> {
    document
        .get("criterion")
        .and_then(serde_json::Value::as_str)
}

/// One session of the store, as far as it can be read.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StoredSession {
    /// The suite.
    pub suite: SuiteId,
    /// The timestamp of the record.
    pub timestamp: String,
    /// The criterion its entry names, when it names one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub criterion: Option<String>,
    /// The criterion its document names, also when the document is not valid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub document_criterion: Option<String>,
    /// The symbol of its entry, when it can be read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symbol: Option<String>,
    /// Its run file, from the root of the store.
    pub run: String,
    /// Its document, from the root of the store, whether or not it is there.
    pub document: String,
    /// Whether the document is missing.
    pub document_missing: bool,
    /// Whether the document or the entry says that it recorded a violation.
    pub violation: bool,
    /// The document, when it is valid. It can still disagree with the run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<SessionResult>,
    /// Why run and document are not accepted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl StoredSession {
    /// The files of the session that are in the store.
    pub fn files(&self) -> impl Iterator<Item = &str> {
        std::iter::once(self.run.as_str())
            .chain((!self.document_missing).then_some(self.document.as_str()))
    }

    /// The criteria that its run and its document name.
    pub fn criteria(&self) -> impl Iterator<Item = &str> {
        let named = [&self.criterion, &self.document_criterion];
        named.into_iter().filter_map(|named| named.as_deref())
    }

    /// Whether it counts for a criterion of its suite. Without a document that confirms
    /// the criterion of the run, the session can have been one about any of them, and
    /// only a `pass` hides nothing.
    #[implements("FR-280-AC-69", "FR-280-AC-70")]
    #[must_use]
    pub fn counts_for(&self, criterion: &str) -> bool {
        let result = self.result.as_ref().filter(|_| self.error.is_none());
        let is_about_its_own = result
            .is_some_and(|result| result.track.is_some() || result.outcome == SessionOutcome::Pass);
        !is_about_its_own || self.criteria().any(|named| named == criterion)
    }

    /// What it contributes to the state of its suite.
    #[must_use]
    pub fn standing(&self, closed: bool) -> Standing {
        let result = self.result.as_ref();
        let accepted = self.error.is_none();
        let track = result.and_then(|result| result.track.as_ref());
        let track = track.filter(|_| accepted);
        let followed = track.map(|track| &track.followed);
        // A damaged document that states lines received them all the same: it never
        // looks better than a sound one.
        let lines = result
            .and_then(|result| result.track.as_ref())
            .map_or(0, |track| track.followed.lines.count);
        let reasons = result.map_or(&[][..], |result| result.reasons.as_slice());
        let has_one = |named: &[Reason]| named.iter().any(|reason| reasons.contains(reason));
        // Neither of these says that something was not judged.
        let complete = [Reason::RuleViolated, Reason::NoSubjectEvent];
        let source = result.map(|result| result.source.as_str());
        let span = followed.and_then(|followed| followed.span.as_ref());
        let gaps = result.map_or(&[][..], |result| result.gaps.ranges.as_slice());
        let lost_before = span.zip(gaps.first()).and_then(|(span, gap)| {
            // The gap can go on into the first window, as when the event after the lost
            // close is lost too.
            (gap.first < span.first).then(|| GapRange {
                first: gap.first,
                last: span.first.saturating_sub(1),
            })
        });
        Standing {
            recorded: Moment::parse(&self.timestamp),
            period: result.map(|result| result.period.clone()),
            covered_until: result.map(|result| result.covered_until.clone()),
            accepted,
            supports: accepted && result.is_some_and(is_support),
            violation: self.violation,
            document_missing: self.document_missing,
            closed,
            received: if result.is_some_and(|result| result.windows > 0) {
                Received::Windows
            } else if lines > 0 || has_one(&[Reason::StreamCut, Reason::EventRefused]) {
                Received::Lines
            } else {
                Received::Nothing
            },
            is_incomplete: reasons.iter().any(|reason| !complete.contains(reason)),
            is_doubtful: has_one(&[
                Reason::EventRefused,
                Reason::SequenceConflict,
                Reason::RuleChanged,
            ]),
            source: source
                .or_else(|| self.symbol.as_deref().and_then(source_of))
                .map(str::to_owned),
            subject: result.map(|result| Subject {
                source: result.source.clone(),
                authority: result.rule.authority.clone(),
                identity: result.rule.identity.clone(),
            }),
            version: result.map(|result| RuleVersion::of(&result.rule)),
            replaces: track
                .into_iter()
                .flat_map(|track| &track.replaces_rule)
                .map(|digest| digits(digest).to_owned())
                .collect(),
            span: followed.and_then(|followed| followed.span.clone()),
            lost_before,
            watched_between: followed.and_then(watched_between),
        }
    }
}

/// The times of the first and the last event that the rule had to check.
fn watched_between(followed: &Followed) -> Option<WatchedBetween> {
    let times = followed
        .watched
        .first
        .clone()
        .zip(followed.watched.last.clone());
    times.map(|(first, last)| WatchedBetween { first, last })
}

/// Every session of a store.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StoredSessions {
    /// The sessions, by suite and then by time.
    pub sessions: Vec<StoredSession>,
    /// The runs, and the documents beside them, that are no session although
    /// their suite holds one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub other_files: Vec<String>,
    /// The session documents without a run.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub without_run: Vec<OrphanDocument>,
}

/// A session document whose run is missing. The run may have been a violation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OrphanDocument {
    /// The suite.
    pub suite: SuiteId,
    /// The timestamp to give when the pair is completed.
    pub timestamp: String,
    /// The document, from the root of the store.
    pub document: String,
    /// The version of `fsl` it names, when it is valid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fsl_version: Option<String>,
}
