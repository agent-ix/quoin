// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Monitoring sessions in the store: a run and the document it was made from,
//! written and read back as one pair (FR-280, FR-030).

use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;
use serde_json::Value;

use super::codec::{canonical_bytes_of, decode};
use super::records::{StoredRecord, refuse_timestamp_alias};
use super::{bind, read_bindings, write_bindings};
use crate::error::EvidenceError;
use crate::ids::{ObligationId, SuiteId};
use crate::monitoring::{
    Contracts, IN_RUN, OrphanDocument, STORE, SessionEvents, SessionKey, SessionResult,
    StoredSession, StoredSessions, differing_member, document_says_violation, entry_says_violation,
    is_session_run, is_support, read_result, session_run_with_events, session_symbol,
};
use crate::paths::{
    ANALYSIS_REPORTS_DIR, RUNS_DIR, SCANS_DIR, record_path, stem_timestamp, suite_dir,
};
use crate::source::EvidenceSource;
use crate::types::{Binding, EvidenceLineage, RunRecord, SESSION_RUN_VERSION};

/// The part of the schema name that every version of the document has.
const DOCUMENT_SCHEMA: &str = "monitoring-session-result/";

/// The schemas, compiled when the first session document is read.
#[derive(Default)]
struct Reader {
    contracts: OnceCell<Contracts>,
}

impl Reader {
    fn contracts(&self) -> Result<&Contracts, EvidenceError> {
        if let Some(contracts) = self.contracts.get() {
            return Ok(contracts);
        }
        let contracts = Contracts::load()?;
        Ok(self.contracts.get_or_init(|| contracts))
    }
}

/// A run file, as far as it can be read.
enum RunFile {
    Missing,
    Unreadable,
    /// The entry can be read; the record may still be refused.
    Read {
        run: Box<RunRecord>,
        is_valid: bool,
    },
}

/// A companion file, as far as it can be read.
enum DocumentFile {
    Missing,
    Unreadable,
    Read { text: String, value: Value },
}

/// The two files of one key.
struct Files {
    run_path: String,
    document_path: String,
    timestamp: String,
    run: RunFile,
    document: DocumentFile,
}

/// A store file, as far as it can be read.
enum FileText {
    Missing,
    /// It is there, and its bytes are not UTF-8.
    Unreadable,
    Read(String),
}

fn text_of<S: EvidenceSource + ?Sized>(source: &S, path: &str) -> Result<FileText, EvidenceError> {
    match source.read(path) {
        Ok(Some(text)) => Ok(FileText::Read(text)),
        Ok(None) => Ok(FileText::Missing),
        Err(EvidenceError::StoreRead { .. }) => Ok(FileText::Unreadable),
        Err(other) => Err(other),
    }
}

impl Files {
    fn read<S: EvidenceSource + ?Sized>(
        source: &S,
        suite: &SuiteId,
        name: &str,
    ) -> Result<Self, EvidenceError> {
        let run_path = format!("{}/{name}", suite_dir(RUNS_DIR, suite));
        let document_path = format!("{}/{name}", suite_dir(ANALYSIS_REPORTS_DIR, suite));
        let run = match text_of(source, &run_path)? {
            FileText::Missing => RunFile::Missing,
            FileText::Unreadable => RunFile::Unreadable,
            FileText::Read(text) => {
                decode::<RunRecord>(&run_path, &text)
                    .ok()
                    .map_or(RunFile::Unreadable, |run| RunFile::Read {
                        is_valid: run.validate().is_ok()
                            && run.suite == *suite
                            && record_path(RUNS_DIR, suite, &run.timestamp) == run_path,
                        run: Box::new(run),
                    })
            }
        };
        let document = match text_of(source, &document_path)? {
            FileText::Missing => DocumentFile::Missing,
            FileText::Unreadable => DocumentFile::Unreadable,
            FileText::Read(text) => match serde_json::from_str(&text) {
                Ok(value) => DocumentFile::Read { text, value },
                Err(_) => DocumentFile::Unreadable,
            },
        };
        let stem = name.strip_suffix(".json").unwrap_or(name);
        Ok(Self {
            timestamp: stem_timestamp(stem).unwrap_or_else(|| stem.to_owned()),
            run_path,
            document_path,
            run,
            document,
        })
    }

    fn has_session_document(&self) -> bool {
        matches!(&self.document, DocumentFile::Read { value, .. }
            if value.get("schema").and_then(Value::as_str)
                .is_some_and(|schema| schema.starts_with(DOCUMENT_SCHEMA)))
    }

    /// Whether a legible part says that this is a session.
    fn says_session(&self) -> bool {
        self.has_session_document()
            || matches!(&self.run, RunFile::Read { run, .. }
                if is_session_run(run) || run.schema_version == SESSION_RUN_VERSION)
    }

    /// Whether this could be a session and nothing legible says that it is
    /// none. `beside_session` says that the suite holds a session.
    fn may_be_session(&self, beside_session: bool) -> bool {
        let is_illegible = matches!(
            &self.run,
            RunFile::Unreadable
                | RunFile::Read {
                    is_valid: false,
                    ..
                }
        );
        match (&self.run, &self.document) {
            (RunFile::Missing, DocumentFile::Unreadable) => beside_session,
            (_, DocumentFile::Unreadable) => is_illegible,
            _ => is_illegible && beside_session,
        }
    }

    /// The session of these files. Every error names a file, a member and a
    /// rule, and quotes no value.
    #[implements("FR-280-AC-8", "FR-280-AC-16", "FR-280-AC-43", "FR-280-AC-44")]
    fn session(self, suite: &SuiteId, reader: &Reader) -> Result<StoredSession, EvidenceError> {
        let mut errors = Vec::new();
        let run = match self.run {
            RunFile::Read { run, is_valid } => {
                if !is_valid {
                    errors.push(format!("{}: the run record is not valid", self.run_path));
                }
                Some(*run)
            }
            RunFile::Missing | RunFile::Unreadable => {
                errors.push(format!("{}: the run record cannot be read", self.run_path));
                None
            }
        };
        let criterion = run.as_ref().and_then(|run| {
            let [entry] = run.entries.as_slice() else {
                return None;
            };
            match entry.trace_ids.as_deref() {
                Some([criterion]) => Some(criterion.clone()),
                _ => None,
            }
        });
        let events = match run.as_ref().map(events_of) {
            Some(Ok(events)) => events,
            Some(Err(member)) => {
                errors.push(format!(
                    "{}: {IN_RUN}{member} is missing or malformed",
                    self.run_path
                ));
                None
            }
            None => None,
        };
        let mut violation = run.as_ref().is_some_and(entry_says_violation);
        let mut result = None;
        match &self.document {
            DocumentFile::Missing => errors.push(format!("{} is missing", self.document_path)),
            DocumentFile::Unreadable => {
                errors.push(format!("{} cannot be read", self.document_path));
            }
            DocumentFile::Read { text, value } => {
                violation |= document_says_violation(value);
                match read_result(reader.contracts()?, text.as_bytes()) {
                    Ok(read) => {
                        if let (Some(run), Some(criterion), true) =
                            (&run, &criterion, errors.is_empty())
                        {
                            let key = SessionKey {
                                suite: suite.clone(),
                                timestamp: run.timestamp.clone(),
                                criterion: criterion.clone(),
                            };
                            let digest = quoin_store::attachment::sha256_hex(text.as_bytes());
                            let expected =
                                session_run_with_events(&key, &read, &digest, events.as_ref());
                            if let Some(member) = differing_member(&expected, run) {
                                errors.push(format!(
                                    "{}: {member} does not match {}",
                                    self.run_path, self.document_path
                                ));
                            } else if let Some(fault) = events
                                .as_ref()
                                .and_then(|events| events.ruled_out_by(&read))
                            {
                                errors.push(format!("{}: {fault}", self.run_path));
                            }
                        }
                        result = Some(read);
                    }
                    Err(refusal) => errors.push(format!("{}: {refusal}", self.document_path)),
                }
            }
        }
        if run.is_some() && criterion.is_none() {
            errors.push(format!(
                "{}: /entries does not hold one entry for one criterion",
                self.run_path
            ));
        }
        Ok(StoredSession {
            suite: suite.clone(),
            timestamp: self.timestamp,
            criterion,
            symbol: run
                .and_then(|run| run.entries.into_iter().next())
                .map(|entry| entry.symbol.as_str().to_owned()),
            run: self.run_path,
            document_missing: matches!(self.document, DocumentFile::Missing),
            document: self.document_path,
            violation,
            result,
            events: events.filter(|_| errors.is_empty()),
            error: (!errors.is_empty()).then(|| errors.join("; ")),
        })
    }
}

/// What a run says about the events of its session, or the member that is wrong.
fn events_of(run: &RunRecord) -> Result<Option<SessionEvents>, &'static str> {
    let entry = run.entries.first();
    SessionEvents::stated(entry.and_then(|entry| entry.config.as_ref()))
}

/// The names of the files that a suite has as runs or companions.
fn key_names<S: EvidenceSource + ?Sized>(
    source: &S,
    suite: &SuiteId,
) -> Result<BTreeSet<String>, EvidenceError> {
    let mut names = BTreeSet::new();
    for family in [RUNS_DIR, ANALYSIS_REPORTS_DIR] {
        names.extend(source.list_files(&suite_dir(family, suite))?);
    }
    Ok(names)
}

/// Read the sessions of one suite into `found`.
fn read_suite<S: EvidenceSource + ?Sized>(
    source: &S,
    suite: &SuiteId,
    reader: &Reader,
    found: &mut StoredSessions,
) -> Result<(), EvidenceError> {
    let files = key_names(source, suite)?
        .iter()
        .map(|name| Files::read(source, suite, name))
        .collect::<Result<Vec<_>, _>>()?;
    let beside_session = files.iter().any(Files::says_session);
    let mut sessions = Vec::new();
    let mut others = Vec::new();
    for file in files {
        if !file.says_session() && !file.may_be_session(beside_session) {
            others.extend([file.run_path, file.document_path]);
        } else if matches!(file.run, RunFile::Missing) {
            let fsl_version = match &file.document {
                DocumentFile::Read { text, .. } => {
                    read_result(reader.contracts()?, text.as_bytes())
                        .ok()
                        .map(|result| result.fsl_version)
                }
                DocumentFile::Missing | DocumentFile::Unreadable => None,
            };
            found.without_run.push(OrphanDocument {
                suite: suite.clone(),
                timestamp: file.timestamp,
                document: file.document_path,
                fsl_version,
            });
        } else {
            sessions.push(file.session(suite, reader)?);
        }
    }
    if !sessions.is_empty() {
        found.other_files.append(&mut others);
    }
    sessions.sort_by(|left, right| {
        let at = |session: &StoredSession| crate::timestamp::parse_timestamp(&session.timestamp);
        at(left)
            .cmp(&at(right))
            .then_with(|| left.timestamp.cmp(&right.timestamp))
    });
    found.sessions.append(&mut sessions);
    Ok(())
}

/// Every monitoring session of a store, by suite and then by time.
///
/// A session that is not accepted is in the list with what is wrong with it, so
/// that a damaged one never looks better than a sound one.
///
/// # Errors
///
/// [`EvidenceError::StoreIo`] when the store cannot be read.
#[implements("FR-280-AC-16", "FR-280-AC-17", "FR-280-AC-28")]
pub fn read_sessions<S: EvidenceSource + ?Sized>(
    source: &S,
) -> Result<StoredSessions, EvidenceError> {
    let mut suites = BTreeSet::new();
    for family in [RUNS_DIR, ANALYSIS_REPORTS_DIR] {
        suites.extend(source.list_directories(family)?);
    }
    let reader = Reader::default();
    let mut found = StoredSessions::default();
    for suite in suites {
        read_suite(source, &SuiteId::new(suite), &reader, &mut found)?;
    }
    Ok(found)
}

/// The sessions of one suite.
///
/// # Errors
///
/// Those of [`read_sessions`].
pub fn sessions_of<S: EvidenceSource + ?Sized>(
    source: &S,
    suite: &SuiteId,
) -> Result<StoredSessions, EvidenceError> {
    let mut found = StoredSessions::default();
    read_suite(source, suite, &Reader::default(), &mut found)?;
    Ok(found)
}

fn refuse(at: impl Into<String>, detail: impl Into<String>) -> EvidenceError {
    EvidenceError::MonitoringSession {
        at: at.into(),
        detail: detail.into(),
    }
}

/// Refuse a run or scan that is no session for a suite that holds one.
#[implements("FR-280-AC-27")]
pub(super) fn refuse_session_suite<S: EvidenceSource + ?Sized>(
    source: &S,
    suite: &SuiteId,
) -> Result<(), EvidenceError> {
    let found = sessions_of(source, suite)?;
    let document = found.without_run.first().map(|orphan| &orphan.document);
    match found
        .sessions
        .first()
        .map(|session| &session.run)
        .or(document)
    {
        Some(file) => Err(refuse(
            file.clone(),
            format!("{suite} holds monitoring sessions, and nothing else can be recorded in it"),
        )),
        None => Ok(()),
    }
}

/// What every session of one suite has in common. The version of the rule may change.
#[derive(Debug, Clone, Copy)]
pub struct SuiteSubject<'a> {
    /// The source.
    pub source: &'a str,
    /// The authority of the rule.
    pub authority: &'a str,
    /// The identity of the rule.
    pub identity: &'a str,
    /// The criterion.
    pub criterion: &'a str,
}

impl<'a> SuiteSubject<'a> {
    fn of(result: &'a SessionResult, criterion: &'a str) -> Self {
        Self {
            source: &result.source,
            authority: &result.rule.authority,
            identity: &result.rule.identity,
            criterion,
        }
    }

    /// The first thing a stored session does not have in common with it.
    fn difference(&self, session: &StoredSession) -> Option<&'static str> {
        if session
            .criterion
            .as_deref()
            .is_some_and(|criterion| criterion != self.criterion)
        {
            return Some("criterion");
        }
        if let Some(result) = &session.result {
            let stored = SuiteSubject::of(result, self.criterion);
            return if stored.source != self.source {
                Some("source")
            } else if stored.authority != self.authority || stored.identity != self.identity {
                Some("rule")
            } else {
                None
            };
        }
        // Without its document, the entry still names the source.
        let own = session_symbol(self.source, "");
        let symbol = session.symbol.as_deref();
        symbol
            .filter(|stored| !stored.starts_with(&own))
            .map(|_| "source")
    }
}

/// Refuse a suite that a session about `subject` may not be recorded in: one
/// with a run that cannot be read, with a run or scan that is no session, or
/// with a session about something else. Every run is checked, not only the
/// newest. Another version of the rule is no reason to refuse: a violation that a
/// monitor finds under it has to be stored.
///
/// A session whose document is missing or damaged is no reason to refuse,
/// because the monitoring has to go on.
///
/// # Errors
///
/// [`EvidenceError::MonitoringSession`] naming the file, or
/// [`EvidenceError::StoreIo`].
#[implements("FR-280-AC-13", "FR-280-AC-27", "FR-280-AC-55")]
pub fn check_session_suite<S: EvidenceSource + ?Sized>(
    source: &S,
    suite: &SuiteId,
    subject: SuiteSubject<'_>,
) -> Result<(), EvidenceError> {
    let other = |file: String| {
        refuse(
            file,
            format!("{suite} holds a record that is no monitoring session"),
        )
    };
    let directory = suite_dir(SCANS_DIR, suite);
    if let Some(name) = source.list_files(&directory)?.first() {
        return Err(other(format!("{directory}/{name}")));
    }
    let directory = suite_dir(RUNS_DIR, suite);
    for name in source.list_files(&directory)? {
        let files = Files::read(source, suite, &name)?;
        match &files.run {
            RunFile::Read { is_valid: true, .. } if files.says_session() => {}
            RunFile::Read { is_valid: true, .. } => return Err(other(files.run_path)),
            RunFile::Read { .. } | RunFile::Unreadable | RunFile::Missing => {
                return Err(refuse(files.run_path, "the run record cannot be read"));
            }
        }
    }
    for session in sessions_of(source, suite)?.sessions {
        if let Some(what) = subject.difference(&session) {
            return Err(refuse(
                session.run,
                format!("{suite} holds a session of another {what}"),
            ));
        }
    }
    Ok(())
}

/// Where a session was written, and whether it bound its criterion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionWritten {
    /// The run, from the root of the store.
    pub run_path: String,
    /// The document, from the root of the store.
    pub document_path: String,
    /// Whether it bound the criterion for the first time.
    pub is_newly_bound: bool,
}

/// Record a session whose events are not at hand, from its document. See
/// [`write_session_with_events`].
///
/// # Errors
///
/// Those of [`write_session_with_events`].
pub fn write_session<S: EvidenceSource + ?Sized>(
    source: &mut S,
    key: &SessionKey,
    result: &SessionResult,
    lineage: Option<EvidenceLineage>,
) -> Result<SessionWritten, EvidenceError> {
    write_session_with_events(source, key, result, None, lineage)
}

/// Record a session: its document first and then its run, so that a crash
/// between the two leaves the case that stops the audit. The same session again
/// changes nothing, and completes a pair of which one file is missing.
/// Without `events`, a run that is already there keeps what it says about them.
/// Values that `result` rules out are refused.
///
/// Only a session that supports the criterion binds it: a `pass` whose rule had
/// something to check.
///
/// # Errors
///
/// [`EvidenceError::MonitoringSession`] for a suite the session may not be
/// recorded in, [`EvidenceError::RecordIntegrity`] when the key is taken, and
/// [`EvidenceError::StoreIo`] when the write fails. Nothing is recorded then.
#[implements(
    "FR-280-AC-4",
    "FR-280-AC-17",
    "FR-280-AC-27",
    "FR-280-AC-28",
    "FR-280-AC-43",
    "FR-280-AC-44",
    "FR-280-AC-47",
    "FR-280-AC-56",
    "FR-030-AC-52"
)]
pub fn write_session_with_events<S: EvidenceSource + ?Sized>(
    source: &mut S,
    key: &SessionKey,
    result: &SessionResult,
    events: Option<&SessionEvents>,
    lineage: Option<EvidenceLineage>,
) -> Result<SessionWritten, EvidenceError> {
    let _lock = source.lock_store()?;
    check_session_suite(source, &key.suite, SuiteSubject::of(result, &key.criterion))?;
    let document = result.bytes()?;
    let run_path = record_path(RUNS_DIR, &key.suite, &key.timestamp);
    let stored = match text_of(source, &run_path)? {
        FileText::Read(text) if events.is_none() => decode::<RunRecord>(&run_path, &text)
            .ok()
            .and_then(|run| events_of(&run).ok().flatten()),
        _ => None,
    };
    let events = events.or(stored.as_ref());
    if let Some(fault) = events.and_then(|events| events.ruled_out_by(result)) {
        return Err(EvidenceError::MonitoringSession {
            at: run_path,
            detail: fault,
        });
    }
    let digest = quoin_store::attachment::sha256_hex(&document);
    let run = session_run_with_events(key, result, &digest, events);
    run.validate()?;
    let document_path = record_path(ANALYSIS_REPORTS_DIR, &key.suite, &key.timestamp);
    refuse_timestamp_alias::<S, RunRecord>(source, &run, &run_path)?;
    let run_bytes = canonical_bytes_of("run record", &run)?;
    let taken = |path: &str| EvidenceError::RecordIntegrity {
        what: "monitoring session",
        path: path.to_owned(),
        note: "; existing bytes were not overwritten",
    };
    // Both are looked at before either is written.
    for (path, bytes) in [(&document_path, &document), (&run_path, &run_bytes)] {
        match text_of(source, path)? {
            FileText::Missing => {}
            FileText::Read(text) if text.as_bytes() == bytes.as_slice() => {}
            FileText::Read(_) | FileText::Unreadable => return Err(taken(path)),
        }
    }
    let mut bindings = read_bindings(source)?.bindings;
    // The suite holds nothing but sessions, so the symbol of a clause that was replaced
    // goes.
    let is_own = |binding: &&mut Binding| {
        binding.obligation.as_str() == key.criterion && binding.suite == key.suite
    };
    for binding in bindings.iter_mut().filter(is_own) {
        binding.symbols.clear();
    }
    let is_new_document = source.publish(&document_path, &document)?;
    let mut is_new_run = false;
    let mut is_newly_bound = false;
    let publish = || -> Result<(), EvidenceError> {
        is_new_run = source.publish(&run_path, &run_bytes)?;
        if !is_support(result, events) {
            return Ok(());
        }
        let outcome = bind(
            &bindings,
            &Binding {
                obligation: ObligationId::new(&key.criterion),
                suite: key.suite.clone(),
                symbols: run
                    .entries
                    .iter()
                    .map(|entry| entry.symbol.clone())
                    .collect(),
                // No source test backs a session (FR-030-AC-52).
                origins: BTreeMap::new(),
                files: BTreeMap::new(),
                lineage,
            },
        );
        is_newly_bound = outcome.created;
        write_bindings(source, &outcome.bindings)
    };
    if let Err(error) = publish() {
        // The run first: a document alone stops the audit.
        if is_new_run {
            source.remove(&run_path)?;
        }
        if is_new_document {
            source.remove(&document_path)?;
        }
        return Err(error);
    }
    Ok(SessionWritten {
        run_path,
        document_path,
        is_newly_bound,
    })
}

/// The files that the Inspection attestations of a store list, from the root of
/// the store. No signature is checked.
///
/// # Errors
///
/// [`EvidenceError::MonitoringSession`] naming an attestation that cannot be
/// read: nobody can say what it lists. [`EvidenceError::StoreIo`] when the store
/// cannot be read.
pub fn attested_files<S: EvidenceSource + ?Sized>(
    source: &S,
) -> Result<BTreeSet<String>, EvidenceError> {
    let mut files = BTreeSet::new();
    for name in source.list_files(INSPECTIONS_DIR)? {
        let path = format!("{INSPECTIONS_DIR}/{name}");
        let value = match text_of(source, &path)? {
            FileText::Read(text) => serde_json::from_str::<Value>(&text).ok(),
            FileText::Missing | FileText::Unreadable => None,
        };
        let Some(value) = value else {
            return Err(refuse(path, "the inspection attestation cannot be read"));
        };
        let targets = value.get("targets").and_then(Value::as_array);
        files.extend(
            targets
                .into_iter()
                .flatten()
                .filter_map(|target| target.get("material")?.as_array())
                .flatten()
                .filter_map(Value::as_str)
                .map(|path| path.strip_prefix(STORE).unwrap_or(path).to_owned()),
        );
    }
    Ok(files)
}

/// Where the store holds Inspection attestations.
const INSPECTIONS_DIR: &str = "inspections";
