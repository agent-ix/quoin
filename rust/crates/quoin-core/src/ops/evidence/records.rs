// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The `evidence` operations that WRITE a record.
//!
//! Transcribing a suite run or a finding-shaped scan, a trust decision, a mock
//! inspection and the two append-only assurance families. Each one
//! acquires the store through the granted [`EvidenceHost`] and hands back the
//! absolute path of what it wrote.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use ix_trace_rs::implements;
use quoin_evidence::adapters::{
    AdapterSelection, CEDAR_ANALYSIS, FindingInputs, check_cedar_selection, matches_declared_tool,
    refuse_artifact, refuse_lockfile, refuse_policy, select_adapter, select_coverage_adapter,
    select_finding_adapter,
};
use quoin_evidence::assurance_records::{
    write_experiment_record, write_operational_evidence_record,
};
use quoin_evidence::composed_proof::{
    read_composed_proof_records, validate_admission_receipt, write_composed_proof_record,
};
use quoin_evidence::customer_artifact::write_customer_artifact;
use quoin_evidence::footprints::{declared_paths, declared_suites};
use quoin_evidence::go_modules::join_go_module;
use quoin_evidence::join::ObligationJoin;
use quoin_evidence::mcdc::{MCDC_ADAPTER, McdcEvidence};
use quoin_evidence::mock_inspection::{MockInspection, inspect_mocks as inspect_suite};
use quoin_evidence::monitoring::{
    Contracts, SESSION_ADAPTER, SessionKey, read_result, session_tool,
};
use quoin_evidence::origin::SourceState;
use quoin_evidence::record::{
    Covered, RecordRequest as StoreRecordRequest, covered_files, entries_with_files,
    record_run_with_coverage_matrix,
};
use quoin_evidence::scan_exceptions::{accept, scan_exceptions};
use quoin_evidence::scenario::{INTAKE_CONTRACT, INTAKE_OWNER, write_scenario_evidence};
use quoin_evidence::source::EvidenceSource;
use quoin_evidence::store::{
    bind, dated_ahead, read_bindings, write_bindings, write_coverage, write_mock_inspection,
    write_scan, write_session, write_trust_decision,
};
use quoin_evidence::trust::assess_trust;
use quoin_evidence::types::{
    Binding, Count, CoverageRecord, FindingRecord, MockInspectionRecord, NotKnownReason, RunEntry,
    RunSource, STORE_SCHEMA_VERSION, StatedTotals, TrustDecision, UnstatedReason,
};
use quoin_evidence::{CLOCK_SKEW_MINUTES, EvidenceError, ObligationId, SuiteId};
use quoin_finding_types::first_files;
use quoin_quire_types::{CoverageMatrixBinder, UnreadableSource};

use crate::capabilities::{Capabilities, EvidenceHost};
use crate::error::{CoreError, CoreErrorCode};
use ix_cli_kit::exit::Outcome;

use crate::protocol::{Diagnostic, Response};

use super::documents::{tool_name, unrepresented_views};
use super::taxonomy::map_error;
use super::wire::{
    AssuranceRecordPayload, AssuranceRecordRequest, ComposedProofRecordPayload,
    ComposedProofRecordRequest, ComposedProofsPayload, ComposedProofsRequest,
    CustomerArtifactPayload, CustomerArtifactRequest, InspectMocksPayload, InspectMocksRequest,
    MAX_ASSURANCE_RECORD_BYTES, MAX_COMPOSED_PROOF_BYTES, MAX_COMPOSED_PROOF_PAIR_BYTES,
    MAX_CUSTOMER_ARTIFACT_BYTES, MAX_INSPECT_MOCKS_BYTES, MAX_RECORD_BYTES,
    MAX_SCENARIO_RECORD_BYTES, MAX_TRUST_DECISION_BYTES, RecordPayload, RecordRequest,
    ScenarioRecordPayload, ScenarioRecordRequest, TrustDecisionPayload, TrustDecisionRequest,
};
use super::{absolute, bound, check_scalar, host, parse, value};

/// Admit and retain one exact composed planner pair.
///
/// The verifier executable comes from runtime settings, not from this request.
///
/// # Errors
/// Refuses an absent verifier, a producer refusal, or a receipt that does not
/// match the submitted pair; other failures retain the evidence error mapping.
#[implements("FR-030-AC-83", "FR-030-AC-84", "FR-030-AC-85", "FR-030-AC-86")]
pub fn record_composed_proof(
    request: &serde_json::Value,
    capabilities: &Capabilities<'_>,
) -> Result<Response, CoreError> {
    let op = "evidence.record_composed_proof";
    bound(request, op, MAX_COMPOSED_PROOF_BYTES)?;
    let request: ComposedProofRecordRequest = parse(request, op)?;
    check_scalar(op, "repo", &request.repo)?;
    check_scalar(op, "producer_identity", &request.producer_identity)?;
    check_scalar(op, "source_claim_id", &request.source_claim_id)?;
    let pair_bytes = serde_json::to_vec(&request.pair)
        .map_err(|error| CoreError::new(CoreErrorCode::BadRequest, error.to_string()))?;
    if pair_bytes.len() > MAX_COMPOSED_PROOF_PAIR_BYTES {
        return Err(CoreError::new(
            CoreErrorCode::Refused,
            "the composed-proof pair exceeds the producer input limit",
        )
        .with_context("op", op)
        .with_context("limit_bytes", MAX_COMPOSED_PROOF_PAIR_BYTES.to_string())
        .with_context("observed_bytes", pair_bytes.len().to_string()));
    }
    let verifier = capabilities.composed_proof_verifier.ok_or_else(|| {
        CoreError::new(
            CoreErrorCode::Refused,
            "composed-proof intake requires an explicitly configured trusted producer verifier",
        )
        .with_context("op", op)
    })?;
    let receipt = verifier
        .verify(&request.pair)
        .map_err(|detail| CoreError::new(CoreErrorCode::Refused, detail).with_context("op", op))?;
    validate_admission_receipt(&request.pair, &receipt).map_err(|error| map_error(&error, op))?;

    let mut input = serde_json::json!({
        "producerIdentity": request.producer_identity,
        "sourceClaimId": request.source_claim_id,
        "pair": request.pair,
    });
    if let Some(record_id) = request.record_id {
        input["recordId"] = serde_json::Value::String(record_id);
    }
    let host = host(capabilities, op)?;
    let payload = host.with_store(Path::new(&request.repo), &mut |source| {
        let stored = write_composed_proof_record(source, &input, &receipt)
            .map_err(|error| map_error(&error, op))?;
        let root = host.store_root(Path::new(&request.repo));
        value(&ComposedProofRecordPayload {
            path: absolute(&root, &stored.path),
            created: stored.created,
            record: stored.record,
        })
    })?;
    Ok(Response::ok(payload))
}

/// Report every retained pair with current producer admission, request freshness
/// and exact obligation-identity matching kept as separate facts.
#[implements("FR-040-AC-22", "FR-040-AC-23", "FR-040-AC-24", "FR-040-AC-25")]
pub fn composed_proofs(
    request: &serde_json::Value,
    capabilities: &Capabilities<'_>,
) -> Result<Response, CoreError> {
    let op = "evidence.composed_proofs";
    bound(request, op, MAX_COMPOSED_PROOF_BYTES)?;
    let request: ComposedProofsRequest = parse(request, op)?;
    check_scalar(op, "repo", &request.repo)?;
    let verifier = capabilities.composed_proof_verifier;
    let host = host(capabilities, op)?;
    let payload = host.with_store(Path::new(&request.repo), &mut |source| {
        let current_requests = request
            .current_requests
            .iter()
            .map(|current| (current.source_claim_id.clone(), current.request.clone()))
            .collect::<Vec<_>>();
        let mut unreadable = Vec::new();
        let records = read_composed_proof_records(
            source,
            &request.obligation_ids,
            &current_requests,
            |pair| {
                let verifier =
                    verifier.ok_or_else(|| "no producer verifier is configured".to_owned())?;
                let receipt = verifier.verify(pair)?;
                validate_admission_receipt(pair, &receipt).map_err(|error| error.to_string())?;
                Ok(receipt)
            },
            &mut unreadable,
        )
        .map_err(|error| map_error(&error, op))?;
        value(&ComposedProofsPayload {
            records,
            unreadable,
        })
    })?;
    Ok(Response::ok(payload))
}

/// Answer an `evidence.record`.
///
/// The branch between a run record and a finding-shaped scan record is taken
/// BEFORE anything is parsed, from the adapter registry alone. Letting a scan
/// fall through to the run path would write it into `runs/` and lose the
/// clean-versus-unrun distinction at the point of intake — silently, and
/// permanently for that record (FR-034).
///
/// # Errors
///
/// - [`CoreErrorCode::Refused`] when the request exceeds [`MAX_RECORD_BYTES`],
///   when the result document names a tool that is not `--tool`, or when the
///   store cannot be written.
/// - [`CoreErrorCode::BadRequest`] when `adapter` names nothing, or the
///   producer document does not read.
/// - [`CoreErrorCode::Io`] when no evidence host was granted.
pub fn record(
    request: &serde_json::Value,
    capabilities: &Capabilities<'_>,
) -> Result<Response, CoreError> {
    let mut response = record_request(request, capabilities)?;
    response
        .diagnostics
        .extend(dated_ahead_warning(request, capabilities)?);
    Ok(response)
}

/// A warning that names the stored records dated ahead of the clock. No reader
/// orders them, so whoever records next hears of them.
#[implements("FR-030-AC-77")]
fn dated_ahead_warning(
    request: &serde_json::Value,
    capabilities: &Capabilities<'_>,
) -> Result<Option<Diagnostic>, CoreError> {
    let op = "evidence.record";
    let request: RecordRequest = parse(request, op)?;
    let mut found = Vec::new();
    host(capabilities, op)?.with_store(Path::new(&request.repo), &mut |source| {
        found = dated_ahead(source).map_err(|e| map_error(&e, op))?;
        Ok(serde_json::Value::Null)
    })?;
    Ok((!found.is_empty()).then(|| Diagnostic {
        code: "record-dated-ahead".to_owned(),
        message: format!(
            "warning: dated more than {CLOCK_SKEW_MINUTES} minutes ahead of this clock, so no audit calls a criterion healthy until it is deleted: {}",
            found.join(", ")
        ),
        context: BTreeMap::from([("records".to_owned(), found.join(", "))]),
    }))
}

fn record_request(
    request: &serde_json::Value,
    capabilities: &Capabilities<'_>,
) -> Result<Response, CoreError> {
    let op = "evidence.record";
    bound(request, op, MAX_RECORD_BYTES)?;
    let request: RecordRequest = parse(request, op)?;
    for (field, text) in [
        ("repo", request.repo.as_str()),
        ("suite", request.suite.as_str()),
        ("tool", request.tool.as_str()),
        ("timestamp", request.timestamp.as_str()),
        ("adapter", request.adapter.as_deref().unwrap_or("")),
        ("kind", request.kind.as_deref().unwrap_or("")),
        ("run_kind", request.run_kind.as_deref().unwrap_or("")),
        (
            "measured_suite",
            request.measured_suite.as_deref().unwrap_or(""),
        ),
    ] {
        check_scalar(op, field, text)?;
    }

    let selection = AdapterSelection {
        adapter: request.adapter.as_deref(),
        tool: Some(request.tool.as_str()),
    };
    check_cedar_selection(selection).map_err(|e| map_error(&e, op))?;
    refuse_cedar_discharges(&request, op)?;
    let host = host(capabilities, op)?;
    refuse_unrecordable(&request, host, op)?;
    let is_session = request.adapter.as_deref() == Some(SESSION_ADAPTER);
    if request.imported && (is_session || select_finding_adapter(selection).is_some()) {
        return Err(CoreError::new(
            CoreErrorCode::BadRequest,
            "--imported applies only to a suite run; a scan or a session states no source",
        )
        .with_context("op", op));
    }
    let is_scan = select_finding_adapter(selection).is_some();
    if request.measured_suite.is_some()
        && (is_session || is_scan || request.adapter.as_deref() == Some(MCDC_ADAPTER))
    {
        return Err(refuse_measured(
            "it applies only to a run of mutation scores",
            op,
        ));
    }
    if is_session {
        return Ok(Response::ok(record_session(&request, host, op)?));
    }
    let is_mcdc = request.adapter.as_deref() == Some(MCDC_ADAPTER);
    if !is_mcdc && request.test_run.is_some() {
        return Err(CoreError::new(
            CoreErrorCode::BadRequest,
            format!("--test-run applies only to the {MCDC_ADAPTER} adapter"),
        )
        .with_context("op", op));
    }
    // Finding-shaped first, and that ORDER is the rule: `select_adapter` has a
    // default, so a scan that fell through here would be parsed as entries and
    // written into `runs/`, losing the clean-versus-unrun distinction at intake.
    let payload = if is_mcdc {
        super::mcdc::record(&request, host, op)?
    } else if let Some(adapter) = select_coverage_adapter(selection) {
        record_coverage(&request, adapter, host, op)?
    } else if let Some(adapter) = select_finding_adapter(selection) {
        if request.run_kind.is_some() || request.formal_rule_selection.is_some() {
            return Err(CoreError::new(
                CoreErrorCode::BadRequest,
                "--run-kind and --formal-rule-selection apply only to the differential-report adapter",
            )
            .with_context("op", op));
        }
        record_scan(&request, adapter, host, op)?
    } else {
        record_entries(
            &request,
            select_adapter(selection).map_err(|e| map_error(&e, op))?,
            host,
            op,
        )?
    };
    let outcome = if payload.get("warning").is_some() {
        Outcome::Partial
    } else {
        Outcome::Ok
    };
    Ok(Response {
        payload,
        diagnostics: Vec::new(),
        outcome,
    })
}

/// Refuse, before anything is written, a run of a suite that the registry of the
/// store does not declare.
#[implements("FR-030-AC-80")]
fn refuse_unrecordable(
    request: &RecordRequest,
    host: &dyn EvidenceHost,
    op: &'static str,
) -> Result<(), CoreError> {
    let refused =
        |message: String| CoreError::new(CoreErrorCode::Refused, message).with_context("op", op);
    let suite = SuiteId::new(&request.suite);
    let mut declared = false;
    host.with_store(Path::new(&request.repo), &mut |source| {
        declared = declared_suites(source)
            .map_err(|e| map_error(&e, op))?
            .contains(&suite);
        Ok(serde_json::Value::Null)
    })?;
    if declared {
        return Ok(());
    }
    Err(refused(format!(
        "suite {suite} is not declared in spec/evidence/suites.md; nothing was recorded",
        suite = request.suite
    )))
}

/// Take the trace ids off each entry whose test only a nested project has, and
/// return the line that names them.
#[implements("FR-030-AC-81")]
fn unbind_nested_tests(entries: &mut [RunEntry], request: &RecordRequest) -> Option<String> {
    let outer = request.source_symbols.as_deref().unwrap_or_default();
    let has = |tests: &[CoverageMatrixBinder], symbol: &str| {
        tests.iter().any(|test| test.qualified_name == symbol)
    };
    let unbound: Vec<String> = entries
        .iter_mut()
        .filter(|entry| {
            has(&request.nested_tests, entry.symbol.as_str()) && !has(outer, entry.symbol.as_str())
        })
        .filter_map(|entry| {
            let ids = entry.trace_ids.take().filter(|ids| !ids.is_empty())?;
            Some(format!("{} ({})", entry.symbol, ids.join(", ")))
        })
        .collect();
    (!unbound.is_empty()).then(|| {
        format!(
            "warning: trace ids of tests of a nested project bind nothing here: {}",
            unbound.join("; ")
        )
    })
}

/// Adapters whose entries are test cases, each of which can carry a trace id.
const TEST_CASE_ADAPTERS: [&str; 4] = ["entries", "junit", "agent-eval", "contract-conformance"];

/// The stderr lines that make a recording of test entries exit 1, if any: the
/// line of the nested project tests, then those of [`recording_warning`]. A
/// mutation run binds nothing by design, so it has no line of its own.
fn run_warning(
    request: &RecordRequest,
    adapter: &str,
    entries: &[quoin_evidence::types::RunEntry],
    (unmatched, ambiguous): (&[String], &[String]),
    join: &ObligationJoin<'_>,
    nested: Option<String>,
) -> Option<String> {
    let own = request
        .measured_suite
        .is_none()
        .then(|| recording_warning(adapter, entries, join, unmatched, ambiguous))
        .flatten();
    let lines: Vec<String> = [nested, own].into_iter().flatten().collect();
    (!lines.is_empty()).then(|| lines.join("\n"))
}

/// The stderr lines that make a recording exit 1, if any.
fn recording_warning(
    adapter: &str,
    entries: &[quoin_evidence::types::RunEntry],
    join: &ObligationJoin<'_>,
    unmatched: &[String],
    ambiguous: &[String],
) -> Option<String> {
    // A pass can bind by the tag of its test in the source, with no trace id.
    let names_criterion = entries
        .iter()
        .any(|entry| !join.obligations_of(entry).is_empty());
    let untagged = untagged_cases(entries, join);
    let warnings: Vec<String> = [
        unbound_warning(
            adapter,
            entries,
            names_criterion,
            unmatched,
            ambiguous,
            &untagged,
        ),
        unobserved_warning(adapter, entries),
    ]
    .into_iter()
    .flatten()
    .collect();
    (!warnings.is_empty()).then(|| warnings.join("\n"))
}

/// The only skip `fsl-monitor` records is a clause that held over a log without
/// an access.
#[implements("FR-277-AC-10")]
fn unobserved_warning(
    adapter: &str,
    entries: &[quoin_evidence::types::RunEntry],
) -> Option<String> {
    let skipped: Vec<&str> = entries
        .iter()
        .filter(|entry| entry.outcome == quoin_evidence::types::Outcome::Skip)
        .map(|entry| entry.symbol.as_str())
        .collect();
    (adapter == "fsl-monitor" && !skipped.is_empty()).then(|| {
        format!(
            "warning: nothing observed: the log holds no access, so {} is no pass; record the log of a period with accesses",
            skipped.join(", ")
        )
    })
}

/// The line for ids that bind nothing, and for a run that names no criterion.
///
/// An unmatched id and a run no entry of which carries an id are never both
/// true: an unmatched id is carried by an entry.
fn unbound_warning(
    adapter: &str,
    entries: &[quoin_evidence::types::RunEntry],
    names_criterion: bool,
    unmatched: &[String],
    ambiguous: &[String],
    untagged: &str,
) -> Option<String> {
    if !ambiguous.is_empty() {
        return Some(format!(
            "warning: ambiguous run symbols: {}",
            ambiguous.join(", ")
        ));
    }
    if !unmatched.is_empty() {
        return Some(format!(
            "warning: unmatched trace ids: {}",
            unmatched.join(", ")
        ));
    }
    (!names_criterion
        && TEST_CASE_ADAPTERS.contains(&adapter)
        && !entries.is_empty()
        && entries
            .iter()
            .all(|entry| entry.trace_ids.as_ref().is_none_or(Vec::is_empty)))
    .then(|| {
        format!(
            "warning: no entry carries a trace id: {} entries recorded, none can bind{untagged}",
            entries.len()
        )
    })
}

/// What to do about passing entries whose tests carry only the id of a test case: a
/// result without a trace id binds by the criterion's own tag alone.
#[implements("FR-030-AC-60")]
fn untagged_cases(
    entries: &[quoin_evidence::types::RunEntry],
    join: &ObligationJoin<'_>,
) -> String {
    let passed = entries
        .iter()
        .filter(|entry| entry.outcome == quoin_evidence::Outcome::Pass);
    let found: BTreeSet<String> = passed
        .flat_map(|entry| {
            let ids = join.by_case_tag(entry).into_iter();
            ids.map(move |id| {
                let test = entry.symbol.as_str();
                format!(
                    "{test} carries only a test case id of {id}: give the test the criterion's tag"
                )
            })
        })
        .collect();
    if found.is_empty() {
        return String::new();
    }
    format!("; {}", first_files(found.iter().map(String::as_str)))
}

/// The scanner's own claim about its identity, checked against the suite's
/// declared tool. A scan recorded under the wrong tool is a transcript that
/// names a producer that did not produce it.
fn require_tool_identity(
    request: &RecordRequest,
    adapter: quoin_evidence::adapters::FindingAdapter,
    reported: Option<&str>,
    op: &'static str,
) -> Result<(), CoreError> {
    let tool_identity_matches = reported.is_none_or(|reported| {
        if ["afl++", "cargo-fuzz", "libfuzzer", "pen-test"].contains(&adapter.name) {
            reported == adapter.name
                && adapter
                    .tools
                    .iter()
                    .any(|alias| matches_declared_tool(&request.tool, alias))
        } else {
            reported == request.tool
                || Some(reported) == tool_name(&request.tool)
                || adapter.tools.iter().any(|alias| {
                    reported == adapter.name && matches_declared_tool(&request.tool, alias)
                })
        }
    });
    if !tool_identity_matches {
        let reported = reported.unwrap_or("unknown");
        return Err(CoreError::new(
            CoreErrorCode::Refused,
            format!(
                "result tool identity {reported:?} does not match --tool {:?}",
                request.tool
            ),
        )
        .with_context("op", op));
    }
    Ok(())
}

/// A coverage recording: the figures of one report, kept beside the runs and
/// scans. It binds nothing, so nothing that would bind is taken.
#[implements("FR-290-AC-1", "FR-290-AC-7", "FR-290-AC-12", "FR-290-AC-15")]
fn record_coverage(
    request: &RecordRequest,
    adapter: quoin_evidence::adapters::CoverageAdapter,
    host: &dyn EvidenceHost,
    op: &'static str,
) -> Result<serde_json::Value, CoreError> {
    let refused = [
        ("--discharges", !request.discharges.is_empty()),
        ("--kind", request.kind.is_some()),
        ("--lineage", request.lineage.is_some()),
        ("--measured-suite", request.measured_suite.is_some()),
        ("--imported", request.imported),
        ("--run-kind", request.run_kind.is_some()),
        (
            "--formal-rule-selection",
            request.formal_rule_selection.is_some(),
        ),
        ("--log", request.log.is_some()),
        ("--policy", request.policy.is_some()),
        ("--capability-root", request.artifact.is_some()),
        ("--lockfile", request.lockfile.is_some()),
    ];
    if let Some((option, _)) = refused.iter().find(|(_, given)| *given) {
        return Err(CoreError::new(
            CoreErrorCode::BadRequest,
            format!(
                "{option} does not apply to the {} adapter: a coverage record discharges nothing \
                 and holds only the figures of the report; nothing was recorded",
                adapter.name
            ),
        )
        .with_context("op", op));
    }
    let refusal = |error: EvidenceError| {
        let mut error = map_error(&error, op);
        if let Some(name) = &request.results_name {
            error.message = format!("{} (results file {name})", error.message).into();
        }
        error
    };
    let repo = Path::new(&request.repo);
    // A report names absolute paths as the tool saw them, with links resolved.
    let absolute_repo = repo
        .canonicalize()
        .or_else(|_| std::path::absolute(repo))
        .map_err(|error| {
            CoreError::new(CoreErrorCode::Io, format!("{}: {error}", request.repo))
                .with_context("op", op)
        })?;
    let result = (adapter.parse)(&request.results, &request.tool)
        .and_then(|result| result.relative_to(adapter.name, &absolute_repo.to_string_lossy()))
        .map_err(refusal)?;
    let report_warnings = stated_total_warnings(&result.files, result.stated_totals);
    let record = CoverageRecord {
        schema_version: STORE_SCHEMA_VERSION,
        suite: SuiteId::new(&request.suite),
        tool: request.tool.clone(),
        timestamp: request.timestamp.clone(),
        files: result.files,
        stated_totals: result.stated_totals,
    };
    let root = host.store_root(repo);
    host.with_store(repo, &mut |source| {
        let path = write_coverage(source, &record).map_err(refusal)?;
        value(&RecordPayload::Coverage {
            coverage_path: absolute(&root, &path),
            files: record.files.len(),
            report_warnings: report_warnings.clone(),
        })
    })
}

/// One line for each kind of total that the report states other than its files
/// list.
#[implements("FR-290-AC-7")]
fn stated_total_warnings(
    files: &[quoin_evidence::types::FileCoverage],
    stated: Option<StatedTotals>,
) -> Vec<String> {
    let Some(stated) = stated else {
        return Vec::new();
    };
    [("lines", stated.lines), ("branches", stated.branches)]
        .into_iter()
        .filter_map(|(kind, stated)| {
            let stated = stated?;
            let listed = counted(files, kind);
            Some(format!(
                "warning: the report states {} of {} {kind} covered and its files list {} of {}; \
                 both are kept",
                stated.covered, stated.valid, listed.covered, listed.valid
            ))
        })
        .collect()
}

/// The sum of the lines, or of the measured branches, of `files`.
fn counted(files: &[quoin_evidence::types::FileCoverage], kind: &str) -> Count {
    files.iter().fold(Count::default(), |sum, file| {
        let count = match (kind, file.branches) {
            ("lines", _) => file.lines,
            (_, quoin_evidence::types::Branches::Measured(branches)) => branches,
            (_, quoin_evidence::types::Branches::NotMeasured) => Count::default(),
        };
        Count {
            covered: sum.covered.saturating_add(count.covered),
            valid: sum.valid.saturating_add(count.valid),
        }
    })
}

/// The finding-shaped half of [`record`]: write the scan, then bind what it
/// discharges unless the scan was vacuous.
#[implements("FR-278-AC-4", "FR-278-AC-7")]
fn record_scan(
    request: &RecordRequest,
    adapter: quoin_evidence::adapters::FindingAdapter,
    host: &dyn EvidenceHost,
    op: &'static str,
) -> Result<serde_json::Value, CoreError> {
    if request.log.is_some() {
        return Err(CoreError::new(
            CoreErrorCode::BadRequest,
            "--log applies only to the fsl-monitor adapter",
        )
        .with_context("op", op));
    }
    let mut result = adapter
        .run_with(
            &request.results,
            FindingInputs {
                policy: request.policy.as_deref(),
                artifact: request.artifact.as_deref(),
                lockfile: request.lockfile.as_deref(),
            },
        )
        .map_err(|e| map_error(&e, op))?;
    require_tool_identity(request, adapter, result.tool.as_deref(), op)?;
    let source = if adapter.reads_source() {
        read_analysed_source(request, &mut result, host, op)?
    } else {
        None
    };
    write_scan_record(request, &result, None, source.as_ref(), host, op)
}

/// Close the findings that a person accepts, and state the files that the store
/// declares for the suite, as the scan read them.
#[implements("FR-310-AC-3", "FR-310-AC-6")]
fn read_analysed_source(
    request: &RecordRequest,
    result: &mut quoin_evidence::adapters::FindingResult,
    host: &dyn EvidenceHost,
    op: &'static str,
) -> Result<Option<RunSource>, CoreError> {
    let suite = SuiteId::new(&request.suite);
    let mut exceptions = Vec::new();
    let mut declared = BTreeSet::new();
    host.with_store(Path::new(&request.repo), &mut |source| {
        exceptions = scan_exceptions(source, &suite).map_err(|e| map_error(&e, op))?;
        declared = declared_paths(source, &suite).map_err(|e| map_error(&e, op))?;
        Ok(serde_json::Value::Null)
    })?;
    if !exceptions.is_empty() {
        let files = exceptions.iter().map(|it| it.path.clone()).collect();
        let objects = match run_source(request, host, files, Covered::default()) {
            RunSource::Read { objects, .. } => objects,
            RunSource::NotKnown { .. } => BTreeMap::new(),
        };
        let notes = accept(&mut result.findings, &exceptions, &objects);
        result.notes.extend(notes);
    }
    if declared.is_empty() {
        return Ok(None);
    }
    Ok(Some(run_source(
        request,
        host,
        declared,
        Covered::default(),
    )))
}

/// Write the scan of `result` and bind what `--discharges` names.
pub(super) fn write_scan_record(
    request: &RecordRequest,
    result: &quoin_evidence::adapters::FindingResult,
    structural_coverage: Option<&McdcEvidence>,
    source_read: Option<&RunSource>,
    host: &dyn EvidenceHost,
    op: &'static str,
) -> Result<serde_json::Value, CoreError> {
    let vacuous = result.rules_evaluated == Some(0);
    let ids = stated_obligations(&request.discharges);

    let root = host.store_root(Path::new(&request.repo));
    host.with_store(Path::new(&request.repo), &mut |source| {
        // Held to the end of the closure: the graph below is read, extended
        // and rewritten whole (PLAT-1791).
        let _lock = source.lock_store().map_err(|e| map_error(&e, op))?;
        let scan_path = write_scan(
            source,
            &FindingRecord {
                schema_version: STORE_SCHEMA_VERSION,
                suite: SuiteId::new(&request.suite),
                tool: request.tool.clone(),
                evidence_kind: request.kind.clone(),
                timestamp: request.timestamp.clone(),
                ruleset: result.ruleset.clone(),
                rules_evaluated: result.rules_evaluated,
                findings: result.findings.clone(),
                evaluated: result.evaluated.clone(),
                notes: result.notes.clone(),
                security_test: result.security_test.clone(),
                structural_coverage: structural_coverage.cloned(),
                source: source_read.cloned(),
            },
        )
        .map_err(|e| map_error(&e, op))?;

        let (mut bound_ids, mut unknown) = (Vec::new(), Vec::new());
        // A rule-less scan reports zero findings and proves nothing, so binding
        // on it would put the store's strongest claim behind its weakest
        // evidence (FR-034 vacuity).
        if !ids.is_empty() && !vacuous {
            let mut bindings = read_bindings(source)
                .map_err(|e| map_error(&e, op))?
                .bindings;
            for id in &ids {
                if !request.obligations.iter().any(|o| &o.id == id) {
                    unknown.push(id.clone());
                    continue;
                }
                let outcome = bind(
                    &bindings,
                    &Binding {
                        obligation: ObligationId::new(id),
                        suite: SuiteId::new(&request.suite),
                        // A scan binds no symbol: it has none. The record is
                        // the evidence.
                        symbols: Vec::new(),
                        origins: BTreeMap::new(),
                        files: BTreeMap::new(),
                        skip_marked: BTreeSet::new(),
                        lineage: request.lineage.clone(),
                    },
                );
                bindings = outcome.bindings;
                if outcome.created {
                    bound_ids.push(id.clone());
                }
            }
            write_bindings(source, &bindings).map_err(|e| map_error(&e, op))?;
        }
        unknown.sort();
        value(&RecordPayload::Scan {
            scan_path: absolute(&root, &scan_path),
            findings: result.findings.clone(),
            bound: bound_ids,
            unknown,
            vacuous,
            rules_evaluated: result.rules_evaluated,
            security_test: result.security_test.clone(),
            notes: result.notes.clone(),
            unrepresented: result.unrepresented.as_deref().map(unrepresented_views),
            source: source_read.cloned(),
        })
    })
}

/// Record a monitoring session from its result document: the run is made from
/// the document, so nothing else about the result can be stated here.
#[implements("FR-280-AC-17", "FR-280-AC-27")]
fn record_session(
    request: &RecordRequest,
    host: &dyn EvidenceHost,
    op: &'static str,
) -> Result<serde_json::Value, CoreError> {
    let bad = |message: &str| {
        CoreError::new(CoreErrorCode::BadRequest, message.to_owned()).with_context("op", op)
    };
    refuse_finding_inputs(request, SESSION_ADAPTER, op)?;
    if request.kind.is_some()
        || request.run_kind.is_some()
        || request.formal_rule_selection.is_some()
    {
        return Err(bad(
            "the fsl-monitor-session adapter takes no --kind, --run-kind or --formal-rule-selection",
        ));
    }
    let stated = stated_obligations(&request.discharges);
    let [criterion] = stated.as_slice() else {
        return Err(bad(
            "the fsl-monitor-session adapter requires exactly one --discharges id",
        ));
    };
    if !request
        .obligations
        .iter()
        .any(|known| &known.id == criterion)
    {
        return Err(bad(&format!(
            "--discharges {criterion}: no requirement states this criterion"
        )));
    }
    let contracts = Contracts::load().map_err(|error| map_error(&error, op))?;
    let result = read_result(&contracts, request.results.as_bytes()).map_err(|refusal| {
        let error = EvidenceError::Adapter {
            adapter: SESSION_ADAPTER.to_owned(),
            message: refusal.to_string(),
        };
        map_error(&error, op)
    })?;
    let tool = session_tool(&result.fsl_version);
    if request.tool != tool {
        return Err(CoreError::new(
            CoreErrorCode::Refused,
            format!(
                "the document names fsl {}, so --tool has to be {tool:?}",
                result.fsl_version
            ),
        )
        .with_context("op", op));
    }
    let key = SessionKey {
        suite: SuiteId::new(&request.suite),
        timestamp: request.timestamp.clone(),
        criterion: criterion.clone(),
    };
    let root = host.store_root(Path::new(&request.repo));
    host.with_store(Path::new(&request.repo), &mut |source| {
        let written = write_session(source, &key, &result, request.lineage.clone())
            .map_err(|error| map_error(&error, op))?;
        value(&RecordPayload::Run {
            run_path: absolute(&root, &written.run_path),
            document_path: Some(absolute(&root, &written.document_path)),
            bound: written
                .is_newly_bound
                .then(|| ObligationId::new(criterion))
                .into_iter()
                .collect(),
            unmatched: Vec::new(),
            declared: Vec::new(),
            ambiguous: Vec::new(),
            warning: None,
            report_warnings: Vec::new(),
            unrepresented: None,
            source: None,
        })
    })
}

/// The obligation ids a recorder stated with `--discharges`: trimmed, sorted,
/// deduplicated, blanks dropped.
fn stated_obligations(discharges: &[String]) -> Vec<String> {
    let mut ids: Vec<String> = discharges
        .iter()
        .map(|id| id.trim().to_owned())
        .filter(|id| !id.is_empty())
        .collect();
    ids.sort();
    ids.dedup();
    ids
}

/// A run-shaped adapter reads no policy and no producer artifact, and only
/// `fsl-monitor` reads a log.
fn refuse_finding_inputs(
    request: &RecordRequest,
    adapter: &str,
    op: &'static str,
) -> Result<(), CoreError> {
    if request.policy.is_some() {
        return Err(map_error(&refuse_policy(adapter), op));
    }
    if request.artifact.is_some() {
        return Err(map_error(&refuse_artifact(adapter), op));
    }
    if request.lockfile.is_some() {
        return Err(map_error(&refuse_lockfile(adapter), op));
    }
    if request.log.is_some() && adapter != "fsl-monitor" {
        return Err(CoreError::new(
            CoreErrorCode::BadRequest,
            format!("--log applies only to the fsl-monitor adapter; {adapter} refuses it"),
        )
        .with_context("op", op));
    }
    Ok(())
}

/// A policy-analysis result names what each question discharges, so a stated id
/// has nowhere to go.
#[implements("FR-276-AC-11")]
fn refuse_cedar_discharges(request: &RecordRequest, op: &'static str) -> Result<(), CoreError> {
    if request.adapter.as_deref() != Some(CEDAR_ANALYSIS) || request.discharges.is_empty() {
        return Ok(());
    }
    Err(CoreError::new(
        CoreErrorCode::BadRequest,
        format!("discharges_not_supported: the {CEDAR_ANALYSIS} adapter takes no --discharges"),
    )
    .with_context("op", op)
    .with_context("refusal", "discharges_not_supported"))
}

/// Run adapters that accept `--discharges` (FR-041 and FR-152).
const DISCHARGING_ADAPTERS: [&str; 2] = ["sbom", "differential-report"];

/// Read a monitor summary with its log, under the exact version FSL printed.
#[implements("FR-041-AC-9", "FR-277-AC-5", "FR-277-AC-7", "FR-277-AC-11")]
fn fsl_monitor_result(
    request: &RecordRequest,
    op: &'static str,
) -> Result<quoin_evidence::adapters::AdapterResult, CoreError> {
    if !request.discharges.is_empty() {
        return Err(CoreError::new(
            CoreErrorCode::BadRequest,
            "fsl-monitor does not carry rule identity and cannot discharge an obligation; use fsl-monitor-session for rule-bound evidence",
        )
        .with_context("op", op));
    }
    if !request
        .tool
        .strip_prefix("fsl monitor ")
        .is_some_and(quoin_evidence::adapters::is_canonical_semver)
    {
        return Err(CoreError::new(
            CoreErrorCode::Refused,
            "fsl-monitor requires --tool \"fsl monitor <semver>\" with an exact semantic version",
        )
        .with_context("op", op));
    }
    let log = request.log.as_deref().ok_or_else(|| {
        CoreError::new(
            CoreErrorCode::BadRequest,
            "--log is required for fsl-monitor",
        )
        .with_context("op", op)
    })?;
    quoin_evidence::adapters::parse_fsl_monitor(&request.results, log)
        .map_err(|error| map_error(&error, op))
}

/// Read the results with the parser and the request members the adapter needs.
fn transcribe(
    request: &RecordRequest,
    adapter: quoin_evidence::adapters::RunAdapter,
    op: &'static str,
) -> Result<quoin_evidence::adapters::AdapterResult, CoreError> {
    if adapter.name == "fsl-monitor" {
        fsl_monitor_result(request, op)
    } else if adapter.name == "differential-report" {
        let run_kind = request.run_kind.as_deref().ok_or_else(|| {
            CoreError::new(
                CoreErrorCode::BadRequest,
                "--run-kind is required for differential-report runs",
            )
            .with_context("op", op)
        })?;
        quoin_evidence::adapters::parse_differential_report_for_run(
            &request.results,
            run_kind,
            request.formal_rule_selection.as_ref(),
        )
        .map_err(|error| map_error(&error, op))
    } else {
        if adapter.name == "junit" {
            quoin_evidence::adapters::parse_junit_for_tool(&request.results, &request.tool)
        } else {
            (adapter.parse)(&request.results)
        }
        .map_err(|e| {
            let mut error = map_error(&e, op);
            if let Some(name) = &request.results_name {
                error.message = format!("{} (results file {name})", error.message).into();
            }
            error
        })
    }
}

/// What the request says about the tests of the source.
fn source_state(request: &RecordRequest) -> SourceState {
    let tests = request.source_symbols.as_deref().unwrap_or_default();
    let unread = &request.unreadable_sources;
    let mut state = SourceState::scanned(&request.coverage_matrix, tests, unread);
    if request.source_symbols.is_none() {
        // A caller that did not look knows as little as one that could read no file.
        state.set_scanned(&[UnreadableSource::default()]);
    }
    state.set_root(Path::new(&request.repo));
    for obligation in &request.obligations {
        for case in obligation.target_ids.iter().flatten() {
            state.add_case(&obligation.id, case);
        }
    }
    state
}

/// Each ambiguous symbol, followed by the files that hold its name.
fn with_candidate_files(ambiguous: &[String], state: &SourceState) -> Vec<String> {
    let described = ambiguous.iter().map(|symbol| {
        let files = state.candidates(symbol);
        if files.is_empty() {
            symbol.clone()
        } else {
            format!("{symbol} ({files})")
        }
    });
    described.collect()
}

/// What the run of `entries` says about its source: the footprint that the store
/// declares for the suite, and what the results connect.
#[implements("FR-296-AC-1", "FR-296-AC-10")]
fn stated_source(
    request: &RecordRequest,
    host: &dyn EvidenceHost,
    source: &dyn EvidenceSource,
    (suite, entries): (&SuiteId, &[quoin_evidence::types::RunEntry]),
    state: &SourceState,
    projection: Option<&serde_json::Value>,
) -> Result<RunSource, EvidenceError> {
    let declared = declared_paths(source, suite)?;
    let covered = covered_files(
        entries,
        &request.obligations,
        &request.coverage_matrix,
        state,
        projection,
    )?;
    Ok(run_source(request, host, declared, covered))
}

/// What a run of `suite` says about its source: the declared footprint and `files`,
/// the tests and documents that it connects, as they are on disk.
#[implements("FR-296-AC-1", "FR-296-AC-8", "FR-296-AC-10")]
fn run_source(
    request: &RecordRequest,
    host: &dyn EvidenceHost,
    mut declared: BTreeSet<String>,
    covered: Covered,
) -> RunSource {
    let not_known = |reason| RunSource::NotKnown { reason };
    if request.imported {
        return not_known(NotKnownReason::ImportedResult);
    }
    let Some(results_written) = request.results_written else {
        return not_known(NotKnownReason::ResultsTimeNotKnown);
    };
    declared.extend(covered.files);
    let mut source = host.read_source(Path::new(&request.repo), &declared, results_written);
    if let RunSource::Read { unstated_tests, .. } = &mut source {
        let unfiled = covered.unfiled.into_iter();
        unstated_tests.extend(unfiled.map(|test| (test, UnstatedReason::NameNotInSource)));
    }
    source
}

/// The run adapters that take no `--discharges`, and those that alone take
/// `--run-kind` and `--formal-rule-selection`.
fn refuse_run_flags(
    request: &RecordRequest,
    adapter: &str,
    discharges: bool,
    op: &'static str,
) -> Result<(), CoreError> {
    if discharges && !DISCHARGING_ADAPTERS.contains(&adapter) {
        return Err(CoreError::new(
            CoreErrorCode::BadRequest,
            format!(
                "--discharges applies to finding-shaped recordings and the {} adapters; the {} adapter derives what it discharges from the trace ids its entries carry",
                DISCHARGING_ADAPTERS.join(" and "),
                adapter
            ),
        )
        .with_context("op", op));
    }
    if adapter != "differential-report"
        && (request.run_kind.is_some() || request.formal_rule_selection.is_some())
    {
        return Err(CoreError::new(
            CoreErrorCode::BadRequest,
            "--run-kind and --formal-rule-selection apply only to the differential-report adapter",
        )
        .with_context("op", op));
    }
    Ok(())
}

fn refuse_measured(why: &str, op: &'static str) -> CoreError {
    CoreError::new(
        CoreErrorCode::BadRequest,
        format!("--measured-suite refused: {why}; nothing was recorded"),
    )
    .with_context("op", op)
}

/// What `--measured-suite` takes: mutation scores alone, of another suite.
#[implements("FR-030-AC-73")]
fn refuse_measured_run(
    request: &RecordRequest,
    entries: &[quoin_evidence::types::RunEntry],
    op: &'static str,
) -> Result<(), CoreError> {
    let Some(measured) = request.measured_suite.as_deref() else {
        return Ok(());
    };
    if measured.trim().is_empty() {
        return Err(refuse_measured("the suite id is empty", op));
    }
    if measured == request.suite {
        return Err(refuse_measured("a run cannot measure its own suite", op));
    }
    if !request.discharges.is_empty() {
        return Err(refuse_measured("a mutation run takes no --discharges", op));
    }
    for entry in entries {
        let symbol = entry.symbol.as_str();
        if entry.metric.as_deref() != Some(quoin_evidence::types::MUTATION_SCORE_METRIC) {
            return Err(refuse_measured(
                &format!("entry {symbol} is not labelled metric: mutation-score"),
                op,
            ));
        }
        if entry.trace_ids.as_ref().is_some_and(|ids| !ids.is_empty()) {
            return Err(refuse_measured(
                &format!("entry {symbol} carries a trace id"),
                op,
            ));
        }
    }
    Ok(())
}

/// The trace ids that bind nothing, split into those that the specification declares
/// and those that name nothing.
#[implements("FR-030-AC-7", "FR-030-AC-75")]
fn by_declaration(
    unbound: Vec<String>,
    declared_ids: &BTreeSet<String>,
) -> (Vec<String>, Vec<String>) {
    unbound
        .into_iter()
        .partition(|id| declared_ids.contains(id))
}

/// Puts each id of `known` on every entry that does not carry it.
fn add_trace_ids(entries: &mut [RunEntry], known: &[String]) {
    if known.is_empty() {
        return;
    }
    for entry in entries {
        let trace_ids = entry.trace_ids.get_or_insert_with(Vec::new);
        for id in known {
            if !trace_ids.contains(id) {
                trace_ids.push(id.clone());
            }
        }
    }
}

/// The run-shaped half of [`record`]: transcribe the entries and let
/// `quoin_evidence::record::record_run` update the binding graph.
#[implements("FR-030-AC-18", "FR-030-AC-82", "FR-277-AC-6")]
fn record_entries(
    request: &RecordRequest,
    adapter: quoin_evidence::adapters::RunAdapter,
    host: &dyn EvidenceHost,
    op: &'static str,
) -> Result<serde_json::Value, CoreError> {
    refuse_finding_inputs(request, adapter.name, op)?;
    let result = transcribe(request, adapter, op)?;
    let unrepresented = result.unrepresented.as_deref().map(unrepresented_views);
    let analysis_projection = result.analysis_projection;
    let modules = result.modules;
    let dotted = result.dotted;
    // An inventory (SBOM) names no obligation, so the recorder states which
    // one it was produced to discharge (FR-041). A stated id an obligation
    // states goes onto every entry as a trace id, which is the one join
    // `record_run` already makes, so only a passing entry binds. An id no
    // obligation states is reported `unmatched` here, so an inventory with no
    // entries cannot swallow it. Only the adapters in
    // `DISCHARGING_ADAPTERS` take `--discharges`: on a test run it would let a red suite
    // discharge a stated obligation. An FSL summary also cannot take it: it names
    // no rule identity, so only the rule-bound session adapter can discharge.
    let stated = stated_obligations(&request.discharges);
    refuse_run_flags(request, adapter.name, !stated.is_empty(), op)?;
    refuse_measured_run(request, &result.entries, op)?;
    let (known, unknown): (Vec<String>, Vec<String>) = stated
        .into_iter()
        .partition(|id| request.obligations.iter().any(|o| &o.id == id));
    let report_warnings = result.warnings;
    let state = source_state(request);
    let join = ObligationJoin::new(&request.obligations, &request.coverage_matrix, &state);
    let root = host.store_root(Path::new(&request.repo));
    host.with_store(Path::new(&request.repo), &mut |source| {
        let suite = SuiteId::new(&request.suite);
        let external = quoin_evidence::external::suites(source)
            .map_err(|e| map_error(&e, op))?
            .contains_key(suite.as_str());
        let mut entries = result.entries.clone();
        let nested = if external {
            None
        } else {
            if let Some(module) = &result.go_module {
                join_go_module(adapter.name, &mut entries, module, Path::new(&request.repo))
                    .map_err(|e| map_error(&e, op))?;
            }
            let nested = unbind_nested_tests(&mut entries, request);
            add_trace_ids(&mut entries, &known);
            nested
        };
        let key = (&suite, request.timestamp.as_str());
        let files = (&modules, &dotted);
        let entries = entries_with_files(source, key, entries, files, &state)
            .map_err(|e| map_error(&e, op))?;
        let projection = analysis_projection.as_ref();
        let stated = if external {
            RunSource::NotKnown {
                reason: NotKnownReason::ImportedResult,
            }
        } else {
            stated_source(
                request,
                host,
                source,
                (&suite, &entries),
                &state,
                projection,
            )
            .map_err(|e| map_error(&e, op))?
        };
        let store_request = StoreRecordRequest {
            suite: suite.clone(),
            tool: request.tool.clone(),
            evidence_kind: request.kind.clone(),
            lineage: request.lineage.clone(),
            timestamp: request.timestamp.clone(),
            entries: entries.clone(),
            source: Some(stated),
            measured_suite: request.measured_suite.as_deref().map(SuiteId::new),
        };
        let outcome = if let Some(projection) = analysis_projection.as_ref() {
            quoin_evidence::record::record_run_with_analysis_projection(
                source,
                &store_request,
                &request.obligations,
                &state,
                projection,
            )
        } else {
            record_run_with_coverage_matrix(
                source,
                &store_request,
                &request.obligations,
                &request.coverage_matrix,
                &state,
            )
        }
        .map_err(|e| map_error(&e, op))?;
        let (declared, mut unmatched) = by_declaration(outcome.unmatched, &request.declared_ids);
        let ambiguous = outcome.ambiguous;
        let candidates = with_candidate_files(&ambiguous, &state);
        unmatched.extend(unknown.iter().cloned());
        unmatched.sort();
        unmatched.dedup();
        value(&RecordPayload::Run {
            run_path: absolute(&root, &outcome.run_path),
            document_path: None,
            bound: outcome.bound,
            // A mutation run binds nothing by design, so it warns of nothing.
            warning: if external {
                unobserved_warning(adapter.name, &entries)
            } else {
                run_warning(
                    request,
                    adapter.name,
                    // As stored: the source's names and files, not the report's.
                    &entries,
                    (&unmatched, &candidates),
                    &join,
                    nested,
                )
            },
            unmatched,
            declared,
            ambiguous,
            unrepresented: unrepresented.clone(),
            source: outcome.source,
            report_warnings: report_warnings.clone(),
        })
    })
}

/// Answer an `evidence.trust_decision`.
///
/// # Errors
///
/// - [`CoreErrorCode::Refused`] when the request exceeds
///   [`MAX_TRUST_DECISION_BYTES`], or when the store cannot be written.
/// - [`CoreErrorCode::BadRequest`] when the document is not a trust decision or
///   fails the FR-093 boundary.
/// - [`CoreErrorCode::Io`] when no evidence host was granted.
pub fn trust_decision(
    request: &serde_json::Value,
    capabilities: &Capabilities<'_>,
) -> Result<Response, CoreError> {
    let op = "evidence.trust_decision";
    bound(request, op, MAX_TRUST_DECISION_BYTES)?;
    let request: TrustDecisionRequest = parse(request, op)?;
    check_scalar(op, "repo", &request.repo)?;
    let decision: TrustDecision =
        serde_json::from_value(request.decision.clone()).map_err(|e| {
            CoreError::new(CoreErrorCode::BadRequest, format!("trust decision: {e}"))
                .with_context("op", op)
        })?;
    // Assessed BEFORE it is written, because `assess_trust` validates: a
    // decision the boundary refuses must never reach the store, and a store
    // that held one could render it as `accepted`.
    let assessment = assess_trust(&decision).map_err(|e| map_error(&e, op))?;

    let host = host(capabilities, op)?;
    let root = host.store_root(Path::new(&request.repo));
    let payload = host.with_store(Path::new(&request.repo), &mut |source| {
        let path = write_trust_decision(source, &decision).map_err(|e| map_error(&e, op))?;
        value(&TrustDecisionPayload {
            path: absolute(&root, &path),
            assessment: assessment.clone(),
        })
    })?;
    Ok(Response::ok(payload))
}

/// Answer an `evidence.inspect_mocks`.
///
/// An empty completed inspection is recorded too. That is how audit tells
/// "looked and found no relevant injections" from "nobody looked"
/// (agent-ix/quoin#204). The record names the tests it answers for, so a suite
/// the inspection cannot read is not one it found clean.
///
/// # Errors
///
/// - [`CoreErrorCode::Refused`] when the request exceeds
///   [`MAX_INSPECT_MOCKS_BYTES`], or when the source walk fails.
/// - [`CoreErrorCode::Io`] when no evidence host was granted.
pub fn inspect_mocks(
    request: &serde_json::Value,
    capabilities: &Capabilities<'_>,
) -> Result<Response, CoreError> {
    let op = "evidence.inspect_mocks";
    bound(request, op, MAX_INSPECT_MOCKS_BYTES)?;
    let request: InspectMocksRequest = parse(request, op)?;
    for (field, text) in [
        ("repo", request.repo.as_str()),
        ("suite", request.suite.as_str()),
        ("tool", request.tool.as_str()),
        ("timestamp", request.timestamp.as_str()),
    ] {
        check_scalar(op, field, text)?;
    }

    let host = host(capabilities, op)?;
    let root = host.store_root(Path::new(&request.repo));
    let payload = host.with_store(Path::new(&request.repo), &mut |source| {
        let suite = SuiteId::new(&request.suite);
        let MockInspection { injections, tests } =
            inspect_suite(source, &suite).map_err(|e| map_error(&e, op))?;
        let path = if request.dry_run {
            None
        } else {
            Some(
                write_mock_inspection(
                    source,
                    &MockInspectionRecord {
                        schema_version: STORE_SCHEMA_VERSION,
                        suite: suite.clone(),
                        tool: request.tool.clone(),
                        timestamp: request.timestamp.clone(),
                        injections: injections.clone(),
                        tests: Some(tests.clone()),
                    },
                )
                .map_err(|e| map_error(&e, op))
                .map(|written| absolute(&root, written))?,
            )
        };
        value(&InspectMocksPayload {
            path,
            injections,
            tests,
        })
    })?;
    Ok(Response::ok(payload))
}

/// Answer an `evidence.record_experiment`.
///
/// # Errors
///
/// As [`record_operational`].
pub fn record_experiment(
    request: &serde_json::Value,
    capabilities: &Capabilities<'_>,
) -> Result<Response, CoreError> {
    assurance_record(request, capabilities, AssuranceFamily::Experiment)
}

/// Answer an `evidence.record_operational`.
///
/// # Errors
///
/// - [`CoreErrorCode::Refused`] when the request exceeds
///   [`MAX_ASSURANCE_RECORD_BYTES`], when the store cannot be written, or when
///   the path already holds different bytes under the same identity.
/// - [`CoreErrorCode::BadRequest`] when the document does not validate.
/// - [`CoreErrorCode::Io`] when no evidence host was granted.
pub fn record_operational(
    request: &serde_json::Value,
    capabilities: &Capabilities<'_>,
) -> Result<Response, CoreError> {
    assurance_record(request, capabilities, AssuranceFamily::Operational)
}

/// Answer an `evidence.record_scenario`: the Quire Protocol scenario-evidence
/// intake.
///
/// # Errors
///
/// - [`CoreErrorCode::Refused`] when the request exceeds
///   [`MAX_SCENARIO_RECORD_BYTES`], or when the key already holds a different
///   record or the store cannot be written.
/// - [`CoreErrorCode::BadRequest`] when the document names another contract
///   version or has a missing, duplicated or cross-wired component; the
///   `evidence_code` context is `QE-E010` and `refusal` names the kind.
/// - [`CoreErrorCode::Io`] when no evidence host was granted.
pub fn record_scenario(
    request: &serde_json::Value,
    capabilities: &Capabilities<'_>,
) -> Result<Response, CoreError> {
    let op = "evidence.record_scenario";
    bound(request, op, MAX_SCENARIO_RECORD_BYTES)?;
    let request: ScenarioRecordRequest = parse(request, op)?;
    check_scalar(op, "repo", &request.repo)?;

    let host = host(capabilities, op)?;
    let root = host.store_root(Path::new(&request.repo));
    let payload = host.with_store(Path::new(&request.repo), &mut |source| {
        let stored =
            write_scenario_evidence(source, &request.document).map_err(|e| map_error(&e, op))?;
        value(&ScenarioRecordPayload {
            contract: INTAKE_CONTRACT.to_owned(),
            owner: INTAKE_OWNER.to_owned(),
            path: absolute(&root, &stored.path),
            created: stored.created,
            record: stored.record,
        })
    })?;
    Ok(Response::ok(payload))
}

/// Answer an `evidence.record_customer_artifact`: retain one record or document
/// the customer supplied, as a description and a locator (FR-030).
///
/// # Errors
///
/// - [`CoreErrorCode::Refused`] when the request exceeds
///   [`MAX_CUSTOMER_ARTIFACT_BYTES`], or when the file name already holds a
///   different document or the store cannot be written.
/// - [`CoreErrorCode::BadRequest`] when the document does not validate; an
///   inadmissible id carries `evidence_code` `QE-E011` and `refusal` naming
///   `invalid-identifier` or `case-collision`.
/// - [`CoreErrorCode::Io`] when no evidence host was granted.
pub fn record_customer_artifact(
    request: &serde_json::Value,
    capabilities: &Capabilities<'_>,
) -> Result<Response, CoreError> {
    let op = "evidence.record_customer_artifact";
    bound(request, op, MAX_CUSTOMER_ARTIFACT_BYTES)?;
    let request: CustomerArtifactRequest = parse(request, op)?;
    check_scalar(op, "repo", &request.repo)?;

    let host = host(capabilities, op)?;
    let root = host.store_root(Path::new(&request.repo));
    let payload = host.with_store(Path::new(&request.repo), &mut |source| {
        let stored =
            write_customer_artifact(source, &request.document).map_err(|e| map_error(&e, op))?;
        value(&CustomerArtifactPayload {
            path: absolute(&root, &stored.path),
            created: stored.created,
            record: stored.record,
        })
    })?;
    Ok(Response::ok(payload))
}

/// Which append-only assurance family a record belongs to.
///
/// The two operations share one request shape, one ceiling and one payload
/// shape, and differ only in which writer they call and which directory the
/// record lands in. That difference was an `if op == "evidence.record_experiment"`
/// over the operation NAME, which is a string comparison standing in for a
/// choice with exactly two answers: a misspelling silently selected the other
/// family and the `else` branch would have swallowed a third family added
/// later. As an enum the match is exhaustive, so a new family is a compile
/// error rather than a skipped branch — the quoin#447 trap, one level down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AssuranceFamily {
    /// A design-of-experiments record, under `experiments/`.
    Experiment,
    /// An operational evidence record, under `operational/`.
    Operational,
}

impl AssuranceFamily {
    /// The wire spelling of the operation that writes this family.
    pub(super) const fn op(self) -> &'static str {
        match self {
            Self::Experiment => "evidence.record_experiment",
            Self::Operational => "evidence.record_operational",
        }
    }

    /// The family one wire spelling selects, or `None` for any other.
    ///
    /// Only the round-trip test calls this: production goes the other way,
    /// from a dispatch arm that already knows which family it routed. It
    /// exists so the round trip is a property something can check, rather than
    /// two literal lists nobody compares.
    #[cfg(test)]
    pub(super) fn from_op(op: &str) -> Option<Self> {
        match op {
            "evidence.record_experiment" => Some(Self::Experiment),
            "evidence.record_operational" => Some(Self::Operational),
            _ => None,
        }
    }
}

/// Publish one append-only assurance record, experiment or operational.
fn assurance_record(
    request: &serde_json::Value,
    capabilities: &Capabilities<'_>,
    family: AssuranceFamily,
) -> Result<Response, CoreError> {
    let op = family.op();
    bound(request, op, MAX_ASSURANCE_RECORD_BYTES)?;
    let request: AssuranceRecordRequest = parse(request, op)?;
    check_scalar(op, "repo", &request.repo)?;

    let host = host(capabilities, op)?;
    let root = host.store_root(Path::new(&request.repo));
    let payload = host.with_store(Path::new(&request.repo), &mut |source| {
        let (path, created, record) = match family {
            AssuranceFamily::Experiment => {
                let stored = write_experiment_record(source, &request.document)
                    .map_err(|e| map_error(&e, op))?;
                (
                    stored.path,
                    stored.created,
                    serde_json::to_value(&stored.record),
                )
            }
            AssuranceFamily::Operational => {
                let stored = write_operational_evidence_record(source, &request.document)
                    .map_err(|e| map_error(&e, op))?;
                (
                    stored.path,
                    stored.created,
                    serde_json::to_value(&stored.record),
                )
            }
        };
        let record = record.map_err(|e| CoreError::new(CoreErrorCode::Io, e.to_string()))?;
        value(&AssuranceRecordPayload {
            path: absolute(&root, &path),
            created,
            record,
        })
    })?;
    Ok(Response::ok(payload))
}
