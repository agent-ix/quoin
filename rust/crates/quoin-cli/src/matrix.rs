// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `quoin matrix`: the evidence-backed test matrix, rendered (FR-115).
//!
//! Read-only. It assembles the audit exactly as `quoin evidence audit` does
//! (the shared [`assemble`]), hands the three inputs to `matrix.build`, and
//! prints the result. It writes nothing, anywhere, and gates nothing: the
//! static axis is gated by `quire matrix --strict` and the evidence axis by
//! `quoin evidence audit --strict`.

use std::collections::BTreeMap;
use std::path::Path;

use clap::{Arg, ArgAction, ArgMatches, Command};
use ix_trace_rs::implements;
use quoin_config::{ConfigService, IncidentLog, ProcessEnvironment, QuoinConfig};
use quoin_core::protocol::{Diagnostic, Response, canonical_json};
use quoin_evidence::qualify::{Cause, Premise, RetainedRun};

use crate::core_runtime::{Failure, invoke};
use crate::evidence::audit::{
    Assembly, AuditOptions, assemble_for_matrix_with, module_arg, policy_args,
};
use crate::evidence::{json_arg, repo_arg, required};

/// The one-line summary, shared by the grammar and the root help catalogue.
pub(crate) const ABOUT: &str = "Render the evidence-backed test matrix, per criterion.";
const DEFAULT_MAX_REQUEST_BYTES: usize = 64 * 1024 * 1024;

const HARD_MAX_REQUEST_BYTES: usize = quoin_core::ops::matrix::MAX_MATRIX_BUILD_BYTES;

pub(crate) fn command() -> Command {
    Command::new("matrix")
        .about(ABOUT)
        .arg(repo_arg())
        .arg(
            module_arg().help("Limit assembly to this traceability module (repeatable)"),
        )
        .arg(
            Arg::new("max-request-bytes")
                .long("max-request-bytes")
                .value_name("BYTES")
                .value_parser(clap::value_parser!(usize))
                .help(format!(
                    "Set the serialized matrix request limit in bytes (default {DEFAULT_MAX_REQUEST_BYTES}; hard maximum {HARD_MAX_REQUEST_BYTES}); overrides quoin.matrix_max_request_bytes"
                )),
        )
        .arg(json_arg())
        .arg(
            Arg::new("run-observation")
                .long("run-observation")
                .action(ArgAction::Append)
                .num_args(1)
                .value_name("FILE"),
        )
        .args(crate::formal_rules::trust_arguments())
        .args(crate::analysis_evidence::host_arguments())
        .args(policy_args())
}

#[implements("FR-027-AC-10", "FR-115-AC-27", "FR-115-AC-28")]
pub(crate) fn run(arguments: &ArgMatches) -> Result<Response, String> {
    eprintln!("Building evidence-backed matrix...");
    let host = crate::analysis_evidence::HostInputs::from_arguments(arguments)?;
    let repo = required(arguments, "repo")?;
    let request_limit = selected_request_limit(arguments, &repo)?;
    let options = AuditOptions::from_arguments(arguments);
    let built = match build_with_limit(&options, &repo, &host, request_limit, true)? {
        Built::Matrix(built) => built,
        Built::Declined(response) => return Ok(response),
    };
    if !built.response.outcome.carries_payload() {
        return Ok(built.response);
    }
    let rendered = if arguments.get_flag("json") {
        canonical_json(&built.response.payload).map_err(|error| error.to_string())?
    } else {
        let matrix: quoin_assurance::matrix::MatrixOutput =
            serde_json::from_value(built.response.payload.clone())
                .map_err(|error| error.to_string())?;
        quoin_assurance::matrix::render_markdown(&matrix)
            .trim_end()
            .to_owned()
    };
    let mut diagnostics = built.audit_diagnostics;
    diagnostics.extend(built.response.diagnostics);
    Ok(Response {
        payload: serde_json::json!({ "rendered": rendered }),
        diagnostics,
        outcome: built.response.outcome,
    })
}

/// The matrix `matrix.build` answered, and the audit diagnostics that came
/// with the assembly.
pub(crate) struct MatrixBuilt {
    /// The `matrix.build` response.
    pub(crate) response: Response,
    /// The diagnostics of the `auditor.audit` step.
    pub(crate) audit_diagnostics: Vec<Diagnostic>,
}

/// What [`build`] produced.
pub(crate) enum Built {
    /// The matrix step ran; its response may still decline.
    Matrix(MatrixBuilt),
    /// An earlier step declined; its response is the command's answer.
    Declined(Response),
}

/// Assemble the audit over `repo` and join it into the evidence-backed matrix.
///
/// The one path `quoin matrix` and `quoin release snapshot` share (FR-115).
#[implements("FR-027-AC-10", "FR-165-AC-21", "FR-165-AC-22")]
pub(crate) fn build(
    options: &AuditOptions,
    repo: &str,
    host: &crate::analysis_evidence::HostInputs,
) -> Result<Built, String> {
    build_with_limit(
        options,
        repo,
        host,
        configured_request_limit(repo).unwrap_or(DEFAULT_MAX_REQUEST_BYTES),
        false,
    )
}

#[implements("FR-027-AC-10", "FR-165-AC-21", "FR-165-AC-22", "FR-115-AC-27")]
fn build_with_limit(
    options: &AuditOptions,
    repo: &str,
    host: &crate::analysis_evidence::HostInputs,
    request_limit: usize,
    has_limit_flag: bool,
) -> Result<Built, String> {
    let audited = match assemble_for_matrix_with(options, repo)? {
        Assembly::Audited(audited) => audited,
        Assembly::Declined(response) => return Ok(Built::Declined(response)),
    };
    let report = audited
        .response
        .payload
        .get("report")
        .cloned()
        .ok_or_else(|| "auditor.audit did not return report".to_owned())?;
    let obligations: Vec<quoin_quire_types::Obligation> = serde_json::from_value(
        audited
            .coverage
            .get("obligations")
            .cloned()
            .ok_or_else(|| "quire.coverage did not return obligations".to_owned())?,
    )
    .map_err(|error| format!("quire.coverage obligations are malformed: {error}"))?;
    let (analysis, design_coverage, design_errors, retained) =
        match crate::analysis_evidence::compute_for_matrix(
            repo,
            options.module_paths(),
            &audited.store_inputs,
            &obligations,
            host,
        ) {
            Ok(computed) => computed,
            Err(Failure::Refused(response)) => return Ok(Built::Declined(response)),
            Err(Failure::Message(message)) => return Err(message),
        };
    let evidence_report = serde_json::to_value(&analysis.report)
        .map_err(|error| format!("analysis evidence report is malformed: {error}"))?;
    let mut request = serde_json::Map::new();
    request.insert(
        "bindings".to_owned(),
        serde_json::json!({
            "schemaVersion": quoin_evidence::STORE_SCHEMA_VERSION,
            "bindings": audited.bindings,
        }),
    );
    request.insert("audit".to_owned(), report);
    if let Some(coverage) = evidence_report.get("coverage_matrix") {
        request.insert("coverage".to_owned(), coverage.clone());
    }
    // Display the design rows from the same Quire result as the analysis items.
    request.insert("design_coverage".to_owned(), design_coverage);
    request.insert(
        "parented_target_groups".to_owned(),
        audited
            .coverage
            .get("parented_target_groups")
            .cloned()
            .unwrap_or_else(|| serde_json::json!([])),
    );
    request.insert(
        "analysis_evidence".to_owned(),
        serde_json::json!({
            "record_binders": evidence_report.get("record_binders").cloned().unwrap_or_else(|| serde_json::json!([])),
            "evidence_results": evidence_report.get("evidence_results").cloned().unwrap_or_else(|| serde_json::json!([])),
        }),
    );
    let bindings: Vec<quoin_evidence::types::Binding> =
        serde_json::from_value(audited.bindings.clone())
            .map_err(|error| format!("the binding graph is malformed: {error}"))?;
    request.insert(
        "runs".to_owned(),
        serde_json::to_value(quoin_assurance::matrix::bounded_runs(&bindings, &retained))
            .map_err(|error| format!("the retained runs are malformed: {error}"))?,
    );
    let request = serde_json::Value::Object(request);
    ensure_request_size(&request, request_limit, has_limit_flag)?;
    let mut response = invoke("matrix.build", &request)?;
    keep_spec_requirements(&mut response.payload, repo)?;
    let mut diagnostics = audited.response.diagnostics;
    diagnostics.extend(design_errors.into_iter().map(|error| Diagnostic {
        code: "design-matrix-partial".to_owned(),
        message: format!(
            "quire-rs dropped a design relation while retaining valid matrix entries: {error}"
        ),
        context: BTreeMap::default(),
    }));
    diagnostics.extend(unadmitted_observations(&retained)?);
    Ok(Built::Matrix(MatrixBuilt {
        response,
        audit_diagnostics: diagnostics,
    }))
}

/// Keep only the requirements whose document lies below `<repo>/spec`. The
/// engine's coverage walk can also report an id it finds in a file outside the
/// document root, such as a requirement-shaped file under `skills/` or
/// `tests/fixtures/`; that file is not a record (FR-030, FR-191-AC-42).
#[implements("FR-191-AC-42", "FR-115-AC-29")]
fn keep_spec_requirements(payload: &mut serde_json::Value, repo: &str) -> Result<(), String> {
    let declared = quoin_quire::records::document_ids(Path::new(repo))
        .map_err(|error| format!("the document ids of {repo}/spec are unreadable: {error}"))?;
    if let Some(requirements) = payload
        .get_mut("requirements")
        .and_then(serde_json::Value::as_array_mut)
    {
        requirements.retain(|requirement| {
            requirement
                .get("id")
                .and_then(serde_json::Value::as_str)
                .is_some_and(|id| declared.contains(id))
        });
    }
    rederive_figures(payload);
    Ok(())
}

/// Derive again, from the kept requirements only, every figure the engine
/// derived from all of them: the unclassified count, the empty-matrix reason and
/// the parent groups, each of which names the document it came from.
fn rederive_figures(payload: &mut serde_json::Value) {
    let kept = payload
        .get("requirements")
        .and_then(serde_json::Value::as_array)
        .cloned()
        .unwrap_or_default();
    let criteria: Vec<&serde_json::Value> = kept
        .iter()
        .filter_map(|requirement| {
            requirement
                .get("criteria")
                .and_then(serde_json::Value::as_array)
        })
        .flatten()
        .collect();
    if let Some(object) = payload.as_object_mut() {
        if object.contains_key("unclassified") {
            let unclassified = criteria
                .iter()
                .filter(|criterion| criterion.get("class").is_none())
                .count();
            object.insert("unclassified".to_owned(), serde_json::json!(unclassified));
        }
        if criteria.is_empty() {
            object.insert(
                "reason".to_owned(),
                serde_json::json!(quoin_assurance::matrix::EMPTY_REASON),
            );
        }
        if let Some(groups) = object
            .get_mut("parented_target_groups")
            .and_then(serde_json::Value::as_array_mut)
        {
            groups.retain(|group| {
                group
                    .get("parent_document")
                    .and_then(serde_json::Value::as_str)
                    .is_none_or(|document| document.starts_with("spec/"))
            });
        }
        if object
            .get("parented_target_groups")
            .and_then(serde_json::Value::as_array)
            .is_some_and(Vec::is_empty)
        {
            object.remove("parented_target_groups");
        }
    }
}

/// Why each supplied run observation, or its actor, was not admitted. The
/// matrix states a cause only on a criterion the record is counted for, and a
/// refused observation can leave its record counted for none.
fn unadmitted_observations(runs: &[RetainedRun]) -> Result<Vec<Diagnostic>, String> {
    let mut diagnostics = Vec::new();
    for run in runs {
        let execution = run
            .observation
            .execution_refusal
            .as_ref()
            .map(|(cause, reason)| (*cause, Premise::ExecutionAssociation, reason));
        let actor = run.observation.actor_rejection.as_ref().map(|reason| {
            (
                Cause::QualificationRejected,
                Premise::ActorAuthority,
                reason,
            )
        });
        for (cause, premise, reason) in execution.into_iter().chain(actor) {
            let cause = serde_json::to_value(quoin_quire::evidence::cause_code(cause))
                .map_err(|error| error.to_string())?;
            let cause = cause
                .as_str()
                .ok_or_else(|| "an evidence cause is not a string".to_owned())?;
            diagnostics.push(Diagnostic {
                code: "observation-not-admitted".to_owned(),
                message: format!(
                    "{}: {cause}: {} premise: {reason}",
                    run.file,
                    premise.as_str()
                ),
                context: BTreeMap::from([
                    ("cause".to_owned(), cause.to_owned()),
                    ("record".to_owned(), run.file.clone()),
                ]),
            });
        }
    }
    Ok(diagnostics)
}

#[implements("FR-027-AC-10", "FR-115-AC-27")]
fn selected_request_limit(arguments: &ArgMatches, repo: &str) -> Result<usize, String> {
    let configured = if arguments.get_one::<usize>("max-request-bytes").is_none() {
        configured_request_limit(repo)
    } else {
        None
    };
    select_request_limit(
        arguments.get_one::<usize>("max-request-bytes").copied(),
        configured,
    )
}

#[implements("FR-027-AC-10")]
fn configured_request_limit(repo: &str) -> Option<usize> {
    let environment = ProcessEnvironment;
    let context = crate::config::context_for_repo(std::path::Path::new(repo));
    let service = ConfigService::<QuoinConfig>::for_plugin(&environment, &context);
    service
        .get(&mut IncidentLog::new())
        .value
        .matrix_max_request_bytes
}

fn select_request_limit(cli: Option<usize>, configured: Option<usize>) -> Result<usize, String> {
    let limit = cli.or(configured).unwrap_or(DEFAULT_MAX_REQUEST_BYTES);
    if limit == 0 {
        return Err("the matrix request limit must be greater than zero".to_owned());
    }
    if limit > HARD_MAX_REQUEST_BYTES {
        return Err(format!(
            "the selected matrix request limit is {limit} bytes; the hard maximum is {HARD_MAX_REQUEST_BYTES} bytes. Reduce the configured value or use repeatable --module PATH to scope the matrix"
        ));
    }
    Ok(limit)
}

#[implements("FR-115-AC-27")]
fn ensure_request_size(
    request: &serde_json::Value,
    limit: usize,
    has_limit_flag: bool,
) -> Result<(), String> {
    let observed = serde_json::to_vec(request)
        .map_err(|error| format!("cannot measure the matrix request: {error}"))?
        .len();
    if observed <= limit {
        return Ok(());
    }
    Err(request_size_error(observed, limit, has_limit_flag))
}

#[implements("FR-115-AC-27")]
fn request_size_error(observed: usize, limit: usize, has_limit_flag: bool) -> String {
    let raise_limit = if has_limit_flag {
        format!(
            "raise it with --max-request-bytes {observed} or `quoin config set matrix_max_request_bytes {observed}`"
        )
    } else {
        format!("raise it with `quoin config set matrix_max_request_bytes {observed}`")
    };
    if observed <= HARD_MAX_REQUEST_BYTES {
        format!(
            "matrix.build request is {observed} bytes, over the selected {limit}-byte limit. You can {raise_limit}, or set `matrix_max_request_bytes: {observed}` in the selected repository's .ix/config.d/quoin.yaml (quoin.matrix_max_request_bytes); reduce the request with repeatable --module PATH. The hard maximum is {HARD_MAX_REQUEST_BYTES} bytes"
        )
    } else {
        format!(
            "matrix.build request is {observed} bytes, over the selected {limit}-byte limit and the {HARD_MAX_REQUEST_BYTES}-byte hard maximum. You can {raise_limit}, but the selected limit cannot exceed the hard maximum; the configuration key is `quoin.matrix_max_request_bytes`; reduce the request with repeatable --module PATH"
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{
        DEFAULT_MAX_REQUEST_BYTES, HARD_MAX_REQUEST_BYTES, ensure_request_size, rederive_figures,
        request_size_error, select_request_limit,
    };
    use ix_trace_rs::trace;
    use serde_json::json;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    #[trace("FR-191-AC-42")]
    #[test]
    fn figures_are_derived_from_the_kept_requirements_only() {
        let mut payload = json!({
            "requirements": [{"id": "FR-001", "criteria": [{"id": "FR-001-AC-1", "class": "class-2"}]}],
            "unclassified": 5,
            "parented_target_groups": [
                {"parent_document": "spec/a.md", "parent_id": "A"},
                {"parent_document": "skills/b.md", "parent_id": "B"}
            ],
        });
        rederive_figures(&mut payload);
        assert_eq!(payload["unclassified"], 0);
        assert_eq!(
            payload["parented_target_groups"].as_array().map(Vec::len),
            Some(1)
        );
        assert!(payload.get("reason").is_none());

        payload["requirements"] = json!([]);
        payload["parented_target_groups"] = json!([{"parent_document": "skills/b.md"}]);
        rederive_figures(&mut payload);
        assert_eq!(payload["unclassified"], 0);
        assert!(payload.get("parented_target_groups").is_none());
        assert_eq!(payload["reason"], quoin_assurance::matrix::EMPTY_REASON);
    }

    #[trace("FR-115-AC-27")]
    #[test]
    fn request_limit_accepts_hand_written_under_value_and_refuses_over_value_actionably()
    -> TestResult {
        let request = json!({"request": "fixture"});
        let observed = serde_json::to_vec(&request)?.len();
        assert!(ensure_request_size(&request, observed + 1, true).is_ok());

        let Err(error) = ensure_request_size(&request, observed - 1, true) else {
            return Err("request over the hand-written limit was accepted".into());
        };
        assert!(error.contains(&format!("request is {observed} bytes")));
        assert!(error.contains(&format!("selected {}-byte limit", observed - 1)));
        assert!(error.contains("--max-request-bytes"));
        assert!(error.contains("quoin.matrix_max_request_bytes"));
        assert!(error.contains("--module PATH"));

        let dossier_error = request_size_error(observed, observed - 1, false);
        assert!(!dossier_error.contains("--max-request-bytes"));
        assert!(dossier_error.contains("quoin config set matrix_max_request_bytes"));
        Ok(())
    }

    #[trace("FR-115-AC-27")]
    #[test]
    fn request_limit_override_precedence_and_hard_ceiling_are_enforced() -> TestResult {
        assert_eq!(select_request_limit(None, None)?, DEFAULT_MAX_REQUEST_BYTES);
        assert_eq!(select_request_limit(None, Some(32))?, 32);
        assert_eq!(select_request_limit(Some(48), Some(32))?, 48);
        assert!(select_request_limit(Some(0), None).is_err());
        let Err(error) = select_request_limit(Some(HARD_MAX_REQUEST_BYTES + 1), None) else {
            return Err("the hard ceiling was overridden".into());
        };
        assert!(error.contains("hard maximum"));
        Ok(())
    }

    #[trace("FR-115-AC-27")]
    #[test]
    fn refusal_over_hard_max_names_limit_and_scoped_alternative() {
        let observed = HARD_MAX_REQUEST_BYTES + 1;
        let error = request_size_error(observed, HARD_MAX_REQUEST_BYTES, true);

        assert!(error.contains(&format!("request is {observed} bytes")));
        assert!(error.contains(&format!("{HARD_MAX_REQUEST_BYTES}-byte hard maximum")));
        assert!(error.contains("--max-request-bytes"));
        assert!(error.contains("quoin.matrix_max_request_bytes"));
        assert!(error.contains("repeatable --module PATH"));
        assert!(error.contains("cannot exceed the hard maximum"));

        let dossier_error = request_size_error(observed, HARD_MAX_REQUEST_BYTES, false);
        assert!(!dossier_error.contains("--max-request-bytes"));
        assert!(dossier_error.contains("quoin.matrix_max_request_bytes"));
    }
}
