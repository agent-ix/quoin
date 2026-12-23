// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Retention: keep the latest record per suite, the runs that `audit` and `matrix`
//! still speak about, and what another record of the store names.

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;
use serde_json::{Value, json};

use crate::error::EvidenceError;
use crate::monitoring::{SessionKey, StoredSession, collectable, session_run};
use crate::paths::{
    ANALYSIS_REPORTS_DIR, RUNS_DIR, SCANS_DIR, bindings_path, inspections_path, record_path,
    suite_dir,
};
use crate::source::EvidenceSource;
use crate::store::codec::{canonical_bytes_of, decode};
use crate::store::graph::read_bindings;
use crate::store::monitoring::sessions_of;
use crate::store::policy_analysis::read_policy_analyses;
use crate::store::records::{StoredRecord, list, list_recorded_suites};
use crate::timestamp::{TimestampKey, parse_timestamp};
use crate::types::{
    Binding, FindingRecord, MUTATION_SCORE_METRIC, Outcome, RunEntry, RunRecord,
    STORE_SCHEMA_VERSION,
};

/// Where `gc` records what it retired (FR-030-AC-23).
const RETIRED_DIR: &str = "retired";

/// How many same-named retirement logs `gc` will tell apart before refusing.
const MAX_LOG_NAMES: u32 = 1000;

/// A record that `gc` could read, with its file name and its instant.
struct Readable<T> {
    name: String,
    at: TimestampKey,
    record: T,
}

/// What the other records of the store say about its runs and scans.
struct References {
    /// The runs, scans and companion documents that one of them names by its path.
    named: BTreeSet<String>,
    bindings: Vec<Binding>,
}

/// What a retired record said, kept after the record itself is gone.
trait Retire: StoredRecord + Sized {
    /// The record's own counts, beside its path, suite and timestamp.
    fn facts(&self) -> Value;

    /// Add to `kept` what the readers of the store still need, and what the records
    /// in it need. `kept` holds positions in `records`, which is ordered from the
    /// oldest to the newest. `bindings` are those of the suite.
    fn keep_needed(
        _records: &[Readable<Self>],
        _bindings: &[&Binding],
        _kept: &mut BTreeSet<usize>,
    ) {
    }
}

impl Retire for RunRecord {
    fn facts(&self) -> Value {
        let count = |wanted: Outcome| {
            self.entries
                .iter()
                .filter(|entry| entry.outcome == wanted)
                .count()
        };
        json!({
            "tool": self.tool,
            "passed": count(Outcome::Pass),
            "failed": count(Outcome::Fail),
            "skipped": count(Outcome::Skip),
            "errored": count(Outcome::Error),
        })
    }

    /// The latest run of each failure that stands, and the latest pass that ended
    /// a failure of a kept run. Without that pass the failure would stand again.
    ///
    /// A failure ends by the rule of the audit (FR-032-AC-25): a strictly later
    /// run of the suite passes the same symbol, at the same path when both
    /// entries carry one, and without a path while the runs name at most one file
    /// for it. A symbol with several files and a standing failure keeps the latest
    /// run of each file, or it would read as a symbol with one.
    /// A failure without a trace id is kept as well, because
    /// only the source can say which criterion it belongs to.
    #[implements("FR-030-AC-53", "FR-030-AC-54")]
    fn keep_needed(records: &[Readable<Self>], bindings: &[&Binding], kept: &mut BTreeSet<usize>) {
        let mut passes: BTreeMap<_, BTreeMap<_, _>> = BTreeMap::new();
        for (index, run) in records.iter().enumerate() {
            let entries = run.record.entries.iter();
            for entry in entries.filter(|entry| entry.outcome == Outcome::Pass) {
                let paths = passes.entry(&entry.symbol).or_default();
                paths.insert(entry.path.as_deref(), (run.at, index));
            }
        }
        // The latest run that names each file of a symbol.
        let mut files: BTreeMap<_, BTreeMap<_, usize>> = BTreeMap::new();
        for (index, run) in records.iter().enumerate() {
            let entries = run.record.entries.iter();
            for entry in entries.filter(|entry| entry.outcome != Outcome::Skip) {
                let named = files.entry(&entry.symbol).or_default();
                if let Some(path) = entry.path.as_deref() {
                    named.insert(path, index);
                }
            }
        }
        let ending = |at: TimestampKey, failure: &RunEntry| {
            let own = failure.path.as_deref();
            let is_one_file = files.get(&failure.symbol).is_none_or(|it| it.len() < 2);
            let paths = passes.get(&failure.symbol).into_iter().flatten();
            paths
                .filter(|(path, (pass, _))| {
                    let is_nameless = path.is_none() || own.is_none();
                    *pass > at && ((is_nameless && is_one_file) || **path == own && !is_nameless)
                })
                .map(|(_, pass)| *pass)
                .max()
        };
        let mut standing = BTreeMap::new();
        for (index, run) in records.iter().enumerate() {
            for entry in failures(&run.record) {
                if ending(run.at, entry).is_some() {
                    continue;
                }
                let ids: BTreeSet<&String> = entry.trace_ids.iter().flatten().collect();
                let failure = (run.at, entry.outcome, index);
                let last = standing
                    .entry((&entry.symbol, &entry.path, ids))
                    .or_insert(failure);
                *last = (*last).max(failure);
            }
        }
        let failed = standing.keys().filter_map(|(symbol, ..)| files.get(symbol));
        kept.extend(
            failed
                .filter(|named| named.len() > 1)
                .flat_map(|named| named.values().copied()),
        );
        kept.extend(standing.into_values().map(|(.., index)| index));
        kept.extend(named_by_the_matrix(records));
        kept.extend(
            bindings
                .iter()
                .filter_map(|binding| newest_bound(records, binding)),
        );
        let mut unread: Vec<usize> = kept.iter().copied().collect();
        while let Some(run) = unread.pop().and_then(|index| records.get(index)) {
            let ended = failures(&run.record).filter_map(|entry| ending(run.at, entry));
            for (_, pass) in ended {
                if kept.insert(pass) {
                    unread.push(pass);
                }
            }
        }
    }
}

/// The older runs that decide what `quoin matrix` says of a criterion beside the
/// newest run (FR-153-AC-5): the latest pass of a test that did not pass in the
/// newest run, the latest run that names a criterion which the newest one does not
/// name, and every run that shares its instant with another one. Without one of
/// two such runs the other would count, and no run says which of them is right.
#[implements("FR-030-AC-56")]
fn named_by_the_matrix(records: &[Readable<RunRecord>]) -> BTreeSet<usize> {
    let mut kept = BTreeSet::new();
    let mut superseding = BTreeSet::new();
    let mut named = BTreeSet::new();
    let mut later: Option<TimestampKey> = None;
    for (index, run) in records.iter().enumerate().rev() {
        if later == Some(run.at) {
            kept.extend([index, index + 1]);
        }
        let is_newest = later.replace(run.at).is_none();
        for entry in &run.record.entries {
            for id in entry.trace_ids.iter().flatten() {
                let test = (&entry.symbol, id);
                if is_newest {
                    named.insert(id);
                    if entry.outcome != Outcome::Pass {
                        superseding.insert(test);
                    }
                    continue;
                }
                let is_superseded = entry.outcome == Outcome::Pass && superseding.remove(&test);
                if named.insert(id) || is_superseded {
                    kept.insert(index);
                }
            }
        }
    }
    kept
}

/// The newest run that holds a test of the binding, whatever its outcome and its
/// trace ids. `quoin matrix` and `quoin advise` name it as the run that backs the
/// criterion (FR-115-AC-30).
#[implements("FR-030-AC-56")]
fn newest_bound(records: &[Readable<RunRecord>], binding: &Binding) -> Option<usize> {
    records.iter().rposition(|run| {
        let mut entries = run.record.entries.iter();
        entries.any(|entry| binding.symbols.contains(&entry.symbol))
    })
}

/// The failures of a run that a criterion can depend on. A surviving mutant
/// without a trace id is none: no reader joins it to a criterion (FR-032-AC-30).
fn failures(run: &RunRecord) -> impl Iterator<Item = &RunEntry> {
    run.entries.iter().filter(|entry| {
        let is_mutant = entry.metric.as_deref() == Some(MUTATION_SCORE_METRIC);
        matches!(entry.outcome, Outcome::Fail | Outcome::Error)
            && !(is_mutant && entry.trace_ids.iter().flatten().next().is_none())
    })
}

impl Retire for FindingRecord {
    fn facts(&self) -> Value {
        json!({ "tool": self.tool, "findings": self.findings.len() })
    }
}

/// Delete the runs and scans that a newer one of their suite supersedes. Returns
/// the deleted store-relative paths, sorted.
///
/// "Latest" is the newest by parsed UTC instant read from the record, whatever
/// the file is called, so a store written under an older naming scheme is safe.
///
/// An older run stays while the audit needs it: `gc` never changes which recorded
/// failures stand (FR-030-AC-53). A failure stands until a later run of its suite
/// passes its test, so deleting its last run would end it without a pass. The same
/// holds for what `quoin matrix` says of a criterion (FR-030-AC-56). A record also
/// stays while another record of the store names its path (FR-030-AC-55). When a
/// file that could name one cannot be read, nothing is deleted.
///
/// Of the scans only the newest stays. Walking only `runs/` left every scan
/// record on disk forever, so a store with scan suites grew without bound while
/// `gc` reported it had collected everything (SR-005 FND-004).
///
/// Before anything is removed, `gc` publishes `retired/<first path>.json`
/// naming every record it is about to delete, with its suite, timestamp, tool
/// and outcome counts. Deleting a superseded failure used to leave no trace
/// that it had existed (PLAT-1791; 21 CFR 11.10(e)). The log is written first
/// and is keyed on its first retired path (suffixed when that name already holds a
/// different log), so a `gc` interrupted mid-delete and repeated completes. A record that cannot be
/// read is kept: `gc` does not delete what it cannot
/// characterise, and it names the file in `skipped`. A suite with any record it
/// cannot read has nothing collected from that family: the unreadable file may
/// be the newest, and deleting the readable ones around it could leave no
/// evidence of the suite at all. `gc` holds the store lock while it runs.
///
/// A suite of monitoring sessions has its own rule: every violation, the two
/// newest sessions and every session that another record names are kept. Nothing of
/// the suite is collected while one of its sessions is not accepted and while they
/// name more than one criterion (FR-280-AC-22).
///
/// Mock inspections are deliberately **not** collected, matching the retained
/// behaviour: an inspection record is the only evidence anybody looked, and
/// there is no second place that fact is written.
///
/// # Errors
///
/// [`EvidenceError::StoreIo`] when a directory cannot be listed or a file
/// cannot be removed.
pub fn gc<S: EvidenceSource + ?Sized>(
    source: &mut S,
    dry_run: bool,
    skipped: &mut Vec<String>,
) -> Result<Vec<String>, EvidenceError> {
    let _lock = source.lock_store()?;
    let mut deleted = Vec::new();
    let mut retired = Vec::new();
    let references = references(source, skipped)?;
    for suite in list_recorded_suites(source)? {
        let sessions = sessions_of(source, &suite)?.sessions;
        if !sessions.is_empty() {
            let references = references.as_ref();
            collect_sessions(&sessions, references, skipped, &mut deleted, &mut retired);
            continue;
        }
        let Some(references) = &references else {
            continue;
        };
        let before_runs = deleted.len();
        collect::<S, RunRecord>(
            source,
            &suite,
            references,
            skipped,
            &mut deleted,
            &mut retired,
        )?;
        let removed_runs = deleted.get(before_runs..).unwrap_or_default().to_vec();
        for run in &removed_runs {
            if let Some(suffix) = run.strip_prefix("runs/") {
                let projection = format!("{ANALYSIS_REPORTS_DIR}/{suffix}");
                if source.read(&projection)?.is_some() {
                    deleted.push(projection);
                }
            }
        }
        collect::<S, FindingRecord>(
            source,
            &suite,
            references,
            skipped,
            &mut deleted,
            &mut retired,
        )?;
    }
    if !dry_run {
        publish_retirement_log(source, &mut deleted, &retired)?;
        for path in &deleted {
            source.remove(path)?;
        }
    }
    deleted.sort();
    Ok(deleted)
}

/// What the other records of the store say about runs and scans, or `None` when one
/// of those records cannot be read: nobody can say what it names.
///
/// A retirement log names what is gone, so it keeps nothing.
#[implements("FR-030-AC-55")]
fn references<S: EvidenceSource + ?Sized>(
    source: &S,
    skipped: &mut Vec<String>,
) -> Result<Option<References>, EvidenceError> {
    let skipped_before = skipped.len();
    let mut named = BTreeSet::new();
    let mut directories = vec![String::new()];
    let mut files = vec![inspections_path()];
    while let Some(directory) = directories.pop() {
        let inside = |name: String| match directory.as_str() {
            "" => name,
            directory => format!("{directory}/{name}"),
        };
        files.extend(source.list_files(&directory)?.into_iter().map(inside));
        let below = source.list_directories(&directory)?.into_iter().map(inside);
        directories.extend(below.filter(|path| {
            ![RUNS_DIR, SCANS_DIR, ANALYSIS_REPORTS_DIR, RETIRED_DIR].contains(&path.as_str())
        }));
    }
    for path in files {
        let text = match source.read(&path) {
            Ok(Some(text)) => text,
            Ok(None) => continue,
            Err(EvidenceError::StoreRead { .. }) => {
                skipped.push(path);
                continue;
            }
            Err(other) => return Err(other),
        };
        if path == inspections_path() {
            named.extend(record_paths(&text));
        } else if let Ok(value) = serde_json::from_str::<Value>(&text) {
            // Written again, so that an escaped slash is a slash.
            named.extend(record_paths(&value.to_string()));
        } else {
            skipped.push(path);
        }
    }
    if skipped.len() > skipped_before {
        return Ok(None);
    }
    let bindings = match read_bindings(source) {
        Ok(graph) => graph.bindings,
        Err(EvidenceError::StoreRead { .. }) => {
            skipped.push(bindings_path());
            return Ok(None);
        }
        Err(other) => return Err(other),
    };
    named.extend(damaged_analyses(source, skipped)?);
    Ok(Some(References { named, bindings }))
}

/// The runs with a companion document that cannot be read or does not match its
/// run. `quoin matrix` reports each of them, and `gc` does not delete what it
/// cannot characterise.
#[implements("FR-030-AC-56")]
fn damaged_analyses<S: EvidenceSource + ?Sized>(
    source: &S,
    skipped: &mut Vec<String>,
) -> Result<BTreeSet<String>, EvidenceError> {
    let mut damaged = BTreeSet::new();
    for suite in source.list_directories(ANALYSIS_REPORTS_DIR)? {
        for name in source.list_files(&format!("{ANALYSIS_REPORTS_DIR}/{suite}"))? {
            let path = format!("{ANALYSIS_REPORTS_DIR}/{suite}/{name}");
            let is_json = match source.read(&path) {
                Ok(text) => text.is_none_or(|text| serde_json::from_str::<Value>(&text).is_ok()),
                Err(EvidenceError::StoreRead { .. }) => false,
                Err(other) => return Err(other),
            };
            if !is_json {
                damaged.insert(path);
            }
        }
    }
    for analysis in read_policy_analyses(source)? {
        let run = record_path(RUNS_DIR, &analysis.suite, &analysis.timestamp);
        let companion = record_path(ANALYSIS_REPORTS_DIR, &analysis.suite, &analysis.timestamp);
        if analysis.record.is_err() && !damaged.contains(&companion) {
            damaged.insert(run);
        }
    }
    skipped.extend(damaged.iter().cloned());
    Ok(damaged)
}

/// The file of every `<family>/<suite>/<timestamp>` in a text, with or without
/// `.json` after it and whatever stands before it: a path from the root of the
/// store or of the repository, or `evidence://runs/SUITE-1/<timestamp>`.
fn record_paths(text: &str) -> Vec<String> {
    let mut paths = Vec::new();
    for family in [RUNS_DIR, SCANS_DIR, ANALYSIS_REPORTS_DIR] {
        for (at, _) in text.match_indices(&format!("{family}/")) {
            let mut parts = text.get(at..).unwrap_or_default().splitn(3, '/').skip(1);
            let (Some(suite), Some(file)) = (parts.next(), parts.next()) else {
                continue;
            };
            // The characters that a file name is written in (`record_stem`).
            let of_a_name = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '~';
            let stem = file.split(|c| !of_a_name(c)).next().unwrap_or_default();
            // A suite id is in one JSON string and on one line.
            if !suite.contains(['"', '\n']) {
                paths.push(format!("{family}/{suite}/{stem}.json"));
            }
        }
    }
    paths
}

/// Collect the sessions of one suite that decide nothing. No signature is
/// checked here, so every attestation on disk protects what it lists.
#[implements("FR-280-AC-22", "FR-030-AC-51", "FR-030-AC-55")]
fn collect_sessions(
    sessions: &[StoredSession],
    references: Option<&References>,
    skipped: &mut Vec<String>,
    deleted: &mut Vec<String>,
    retired: &mut Vec<(String, Value)>,
) {
    skipped.extend(
        sessions
            .iter()
            .filter(|session| session.error.is_some())
            .map(|session| session.run.clone()),
    );
    let criteria: BTreeSet<_> = sessions
        .iter()
        .map(|session| session.criterion.as_deref())
        .collect();
    let standings: Vec<_> = sessions
        .iter()
        .map(|session| session.standing(false))
        .collect();
    // Without the last session about one of them, that criterion would lose the
    // suite and what keeps it from being healthy.
    if criteria.len() > 1 {
        return;
    }
    let Some(References { named, .. }) = references else {
        return;
    };
    let collectable = collectable(&standings);
    for (index, session) in sessions.iter().enumerate() {
        let (true, Some(result), Some(criterion)) = (
            collectable.contains(&index),
            &session.result,
            &session.criterion,
        ) else {
            continue;
        };
        if session.files().any(|file| named.contains(file)) {
            continue;
        }
        let key = SessionKey {
            suite: session.suite.clone(),
            timestamp: session.timestamp.clone(),
            criterion: criterion.clone(),
        };
        let run = session_run(&key, result, "");
        retired.push((session.run.clone(), facts_of(&run, &session.run)));
        deleted.extend(session.files().map(str::to_owned));
    }
}

/// The facts of a record with its path, suite and timestamp.
fn facts_of<T: Retire>(record: &T, path: &str) -> Value {
    let mut facts = record.facts();
    if let Some(object) = facts.as_object_mut() {
        object.insert("path".to_owned(), json!(path));
        object.insert("suite".to_owned(), json!(record.suite().as_str()));
        object.insert("timestamp".to_owned(), json!(record.timestamp()));
    }
    facts
}

fn publish_retirement_log<S: EvidenceSource + ?Sized>(
    source: &mut S,
    deleted: &mut [String],
    retired: &[(String, Value)],
) -> Result<(), EvidenceError> {
    deleted.sort();
    let mut records: Vec<&(String, Value)> = retired.iter().collect();
    records.sort_by(|a, b| a.0.cmp(&b.0));
    let Some((first, _)) = records.first() else {
        return Ok(());
    };
    let projections: Vec<&String> = deleted
        .iter()
        .filter(|path| path.starts_with(ANALYSIS_REPORTS_DIR))
        .collect();
    let log = json!({
        "schemaVersion": STORE_SCHEMA_VERSION,
        "retired": records.iter().map(|(_, facts)| facts).collect::<Vec<_>>(),
        "projections": projections,
    });
    let bytes = canonical_bytes_of("retirement log", &log)?;
    let name = first.trim_end_matches(".json").replace('/', "-");
    // The first retired path names the log. A later `gc` can retire a different
    // set under the same first path (an interrupted gc, or a key recorded again
    // after being collected); that is a new log, never a refusal that would
    // block collection for good. Identical bytes are the interrupted-and-
    // repeated case and publish as a no-op.
    for attempt in 0..MAX_LOG_NAMES {
        let suffix = if attempt == 0 {
            String::new()
        } else {
            format!("-{attempt}")
        };
        match source.publish(&format!("{RETIRED_DIR}/{name}{suffix}.json"), &bytes) {
            Ok(_) => return Ok(()),
            Err(EvidenceError::RecordIntegrity { .. }) => {}
            Err(other) => return Err(other),
        }
    }
    Err(EvidenceError::RecordIntegrity {
        what: "retirement log names exhausted",
        path: format!("{RETIRED_DIR}/{name}.json"),
        note: "",
    })
}

fn collect<S, T>(
    source: &S,
    suite: &crate::ids::SuiteId,
    references: &References,
    skipped: &mut Vec<String>,
    deleted: &mut Vec<String>,
    retired: &mut Vec<(String, Value)>,
) -> Result<(), EvidenceError>
where
    S: EvidenceSource + ?Sized,
    T: Retire + serde::de::DeserializeOwned,
{
    let names = list::<S, T>(source, suite)?;
    // The newest record is chosen by the timestamp read from each file, never
    // by its name, so a file under any older naming scheme is still weighed.
    let directory = suite_dir(T::FAMILY, suite);
    let skipped_before = skipped.len();
    let mut readable: Vec<Readable<T>> = Vec::new();
    for name in &names {
        let path = format!("{directory}/{name}");
        let text = match source.read(&path) {
            Ok(Some(text)) => text,
            Ok(None) | Err(EvidenceError::StoreRead { .. }) => {
                skipped.push(path);
                continue;
            }
            Err(other) => return Err(other),
        };
        match decode::<T>(&path, &text) {
            Ok(record)
                if record.validate().is_ok()
                    && record.suite() == suite
                    && crate::paths::record_path(T::FAMILY, record.suite(), record.timestamp())
                        == path =>
            {
                if let Some(at) = parse_timestamp(record.timestamp()) {
                    let name = name.clone();
                    readable.push(Readable { name, at, record });
                } else {
                    skipped.push(path);
                }
            }
            Ok(_) | Err(EvidenceError::StoreRead { .. }) => skipped.push(path),
            Err(other) => return Err(other),
        }
    }
    if skipped.len() > skipped_before {
        return Ok(());
    }
    readable.sort_by(|left, right| (left.at, &left.name).cmp(&(right.at, &right.name)));
    let companions = suite_dir(ANALYSIS_REPORTS_DIR, suite);
    let is_named = |name: &String| {
        [&directory, &companions]
            .iter()
            .any(|at| references.named.contains(&format!("{at}/{name}")))
    };
    let newest = readable.len().checked_sub(1);
    let mut kept: BTreeSet<usize> = newest.into_iter().collect();
    kept.extend((0..readable.len()).filter(|index| {
        readable
            .get(*index)
            .is_some_and(|record| is_named(&record.name))
    }));
    let bindings = references.bindings.iter();
    let bindings: Vec<_> = bindings.filter(|binding| binding.suite == *suite).collect();
    T::keep_needed(&readable, &bindings, &mut kept);
    for (index, Readable { name, record, .. }) in readable.iter().enumerate() {
        if kept.contains(&index) {
            continue;
        }
        let path = format!("{directory}/{name}");
        retired.push((path.clone(), facts_of(record, &path)));
        deleted.push(path);
    }
    Ok(())
}

/// The two families `gc` collects, named so a test can assert the population is
/// not empty.
pub const COLLECTED_FAMILIES: [&str; 2] = [RUNS_DIR, SCANS_DIR];
