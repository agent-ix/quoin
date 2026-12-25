// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Retention: keep the latest record per suite, the runs that `audit` and `matrix`
//! still speak about, and what another record of the store names.

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;
use serde_json::{Value, json};

use crate::error::EvidenceError;
use crate::ids::{SuiteId, SymbolId};
use crate::paths::{
    ANALYSIS_REPORTS_DIR, COVERAGE_DIR, RUNS_DIR, SCANS_DIR, TEST_FILES_DIR, bindings_path,
    inspections_path, record_path, suite_dir, test_files_path,
};
use crate::results::is_unclear_path;
use crate::source::EvidenceSource;
use crate::store::codec::{canonical_bytes_of, decode};
use crate::store::graph::read_bindings;
use crate::store::history::Endings;
use crate::store::monitoring::sessions_of;
use crate::store::policy_analysis::read_policy_analyses;
use crate::store::records::{StoredRecord, list, list_recorded_suites};
use crate::store::test_files::{TestFiles, read_test_files, write_test_files};
use crate::timestamp::{TimestampKey, is_ahead_of_clock, parse_timestamp};
use crate::types::{
    Binding, CoverageRecord, FindingRecord, MUTATION_SCORE_METRIC, Outcome, RunEntry, RunRecord,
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
    /// oldest to the newest. `bindings` are those of the suite, and `files` what an
    /// earlier `gc` kept of the files of its tests.
    fn keep_needed(
        _records: &[Readable<Self>],
        _bindings: &[&Binding],
        _files: &TestFiles,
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

    /// The latest run of each failure that stands, what every failure of a kept run is
    /// judged with, and the runs that say a bound test carried its tag.
    ///
    /// A failure ends here by the rule of the audit on the paths as stored
    /// ([`Endings`]). The audit resolves those paths and drops a file that the test
    /// has left, and a later run can name another file. Both change which passes end a
    /// failure, so [`judged_with`] does not depend on whether it stands now. A failure
    /// without a trace id is kept as well, because only the source can say which
    /// criterion it belongs to.
    #[implements("FR-030-AC-53", "FR-030-AC-54", "FR-030-AC-56", "FR-030-AC-69")]
    fn keep_needed(
        records: &[Readable<Self>],
        bindings: &[&Binding],
        files: &TestFiles,
        kept: &mut BTreeSet<usize>,
    ) {
        let runs = records.iter().map(|run| (run.at, &run.record));
        let endings = Endings::of(runs, files);
        let mut standing = BTreeMap::new();
        let mut last_failed = BTreeMap::<_, BTreeMap<_, _>>::new();
        for (index, run) in records.iter().enumerate() {
            for entry in failures(&run.record) {
                let paths = last_failed.entry(&entry.symbol).or_default();
                paths.insert(entry.path.as_deref(), index);
                // A later run can name another file, and then a pass at the same
                // unclear path has not ended the failure.
                let is_unclear = entry.path.as_deref().is_some_and(is_unclear_path);
                if !is_unclear && endings.ending(run.at, entry).is_some() {
                    continue;
                }
                let ids: BTreeSet<&String> = entry.trace_ids.iter().flatten().collect();
                let failure = (run.at, entry.outcome, index);
                // Once for the failure, and once for each criterion its test carried.
                let carried = entry.found_in_source.iter().flatten().map(Some);
                for tag in std::iter::once(None).chain(carried) {
                    let key = (&entry.symbol, &entry.path, ids.clone(), tag);
                    let last = standing.entry(key).or_insert(failure);
                    *last = (*last).max(failure);
                }
            }
        }
        kept.extend(standing.into_values().map(|(.., index)| index));
        kept.extend(named_by_the_matrix(records));
        for binding in bindings {
            kept.extend(newest_bound(records, binding));
            let symbols = binding.symbols.iter();
            kept.extend(symbols.filter_map(|symbol| origin_run(records, binding, symbol)));
        }
        let mut unread: Vec<usize> = kept.iter().copied().collect();
        while let Some(run) = unread.pop().and_then(|index| records.get(index)) {
            for entry in failures(&run.record) {
                let failed = last_failed.get(&entry.symbol).into_iter().flatten();
                let needed = judged_with(&endings, run.at, &entry.symbol);
                for index in needed.chain(failed.map(|(_, index)| *index)) {
                    if kept.insert(index) {
                        unread.push(index);
                    }
                }
            }
        }
    }
}

/// The runs that decide whether a failure of `symbol` at the instant `at` stands, now
/// or after a later run: the latest later pass of each path, the latest run that names
/// each file, and the latest run in which each file stood beside another one.
#[implements("FR-030-AC-53", "FR-030-AC-54")]
fn judged_with(
    endings: &Endings<'_, TimestampKey>,
    at: TimestampKey,
    symbol: &SymbolId,
) -> impl Iterator<Item = usize> {
    let files = [&endings.files, &endings.shared].map(|runs| runs.get(symbol));
    let files = files.into_iter().flatten().flat_map(BTreeMap::values);
    endings.passes_after(at, symbol).chain(files.copied())
}

/// The run that a recording takes the origin of `symbol` from when `binding` holds
/// none (FR-030-AC-69): the latest one in which it passed with the tag, and without
/// such a run the latest one that says it passed without.
#[implements("FR-030-AC-69")]
fn origin_run(
    records: &[Readable<RunRecord>],
    binding: &Binding,
    symbol: &SymbolId,
) -> Option<usize> {
    let passed = records.iter().enumerate().flat_map(|(index, run)| {
        let entries = run.record.entries.iter();
        entries
            .filter(|entry| entry.outcome == Outcome::Pass && entry.symbol == *symbol)
            .filter_map(move |entry| {
                let tagged = entry.found_in_source.as_ref()?;
                Some((tagged.contains(binding.obligation.as_str()), index))
            })
    });
    passed.max().map(|(_, index)| index)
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

impl Retire for CoverageRecord {
    #[implements("FR-290-AC-16")]
    fn facts(&self) -> Value {
        json!({ "tool": self.tool, "files": self.files.len() })
    }
}

/// Delete the runs, scans and coverage records that a newer one of their suite
/// supersedes. Returns
/// the deleted store-relative paths, sorted.
///
/// "Latest" is the newest by parsed UTC instant read from the record, whatever
/// the file is called, so a store written under an older naming scheme is safe.
///
/// An older run stays while the audit needs it: `gc` never changes which recorded
/// failures stand (FR-030-AC-53). A failure stands until a later run of its suite
/// passes its test, so deleting its last run would end it without a pass, and so would
/// deleting the run that names its file (FR-030-AC-54). Of every test, the runs it
/// deletes leave at most two of the files that they name in `test-files/<suite>.json`,
/// written before anything is deleted: a later failure without a path is judged as
/// beside those runs (FR-030-AC-79). A suite whose file of them cannot be read has no
/// run collected. The same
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
/// Nothing of a suite of monitoring sessions is removed: only the sessions
/// themselves show whether one follows another (FR-280-AC-22). Those that are not
/// accepted are named in `skipped`.
///
/// Mock inspections are deliberately **not** collected, matching the retained
/// behaviour: an inspection record is the only evidence anybody looked, and
/// there is no second place that fact is written.
///
/// # Errors
///
/// [`EvidenceError::StoreIo`] when a directory cannot be listed or a file
/// cannot be removed.
#[implements("FR-280-AC-22", "FR-030-AC-51")]
pub fn gc<S: EvidenceSource + ?Sized>(
    source: &mut S,
    dry_run: bool,
    skipped: &mut Vec<String>,
) -> Result<Vec<String>, EvidenceError> {
    let _lock = source.lock_store()?;
    let mut deleted = Vec::new();
    let mut retired = Vec::new();
    let references = references(source, skipped)?;
    let mut collectable = Vec::new();
    for suite in list_recorded_suites(source)? {
        let sessions = sessions_of(source, &suite)?.sessions;
        if !sessions.is_empty() {
            let damaged = sessions
                .into_iter()
                .filter(|session| session.error.is_some());
            skipped.extend(damaged.map(|session| session.run));
            continue;
        }
        collectable.push(suite);
    }
    let Some(mut references) = references else {
        return finish(source, dry_run, deleted, &retired, &[]);
    };
    let none = TestFiles::default();
    // Scans first: a run that a kept scan names is kept, whatever its suite.
    for suite in &collectable {
        let mut collecting = Collecting {
            references: &references,
            files: &none,
            skipped: &mut *skipped,
            deleted: &mut deleted,
            retired: &mut retired,
        };
        collect::<S, FindingRecord>(source, suite, &mut collecting)?;
        collect::<S, CoverageRecord>(source, suite, &mut collecting)?;
    }
    references
        .named
        .extend(runs_named_by_scans(source, &deleted)?);
    let mut test_files = Vec::new();
    for suite in &collectable {
        let files = match read_test_files(source, suite) {
            Ok(files) => files,
            Err(EvidenceError::StoreRead { .. }) => {
                skipped.push(test_files_path(suite));
                continue;
            }
            Err(other) => return Err(other),
        };
        let before_runs = deleted.len();
        let mut collecting = Collecting {
            references: &references,
            files: &files,
            skipped: &mut *skipped,
            deleted: &mut deleted,
            retired: &mut retired,
        };
        let removed = collect::<S, RunRecord>(source, suite, &mut collecting)?;
        let kept = files.with(removed.iter());
        if kept != files {
            test_files.push((suite.clone(), kept));
        }
        let removed_runs = deleted.get(before_runs..).unwrap_or_default().to_vec();
        for run in &removed_runs {
            if let Some(suffix) = run.strip_prefix("runs/") {
                let projection = format!("{ANALYSIS_REPORTS_DIR}/{suffix}");
                if source.read(&projection)?.is_some() {
                    deleted.push(projection);
                }
            }
        }
    }
    finish(source, dry_run, deleted, &retired, &test_files)
}

/// Write what `gc` keeps of the records it deletes, then delete them. A `gc` that
/// stops between two of these steps loses nothing: a log and the files of tests that
/// name runs which are still there say only what those runs say, and a repeated `gc`
/// writes the same again.
#[implements("FR-030-AC-79")]
fn finish<S: EvidenceSource + ?Sized>(
    source: &mut S,
    dry_run: bool,
    mut deleted: Vec<String>,
    retired: &[(String, Value)],
    test_files: &[(SuiteId, TestFiles)],
) -> Result<Vec<String>, EvidenceError> {
    if !dry_run {
        publish_retirement_log(source, &mut deleted, retired)?;
        for (suite, files) in test_files {
            write_test_files(source, suite, files)?;
        }
        for path in &deleted {
            source.remove(path)?;
        }
    }
    deleted.sort();
    Ok(deleted)
}

/// The test run that each scan outside `deleted` names (FR-298). A scan that
/// cannot be read names none; its report refuses it.
#[implements("FR-298-AC-12")]
fn runs_named_by_scans<S: EvidenceSource + ?Sized>(
    source: &S,
    deleted: &[String],
) -> Result<BTreeSet<String>, EvidenceError> {
    let mut named = BTreeSet::new();
    for suite in list_recorded_suites(source)? {
        let directory = suite_dir(SCANS_DIR, &suite);
        for name in list::<S, FindingRecord>(source, &suite)? {
            let path = format!("{directory}/{name}");
            if deleted.contains(&path) {
                continue;
            }
            let text = match source.read(&path) {
                Ok(Some(text)) => text,
                Ok(None) | Err(EvidenceError::StoreRead { .. }) => continue,
                Err(other) => return Err(other),
            };
            let scan = decode::<FindingRecord>(&path, &text).ok();
            if let Some(coverage) = scan.and_then(|scan| scan.structural_coverage) {
                let run = coverage.test_run;
                named.insert(record_path(RUNS_DIR, &run.suite, &run.timestamp));
            }
        }
    }
    Ok(named)
}

/// What the other records of the store say about runs and scans, or `None` when one
/// of those records cannot be read: nobody can say what it names.
///
/// A retirement log names what is gone, so it keeps nothing, and the files that `gc`
/// kept of the tests are files of the repository.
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
            ![
                RUNS_DIR,
                SCANS_DIR,
                COVERAGE_DIR,
                ANALYSIS_REPORTS_DIR,
                RETIRED_DIR,
                TEST_FILES_DIR,
            ]
            .contains(&path.as_str())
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
    for family in [RUNS_DIR, SCANS_DIR, COVERAGE_DIR, ANALYSIS_REPORTS_DIR] {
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

/// What one family of a suite is collected with, and what it adds to.
struct Collecting<'a> {
    references: &'a References,
    files: &'a TestFiles,
    skipped: &'a mut Vec<String>,
    deleted: &'a mut Vec<String>,
    retired: &'a mut Vec<(String, Value)>,
}

/// Collect one family of a suite, and return the records it deletes.
fn collect<S, T>(
    source: &S,
    suite: &SuiteId,
    collecting: &mut Collecting<'_>,
) -> Result<Vec<T>, EvidenceError>
where
    S: EvidenceSource + ?Sized,
    T: Retire + serde::de::DeserializeOwned,
{
    let Collecting {
        references,
        files,
        skipped,
        deleted,
        retired,
    } = collecting;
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
                if is_ahead_of_clock(record.timestamp()) {
                    // No reader orders it, so it stays, and nothing is newer for it.
                } else if let Some(at) = parse_timestamp(record.timestamp()) {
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
        return Ok(Vec::new());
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
    T::keep_needed(&readable, &bindings, files, &mut kept);
    let mut removed = Vec::new();
    for (index, Readable { name, record, .. }) in readable.into_iter().enumerate() {
        if kept.contains(&index) {
            continue;
        }
        let path = format!("{directory}/{name}");
        retired.push((path.clone(), facts_of(&record, &path)));
        deleted.push(path);
        removed.push(record);
    }
    Ok(removed)
}

/// The families `gc` collects, named so a test can assert the population is
/// not empty.
pub const COLLECTED_FAMILIES: [&str; 3] = [RUNS_DIR, SCANS_DIR, COVERAGE_DIR];
