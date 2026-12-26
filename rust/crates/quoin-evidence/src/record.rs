// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Transcribing a suite run into the store (FR-030).
//!
//! quoin **transcribes**; the consumer's CI executes (ADR-0011 invariant 1).
//! Nothing here runs a test, and nothing here decides whether a result is
//! acceptable — recording a failing run is as legitimate as recording a passing
//! one, and more useful, because a suite that stopped passing is exactly what a
//! freshness check needs to see.

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;
use quoin_finding_types::{UnbackedReason, UnbackedTest};
use quoin_quire_types::{CoverageMatrixRequirement, Obligation};

use crate::adapters::{DottedName, ReportModule};
use crate::error::EvidenceError;
use crate::ids::{ObligationId, SuiteId, SymbolId};
use crate::join::ObligationJoin;
use crate::marks::{clear_open, is_stored, mark_open};
use crate::origin::{SourceState, count_keeping};
use crate::paths::{RUNS_DIR, record_path};
use crate::report_modules::is_same_result;
use crate::source::EvidenceSource;
use crate::store::{
    bind, latest_run, open_questions, read_bindings, read_runs, write_analysis_pair,
    write_bindings, write_run,
};
use crate::types::{
    Binding, EvidenceLineage, MEASURED_RUN_VERSION, Outcome, RunEntry, RunRecord, RunSource,
    SOURCE_RUN_VERSION, STORE_SCHEMA_VERSION, SymbolOrigin, is_source_path,
};

/// What a caller supplies to record one run.
#[derive(Debug, Clone)]
pub struct RecordRequest {
    /// The suite that ran.
    pub suite: SuiteId,
    /// Tool and version, as the adapter reported them.
    pub tool: String,
    /// The declared `test_type`, when the caller names one.
    pub evidence_kind: Option<String>,
    /// Separation facts for each binding this run creates.
    pub lineage: Option<EvidenceLineage>,
    /// Canonical UTC timestamp. Passed in rather than read from the clock, so
    /// a record is reproducible.
    pub timestamp: String,
    /// The transcribed producer results.
    pub entries: Vec<RunEntry>,
    /// The source that the run covered, when the caller looked (FR-296).
    pub source: Option<RunSource>,
    /// The suite whose tests this mutation run measured. With it the run binds
    /// nothing (FR-039).
    pub measured_suite: Option<SuiteId>,
}

/// What recording a run changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordOutcome {
    /// Where the run record was written, store-relative.
    pub run_path: String,
    /// Obligations bound for the first time by this run, sorted.
    pub bound: Vec<ObligationId>,
    /// Trace ids in the run that match no derived obligation, sorted.
    pub unmatched: Vec<String>,
    /// Qualified symbols that occur in more than one source file without an entry path.
    pub ambiguous: Vec<String>,
    /// What the stored run says about its source.
    pub source: Option<RunSource>,
}

/// Record one suite run and update the binding graph, without a look at the
/// source: no origin is stored, so a bound test counts only while it is tagged.
///
/// The join is: run entry → trace ids it carries → obligation of the same id.
/// A trace id matching no obligation is reported rather than dropped, because
/// that is the quire-rs#72 class arriving from the other direction — a test
/// claiming to verify something the spec does not state.
///
/// **Interruption.** The run record is published first and the graph written
/// last, so a recording interrupted between them leaves a complete run and no
/// bindings, never bindings without a run. Repeating the same request finishes
/// it: the identical run is a no-op and the graph write binds what was missing
/// (FR-030-AC-21).
///
/// `obligations` are the obligations as quire derives them **today**. Read live
/// rather than stored: an obligation is always re-derivable from spec and code
/// at HEAD, so a stored copy could only ever disagree with the requirement it
/// describes.
///
/// # Errors
///
/// [`EvidenceError::StoreRead`] when `bindings.json` is present and
/// unparseable, [`EvidenceError::RecordIntegrity`] when the run key is occupied
/// by a different record, otherwise [`EvidenceError::Canonicalization`] or
/// [`EvidenceError::StoreIo`].
#[implements("NFR-029-M-2")]
pub fn record_run<S: EvidenceSource + ?Sized>(
    source: &mut S,
    request: &RecordRequest,
    obligations: &[Obligation],
) -> Result<RecordOutcome, EvidenceError> {
    let unseen = SourceState::default();
    record_run_inner(source, request, obligations, &[], &unseen, None)
}

/// Record one suite run and use Quire's coverage binders to resolve source symbols.
///
/// An entry that does not say which of several tests of its name ran is reported as
/// ambiguous and does not bind through the symbol join. Explicit trace ids are
/// processed independently and continue to bind.
/// Each bound test gets its origin from `state`, and the suite's bindings lose
/// the tests that no longer count (FR-030-AC-46).
///
/// # Errors
///
/// Returns the same errors as [`record_run`].
pub fn record_run_with_coverage_matrix<S: EvidenceSource + ?Sized>(
    source: &mut S,
    request: &RecordRequest,
    obligations: &[Obligation],
    coverage_matrix: &[CoverageMatrixRequirement],
    state: &SourceState,
) -> Result<RecordOutcome, EvidenceError> {
    record_run_inner(source, request, obligations, coverage_matrix, state, None)
}

/// Record a run and the immutable document it came from: a differential
/// report's allowlisted projection, or a complete policy-analysis result. Its
/// questions and claims bind by trace id only; `state` gives their origin.
///
/// # Errors
///
/// Returns [`EvidenceError::RecordIntegrity`] when the paired key is occupied
/// by different bytes or by one member that this request does not complete,
/// [`EvidenceError::AnalysisPair`] when a policy-analysis result and the run
/// disagree, or a store/canonicalization error
/// when either member cannot be written.
pub fn record_run_with_analysis_projection<S: EvidenceSource + ?Sized>(
    source: &mut S,
    request: &RecordRequest,
    obligations: &[Obligation],
    state: &SourceState,
    projection: &serde_json::Value,
) -> Result<RecordOutcome, EvidenceError> {
    record_run_inner(source, request, obligations, &[], state, Some(projection))
}

/// `entries` with the repository path of each file that they name, for a run of `suite`
/// at `timestamp`. When the store holds that run and `entries` say the same, they keep
/// the stored paths, so recording it again is no change, wherever the tests are now.
/// Else each entry takes its name in `dotted` where the source has that one.
///
/// # Errors
///
/// [`EvidenceError::StoreIo`] when the store cannot be read.
#[implements(
    "FR-030-AC-59",
    "FR-030-AC-67",
    "FR-030-AC-82",
    "FR-033-AC-22",
    "FR-033-AC-38"
)]
pub fn entries_with_files<S: EvidenceSource + ?Sized>(
    source: &S,
    (suite, timestamp): (&SuiteId, &str),
    entries: Vec<RunEntry>,
    (modules, dotted): (&BTreeMap<usize, ReportModule>, &BTreeMap<usize, DottedName>),
    state: &SourceState,
) -> Result<Vec<RunEntry>, EvidenceError> {
    if crate::external::suites(source)?.contains_key(suite.as_str()) {
        return Ok(entries);
    }
    let stored = source.read(&record_path(RUNS_DIR, suite, timestamp))?;
    let stored = stored.and_then(|text| serde_json::from_str::<RunRecord>(&text).ok());
    let is_same = |stored: &[RunEntry]| {
        let mut pairs = stored.iter().zip(&entries).enumerate();
        stored.len() == entries.len()
            && pairs.all(|(at, (was, is))| {
                // The stored name stands, though the source may no longer say it.
                let mut is = is.clone();
                if dotted
                    .get(&at)
                    .is_some_and(|it| it.name == was.symbol.as_str())
                {
                    is.symbol.clone_from(&was.symbol);
                }
                is_same_result(was, &is, modules.get(&at))
            })
    };
    match stored {
        Some(run) if is_same(&run.entries) => Ok(run.entries),
        _ => Ok(state.with_files(state.with_dotted_names(entries, dotted), modules)),
    }
}

/// The run that `request` stores, and whether the store holds that run already.
#[implements("FR-296-AC-12")]
fn run_to_store<S: EvidenceSource + ?Sized>(
    source: &S,
    request: &RecordRequest,
    state: &SourceState,
) -> Result<(RunRecord, bool), EvidenceError> {
    let mut run = RunRecord {
        schema_version: if request.measured_suite.is_some() {
            MEASURED_RUN_VERSION
        } else if request.source.is_some() {
            SOURCE_RUN_VERSION
        } else {
            STORE_SCHEMA_VERSION
        },
        suite: request.suite.clone(),
        tool: request.tool.clone(),
        evidence_kind: request.evidence_kind.clone(),
        timestamp: request.timestamp.clone(),
        entries: request.entries.clone(),
        source: request.source.clone(),
        measured_suite: request.measured_suite.clone(),
    };
    if run.source.is_some() {
        state.mark_found(&mut run.entries);
    }
    let record = record_path(RUNS_DIR, &run.suite, &run.timestamp);
    let stored = source.read(&record)?;
    keep_stored_source(&mut run, stored.as_deref());
    Ok((run, stored.is_some()))
}

#[implements("FR-030-AC-46", "FR-030-AC-82")]
fn record_run_inner<S: EvidenceSource + ?Sized>(
    source: &mut S,
    request: &RecordRequest,
    obligations: &[Obligation],
    coverage_matrix: &[CoverageMatrixRequirement],
    state: &SourceState,
    projection: Option<&serde_json::Value>,
) -> Result<RecordOutcome, EvidenceError> {
    // From the run write to the graph write. `bindings.json` is read, extended
    // and rewritten whole, so a second recorder that read before this one wrote
    // would drop this recorder's bindings (PLAT-1791, FR-030-AC-20).
    let _lock = source.lock_store()?;
    let is_external = crate::external::suites(source)?.contains_key(request.suite.as_str());
    let unseen = SourceState::default();
    let state = if is_external { &unseen } else { state };
    let (run, is_replay) = run_to_store(source, request, state)?;
    let run_path = match projection {
        Some(projection) => write_analysis_pair(source, &run, projection)?,
        None => write_run(source, &run)?,
    };

    if is_external {
        return Ok(RecordOutcome {
            run_path,
            bound: Vec::new(),
            unmatched: Vec::new(),
            ambiguous: Vec::new(),
            source: run.source,
        });
    }

    let mut bindings = read_bindings(source)?.bindings;
    let known = is_replay.then_some((&run.suite, bindings.as_slice()));
    let Discharge {
        discharged,
        unmatched,
        ambiguous,
    } = discharge_answered(
        // A mutation run is never test evidence, also where the coverage matrix
        // would join the mutated symbol to a criterion (FR-030-AC-74).
        if request.measured_suite.is_some() {
            &[]
        } else {
            &request.entries
        },
        obligations,
        coverage_matrix,
        projection,
        state,
        known,
    )?;

    let latest = latest_run(source, &run.suite, &mut Vec::new())?.filter(|_| !is_replay);
    let is_newest = latest.as_ref() == Some(&run);
    let known = bindings.clone();
    if is_newest {
        clear_open(&mut bindings, &run.suite);
    }
    // A run that is recorded again changes nothing, so no other suite is asked.
    let mut before: Vec<Binding> = bindings
        .iter()
        .filter(|binding| discharged.contains_key(binding.obligation.as_str()))
        .filter(|binding| !is_replay || binding.suite == run.suite)
        .cloned()
        .collect();
    restore_origins(source, &mut before, &run.timestamp)?;
    let suites: BTreeSet<&SuiteId> = before.iter().map(|binding| &binding.suite).collect();
    let newest = suites
        .into_iter()
        .filter_map(|suite| latest_run(source, suite, &mut Vec::new()).transpose())
        .collect::<Result<Vec<_>, _>>()?;
    // The suite's newest run decides again for each of its stored tests. The rule
    // keeps a test that failed in it, and `bind` puts back one that it connects.
    // A criterion whose tag may be in an unread file keeps every test, and a test
    // whose own file is unread stays too.
    if is_newest {
        let is_stored_unread = |test: &UnbackedTest| {
            let own = known.iter().filter(|binding| {
                binding.suite == run.suite && binding.obligation.as_str() == test.obligation
            });
            let files = own.filter_map(|binding| {
                binding
                    .files
                    .iter()
                    .find(|(symbol, _)| symbol.as_str() == test.symbol)
            });
            files
                .flat_map(|(_, files)| files)
                .any(|file| state.unread.contains(file))
        };
        let is_undecided = |test: &UnbackedTest| {
            matches!(
                test.reason,
                UnbackedReason::SourceUnreadable | UnbackedReason::SeveralTests
            ) || !state.is_complete(&test.obligation)
                || is_stored_unread(test)
        };
        let newest = std::slice::from_ref(&run);
        bindings = count_keeping(bindings, newest, state, is_undecided);
    }
    let mut bound = Vec::new();

    // `BTreeMap` iteration is already the plain byte order the retained source
    // sorts into, and deliberately not a locale collation: the store is written
    // from this order and two machines with different ICU data would otherwise
    // produce a diff nobody made (agent-ix/quoin#106).
    for (id, mut symbols) in discharged {
        symbols.sort();
        symbols.dedup();
        let obligation = ObligationId::new(id);
        if !before
            .iter()
            .any(|it| it.obligation == obligation && it.suite == run.suite)
        {
            bound.push(obligation);
        }
        let mut binding = binding_of(state, id, symbols, &run, (&before, &newest), is_replay);
        binding.lineage.clone_from(&request.lineage);
        bindings = bind(&bindings, &binding).bindings;
    }
    if let Some(latest) = &latest {
        let known = (!is_newest).then_some(known.as_slice());
        mark_open(&mut bindings, latest, state, known);
    }

    write_bindings(source, &bindings)?;

    bound.sort();
    Ok(RecordOutcome {
        run_path,
        bound,
        unmatched: unmatched.into_iter().collect(),
        ambiguous: ambiguous.into_iter().collect(),
        source: run.source,
    })
}

/// The binding of a criterion to the `symbols` that `run` passed for it, with what the
/// source says about each. `before` are the stored bindings of the criterion, and
/// `newest` the newest runs of their suites.
#[implements("FR-030-AC-47", "FR-030-AC-48", "FR-030-AC-71")]
fn binding_of(
    state: &SourceState,
    id: &str,
    symbols: Vec<SymbolId>,
    run: &RunRecord,
    (before, newest): (&[Binding], &[RunRecord]),
    is_replay: bool,
) -> Binding {
    let mut binding = Binding {
        obligation: ObligationId::new(id),
        suite: run.suite.clone(),
        symbols,
        origins: BTreeMap::new(),
        files: BTreeMap::new(),
        skip_marked: BTreeSet::new(),
        lineage: None,
    };
    let mut own = before.iter();
    let own = own.find(|it| it.obligation == binding.obligation && it.suite == binding.suite);
    for symbol in &binding.symbols {
        let was = state.stored_test(id, symbol, run, before, newest);
        // A stored run that is recorded again changes no mark.
        let mark = if is_replay {
            None
        } else {
            state.skip_mark(id, symbol, &run.entries, &was)
        };
        if mark.unwrap_or_else(|| own.is_some_and(|it| it.skip_marked.contains(symbol))) {
            binding.skip_marked.insert(symbol.clone());
        }
        let now = state.at_recording(id, symbol, &run.entries, was, is_replay);
        let origin = now.origin.map(|origin| (symbol.clone(), origin));
        binding.origins.extend(origin);
        if !now.files.is_empty() {
            binding.files.insert(symbol.clone(), now.files);
        }
    }
    binding
}

/// A test whose binding says nothing about its origin, while an earlier run says that
/// the source held it when it passed, lost the origin to an older version, which
/// rewrites `bindings.json` without the members it does not know. The origin is taken
/// from the run again, so a test that lost its tag since stays withdrawn.
#[implements("FR-030-AC-69")]
fn restore_origins<S: EvidenceSource + ?Sized>(
    source: &S,
    bindings: &mut [Binding],
    timestamp: &str,
) -> Result<(), EvidenceError> {
    for binding in bindings {
        let unknown: Vec<SymbolId> = binding
            .symbols
            .iter()
            .filter(|symbol| !binding.origins.contains_key(symbol))
            .cloned()
            .collect();
        if unknown.is_empty() {
            continue;
        }
        let runs = read_runs(source, &binding.suite, &mut Vec::new())?;
        let earlier = runs.iter().filter(|run| run.timestamp != timestamp);
        for entry in earlier.flat_map(|run| &run.entries) {
            let Some(tagged) = &entry.found_in_source else {
                continue;
            };
            if entry.outcome != Outcome::Pass || !unknown.contains(&entry.symbol) {
                continue;
            }
            let origin = if tagged.contains(binding.obligation.as_str()) {
                SymbolOrigin::Tagged
            } else {
                SymbolOrigin::Untagged
            };
            let held = binding
                .origins
                .entry(entry.symbol.clone())
                .or_insert(origin);
            *held = (*held).max(origin);
        }
    }
    Ok(())
}

/// Take over what the stored record of the same run says about its source. The run
/// is over, so the files on disk now say nothing new about it.
#[implements("FR-296-AC-12")]
fn keep_stored_source(run: &mut RunRecord, stored: Option<&str>) {
    let stored = stored.and_then(|text| serde_json::from_str::<RunRecord>(text).ok());
    let Some(stored) = stored else { return };
    let mut as_stored = RunRecord {
        schema_version: stored.schema_version,
        source: stored.source.clone(),
        ..run.clone()
    };
    // Nor do they say anything new about which tests the run found there.
    for (entry, was) in as_stored.entries.iter_mut().zip(&stored.entries) {
        entry.found_in_source.clone_from(&was.found_in_source);
    }
    if as_stored == stored {
        *run = stored;
    }
}

/// What a run connects to its criteria.
#[derive(Debug, Default)]
pub struct Covered {
    /// The files of the tests and the documents of the criteria.
    pub files: BTreeSet<String>,
    /// The tests whose file the source does not tell.
    pub unfiled: BTreeSet<String>,
}

/// The files of each test that `entries` connect to a criterion with a pass, and the
/// document of each of these criteria.
///
/// # Errors
///
/// As [`record_run_with_analysis_projection`] for a result with open questions.
#[implements("FR-296-AC-1", "FR-296-AC-15")]
pub fn covered_files(
    entries: &[RunEntry],
    obligations: &[Obligation],
    coverage_matrix: &[CoverageMatrixRequirement],
    state: &SourceState,
    projection: Option<&serde_json::Value>,
) -> Result<Covered, EvidenceError> {
    let Discharge { discharged, .. } = discharge_answered(
        entries,
        obligations,
        coverage_matrix,
        projection,
        state,
        None,
    )?;
    let symbols: BTreeSet<&SymbolId> = discharged.values().flatten().collect();
    let passed = entries
        .iter()
        .filter(|entry| entry.outcome == Outcome::Pass && symbols.contains(&entry.symbol));
    let mut covered = Covered::default();
    let mut paths = Vec::new();
    for entry in passed {
        let before = paths.len();
        paths.extend(state.test_files(&entry.symbol, entry.path.as_deref()));
        if paths.len() == before {
            covered.unfiled.insert(entry.symbol.as_str().to_owned());
        }
    }
    let documents = obligations
        .iter()
        .filter(|obligation| discharged.contains_key(obligation.id.as_str()))
        .filter_map(|obligation| obligation.document.as_deref());
    paths.extend(documents);
    let paths = paths.into_iter().map(|path| path.trim_start_matches("./"));
    covered.files = paths
        .filter(|path| is_source_path(path))
        .map(str::to_owned)
        .collect();
    Ok(covered)
}

/// What a run's entries say about today's obligations.
struct Discharge<'a> {
    /// Obligation id to the passing symbols that discharge it. Every key is the
    /// id of one of the obligations given.
    discharged: BTreeMap<&'a str, Vec<SymbolId>>,
    /// Trace ids no obligation answers to.
    unmatched: BTreeSet<String>,
    /// Symbols whose result does not say which of several tests of the name ran.
    ambiguous: BTreeSet<String>,
}

/// [`discharge_entries`] without the criteria that an analysis leaves open.
fn discharge_answered<'a>(
    entries: &[RunEntry],
    obligations: &'a [Obligation],
    coverage_matrix: &'a [CoverageMatrixRequirement],
    projection: Option<&serde_json::Value>,
    state: &SourceState,
    known: Option<(&SuiteId, &[Binding])>,
) -> Result<Discharge<'a>, EvidenceError> {
    let mut discharge = discharge_entries(entries, obligations, coverage_matrix, state, known);
    // A policy analysis asks several questions about one criterion, and one
    // that is not answered leaves the criterion open (FR-276-AC-20).
    if let Some(projection) = projection {
        let open = open_questions(projection)?;
        let left_open =
            discharge_entries(&open, obligations, coverage_matrix, state, None).discharged;
        discharge
            .discharged
            .retain(|id, _| !left_open.contains_key(id));
    }
    Ok(discharge)
}

/// Join a run's entries to obligations by coverage-matrix symbol and trace id.
///
/// `known` holds the suite and the stored bindings when the store has the run already.
/// A result without a path then adds no test by its name: which tests of the name the
/// source held at the first recording is not known any more.
#[implements("FR-030-AC-18", "FR-030-AC-67")]
fn discharge_entries<'a>(
    entries: &[RunEntry],
    obligations: &'a [Obligation],
    coverage_matrix: &'a [CoverageMatrixRequirement],
    state: &SourceState,
    known: Option<(&SuiteId, &[Binding])>,
) -> Discharge<'a> {
    let join = ObligationJoin::new(obligations, coverage_matrix, state);
    let mut discharged: BTreeMap<&str, Vec<SymbolId>> = BTreeMap::new();
    let mut unmatched: BTreeSet<String> = BTreeSet::new();
    let mut ambiguous: BTreeSet<String> = BTreeSet::new();

    for entry in entries {
        if entry.outcome == Outcome::Pass {
            let mut named = join.by_symbol(entry);
            if let Some((suite, bindings)) = known.filter(|_| entry.path.is_none()) {
                let stated = join.stated(entry);
                let is_bound = |id: &&str| {
                    stated.contains(*id) || is_stored(bindings, id, suite, &entry.symbol)
                };
                let (own, open): (Vec<&str>, Vec<&str>) = named.own.into_iter().partition(is_bound);
                named.own = own;
                named.open.extend(open);
            }
            for id in named.own {
                discharged.entry(id).or_default().push(entry.symbol.clone());
            }
            if !named.open.is_empty() {
                ambiguous.insert(entry.symbol.as_str().to_owned());
            }
        }
        for id in entry.trace_ids.iter().flatten() {
            let matched = join.by_trace_id(id);
            if matched.is_empty() {
                unmatched.insert(id.clone());
                continue;
            }
            // Only a passing symbol discharges. A failing or skipped test is
            // evidence that the suite ran, which the run record already holds —
            // it is not evidence that the obligation holds, and binding on it
            // would make the store agree with a red build.
            if entry.outcome != Outcome::Pass {
                continue;
            }
            for id in matched {
                discharged.entry(id).or_default().push(entry.symbol.clone());
            }
        }
    }

    Discharge {
        discharged,
        unmatched,
        ambiguous,
    }
}
