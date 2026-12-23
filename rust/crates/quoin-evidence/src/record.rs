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

use crate::error::EvidenceError;
use crate::ids::{ObligationId, SuiteId, SymbolId};
use crate::join::ObligationJoin;
use crate::origin::{SourceState, count_keeping};
use crate::paths::{RUNS_DIR, record_path};
use crate::source::EvidenceSource;
use crate::store::{
    bind, latest_run, open_questions, read_bindings, write_analysis_pair, write_bindings, write_run,
};
use crate::types::{Binding, EvidenceLineage, Outcome, RunEntry, RunRecord, STORE_SCHEMA_VERSION};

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
/// An unpathed qualified name that appears in multiple files is reported as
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

#[implements("FR-030-AC-46")]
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
    let run = RunRecord {
        schema_version: STORE_SCHEMA_VERSION,
        suite: request.suite.clone(),
        tool: request.tool.clone(),
        evidence_kind: request.evidence_kind.clone(),
        timestamp: request.timestamp.clone(),
        entries: request.entries.clone(),
    };
    let record = record_path(RUNS_DIR, &run.suite, &run.timestamp);
    let is_replay = source.read(&record)?.is_some();
    let run_path = match projection {
        Some(projection) => write_analysis_pair(source, &run, projection)?,
        None => write_run(source, &run)?,
    };

    let Discharge {
        mut discharged,
        unmatched,
        ambiguous,
    } = discharge_entries(&request.entries, obligations, coverage_matrix);
    // A policy analysis asks several questions about one criterion, and one
    // that is not answered leaves the criterion open (FR-276-AC-20).
    if let Some(projection) = projection {
        let open = open_questions(projection)?;
        let left_open = discharge_entries(&open, obligations, coverage_matrix).discharged;
        discharged.retain(|id, _| !left_open.contains_key(id));
    }

    let mut bindings = read_bindings(source)?.bindings;
    // A run that is recorded again changes nothing, so no other suite is asked.
    let before: Vec<Binding> = bindings
        .iter()
        .filter(|binding| discharged.contains_key(binding.obligation.as_str()))
        .filter(|binding| !is_replay || binding.suite == run.suite)
        .cloned()
        .collect();
    let suites: BTreeSet<&SuiteId> = before.iter().map(|binding| &binding.suite).collect();
    let newest = suites
        .into_iter()
        .filter_map(|suite| latest_run(source, suite, &mut Vec::new()).transpose())
        .collect::<Result<Vec<_>, _>>()?;
    // The suite's newest run decides again for each of its stored tests. The rule
    // keeps a test that failed in it, and `bind` puts back one that it connects.
    // A criterion whose tag may be in an unread file keeps every test, and a test
    // whose own file is unread stays too.
    if !is_replay && latest_run(source, &run.suite, &mut Vec::new())?.as_ref() == Some(&run) {
        let is_undecided = |test: &UnbackedTest| {
            test.reason == UnbackedReason::SourceUnreadable || !state.is_complete(&test.obligation)
        };
        let run = std::slice::from_ref(&run);
        bindings = count_keeping(bindings, run, state, is_undecided).bindings;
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

    write_bindings(source, &bindings)?;

    bound.sort();
    Ok(RecordOutcome {
        run_path,
        bound,
        unmatched: unmatched.into_iter().collect(),
        ambiguous: ambiguous.into_iter().collect(),
    })
}

/// The binding of a criterion to the `symbols` that `run` passed for it, with what the
/// source says about each. `before` are the stored bindings of the criterion, and
/// `newest` the newest runs of their suites.
#[implements("FR-030-AC-47", "FR-030-AC-48", "FR-030-AC-68")]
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
            state.skip_mark(id, symbol, &run.entries, &was.files)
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

/// What a run's entries say about today's obligations.
struct Discharge<'a> {
    /// Obligation id to the passing symbols that discharge it. Every key is the
    /// id of one of the obligations given.
    discharged: BTreeMap<&'a str, Vec<SymbolId>>,
    /// Trace ids no obligation answers to.
    unmatched: BTreeSet<String>,
    /// Unpathed symbols the coverage matrix places in more than one file.
    ambiguous: BTreeSet<String>,
}

/// Join a run's entries to obligations by coverage-matrix symbol and trace id.
#[implements("FR-030-AC-18")]
fn discharge_entries<'a>(
    entries: &[RunEntry],
    obligations: &'a [Obligation],
    coverage_matrix: &'a [CoverageMatrixRequirement],
) -> Discharge<'a> {
    let join = ObligationJoin::new(obligations, coverage_matrix);
    let mut discharged: BTreeMap<&str, Vec<SymbolId>> = BTreeMap::new();
    let mut unmatched: BTreeSet<String> = BTreeSet::new();
    let mut ambiguous: BTreeSet<String> = BTreeSet::new();

    for entry in entries {
        if entry.outcome == Outcome::Pass {
            if let Some(ids) = join.by_symbol(entry) {
                for id in ids {
                    discharged.entry(id).or_default().push(entry.symbol.clone());
                }
            } else {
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
