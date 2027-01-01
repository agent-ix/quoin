// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Domain `quire`: obligations and criterion shapes, from the linked engine
//! (quoin#502, Stage 7).
//!
//! Replaces `src/quire/` — 1,342 lines of TypeScript and five vendored JSON
//! schemas — with two operations. The ratio is not an accident: roughly half of
//! that directory existed only because the boundary was a **subprocess with no
//! shared types**, and a linked engine has no path to resolve, no bytes to pin
//! at run time, no pipe to overflow and no exit status to interpret.
//!
//! # What disappears rather than moving
//!
//! | `src/quire/` | here |
//! |---|---|
//! | `exec.ts` — executable resolution, a 64 MiB `maxBuffer`, a three-way termination taxonomy | nothing. There is no child process |
//! | `contract.ts` — a `minimumCli` floor, five schema digests, `checkVersionPremise` | nothing. The premise is the `rev` pin in `quoin-quire`'s manifest, checked by Cargo at build time rather than by quoin at run time |
//! | `validate.ts` — ajv compilation, `ContractViolation` | serde. The type a payload is read into is the engine's own |
//! | `types.ts` — hand-written mirrors of quire's payloads | [`wire`], which restates nothing: both payloads are built from types that already cross the boundary |
//!
//! **`checkVersionPremise` is the one worth naming**, because it was a
//! user-visible error and it can no longer fire. Six commands called it, and it
//! answered "is the `quire` on this machine new enough to emit the payload
//! shape I am about to parse?". After the cutover there is no `quire` on the
//! machine in that sense: quoin links one engine at one revision, so the
//! question is answered by construction. That is strictly stronger than the
//! check it replaces — a version floor compares numbers, a Cargo `rev` compares
//! the object.
//!
//! # No host capability, and how
//!
//! A coverage run walks a repository's whole `spec/` tree, its trace tags and
//! every installed module; those bytes cannot ride on stdin, and
//! `ScopeRoot::open` canonicalizes a path, which is itself a filesystem call.
//! So this module reads nothing: it is **granted** a
//! [`QuireHost`](crate::capabilities::QuireHost) by `main.rs`, the only file in
//! the crate allowed to hold one. What it decides on its own — that a request
//! is well formed, that a path is within its ceiling, how a `quoin_quire::
//! Error` maps onto the exit taxonomy, and which fields of an unbounded report
//! the boundary actually carries — is decided with no disk at all, and the
//! tests below prove it against an in-memory host.
//!
//! # Notices
//!
//! `quoin_quire` returns advisory [`Notice`](quoin_quire::Notice)s from the
//! module, corpus and symbol walks. Two parts of the symbol walk are carried:
//! the engine's warnings about source it could not count, as diagnostics
//! (`source-warning`, FR-029), and the files it could not read, on the payload:
//! without them a test in such a file looks deleted (FR-030-AC-49). Module and
//! corpus notices are not carried.

mod taxonomy;
mod wire;

#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use ix_trace_rs::implements;
use quoin_auditor::advise::PropertyShape;
use quoin_evidence::join::ObligationJoin;
use quoin_evidence::origin::SourceState;
use quoin_quire_types::{
    CoverageDiagnostic, CoverageMatrixBinder, CoverageMatrixCriterion, CoverageMatrixRequirement,
    CoverageMatrixUnbackedClaim, ImplementsRecord, Obligation,
};
use serde::{Deserialize, Serialize};

use crate::capabilities::{Capabilities, QuireHost};
use crate::error::{CoreError, CoreErrorCode};
use crate::ops::{refusal, request_size};
use crate::protocol::{Diagnostic, Response};

pub use self::taxonomy::{declarations_dropped, map_error};
pub use self::wire::{
    AdviseInputsPayload, AdviseInputsRequest, CoveragePayload, CoverageRequest, DesignJoinRequest,
    DesignMatrixPayload, DesignMatrixRequest, DocumentSnapshotEntry, DocumentSnapshotPayload,
    DocumentSnapshotRequest, FormalizationIdentity, MAX_REQUEST_BYTES, MAX_SCALAR_BYTES,
    PropertiesPayload, PropertiesRequest,
};

type TestCaseBinders = BTreeMap<String, Vec<CoverageMatrixBinder>>;

/// Return the canonical `spec/` document contents loaded by Quire's walker.
///
/// Consumers such as `quoin completeness` reuse selected content instead of
/// reopening a document already read for this invocation.
///
/// # Errors
/// - [`CoreErrorCode::BadRequest`] when stdin is not a
///   [`DocumentSnapshotRequest`].
/// - [`CoreErrorCode::Refused`] when the scope exceeds its ceiling, or when
///   this build was dispatched without a quire host.
/// - Whatever [`map_error`] makes of the engine's failure.
#[implements("NFR-011-M-2")]
pub fn document_snapshot(
    request: &serde_json::Value,
    capabilities: &Capabilities<'_>,
) -> Result<Response, CoreError> {
    const OP: &str = "quire.document_snapshot";
    let request: DocumentSnapshotRequest = read(request, OP)?;
    check_bound(OP, "scope", &request.scope)?;
    let host = host(capabilities, OP)?;
    let unread = match &request.bundle {
        Some(bundle) => {
            check_bound(OP, "bundle", bundle)?;
            host.unread_documents(Path::new(bundle))
        }
        None => Vec::new(),
    };
    let reads = host
        .document_snapshot(Path::new(&request.scope))
        .map_err(|error| map_error(&error, OP))?;
    let entry = |read: quoin_quire::coverage::DocumentRead| DocumentSnapshotEntry {
        path: read.path.display().to_string(),
        content: read.content,
        error: read.error,
    };
    ok(&DocumentSnapshotPayload {
        documents: reads.into_iter().map(entry).collect(),
        unread: unread.into_iter().map(entry).collect(),
    })
}

/// Answer a `quire.coverage`.
///
/// # Errors
///
/// - [`CoreErrorCode::BadRequest`] when stdin is not a [`CoverageRequest`].
/// - [`CoreErrorCode::Refused`] when the request or a path exceeds its ceiling,
///   or when this build was dispatched without a quire host.
/// - Whatever [`map_error`] makes of the engine's failure.
pub fn coverage(
    request: &serde_json::Value,
    capabilities: &Capabilities<'_>,
) -> Result<Response, CoreError> {
    const OP: &str = "quire.coverage";
    let request: CoverageRequest = read(request, OP)?;
    check_bound(OP, "scope", &request.scope)?;
    for module in &request.modules {
        check_bound(OP, "modules", module)?;
    }

    let outcome = host(capabilities, OP)?
        .coverage(Path::new(&request.scope), &paths(&request.modules))
        .map_err(|e| map_error(&e, OP))?;

    // The projection, and the only decision this operation makes. `report` is
    // an unbounded structure — rows, symbols, totals, the status census — of
    // which the retained TypeScript read exactly two fields across six
    // commands. Carrying the rest would put quire's whole rollup vocabulary on
    // quoin's boundary for nobody.
    ok_with_source_warnings(
        &coverage_payload(&outcome, request.include_formalization_identities),
        &outcome.notices,
        &outcome.report,
    )
}

/// Load coverage and property shapes for `quoin advise` from one Quire `Spec`.
///
/// # Errors
/// The same request, bound, host and engine failures as [`coverage`].
#[implements("NFR-011-M-2")]
pub fn advise_inputs(
    request: &serde_json::Value,
    capabilities: &Capabilities<'_>,
) -> Result<Response, CoreError> {
    const OP: &str = "quire.advise_inputs";
    let request: AdviseInputsRequest = read(request, OP)?;
    check_bound(OP, "scope", &request.scope)?;
    for module in &request.modules {
        check_bound(OP, "modules", module)?;
    }
    let inputs = host(capabilities, OP)?
        .advise_inputs(Path::new(&request.scope), &paths(&request.modules))
        .map_err(|error| map_error(&error, OP))?;
    ok_with_source_warnings(
        &AdviseInputsPayload {
            coverage: coverage_payload(&inputs.coverage, false),
            properties: properties_payload(&inputs.properties),
        },
        &inputs.coverage.notices,
        &inputs.coverage.report,
    )
}

fn coverage_payload(
    outcome: &quoin_quire::coverage::Outcome,
    include_formalization_identities: bool,
) -> CoveragePayload {
    let report = &outcome.report;
    let obligations: Vec<Obligation> = report.obligations.iter().map(obligation).collect();
    let named = test_case_binders(&obligations, &outcome.test_claims);
    CoveragePayload {
        obligations,
        diagnostics: report.diagnostics.iter().map(diagnostic).collect(),
        coverage_matrix: report
            .coverage_matrix
            .iter()
            .map(|entry| matrix_requirement(entry, &named))
            .collect(),
        source_symbols: outcome.source_symbols.clone(),
        nested_tests: outcome.nested_tests.clone(),
        unreadable_sources: outcome.unread.clone(),
        declared_ids: outcome.declared_ids.iter().cloned().collect(),
        recognition: outcome.recognition.clone(),
        carried_vocabulary: report.carried_vocabulary.clone(),
        formalization_identities: include_formalization_identities.then(|| {
            report
                .obligations
                .iter()
                .map(|row| FormalizationIdentity {
                    source: row.source.clone(),
                    document: row.document.clone(),
                    id: row.id.clone(),
                })
                .collect()
        }),
    }
}

/// Give each criterion in the coverage matrix `rows` its `test_case_binders`.
#[implements("FR-030-AC-50", "FR-115-AC-32")]
pub fn set_test_case_binders(rows: &mut [serde_json::Value], named: &TestCaseBinders) {
    let rows = rows.iter_mut().filter_map(|row| row.get_mut("criteria"));
    let criteria = rows.filter_map(serde_json::Value::as_array_mut);
    for criterion in criteria.flatten() {
        let id = criterion.get("id").and_then(serde_json::Value::as_str);
        let tests = id.and_then(|id| named.get(id)).cloned().unwrap_or_default();
        if let Some(criterion) = criterion.as_object_mut() {
            criterion.insert("test_case_binders".to_owned(), serde_json::json!(tests));
        }
    }
}

/// The tests that carry a test case id, by the criterion whose row names it. The
/// mapping is the one that binds a run entry (FR-030-AC-15).
#[implements("FR-030-AC-50")]
fn test_case_binders(
    obligations: &[Obligation],
    claims: &[(String, CoverageMatrixBinder)],
) -> TestCaseBinders {
    let join = ObligationJoin::new(obligations, &[], &SourceState::default());
    let mut named = TestCaseBinders::new();
    for (id, test) in claims {
        for criterion in join.by_trace_id(id).into_iter().filter(|own| own != id) {
            let tests = named.entry(criterion.to_owned()).or_default();
            if !tests.contains(test) {
                tests.push(test.clone());
            }
        }
    }
    named
}

/// Answer a `quire.design_matrix` over the same request as `quire.coverage`.
///
/// # Errors
/// The same request and host errors as [`coverage`], plus an undeclared design
/// relation, which is identified by the `design-matrix-failed` reason.
#[implements("FR-165-AC-21", "FR-165-AC-22")]
pub fn design_matrix(
    request: &serde_json::Value,
    capabilities: &Capabilities<'_>,
) -> Result<Response, CoreError> {
    const OP: &str = "quire.design_matrix";
    let request: DesignMatrixRequest = read(request, OP)?;
    check_bound(OP, "scope", &request.scope)?;
    for module in &request.modules {
        check_bound(OP, "modules", module)?;
    }

    let outcome = host(capabilities, OP)?
        .design_matrix(Path::new(&request.scope), &paths(&request.modules))
        .map_err(|error| {
            if matches!(
                &error,
                quoin_quire::Error::DesignMatrixUnknownRelation { .. }
            ) {
                CoreError::new(CoreErrorCode::Refused, error.to_string())
                    .with_context("op", OP)
                    .with_context("reason", "design-matrix-failed")
            } else {
                map_error(&error, OP)
            }
        })?;
    let obligations: Vec<Obligation> = outcome.report.obligations.iter().map(obligation).collect();
    let named = test_case_binders(&obligations, &outcome.test_claims);
    let mut coverage_matrix = outcome
        .design_matrix
        .entries
        .iter()
        .map(serde_json::to_value)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| CoreError::new(CoreErrorCode::Io, error.to_string()))?;
    set_test_case_binders(&mut coverage_matrix, &named);
    let design_matrix_errors = outcome
        .design_matrix
        .errors
        .iter()
        .map(serde_json::to_value)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| CoreError::new(CoreErrorCode::Io, error.to_string()))?;
    let parented_target_groups = outcome
        .report
        .parented_target_groups
        .iter()
        .map(serde_json::to_value)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| CoreError::new(CoreErrorCode::Io, error.to_string()))?;
    ok_with_source_warnings(
        &DesignMatrixPayload {
            obligations,
            diagnostics: outcome.report.diagnostics.iter().map(diagnostic).collect(),
            coverage_matrix,
            implements: outcome
                .report
                .implements
                .iter()
                .map(implements_record)
                .collect(),
            source_symbols: outcome.source_symbols,
            unreadable_sources: outcome.unread,
            recognition: outcome.recognition,
            design_matrix_errors,
            parented_target_groups,
            carried_vocabulary: outcome.report.carried_vocabulary.clone(),
        },
        &outcome.notices,
        &outcome.report,
    )
}

/// Answer a `quire.design_join` over the same scope and modules as coverage.
///
/// # Errors
/// Returns the normal request, host-grant, path-bound, or engine error.
pub fn design_join(
    request: &serde_json::Value,
    capabilities: &Capabilities<'_>,
) -> Result<Response, CoreError> {
    const OP: &str = "quire.design_join";
    let request: DesignJoinRequest = read(request, OP)?;
    check_bound(OP, "scope", &request.scope)?;
    for module in &request.modules {
        check_bound(OP, "modules", module)?;
    }
    let joined = host(capabilities, OP)?
        .design_join(Path::new(&request.scope), &paths(&request.modules))
        .map_err(|error| map_error(&error, OP))?;
    ok(&joined)
}

/// Answer a `quire.properties`.
///
/// # Errors
///
/// The same three as [`coverage`].
pub fn properties(
    request: &serde_json::Value,
    capabilities: &Capabilities<'_>,
) -> Result<Response, CoreError> {
    const OP: &str = "quire.properties";
    let request: PropertiesRequest = read(request, OP)?;
    check_bound(OP, "scope", &request.scope)?;
    for module in &request.modules {
        check_bound(OP, "modules", module)?;
    }
    for document in &request.documents {
        check_bound(OP, "documents", document)?;
    }

    let outcome = host(capabilities, OP)?
        .properties(
            Path::new(&request.scope),
            &paths(&request.modules),
            &request.documents,
        )
        .map_err(|e| map_error(&e, OP))?;

    ok(&properties_payload(&outcome))
}

fn properties_payload(outcome: &quoin_quire::properties::Outcome) -> PropertiesPayload {
    // Keyed by `row_id`, and a criterion without one is skipped rather than
    // keyed on something else: `row_id` IS the obligation id the advisor joins
    // on, so a criterion the classifier could not tie to a row has no shape to
    // offer anybody.
    let mut shapes = BTreeMap::new();
    for document in &outcome.report.documents {
        for criterion in &document.criteria {
            if let Some(row_id) = criterion.row_id.clone() {
                shapes.insert(
                    row_id,
                    PropertyShape {
                        property: criterion.property.as_str().to_owned(),
                        archetype: document.archetype.clone(),
                    },
                );
            }
        }
    }
    PropertiesPayload {
        shapes,
        unresolved: outcome
            .unresolved
            .iter()
            .map(|entry| entry.document.clone())
            .collect(),
    }
}

/// Project one engine obligation onto the boundary's reader.
///
/// The five fields quoin reads, and an empty collection back to the absence it
/// was on the wire: quire emits `parameters` and `target_ids` with
/// `skip_serializing_if`, so the retained TypeScript saw a missing key where
/// the engine holds an empty map. `Some(empty)` would be a third state neither
/// side has ever had.
fn obligation(source: &quoin_quire::model::Obligation) -> Obligation {
    Obligation {
        id: source.id.clone(),
        identity: None,
        document: Some(source.document.clone()),
        statement: source.statement.clone(),
        target_ids: some_unless_empty(source.target_ids.clone(), Vec::is_empty),
        method: source.method.clone(),
        criticality: source.criticality.clone(),
        parameters: some_unless_empty(source.parameters.clone(), BTreeMap::is_empty),
    }
}

/// Project one engine diagnostic onto the two fields the advisor joins on.
fn diagnostic(source: &quoin_quire::model::CoverageDiagnostic) -> CoverageDiagnostic {
    CoverageDiagnostic {
        reason: source.reason.clone(),
        value: source.value.clone(),
    }
}

/// Project one engine `coverage_matrix` entry onto the reader quoin carries.
fn matrix_requirement(
    source: &quoin_quire::model::CoverageMatrixRequirement,
    named: &TestCaseBinders,
) -> CoverageMatrixRequirement {
    CoverageMatrixRequirement {
        document: source.document.clone(),
        carried: source.carried.clone(),
        criteria: source
            .criteria
            .iter()
            .map(|criterion| matrix_criterion(criterion, named))
            .collect(),
    }
}

fn matrix_criterion(
    source: &quoin_quire::model::CoverageMatrixCriterion,
    named: &TestCaseBinders,
) -> CoverageMatrixCriterion {
    CoverageMatrixCriterion {
        id: source.id.clone(),
        method: source.method.clone(),
        binders: source.binders.iter().map(matrix_binder).collect(),
        test_case_binders: Some(named.get(&source.id).cloned().unwrap_or_default()),
        identity: source
            .identity
            .as_ref()
            .map(|identity| quoin_quire_types::TargetLocus {
                source: identity.source.clone(),
                document: identity.document.clone(),
                id: identity.id.clone(),
                origin: identity.origin.clone(),
                row: identity.row,
                line: identity.line,
            }),
        unbacked_claims: source
            .unbacked_claims
            .iter()
            .map(matrix_unbacked_claim)
            .collect(),
        status: matrix_status(source.status).to_owned(),
    }
}

fn matrix_unbacked_claim(
    source: &quoin_quire::model::CoverageMatrixUnbackedClaim,
) -> CoverageMatrixUnbackedClaim {
    use quoin_quire::model::CoverageMatrixClaimReason;

    CoverageMatrixUnbackedClaim {
        reason: match source.reason {
            CoverageMatrixClaimReason::UnmarkedTraceId => "unmarked-trace-id".to_owned(),
        },
        id: source.id.clone(),
        path: source.path.clone(),
        line: u64::try_from(source.line).unwrap_or(u64::MAX),
        symbol: source.symbol.clone(),
    }
}

fn matrix_binder(source: &quoin_quire::model::CoverageMatrixBinder) -> CoverageMatrixBinder {
    CoverageMatrixBinder {
        path: source.path.clone(),
        line: u64::try_from(source.line).unwrap_or(u64::MAX),
        column: u64::try_from(source.column).unwrap_or(u64::MAX),
        qualified_name: source.qualified_name.clone(),
        kind: source.kind.clone(),
        ignored: source.ignored,
        gated: source.gated,
    }
}

#[implements("FR-115-AC-36")]
fn implements_record(source: &quoin_quire::model::ImplementsRecord) -> ImplementsRecord {
    ImplementsRecord {
        path: source.path.clone(),
        symbol: source.symbol.clone(),
        trace_id: source.trace_id.clone(),
        form: source.form.clone(),
    }
}

/// The engine's static status in its own wire spelling. `tests.rs` holds this
/// table to the engine's `Serialize`, so a renamed variant fails there.
fn matrix_status(status: quoin_quire::model::CoverageMatrixStatus) -> &'static str {
    use quoin_quire::model::CoverageMatrixStatus as Status;
    match status {
        Status::QualifiedRecord => "qualified-record",
        Status::Retired => "retired",
        Status::Tagged => "tagged",
        Status::Gated => "gated",
        Status::Untagged => "untagged",
        Status::TaggedByIgnoredTest => "tagged-by-ignored-test",
        Status::MethodWithoutSymbol => "method-without-symbol",
        Status::InspectionRecord => "inspection-record",
    }
}

/// `None` for an empty collection, so an absence stays an absence.
fn some_unless_empty<T>(value: T, is_empty: impl FnOnce(&T) -> bool) -> Option<T> {
    if is_empty(&value) { None } else { Some(value) }
}

/// The module roots a request named, as paths.
fn paths(modules: &[String]) -> Vec<PathBuf> {
    modules.iter().map(PathBuf::from).collect()
}

/// Read a request under the domain's whole-request ceiling.
fn read<T: for<'de> Deserialize<'de>>(
    request: &serde_json::Value,
    op: &'static str,
) -> Result<T, CoreError> {
    let size = request_size(request)?;
    if size > MAX_REQUEST_BYTES {
        return Err(refusal(op, MAX_REQUEST_BYTES, size));
    }
    serde_json::from_value(request.clone()).map_err(|e| {
        CoreError::new(CoreErrorCode::BadRequest, e.to_string()).with_context("op", op)
    })
}

/// Serialise a payload into a clean success.
fn ok<T: Serialize>(payload: &T) -> Result<Response, CoreError> {
    let value = serde_json::to_value(payload)
        .map_err(|e| CoreError::new(CoreErrorCode::Io, e.to_string()))?;
    Ok(Response::ok(value))
}

/// The most source warnings of one kind that are written one by one.
const MAX_WARNINGS_PER_KIND: usize = 10;

/// [`ok`], with the warnings of the source walk as diagnostics.
#[implements("FR-029-AC-25")]
fn ok_with_source_warnings<T: Serialize>(
    payload: &T,
    notices: &[quoin_quire::Notice],
    report: &quoin_quire::model::CoverageReport,
) -> Result<Response, CoreError> {
    let mut response = ok(payload)?;
    let diagnostics = &mut response.diagnostics;
    *diagnostics = source_warnings(notices);
    diagnostics.extend(document_warnings(&report.unread_documents));
    diagnostics.extend(ambiguous_requirements(&report.diagnostics));
    diagnostics.extend(unknown_trace_ids(&report.untracked_symbols));
    Ok(response)
}

/// At most [`MAX_WARNINGS_PER_KIND`] of `messages` under `code`, each with its
/// path, then one line with the number left.
fn first_of_each<'a>(
    code: &str,
    messages: impl IntoIterator<Item = (String, Option<&'a str>)>,
) -> Vec<Diagnostic> {
    let one = |message: String, key: &str, value: Option<String>| Diagnostic {
        code: code.to_owned(),
        message,
        context: value
            .map(|value| (key.to_owned(), value))
            .into_iter()
            .collect(),
    };
    let mut messages = messages.into_iter();
    let mut named: Vec<Diagnostic> = messages
        .by_ref()
        .take(MAX_WARNINGS_PER_KIND)
        .map(|(message, path)| one(message, "path", path.map(str::to_owned)))
        .collect();
    let left = messages.count();
    if left > 0 {
        let message = format!("{left} more of this kind are not listed");
        named.push(one(message, "left", Some(left.to_string())));
    }
    named
}

/// What the documents state and the counts cannot hold: a number given twice, a
/// repeated frontmatter key, a row that was not read. `quire matrix --strict`
/// refuses each of them (quire-rs FR-050-AC-84, FR-050-AC-91).
#[implements("FR-029-AC-38")]
fn ambiguous_requirements(found: &[quoin_quire::model::CoverageDiagnostic]) -> Vec<Diagnostic> {
    let is_ambiguous = |one: &&quoin_quire::model::CoverageDiagnostic| match one.reason.as_str() {
        "id-outside-id-column"
        | "repeated-document-id"
        | "repeated-frontmatter-key"
        | "repeated-row-id" => true,
        "obligation-row-states-nothing" => one.value.is_some(),
        _ => false,
    };
    let messages = found.iter().filter(is_ambiguous).map(|one| {
        let mut message = format!("{}: {}", one.reason, one.message);
        // Some of the engine's sentences name the document themselves.
        if let Some(path) = one.path.iter().find(|path| !one.message.contains(*path)) {
            let line = one.line.map_or_else(String::new, |line| format!(":{line}"));
            message = format!("{message} ({path}{line})");
        }
        (message, one.path.as_deref())
    });
    first_of_each("requirement-ambiguous", messages)
}

/// The tests whose trace id the documents give to no criterion or test case, so they back nothing.
#[implements("FR-029-AC-40")]
fn unknown_trace_ids(found: &[quoin_quire::model::UntrackedSymbol]) -> Vec<Diagnostic> {
    let messages = found.iter().map(|one| {
        let line = one.line.map_or_else(String::new, |line| format!(":{line}"));
        let message = format!(
            "the test {} names {}, which the documents give to no criterion or test case ({}{line})",
            one.symbol, one.trace_id, one.path
        );
        (message, Some(one.path.as_str()))
    });
    first_of_each("trace-id-unknown", messages)
}

/// The documents that the engine did not read, so their criteria and test cases
/// are not in the payload: the first ten with their reasons, then the number left.
#[implements("FR-029-AC-36")]
fn document_warnings(unread: &[quoin_quire::model::UnreadInput]) -> Vec<Diagnostic> {
    let named = |message: String, key: &str, value: String| Diagnostic {
        code: "document-unreadable".to_owned(),
        message,
        context: BTreeMap::from([(key.to_owned(), value)]),
    };
    let mut diagnostics: Vec<Diagnostic> = unread
        .iter()
        .take(MAX_WARNINGS_PER_KIND)
        .map(|input| {
            let message = format!(
                "a document was not read, so what it states is unknown: {} ({})",
                input.path, input.message
            );
            named(message, "path", input.path.clone())
        })
        .collect();
    let left = unread.len().saturating_sub(MAX_WARNINGS_PER_KIND);
    if left > 0 {
        let message = format!("{left} more documents that were not read are not listed");
        diagnostics.push(named(message, "left", left.to_string()));
    }
    diagnostics
}

/// The warnings of the source walk up to the limit of their kind, then one line
/// with the number left for each kind that has more.
#[implements("FR-029-AC-25", "FR-029-AC-26")]
fn source_warnings(notices: &[quoin_quire::Notice]) -> Vec<Diagnostic> {
    let warning = |message: String, context: BTreeMap<String, String>| Diagnostic {
        code: "source-warning".to_owned(),
        message,
        context,
    };
    let mut seen: BTreeMap<&str, usize> = BTreeMap::new();
    let mut diagnostics = Vec::new();
    let is_warning =
        |notice: &&quoin_quire::Notice| notice.kind == quoin_quire::NoticeKind::SymbolExtraction;
    for notice in notices.iter().filter(is_warning) {
        // The engine writes each warning as `<kind>: <what and where>`.
        let kind = notice.message.split(':').next().unwrap_or_default();
        let count = seen.entry(kind).or_default();
        *count += 1;
        if *count <= MAX_WARNINGS_PER_KIND {
            let path = notice.path.iter();
            let context = path.map(|path| ("path".to_owned(), path.clone()));
            diagnostics.push(warning(notice.message.clone(), context.collect()));
        }
    }
    for (kind, count) in seen {
        let left = count.saturating_sub(MAX_WARNINGS_PER_KIND);
        if left > 0 {
            let context = [("kind", kind.to_owned()), ("left", left.to_string())];
            diagnostics.push(warning(
                format!("{kind}: {left} more of this kind not listed"),
                context.map(|(key, value)| (key.to_owned(), value)).into(),
            ));
        }
    }
    diagnostics
}

/// The granted quire host, or the internal fault of having none.
fn host<'a>(
    capabilities: &Capabilities<'a>,
    op: &'static str,
) -> Result<&'a dyn QuireHost, CoreError> {
    capabilities.quire.ok_or_else(|| {
        // Internal (4), not Refused (2): the caller did nothing wrong. This is
        // `main.rs` having failed to grant a capability the operation table
        // says this operation needs, and it must read as a build fault rather
        // than as "quoin declined to read your repository".
        CoreError::new(
            CoreErrorCode::Io,
            "this build dispatched a quire operation without granting a quire host",
        )
        .with_context("op", op)
    })
}

/// Refuse an oversized path before any work is done on it.
fn check_bound(op: &'static str, field: &str, value: &str) -> Result<(), CoreError> {
    if value.len() > MAX_SCALAR_BYTES {
        return Err(CoreError::new(
            CoreErrorCode::Refused,
            "a request field exceeds the accepted size",
        )
        .with_context("op", op)
        .with_context("field", field.to_owned())
        .with_context("limit_bytes", MAX_SCALAR_BYTES.to_string())
        .with_context("observed_bytes", value.len().to_string()));
    }
    Ok(())
}
