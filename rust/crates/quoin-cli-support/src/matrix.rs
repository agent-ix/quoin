// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `quoin matrix`: the evidence-backed test matrix, rendered (FR-115).
//!
//! Read-only. It assembles the audit exactly as `quoin evidence audit` does
//! (the shared [`crate::evidence::audit::assemble`]), hands the three inputs to `matrix.build`, and
//! prints the result. It writes nothing, anywhere, and gates nothing: the
//! static axis is gated by `quire matrix --strict` and the evidence axis by
//! `quoin evidence audit --strict`.

use std::collections::BTreeMap;

use clap::{Arg, ArgAction, ArgMatches, Command};
use ix_trace_rs::implements;
use quoin_assurance::matrix::{MonitoringLost, MonitoringRules};
use quoin_config::{ConfigService, IncidentLog, ProcessEnvironment, QuoinConfig};
use quoin_core::ops::quire::set_test_case_binders;
use quoin_core::protocol::{Diagnostic, Response, canonical_json};
use quoin_evidence::monitoring::{SeriesReport, is_session_run};
use quoin_evidence::paths::{RUNS_DIR, record_path};
use quoin_evidence::qualify::{Cause, Premise, RetainedRun, RunObservation};
use quoin_evidence::types::RunRecord;
use quoin_finding_types::UnbackedTest;
use quoin_quire_types::CoverageMatrixRequirement;

use crate::core_runtime::{Failure, invoke};
use crate::evidence::audit::{
    Assembly, AuditOptions, assemble_for_matrix_with, list, module_arg, policy_args,
};
use crate::evidence::{json_arg, repo_arg, required};

/// The one-line summary, shared by the grammar and the root help catalogue.
pub const ABOUT: &str = "Render the evidence-backed test matrix, per criterion.";

/// The evidence statuses of FR-115, and what none of them says.
const STATUS_HELP: &str = "\
Evidence status of a criterion:
  bound            a passing recorded run backs it and the audit found nothing wrong
  stale            the bound suite has no recorded run, or its newest run failed
  suspect          the audit distrusts the evidence: a stand-in, a missing separation,
                   or tests that did not run
  undischarged     no trusted passing evidence for this criterion
  no run evidence  the evidence store binds nothing at all

`bound` does not say that the run is current. The revision that a run tested is not
compared with the present state: a requirement, a test or a program that changed after
the run stays `bound` until its suite is recorded again.";

const DEFAULT_MAX_REQUEST_BYTES: usize = 64 * 1024 * 1024;

const HARD_MAX_REQUEST_BYTES: usize = quoin_core::ops::matrix::MAX_MATRIX_BUILD_BYTES;

/// Define the evidence-backed matrix command.
#[implements("FR-115-AC-46")]
#[must_use]
pub fn command() -> Command {
    Command::new("matrix")
        .about(ABOUT)
        .after_long_help(STATUS_HELP)
        .arg(repo_arg())
        .arg(crate::evidence::external::source_arg())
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
        .arg(crate::analysis_evidence::signet_signer_argument())
        .args(policy_args())
}

/// Assemble, build and render the evidence-backed matrix.
///
/// # Errors
///
/// Returns an error if the evidence inputs or matrix request are invalid, or rendering fails.
#[implements("FR-027-AC-10", "FR-115-AC-27", "FR-115-AC-28")]
pub fn run(arguments: &ArgMatches) -> Result<Response, String> {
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
        quoin_assurance::matrix::render_markdown(&matrix, &built.unbacked_tests)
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
pub struct MatrixBuilt {
    /// The `matrix.build` response.
    pub response: Response,
    /// The diagnostics of the `auditor.audit` step and of the evidence read,
    /// which name each damaged policy analysis.
    pub audit_diagnostics: Vec<Diagnostic>,
    /// Every stored test that the source no longer backs (FR-032-AC-32).
    pub unbacked_tests: Vec<UnbackedTest>,
}

/// What [`build`] produced.
pub enum Built {
    /// The matrix step ran; its response may still decline.
    Matrix(MatrixBuilt),
    /// An earlier step declined; its response is the command's answer.
    Declined(Response),
}

/// Assemble the audit over `repo` and join it into the evidence-backed matrix.
///
/// The one path `quoin matrix` and `quoin release snapshot` share (FR-115).
///
/// # Errors
///
/// Returns an error if the inputs cannot be assembled or the matrix request exceeds its limit.
#[implements("FR-027-AC-10", "FR-165-AC-21", "FR-165-AC-22")]
pub fn build(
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

/// Takes the lists of sessions out of the report of the audit and leaves what was lost
/// and which rules judged. The lists would count toward the request of the matrix.
#[implements("FR-115-AC-34", "FR-115-AC-35")]
fn shorten_for_matrix(report: &mut serde_json::Value) -> Result<(), String> {
    let Some(report) = report.as_object_mut() else {
        return Ok(());
    };
    report.remove("recordedFailures");
    report.remove("monitoringSessions");
    let series: Vec<SeriesReport> = match report.remove("monitoringSeries") {
        Some(series) => serde_json::from_value(series)
            .map_err(|error| format!("auditor.audit monitoringSeries is malformed: {error}"))?,
        None => Vec::new(),
    };
    let rules: Vec<MonitoringRules> = series
        .iter()
        .filter(|series| !series.rules.is_empty())
        .map(|series| MonitoringRules {
            obligation: series.obligation.clone(),
            suite: series.suite.clone(),
            rules: series.rules.iter().map(|it| it.version.clone()).collect(),
        })
        .collect();
    let lost: Vec<MonitoringLost> = series
        .into_iter()
        .filter(|series| !series.lost.is_empty())
        .map(|series| MonitoringLost {
            obligation: series.obligation,
            suite: series.suite,
            lost: series.lost,
        })
        .collect();
    if !lost.is_empty() {
        report.insert("monitoringLost".to_owned(), serde_json::json!(lost));
    }
    if !rules.is_empty() {
        report.insert("monitoringRules".to_owned(), serde_json::json!(rules));
    }
    Ok(())
}

#[implements(
    "FR-027-AC-10",
    "FR-165-AC-21",
    "FR-165-AC-22",
    "FR-115-AC-27",
    "FR-115-AC-37"
)]
fn build_with_limit(
    options: &AuditOptions,
    repo: &str,
    host: &crate::analysis_evidence::HostInputs,
    request_limit: usize,
    has_limit_flag: bool,
) -> Result<Built, String> {
    let audited = match assemble_for_matrix_with(options, repo, host)? {
        Assembly::Audited(audited) => audited,
        Assembly::Declined(response) => return Ok(Built::Declined(response)),
    };
    let mut report = audited
        .response
        .payload
        .get("report")
        .cloned()
        .ok_or_else(|| "auditor.audit did not return report".to_owned())?;
    shorten_for_matrix(&mut report)?;
    let obligations: Vec<quoin_quire_types::Obligation> = serde_json::from_value(
        audited
            .coverage
            .get("obligations")
            .cloned()
            .ok_or_else(|| "quire.coverage did not return obligations".to_owned())?,
    )
    .map_err(|error| format!("quire.coverage obligations are malformed: {error}"))?;
    let analysis = match crate::analysis_evidence::compute_for_matrix(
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
    let evidence_report = serde_json::to_value(&analysis.outcome.report)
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
    // Its rows have no test case members, so those of the coverage run are added.
    let mut design = analysis.design;
    let found: Vec<CoverageMatrixRequirement> = list(&audited.coverage, "coverage_matrix")?;
    let found = found.into_iter().flat_map(|row| row.criteria);
    let named = found.filter_map(|criterion| Some((criterion.id, criterion.test_case_binders?)));
    if let Some(rows) = design.as_array_mut() {
        set_test_case_binders(rows, &named.collect());
    }
    request.insert("design_coverage".to_owned(), design);
    for name in ["parented_target_groups", "implements"] {
        let rows = audited.coverage.get(name).cloned();
        let rows = rows.unwrap_or_else(|| serde_json::json!([]));
        request.insert(name.to_owned(), rows);
    }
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
    let retained = with_session_runs(analysis.runs.clone(), &audited.store_inputs)?;
    request.insert(
        "images".to_owned(),
        serde_json::to_value(quoin_assurance::matrix::image_results(&retained))
            .map_err(|error| format!("the image results are malformed: {error}"))?,
    );
    request.insert(
        "runs".to_owned(),
        serde_json::to_value(quoin_assurance::matrix::bounded_runs(&bindings, &retained))
            .map_err(|error| format!("the retained runs are malformed: {error}"))?,
    );
    keep_spec_documents(&mut request);
    let request = serde_json::Value::Object(request);
    ensure_request_size(&request, request_limit, has_limit_flag)?;
    let response = invoke("matrix.build", &request)?;
    let mut diagnostics = audited.response.diagnostics;
    diagnostics.extend(analysis.diagnostics);
    diagnostics.extend(analysis.design_errors.into_iter().map(|error| Diagnostic {
        code: "design-matrix-partial".to_owned(),
        message: format!(
            "quire-rs dropped a design relation while retaining valid matrix entries: {error}"
        ),
        context: BTreeMap::default(),
    }));
    diagnostics.extend(unadmitted_observations(&analysis.runs)?);
    Ok(Built::Matrix(MatrixBuilt {
        response,
        audit_diagnostics: diagnostics,
        unbacked_tests: list(&audited.store_inputs, "unbacked_tests")?,
    }))
}

/// The retained runs with the newest session of each suite, which the evidence
/// read left out because a session is no act.
fn with_session_runs(
    mut runs: Vec<RetainedRun>,
    store_inputs: &serde_json::Value,
) -> Result<Vec<RetainedRun>, String> {
    let newest: Vec<RunRecord> = store_inputs
        .get("runs")
        .cloned()
        .map_or_else(|| Ok(Vec::new()), serde_json::from_value)
        .map_err(|error| format!("the retained runs are malformed: {error}"))?;
    runs.extend(
        newest
            .into_iter()
            .filter(is_session_run)
            .map(|record| RetainedRun {
                file: record_path(RUNS_DIR, &record.suite, &record.timestamp),
                record,
                report: None,
                observation: RunObservation::default(),
            }),
    );
    Ok(runs)
}

/// Keep only the documents below `<repo>/spec` in what `matrix.build` is
/// given. The engine groups criteria by requirement id across every document it
/// reads, so a requirement-shaped file outside the document root, such as one
/// under `skills/` or `tests/fixtures/`, would add its criteria to a record's
/// requirement or list a requirement of its own; that file is not a record
/// (FR-030, FR-191-AC-42). Filtering the input leaves every figure the engine
/// derives (`unclassified`, `reason`, the requirement list) derived from the
/// records only.
#[implements("FR-191-AC-42", "FR-115-AC-29")]
fn keep_spec_documents(request: &mut serde_json::Map<String, serde_json::Value>) {
    fn below_spec(path: Option<&serde_json::Value>) -> bool {
        path.and_then(serde_json::Value::as_str)
            .is_none_or(|document| document.starts_with("spec/"))
    }
    for (key, field) in [
        ("coverage", "document"),
        ("design_coverage", "document"),
        ("parented_target_groups", "parent_document"),
    ] {
        if let Some(entries) = request
            .get_mut(key)
            .and_then(serde_json::Value::as_array_mut)
        {
            entries.retain(|entry| below_spec(entry.get(field)));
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
        DEFAULT_MAX_REQUEST_BYTES, HARD_MAX_REQUEST_BYTES, ensure_request_size,
        keep_spec_documents, request_size_error, select_request_limit,
    };
    use ix_trace_rs::trace;
    use serde_json::json;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    #[trace("FR-191-AC-42")]
    #[test]
    fn only_documents_below_spec_reach_the_matrix_build() {
        let mut request = json!({
            "coverage": [{"document": "spec/FR-001.md"}, {"document": "skills/x/FR-001.md"}],
            "design_coverage": [{"document": "spec/FR-001.md"}, {"document": "tests/fixtures/FR-001.md"}],
            "parented_target_groups": [
                {"parent_document": "spec/a.md"},
                {"parent_document": "skills/b.md"}
            ],
            "runs": [],
        });
        let Some(map) = request.as_object_mut() else {
            return;
        };
        keep_spec_documents(map);
        assert_eq!(
            request.get("coverage"),
            Some(&json!([{"document": "spec/FR-001.md"}]))
        );
        assert_eq!(
            request.get("design_coverage"),
            Some(&json!([{"document": "spec/FR-001.md"}]))
        );
        assert_eq!(
            request.get("parented_target_groups"),
            Some(&json!([{"parent_document": "spec/a.md"}]))
        );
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
