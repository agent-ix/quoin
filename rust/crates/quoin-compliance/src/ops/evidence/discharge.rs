// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Discharge facts in the evidence store (FR-133).
//!
//! Two operations: `evidence.record_discharge` persists the facts a person
//! attested, and `evidence.discharge_report` re-derives the partition from a
//! live clause-binding report plus the stored facts. The store never holds the
//! clause list.

use std::path::Path;

use crate as quoin_assurance;
use quoin_assurance::{
    BuildDischargeRequest, ClauseSetPolicy, DischargeChecks, DischargeStoreError, PackChecks,
    RecordDischargeRequest, build_checked_discharge_report, build_pack_requirements_mapping,
    build_requirements_mapping, discharge_report_from_store, record_discharge_facts,
    render_inward_completeness, render_pack_requirements_mapping, render_requirements_mapping,
};
use quoin_evidence::EvidenceSource;
use quoin_quire_types::ClauseBindingReport;

use crate::capabilities::ApprovalSetup;
use serde::{Deserialize, Serialize};

use super::taxonomy::map_error;
use super::verification::{
    ApprovalInputs, approval_setup, policy_for_binding, store_error_context, verifier_for,
};
use super::{absolute, bound, check_scalar, host, parse, value};
use crate::capabilities::Capabilities;
use crate::error::{CoreError, CoreErrorCode};
use crate::protocol::Response;

/// The largest `evidence.record_discharge` or `evidence.discharge_report`
/// request, in bytes.
pub const MAX_DISCHARGE_BYTES: usize = 8 * 1024 * 1024;

/// The request accepted by `evidence.discharge_report`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct DischargeReportRequest {
    /// The repository root.
    pub repo: String,
    /// The live `clause-binding-v1` report.
    pub binding: ClauseBindingReport,
    /// The explicit evaluation instant.
    pub as_of: String,
    /// Discharge facts that replace the stored ones; the store still supplies
    /// the records they cite.
    #[serde(default)]
    pub facts: Option<Vec<serde_json::Value>>,
    /// The engineering-assurance inputs approval verification needs.
    #[serde(default)]
    pub approval: Option<ApprovalInputs>,
    /// Never call engineering-assurance: an approval-class clause is open with
    /// `not-verified-offline`.
    #[serde(default)]
    pub offline: bool,
}

/// The request accepted by `evidence.record_discharge`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct RecordDischargeOpRequest {
    /// The repository root.
    pub repo: String,
    /// The live `clause-binding-v1` report the facts are made against.
    pub binding: ClauseBindingReport,
    /// Unvalidated discharge facts.
    pub facts: Vec<serde_json::Value>,
    /// The engineering-assurance inputs approval verification needs.
    #[serde(default)]
    pub approval: Option<ApprovalInputs>,
}

/// The result of an accepted `evidence.record_discharge`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct RecordDischargePayload {
    /// The facts written, each with the absolute path it was written to.
    pub recorded: Vec<RecordedDischargeFact>,
}

/// One written fact.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct RecordedDischargeFact {
    /// The clause the fact is about.
    pub clause_id: String,
    /// Where it was written, as an **absolute** path.
    pub path: String,
}

fn map_store_error(error: DischargeStoreError, op: &'static str) -> CoreError {
    match error {
        DischargeStoreError::Discharge(error) => {
            CoreError::new(CoreErrorCode::BadRequest, error.to_string()).with_context("op", op)
        }
        DischargeStoreError::Refused { kind, detail } => {
            CoreError::new(CoreErrorCode::BadRequest, detail)
                .with_context("op", op)
                .with_context("refusal", kind.as_str())
        }
        DischargeStoreError::Evidence(error) => map_error(&error, op),
        DischargeStoreError::Check(error) => {
            CoreError::new(CoreErrorCode::Refused, error.to_string())
                .with_context("op", op)
                .with_context("refusal", "allowed-signers-invalid")
        }
        failed @ DischargeStoreError::FactsFailed(_) => {
            CoreError::new(CoreErrorCode::BadRequest, failed.to_string())
                .with_context("op", op)
                .with_context(
                    "refusal",
                    store_error_context(&failed).unwrap_or("discharge-facts-failed"),
                )
        }
    }
}

/// The clause policy of the binding report's set and the verification setup
/// for the supplied engineering-assurance inputs.
fn prepare(
    op: &'static str,
    capabilities: &Capabilities<'_>,
    repo: &str,
    binding: &ClauseBindingReport,
    approval: Option<&ApprovalInputs>,
) -> Result<(Option<quoin_quire_types::SetPolicy>, Option<ApprovalSetup>), CoreError> {
    let policy = policy_for_binding(capabilities.modules, &binding.clause_set, op)?;
    let setup = approval
        .map(|inputs| approval_setup(op, repo, inputs))
        .transpose()?;
    Ok((policy, setup))
}

/// The checked report: from the request's facts when it carries them, else
/// from the facts stored for the clause set.
fn report_for(
    source: &dyn EvidenceSource,
    request: &DischargeReportRequest,
    checks: &DischargeChecks<'_>,
) -> Result<quoin_assurance::DischargeReport, DischargeStoreError> {
    match &request.facts {
        Some(facts) => Ok(build_checked_discharge_report(
            &BuildDischargeRequest {
                binding: request.binding.clone(),
                facts: facts.clone(),
                as_of: request.as_of.clone(),
            },
            Some(source),
            checks,
        )?
        .report),
        None => discharge_report_from_store(source, &request.binding, &request.as_of, checks),
    }
}

/// The request accepted by `evidence.approval_subject`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ApprovalSubjectRequest {
    /// The `clause-binding-v1` report the fact is made against.
    pub binding: ClauseBindingReport,
    /// The unvalidated discharge fact.
    pub fact: serde_json::Value,
}

/// Answer an `evidence.approval_subject`: the record id and digest a person
/// signs an approval tag over. Writes nothing.
///
/// # Errors
///
/// - [`CoreErrorCode::Refused`] when the request exceeds [`MAX_DISCHARGE_BYTES`].
/// - [`CoreErrorCode::BadRequest`] for a malformed fact, a clause not in the
///   binding report or a record id over the bound.
pub fn approval_subject(request: &serde_json::Value) -> Result<Response, CoreError> {
    let op = "evidence.approval_subject";
    bound(request, op, MAX_DISCHARGE_BYTES)?;
    let request: ApprovalSubjectRequest = parse(request, op)?;
    let subject = quoin_assurance::approval_subject(&request.binding, &request.fact)
        .map_err(|e| CoreError::new(CoreErrorCode::BadRequest, e).with_context("op", op))?;
    Ok(Response::ok(value(&subject)?))
}

/// Answer an `evidence.record_discharge`.
///
/// # Errors
///
/// - [`CoreErrorCode::Refused`] when the request exceeds
///   [`MAX_DISCHARGE_BYTES`] or the store cannot be written.
/// - [`CoreErrorCode::BadRequest`] when a fact or the instant is refused by the
///   FR-046 predicates, in which case nothing is written.
/// - [`CoreErrorCode::Io`] when no evidence host was granted.
pub fn record_discharge(
    request: &serde_json::Value,
    capabilities: &Capabilities<'_>,
) -> Result<Response, CoreError> {
    let op = "evidence.record_discharge";
    bound(request, op, MAX_DISCHARGE_BYTES)?;
    let request: RecordDischargeOpRequest = parse(request, op)?;
    check_scalar(op, "repo", &request.repo)?;
    let record = RecordDischargeRequest {
        binding: request.binding,
        facts: request.facts,
    };
    let (policy, setup) = prepare(
        op,
        capabilities,
        &request.repo,
        &record.binding,
        request.approval.as_ref(),
    )?;
    let verifier = verifier_for(capabilities, setup.as_ref(), op)?;

    let host = host(capabilities, op)?;
    let root = host.store_root(Path::new(&request.repo));
    let payload = host.with_store(Path::new(&request.repo), &mut |source| {
        let recorded = record_discharge_facts(
            source,
            &record,
            &DischargeChecks {
                policy: policy.as_ref(),
                verifier: verifier.as_deref(),
                offline: false,
            },
        )
        .map_err(|e| map_store_error(e, op))?;
        value(&RecordDischargePayload {
            recorded: recorded
                .into_iter()
                .map(|fact| RecordedDischargeFact {
                    clause_id: fact.clause_id,
                    path: absolute(&root, &fact.path),
                })
                .collect(),
        })
    })?;
    Ok(Response::ok(payload))
}

/// Answer an `evidence.discharge_report`: the clause-discharge report for a
/// live binding report, with the stored facts as the facts.
///
/// # Errors
///
/// - [`CoreErrorCode::Refused`] when the request exceeds
///   [`MAX_DISCHARGE_BYTES`] or a stored file cannot be read.
/// - [`CoreErrorCode::BadRequest`] when `asOf` is refused.
/// - [`CoreErrorCode::Io`] when no evidence host was granted.
pub fn discharge_report(
    request: &serde_json::Value,
    capabilities: &Capabilities<'_>,
) -> Result<Response, CoreError> {
    let op = "evidence.discharge_report";
    bound(request, op, MAX_DISCHARGE_BYTES)?;
    let request: DischargeReportRequest = parse(request, op)?;
    check_scalar(op, "repo", &request.repo)?;
    let (policy, setup) = prepare(
        op,
        capabilities,
        &request.repo,
        &request.binding,
        request.approval.as_ref(),
    )?;
    let verifier = verifier_for(capabilities, setup.as_ref(), op)?;

    let host = host(capabilities, op)?;
    let payload = host.with_store(Path::new(&request.repo), &mut |source| {
        let report = report_for(
            &*source,
            &request,
            &DischargeChecks {
                policy: policy.as_ref(),
                verifier: verifier.as_deref(),
                offline: request.offline,
            },
        )
        .map_err(|e| map_store_error(e, op))?;
        value(&report)
    })?;
    Ok(Response::ok(payload))
}

/// The result of an `evidence.inward_completeness`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct InwardCompletenessPayload {
    /// The accounting of the binding population.
    pub completeness: quoin_assurance::InwardCompleteness,
    /// The same accounting as deterministic Markdown.
    pub rendered: String,
}

/// Answer an `evidence.inward_completeness`: account for the binding
/// population of a live binding report against the stored facts (FR-133).
///
/// The report is built inside the operation from the live binding report, so
/// the populations add up by construction and the caller supplies no
/// snapshot of the obligations.
///
/// # Errors
///
/// As [`discharge_report`].
pub fn inward_completeness(
    request: &serde_json::Value,
    capabilities: &Capabilities<'_>,
) -> Result<Response, CoreError> {
    let op = "evidence.inward_completeness";
    bound(request, op, MAX_DISCHARGE_BYTES)?;
    let request: DischargeReportRequest = parse(request, op)?;
    check_scalar(op, "repo", &request.repo)?;
    let (policy, setup) = prepare(
        op,
        capabilities,
        &request.repo,
        &request.binding,
        request.approval.as_ref(),
    )?;
    let verifier = verifier_for(capabilities, setup.as_ref(), op)?;

    let host = host(capabilities, op)?;
    let payload = host.with_store(Path::new(&request.repo), &mut |source| {
        let report = report_for(
            &*source,
            &request,
            &DischargeChecks {
                policy: policy.as_ref(),
                verifier: verifier.as_deref(),
                offline: request.offline,
            },
        )
        .map_err(|e| map_store_error(e, op))?;
        let completeness = quoin_assurance::build_inward_completeness(&report);
        value(&InwardCompletenessPayload {
            rendered: render_inward_completeness(&completeness),
            completeness,
        })
    })?;
    Ok(Response::ok(payload))
}

/// The result of an `evidence.requirements_matrix`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct RequirementsMatrixPayload {
    /// One row per clause of the binding report.
    pub matrix: quoin_assurance::RequirementsMapping,
    /// The same matrix as deterministic Markdown.
    pub rendered: String,
}

/// Answer an `evidence.requirements_matrix`: the requirements mapping matrix
/// of a live binding report against the stored facts (FR-135).
///
/// # Errors
///
/// As [`discharge_report`].
pub fn requirements_matrix(
    request: &serde_json::Value,
    capabilities: &Capabilities<'_>,
) -> Result<Response, CoreError> {
    let op = "evidence.requirements_matrix";
    bound(request, op, MAX_DISCHARGE_BYTES)?;
    let request: DischargeReportRequest = parse(request, op)?;
    check_scalar(op, "repo", &request.repo)?;
    let (policy, setup) = prepare(
        op,
        capabilities,
        &request.repo,
        &request.binding,
        request.approval.as_ref(),
    )?;
    let verifier = verifier_for(capabilities, setup.as_ref(), op)?;

    let host = host(capabilities, op)?;
    let payload = host.with_store(Path::new(&request.repo), &mut |source| {
        let report = report_for(
            &*source,
            &request,
            &DischargeChecks {
                policy: policy.as_ref(),
                verifier: verifier.as_deref(),
                offline: request.offline,
            },
        )
        .map_err(|e| map_store_error(e, op))?;
        let matrix = build_requirements_mapping(&request.binding, &report)
            .map_err(|e| map_store_error(DischargeStoreError::Discharge(e), op))?;
        value(&RequirementsMatrixPayload {
            rendered: render_requirements_mapping(&matrix),
            matrix,
        })
    })?;
    Ok(Response::ok(payload))
}

/// The request accepted by `evidence.pack_requirements_matrix`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct PackRequirementsMatrixRequest {
    /// The installed module name.
    pub pack: String,
    /// The repository root holding the evidence store.
    pub repo: String,
    /// The explicit evaluation instant.
    pub as_of: String,
    /// `KEY=VALUE` context entries shared by every clause set.
    #[serde(default)]
    pub context: Vec<String>,
    /// The engineering-assurance inputs approval verification needs.
    #[serde(default)]
    pub approval: Option<ApprovalInputs>,
    /// Never call engineering-assurance: an approval-class clause is open with
    /// `not-verified-offline`.
    #[serde(default)]
    pub offline: bool,
}

/// The result of an `evidence.pack_requirements_matrix`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct PackRequirementsMatrixPayload {
    /// The index and one matrix per clause set.
    pub report: quoin_assurance::PackRequirementsMapping,
    /// The same report as deterministic Markdown.
    pub rendered: String,
}

/// Answer an `evidence.pack_requirements_matrix`: one FR-135 matrix for every
/// clause set of an installed module, behind an index (FR-140).
///
/// # Errors
///
/// - [`CoreErrorCode::Refused`] when the name is not an installed module, the
///   module is not installed, declares no clause sets, or fails to load.
/// - [`CoreErrorCode::BadRequest`] when a context entry is malformed or a
///   stored fact is refused.
/// - [`CoreErrorCode::Io`] when no module or evidence host was granted.
pub fn pack_matrix(
    request: &serde_json::Value,
    capabilities: &Capabilities<'_>,
) -> Result<Response, CoreError> {
    let op = "evidence.pack_requirements_matrix";
    bound(request, op, MAX_DISCHARGE_BYTES)?;
    let request: PackRequirementsMatrixRequest = parse(request, op)?;
    check_scalar(op, "repo", &request.repo)?;
    check_scalar(op, "pack", &request.pack)?;

    let context = quoin_quire::clauses::Context::from_entries(&request.context).map_err(|e| {
        CoreError::new(CoreErrorCode::BadRequest, e.to_string()).with_context("op", op)
    })?;
    let refused = |message: String| {
        CoreError::new(CoreErrorCode::Refused, message)
            .with_context("op", op)
            .with_context("pack", request.pack.as_str())
    };
    let modules = capabilities.modules.ok_or_else(|| {
        CoreError::new(
            CoreErrorCode::Io,
            "this build dispatched a pack operation without granting a module host",
        )
        .with_context("op", op)
    })?;
    let installed_modules = modules
        .list(None)
        .map_err(|e| refused(format!("the installed modules cannot be listed: {e}")))?;
    let installed = installed_modules
        .iter()
        .find(|module| module.name.as_str() == request.pack)
        .cloned()
        .ok_or_else(|| refused(format!("{} is not an installed module", request.pack)))?;
    let bindings = modules
        .evaluate_clause_sets(&installed, &context)
        .map_err(|e| refused(format!("module {} failed to load: {e}", request.pack)))?;
    if bindings.is_empty() {
        return Err(refused(format!(
            "module {} declares no clause sets",
            request.pack
        )));
    }

    let mut installed_clause_sets = std::collections::BTreeSet::new();
    let mut approval_policies = Vec::new();
    for module in &installed_modules {
        let policies = modules
            .clause_policies(module, &installed_modules)
            .map_err(|error| {
                refused(format!(
                    "module {} failed to load clause policies: {error}",
                    module.name
                ))
            })?;
        for (set, policy) in policies {
            if !installed_clause_sets.insert(set.clone()) {
                return Err(refused(format!(
                    "multiple installed modules declare clause set {}/{}/{}",
                    set.authority.as_str(),
                    set.id.as_str(),
                    set.version.as_str()
                )));
            }
            if module.name.as_str() == request.pack {
                approval_policies.push(ClauseSetPolicy {
                    authority: set.authority.as_str().to_owned(),
                    id: set.id.as_str().to_owned(),
                    version: set.version.as_str().to_owned(),
                    policy,
                });
            }
        }
    }

    let setup = request
        .approval
        .as_ref()
        .map(|inputs| approval_setup(op, &request.repo, inputs))
        .transpose()?;
    let verifier = verifier_for(capabilities, setup.as_ref(), op)?;

    let host = host(capabilities, op)?;
    let payload = host.with_store(Path::new(&request.repo), &mut |source| {
        let report = build_pack_requirements_mapping(
            &*source,
            &request.pack,
            &request.as_of,
            context.as_map(),
            &bindings,
            &PackChecks {
                policies: &approval_policies,
                verifier: verifier.as_deref(),
                offline: request.offline,
            },
        )
        .map_err(|e| map_store_error(e, op))?;
        value(&PackRequirementsMatrixPayload {
            rendered: render_pack_requirements_mapping(&report),
            report,
        })
    })?;
    Ok(Response::ok(payload))
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::expect_used,
        clippy::unwrap_used,
        reason = "these assertions intentionally panic on a changed operation refusal"
    )]

    use super::{approval_setup, approval_subject, verifier_for};
    use crate::capabilities::Capabilities;
    use crate::ops::evidence::ApprovalInputs;
    use quoin_core::error::CoreErrorCode;
    use serde_json::json;

    #[test]
    fn discharge_request_limit_is_eight_mebibytes_inclusive() {
        const LIMIT: usize = 8_388_608;
        let envelope = serde_json::to_vec(&json!({"fact": ""})).unwrap().len();
        let request_at = |size: usize| json!({"fact": "x".repeat(size - envelope)});

        let exact = approval_subject(&request_at(LIMIT))
            .err()
            .expect("exact-limit malformed input is parsed after the size check");
        assert_eq!(exact.code, CoreErrorCode::BadRequest);

        let over = approval_subject(&request_at(LIMIT + 1))
            .err()
            .expect("one byte over the independent limit is refused");
        assert_eq!(over.code, CoreErrorCode::Refused);
        assert_eq!(
            over.context.get("limit_bytes").map(String::as_str),
            Some("8388608")
        );
        assert_eq!(
            over.context.get("observed_bytes").map(String::as_str),
            Some("8388609")
        );
    }

    #[test]
    fn malformed_and_mismatched_approval_inputs_are_refused() {
        let partial_gitsign = serde_json::from_value::<ApprovalInputs>(json!({
            "engineeringAssurance": "/ea",
            "allowedSigners": "/signers",
            "gitsign": {"certificateIdentity": "release@example.invalid"}
        }));
        assert!(partial_gitsign.is_err());

        let relative_path: ApprovalInputs = serde_json::from_value(json!({
            "engineeringAssurance": "ea",
            "allowedSigners": "/signers"
        }))
        .unwrap();
        let error = approval_setup("evidence.discharge_report", "/repo", &relative_path)
            .err()
            .expect("relative approval paths are refused");
        assert_eq!(error.code, CoreErrorCode::BadRequest);
        assert!(
            error
                .to_string()
                .contains("engineeringAssurance must be an absolute path")
        );

        let valid_paths: ApprovalInputs = serde_json::from_value(json!({
            "engineeringAssurance": "/ea",
            "allowedSigners": "/signers"
        }))
        .expect("absolute approval inputs deserialize");
        let setup = approval_setup("evidence.discharge_report", "/repo", &valid_paths)
            .expect("absolute approval inputs validate");
        let error = verifier_for(
            &Capabilities::none(),
            Some(&setup),
            "evidence.discharge_report",
        )
        .err()
        .expect("approval inputs without a host are not silently dropped");
        assert_eq!(error.code, CoreErrorCode::Io);
    }
}
