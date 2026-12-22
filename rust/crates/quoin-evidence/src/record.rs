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
use quoin_quire_types::{CoverageMatrixRequirement, Obligation};

use crate::error::EvidenceError;
use crate::ids::{ObligationId, SuiteId, SymbolId};
use crate::source::EvidenceSource;
use crate::store::{
    bind, open_questions, read_bindings, write_analysis_pair, write_bindings, write_run,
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

/// Record one suite run and update the binding graph.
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
    record_run_inner(source, request, obligations, &[], None)
}

/// Record one suite run and use Quire's coverage binders to resolve source symbols.
///
/// An unpathed qualified name that appears in multiple files is reported as
/// ambiguous and does not bind through the symbol join. Explicit trace ids are
/// processed independently and continue to bind.
/// A binding for the suite being recorded is withdrawn when the current matrix
/// reports its obligation as untagged with no binders, without removing an
/// independent binding for the same obligation from another suite.
///
/// # Errors
///
/// Returns the same errors as [`record_run`].
#[implements("FR-030-AC-46")]
pub fn record_run_with_coverage_matrix<S: EvidenceSource + ?Sized>(
    source: &mut S,
    request: &RecordRequest,
    obligations: &[Obligation],
    coverage_matrix: &[CoverageMatrixRequirement],
) -> Result<RecordOutcome, EvidenceError> {
    record_run_inner(source, request, obligations, coverage_matrix, None)
}

/// Record a run and the immutable document it came from: a differential
/// report's allowlisted projection, or a complete policy-analysis result.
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
    projection: &serde_json::Value,
) -> Result<RecordOutcome, EvidenceError> {
    record_run_inner(source, request, obligations, &[], Some(projection))
}

fn record_run_inner<S: EvidenceSource + ?Sized>(
    source: &mut S,
    request: &RecordRequest,
    obligations: &[Obligation],
    coverage_matrix: &[CoverageMatrixRequirement],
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
    let untagged: BTreeSet<&str> = coverage_matrix
        .iter()
        .flat_map(|requirement| requirement.criteria.iter())
        .filter(|criterion| criterion.status == "untagged" && criterion.binders.is_empty())
        .map(|criterion| criterion.id.as_str())
        .collect();
    bindings.retain(|binding| {
        binding.suite != request.suite || !untagged.contains(binding.obligation.as_str())
    });
    let mut bound = Vec::new();

    // `BTreeMap` iteration is already the plain byte order the retained source
    // sorts into, and deliberately not a locale collation: the store is written
    // from this order and two machines with different ICU data would otherwise
    // produce a diff nobody made (agent-ix/quoin#106).
    for (id, mut symbols) in discharged {
        symbols.sort();
        symbols.dedup();
        let outcome = bind(
            &bindings,
            &Binding {
                obligation: ObligationId::new(id),
                suite: request.suite.clone(),
                symbols,
                lineage: request.lineage.clone(),
            },
        );
        bindings = outcome.bindings;
        if outcome.created {
            bound.push(ObligationId::new(id));
        }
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
    let by_id: BTreeMap<&str, &Obligation> = obligations
        .iter()
        .map(|obligation| (obligation.id.as_str(), obligation))
        .collect();

    // Test-case id → the obligations whose method cell names it.
    //
    // A tool reports the id it knows: a unit test carries the criterion's own
    // id because the tag is written in the test; an agent-eval report and any
    // other Test-Matrix-keyed tool carries the test case id. Both are stated by
    // the same criteria row, and quire-rs FR-053-AC-11 carries the join on the
    // obligation, so this resolves it rather than re-parsing the table
    // (agent-ix/quoin#144).
    let mut by_target: BTreeMap<&str, Vec<&Obligation>> = BTreeMap::new();
    for obligation in obligations {
        for target in obligation.target_ids.iter().flatten() {
            // An id that is ALSO an obligation id stays an obligation id.
            // Otherwise a criterion naming a sibling criterion would silently
            // bind through the indirect route and report a discharge nobody
            // stated directly.
            if by_id.contains_key(target.as_str()) {
                continue;
            }
            by_target
                .entry(target.as_str())
                .or_default()
                .push(obligation);
        }
    }

    let mut discharged: BTreeMap<&str, Vec<SymbolId>> = BTreeMap::new();
    let mut unmatched: BTreeSet<String> = BTreeSet::new();
    let mut ambiguous: BTreeSet<String> = BTreeSet::new();

    let mut symbols: BTreeMap<&str, Vec<(&str, &str)>> = BTreeMap::new();
    for requirement in coverage_matrix {
        for criterion in &requirement.criteria {
            for binder in &criterion.binders {
                symbols
                    .entry(binder.qualified_name.as_str())
                    .or_default()
                    .push((binder.path.as_str(), criterion.id.as_str()));
            }
        }
    }

    for entry in entries {
        if entry.outcome == Outcome::Pass
            && let Some(candidates) = symbols.get(entry.symbol.as_str())
        {
            if let Some(path) = entry.path.as_deref() {
                for (_, id) in candidates
                    .iter()
                    .filter(|(candidate_path, _)| *candidate_path == path)
                {
                    if by_id.contains_key(id) {
                        discharged.entry(id).or_default().push(entry.symbol.clone());
                    }
                }
            } else {
                let paths: BTreeSet<&str> = candidates.iter().map(|(path, _)| *path).collect();
                if paths.len() > 1 {
                    ambiguous.insert(entry.symbol.as_str().to_owned());
                } else {
                    for (_, id) in candidates {
                        if by_id.contains_key(id) {
                            discharged.entry(id).or_default().push(entry.symbol.clone());
                        }
                    }
                }
            }
        }
        for id in entry.trace_ids.iter().flatten() {
            let matched: Vec<&Obligation> = by_id.get(id.as_str()).map_or_else(
                || by_target.get(id.as_str()).cloned().unwrap_or_default(),
                |obligation| vec![*obligation],
            );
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
            for obligation in matched {
                discharged
                    .entry(obligation.id.as_str())
                    .or_default()
                    .push(entry.symbol.clone());
            }
        }
    }

    Discharge {
        discharged,
        unmatched,
        ambiguous,
    }
}
