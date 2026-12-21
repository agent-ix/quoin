// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `quoin dossier generate | check | export` (FR-191, PLAT-1614).
//!
//! This module owns syntax and rendering only. The registry, the writer, the
//! comparison and the `quire export` hand-off live in `quoin-dossier`; the
//! exit status comes from the error code or the report, never from a number
//! chosen here.

use std::path::PathBuf;
use std::sync::Arc;

use clap::{Arg, ArgAction, ArgMatches, Command};
use ix_cli_kit::exit::Outcome;
use ix_trace_rs::implements;
use quoin_assurance::matrix::MatrixOutput;
use quoin_core::protocol::{Diagnostic, Response, canonical_json};
use quoin_dossier::{
    Comparison, DossierError, ExportOptions, Inputs, MatrixSource, Registry, Report, SourceFailure,
    Status, Submission, builtin_registry,
};

use crate::evidence::audit::AuditOptions;
use crate::matrix::Built;

/// The one-line summary, shared by the grammar and the root help catalogue.
pub(crate) const ABOUT: &str = "Generate, check and export the submission dossier documents.";

/// Where documents are written unless `--out` names another directory.
const DEFAULT_OUT: &str = "dossier";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Generate,
    Check,
    Export,
}

fn many(name: &'static str, value: &'static str, help: &'static str) -> Arg {
    Arg::new(name)
        .long(name)
        .value_name(value)
        .action(ArgAction::Append)
        .help(help)
}

fn one(name: &'static str, value: &'static str, help: &'static str) -> Arg {
    Arg::new(name).long(name).value_name(value).help(help)
}

/// The selectors `generate`, `check` and `export` share.
fn selectors(command: Command) -> Command {
    command
        .arg(many(
            "doc",
            "KIND",
            "Document kind to select; repeat to add. Without it every registered kind is selected",
        ))
        .arg(one(
            "out",
            "DIR",
            "Directory holding the documents; defaults to dossier",
        ))
        .arg(one(
            "scope",
            "DIR",
            "Repository scope the records are read from",
        ))
        .arg(one(
            "scope-identity",
            "ORG/REPO",
            "Caller-declared FR-085 identity of the selected one-member source; without it, qualified edges use lexical trailing-ID resolution",
        ))
        .arg(many(
            "module",
            "PATH",
            "Module root to read record types from; repeat to add. Without it the scope's own manifest.yaml module is read, else the installed modules",
        ))
        .arg(many(
            "clause-binding",
            "PATH",
            "Clause-binding report; repeat to add",
        ))
        .arg(one(
            "soup-binding",
            "FILE",
            "Clause binding passed to quoin soup report",
        ))
        .arg(one(
            "soup-records",
            "DIR",
            "Record directory passed to quoin soup report",
        ))
        .arg(one(
            "soup-support",
            "FILE",
            "Support statements passed to quoin soup report",
        ))
        .arg(one(
            "snapshot",
            "FILE",
            "Committed release snapshot for release-record",
        ))
        .arg(one(
            "release-verify",
            "FILE",
            "EA release-verify result for release-record",
        ))
        .arg(many(
            "approval-trail",
            "FILE",
            "EA approval-trail result for approval-trail, one per record; repeat to add",
        ))
        .arg(
            one(
                "pack",
                "PACK",
                "Regulatory pack, for documents that need one",
            )
            .conflicts_with("clause-binding"),
        )
        .arg(one(
            "as-of",
            "RFC-3339",
            "Explicit evaluation instant; required by documents that record time",
        ))
        .arg(one(
            "version",
            "TEXT",
            "Document version for kinds that use version metadata",
        ))
        .arg(
            one(
                "submission",
                "NAME",
                "Submission profile shipped by a module under submissions/NAME.yaml; selects the documents and writes the DOS-PKG package (FR-244)",
            )
            .conflicts_with("doc"),
        )
        .arg(one(
            "trace-matrix-profile",
            "NAME",
            "Installed trace-matrix vocabulary profile; applies only to trace-matrix and may be combined with --submission (FR-253)",
        ))
        .arg(
            one(
                "applicability",
                "FILE",
                "quoin profile evaluate output (source-profile-evaluation-v1) that says which clauses of the submission apply",
            )
            .requires("submission"),
        )
        .arg(
            Arg::new("json")
                .long("json")
                .action(ArgAction::SetTrue)
                .help("Emit the report as JSON instead of text"),
        )
}

pub(crate) fn command() -> Command {
    Command::new("dossier")
        .about(ABOUT)
        .subcommand_required(true)
        .subcommand(
            Command::new("assurance-report")
                .about("Generate or compare offline reports from frozen assurance evidence")
                .arg(
                    one(
                        "request",
                        "FILE",
                        "Versioned frozen-input assurance-report request",
                    )
                    .required(true),
                ),
        )
        .subcommand(selectors(Command::new("generate").about(
            "Write the selected dossier documents; never calls quire export",
        )))
        .subcommand(selectors(Command::new("check").about(
            "Compare the selected documents with the files on disk; writes nothing",
        )))
        .subcommand(
            selectors(Command::new("export").about(
                "Export the selected, committed and current documents through quire export",
            ))
            .arg(
                Arg::new("to")
                    .long("to")
                    .value_name("FORMAT")
                    .required(true)
                    .value_parser(["pdf", "docx"])
                    .help("Output format"),
            )
            .arg(one("output", "PATH", "The file quire export writes").required(true))
            .arg(one("release", "TAG", "Passed to quire export unchanged"))
            .arg(many(
                "approval",
                "PATH",
                "Passed to quire export unchanged; repeat to add",
            ))
            .arg(one("template", "PATH", "Passed to quire export unchanged"))
            .arg(one(
                "quire",
                "PATH",
                "The quire executable; defaults to quire on PATH",
            )),
        )
}

pub(crate) fn run(arguments: &ArgMatches) -> Result<Response, String> {
    if let Some(("assurance-report", selected)) = arguments.subcommand() {
        return run_assurance_report(selected);
    }
    let registry = builtin_registry(quoin_dossier::Sources {
        matrix: Arc::new(CliMatrix),
        rmm: rmm_source,
        soup: soup_source,
        policy: policy_source,
        threat_model: threat_model_source,
        records_of_processing: records_of_processing_source,
        security_controls: security_controls_source,
        incidents: incidents_source,
    });
    let modules = match (&registry, arguments.subcommand()) {
        (Ok(registry), Some((_, selected))) => selection_modules(registry, selected),
        _ => Ok(Vec::new()),
    };
    if let Ok(modules) = &modules
        && let Some(refusal) = dropped_declarations(arguments, modules)
    {
        return Ok(refusal);
    }
    run_with(registry, arguments, modules)
}

#[implements("FR-239-AC-1")]
fn run_assurance_report(arguments: &ArgMatches) -> Result<Response, String> {
    let request = PathBuf::from(
        arguments
            .get_one::<String>("request")
            .ok_or_else(|| "assurance-report requires --request".to_owned())?,
    );
    match quoin_dossier::generate_assurance_report(&request) {
        Ok(result) => Ok(Response {
            payload: serde_json::json!({
                "rendered": canonical_json(&result).map_err(|error| error.to_string())?
            }),
            diagnostics: Vec::new(),
            outcome: Outcome::Ok,
        }),
        Err(error) => Ok(Response {
            diagnostics: vec![diagnostic(&error)],
            payload: serde_json::Value::Null,
            outcome: error.outcome(),
        }),
    }
}

/// The module list for the selected documents. Only a selection holding a
/// document that reads modules resolves one, so an installed manifest that
/// cannot be read does not stop a document that reads none.
#[implements("FR-191-AC-37")]
fn selection_modules(
    registry: &Registry,
    arguments: &ArgMatches,
) -> Result<Vec<PathBuf>, SourceFailure> {
    // A submission's documents are known only once its profile is read, and
    // the profile is found among the module roots, so a submission run always
    // resolves them (FR-244).
    if text(arguments, "submission").is_some() || registry.reads_modules(&strings(arguments, "doc"))
    {
        source_modules(arguments)
    } else {
        Ok(paths(arguments, "module"))
    }
}

/// The module roots the sources read. `--module` is used as given. Without it
/// the scope's own module is used when the scope holds a `manifest.yaml`, as
/// `quire validate` resolves it, and otherwise the installed modules the
/// module catalog finds. Finding none is a failure: no source falls back to
/// another discovery.
#[implements("FR-191-AC-33")]
#[implements("FR-191-AC-34")]
#[implements("FR-191-AC-35")]
#[implements("FR-191-AC-38")]
fn source_modules(arguments: &ArgMatches) -> Result<Vec<PathBuf>, SourceFailure> {
    let explicit = paths(arguments, "module");
    if !explicit.is_empty() {
        return Ok(explicit);
    }
    let scope = scope_path(arguments);
    if scope.join("manifest.yaml").is_file() {
        return Ok(vec![scope]);
    }
    let failure = |detail: String| SourceFailure {
        source: "modules".to_owned(),
        detail,
    };
    crate::profile::module_roots()
        .map_err(failure)
        .and_then(|modules| {
            if modules.is_empty() {
                return Err(failure(
                    "no installed module was found; run `quoin module ensure-defaults` or pass --module".to_owned(),
                ));
            }
            Ok(modules.into_iter().map(|module| module.root).collect())
        })
}

fn scope_path(arguments: &ArgMatches) -> PathBuf {
    PathBuf::from(text(arguments, "scope").unwrap_or_else(|| ".".to_owned()))
}

/// The `QQ-1022` refusal when the modules the sources will read lost a
/// traceability declaration, asked before any document is computed (FR-029).
///
/// The model is read by several sources (the matrix, the design matrix, the
/// flow report), so the one question is put once, up front, over the same scope
/// and module selection they use. Only an architecture-only generate/check may
/// continue when the loader dropped required relations; that document reports
/// each relation while retaining valid siblings. Every other dossier selection
/// stays strict. Module-resolution failures are left to the source that needs
/// the modules to report them.
#[implements("FR-193-AC-10")]
#[implements("FR-193-AC-11")]
fn dropped_declarations(arguments: &ArgMatches, modules: &[PathBuf]) -> Option<Response> {
    let (subcommand, selected) = arguments.subcommand()?;
    let architecture_only = matches!(subcommand, "generate" | "check")
        && selected.get_many::<String>("doc").is_some_and(|mut docs| {
            docs.next().is_some_and(|doc| doc == "architecture") && docs.next().is_none()
        });
    let scope = quoin_quire::ids::ScopeRoot::open(scope_path(selected)).ok()?;
    let modules = modules
        .iter()
        .map(quoin_quire::ids::ModuleRoot::open)
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    let selection = if modules.is_empty() {
        quoin_quire::ModuleSelection::ScopeOrAmbient
    } else {
        quoin_quire::ModuleSelection::Closed(modules)
    };
    let registry = selection.resolve(&scope, &mut Vec::new()).ok()?;
    let incomplete = if architecture_only {
        quoin_quire::modules::require_design_matrix_compatible_model(&registry)
    } else {
        quoin_quire::modules::require_complete_model(&registry)
    };
    let error = incomplete.err()?;
    match crate::core_runtime::Failure::from_quire(&error, "dossier") {
        crate::core_runtime::Failure::Refused(response) => Some(response),
        crate::core_runtime::Failure::Message(_) => None,
    }
}

fn policy_source(
    inputs: &quoin_dossier::Inputs,
) -> Result<quoin_quire::records::Corpus, quoin_dossier::SourceFailure> {
    let modules = inputs
        .modules
        .iter()
        .map(quoin_quire::ids::ModuleRoot::open)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| quoin_dossier::SourceFailure {
            source: "acceptability policy and risk management plan".to_owned(),
            detail: format!("failed to open module: {error}"),
        })?;
    let selection = quoin_quire::ModuleSelection::Closed(modules);
    quoin_quire::records::read_documents(
        &inputs.scope,
        &selection,
        &["acceptability_policy", "risk_management_plan"],
    )
    .map_err(|error| quoin_dossier::SourceFailure {
        source: "acceptability policy and risk management plan".to_owned(),
        detail: format!("failed to read policy and plan records: {error}"),
    })
}

/// The engine's flow findings for one scope and module set.
///
/// A module part that did not load fails the source named `source`, because the
/// findings would be computed without it. Advisory notices do not.
#[implements("FR-191-AC-39")]
#[implements("FR-191-AC-40")]
fn flow_findings(
    source: &str,
    scope: &std::path::Path,
    modules: quoin_quire::ModuleSelection,
) -> Result<Option<quoin_quire::model::FlowReport>, SourceFailure> {
    let failure = |detail: String| SourceFailure {
        source: source.to_owned(),
        detail,
    };
    let scope = quoin_quire::ids::ScopeRoot::open(scope)
        .map_err(|error| failure(format!("failed to open scope: {error}")))?;
    let (flow, notices) =
        quoin_quire::flow_report::compute(&quoin_quire::coverage::Request { scope, modules })
            .map_err(|error| failure(format!("failed to compute flow report: {error}")))?;
    let unloaded = notices
        .iter()
        .filter(|notice| notice.kind == quoin_quire::NoticeKind::ModuleFailure)
        .map(|notice| notice.message.as_str())
        .collect::<Vec<_>>();
    if !unloaded.is_empty() {
        return Err(failure(unloaded.join("; ")));
    }
    Ok(flow)
}

fn threat_model_source(
    inputs: &quoin_dossier::Inputs,
) -> Result<quoin_dossier::ThreatModelSource, quoin_dossier::SourceFailure> {
    let modules = inputs
        .modules
        .iter()
        .map(quoin_quire::ids::ModuleRoot::open)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| quoin_dossier::SourceFailure {
            source: "threat-model-records".to_owned(),
            detail: format!("failed to open module: {error}"),
        })?;
    let selection = quoin_quire::ModuleSelection::Closed(modules);
    let records = quoin_quire::records::read_documents(
        &inputs.scope,
        &selection,
        &[
            "threat_model",
            "threat",
            "risk",
            "control",
            "connection",
            "data_sink",
            "trust_boundary",
            "data_classification",
        ],
    )
    .map_err(|error| quoin_dossier::SourceFailure {
        source: "threat-model-records".to_owned(),
        detail: format!("failed to read threat-model records: {error}"),
    })?;
    let flow = flow_findings("flow-findings", &inputs.scope, selection)?;
    Ok(quoin_dossier::ThreatModelSource { records, flow })
}

fn records_of_processing_source(
    inputs: &quoin_dossier::Inputs,
) -> Result<quoin_dossier::RecordsOfProcessingSource, quoin_dossier::SourceFailure> {
    let modules = inputs
        .modules
        .iter()
        .map(quoin_quire::ids::ModuleRoot::open)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| quoin_dossier::SourceFailure {
            source: "records-of-processing records".to_owned(),
            detail: format!("failed to open module: {error}"),
        })?;
    let selection = quoin_quire::ModuleSelection::Closed(modules);
    let records = quoin_quire::records::read_documents(
        &inputs.scope,
        &selection,
        &[
            "processing_activity",
            "connection",
            "data_sink",
            "part",
            "data_classification",
            "control",
        ],
    )
    .map_err(|error| quoin_dossier::SourceFailure {
        source: "records-of-processing records".to_owned(),
        detail: format!("failed to read processing records: {error}"),
    })?;
    let flow = flow_findings(
        "records-of-processing model facts",
        &inputs.scope,
        selection,
    )?;
    Ok(quoin_dossier::RecordsOfProcessingSource { records, flow })
}

#[implements("FR-249-AC-11")]
fn security_controls_source(
    inputs: &quoin_dossier::Inputs,
) -> Result<quoin_dossier::SecurityControlsSource, quoin_dossier::SourceFailure> {
    let modules = inputs
        .modules
        .iter()
        .map(quoin_quire::ids::ModuleRoot::open)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| quoin_dossier::SourceFailure {
            source: "security-controls records".to_owned(),
            detail: format!("failed to open module: {error}"),
        })?;
    let selection = quoin_quire::ModuleSelection::Closed(modules);
    let records = quoin_quire::records::read_documents(
        &inputs.scope,
        &selection,
        &[
            "control",
            "role",
            "permission",
            "audit_event",
            "data_classification",
            "connection",
            "data_sink",
            "asset",
            "organizational_unit",
            "governed_asset",
        ],
    )
    .map_err(|error| quoin_dossier::SourceFailure {
        source: "security-controls records".to_owned(),
        detail: format!("failed to read security records: {error}"),
    })?;
    Ok(quoin_dossier::SecurityControlsSource {
        records,
        member_identity: inputs.scope_identity.clone(),
    })
}

#[implements("FR-251-AC-5")]
#[implements("FR-251-AC-6")]
fn incidents_source(
    inputs: &quoin_dossier::Inputs,
) -> Result<quoin_quire::records::Corpus, quoin_dossier::SourceFailure> {
    let modules = inputs
        .modules
        .iter()
        .map(quoin_quire::ids::ModuleRoot::open)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| quoin_dossier::SourceFailure {
            source: "incident records".to_owned(),
            detail: format!("failed to open module: {error}"),
        })?;
    let selection = quoin_quire::ModuleSelection::Closed(modules);
    quoin_quire::records::read_documents(
        &inputs.scope,
        &selection,
        &["incident", "corrective_action"],
    )
    .map_err(|error| quoin_dossier::SourceFailure {
        source: "incident records".to_owned(),
        detail: format!("failed to read incident records: {error}"),
    })
}

/// Run against `registry`; a registry that could not be built is exit 2, so a
/// generator that collides is reported rather than silently missing.
#[implements("FR-253-AC-6")]
fn run_with(
    registry: Result<Registry, DossierError>,
    arguments: &ArgMatches,
    modules: Result<Vec<PathBuf>, SourceFailure>,
) -> Result<Response, String> {
    let (mode, selected) = match arguments.subcommand() {
        Some(("generate", selected)) => (Mode::Generate, selected),
        Some(("check", selected)) => (Mode::Check, selected),
        Some(("export", selected)) => (Mode::Export, selected),
        _ => return Err("an unknown dossier command reached dispatch".to_owned()),
    };
    let json = selected.get_flag("json");
    let result = registry.and_then(|mut registry| {
        let modules = modules.map_err(DossierError::source_failed)?;
        if let Some(name) = text(selected, "trace-matrix-profile") {
            let roots = submission_roots(selected, &modules);
            let profile = quoin_dossier::load_trace_matrix_profile(&name, &roots)?;
            registry.set_trace_matrix_profile(profile)?;
        }
        execute(&registry, mode, selected, modules)
    });
    finish(mode, json, result)
}

fn strings(arguments: &ArgMatches, name: &str) -> Vec<String> {
    arguments
        .get_many::<String>(name)
        .map_or_default(|values| values.cloned().collect())
}

fn paths(arguments: &ArgMatches, name: &str) -> Vec<PathBuf> {
    strings(arguments, name)
        .into_iter()
        .map(PathBuf::from)
        .collect()
}

fn text(arguments: &ArgMatches, name: &str) -> Option<String> {
    arguments.get_one::<String>(name).cloned()
}

#[implements("FR-191-AC-36", "FR-250-AC-10", "FR-253-AC-6")]
fn execute(
    registry: &Registry,
    mode: Mode,
    arguments: &ArgMatches,
    modules: Vec<PathBuf>,
) -> Result<Report, DossierError> {
    let kinds = strings(arguments, "doc");
    let out = PathBuf::from(text(arguments, "out").unwrap_or_else(|| DEFAULT_OUT.to_owned()));
    let inputs = Inputs {
        scope: scope_path(arguments),
        scope_identity: text(arguments, "scope-identity"),
        modules,
        clause_bindings: paths(arguments, "clause-binding"),
        security_control_clauses: Vec::new(),
        security_control_asset_fields: Vec::new(),
        pack: text(arguments, "pack"),
        soup_binding: text(arguments, "soup-binding").map(PathBuf::from),
        soup_records: text(arguments, "soup-records").map(PathBuf::from),
        soup_support: text(arguments, "soup-support").map(PathBuf::from),
        snapshot: text(arguments, "snapshot").map(PathBuf::from),
        release_verify: text(arguments, "release-verify").map(PathBuf::from),
        approval_trails: paths(arguments, "approval-trail"),
        expected_approval_records: None,
        context_decision_sources: None,
        as_of: text(arguments, "as-of"),
        // A missing --version is refused by the library, which owns that rule.
        version: text(arguments, "version").unwrap_or_default(),
        producer_version: crate::build_version().to_owned(),
    };
    let submission = match text(arguments, "submission") {
        Some(name) => Some(Submission {
            profile: quoin_dossier::load_profile(
                &name,
                &submission_roots(arguments, &inputs.modules),
                registry,
            )?,
            applicability: text(arguments, "applicability").map(PathBuf::from),
        }),
        None => None,
    };
    if text(arguments, "trace-matrix-profile").is_some() {
        let selects_trace_matrix = match &submission {
            Some(submission) => submission
                .profile
                .document_kinds()
                .iter()
                .any(|kind| kind == "trace-matrix"),
            None => kinds.is_empty() || kinds.iter().any(|kind| kind == "trace-matrix"),
        };
        if !selects_trace_matrix {
            return Err(DossierError::new(
                quoin_dossier::DossierErrorCode::InvalidTraceMatrixProfile,
                "--trace-matrix-profile requires the trace-matrix document to be selected",
            ));
        }
    }
    match mode {
        Mode::Generate => match &submission {
            Some(submission) => {
                quoin_dossier::generate_submission(registry, submission, &out, &inputs)
            }
            None => quoin_dossier::generate(registry, &kinds, &out, &inputs),
        },
        Mode::Check => match &submission {
            Some(submission) => {
                quoin_dossier::check_submission(registry, submission, &out, &inputs)
            }
            None => quoin_dossier::check(registry, &kinds, &out, &inputs),
        },
        Mode::Export => {
            let mut approvals = paths(arguments, "approval");
            let selects_release_record = match &submission {
                Some(submission) => submission
                    .profile
                    .document_kinds()
                    .iter()
                    .any(|kind| kind == "release-record"),
                None => kinds.is_empty() || kinds.iter().any(|kind| kind == "release-record"),
            };
            if selects_release_record && let Some(result) = inputs.release_verify.as_ref() {
                approvals.retain(|approval| approval != result);
                approvals.push(result.clone());
            }
            let options = ExportOptions {
                to: text(arguments, "to").unwrap_or_default(),
                output: PathBuf::from(text(arguments, "output").unwrap_or_default()),
                release: text(arguments, "release"),
                approvals,
                // quire export resolves its own modules unless one was named.
                modules: paths(arguments, "module"),
                template: text(arguments, "template").map(PathBuf::from),
                quire: PathBuf::from(
                    text(arguments, "quire").unwrap_or_else(|| "quire".to_owned()),
                ),
            };
            match &submission {
                Some(submission) => {
                    quoin_dossier::export_submission(registry, submission, &out, &inputs, &options)
                }
                None => quoin_dossier::export(registry, &kinds, &out, &inputs, &options),
            }
        }
    }
}

/// The module roots a submission profile is looked up in (FR-244): the
/// `--module` roots when given, otherwise the run's module roots when it
/// resolved any, otherwise the installed modules the catalog finds.
#[implements("FR-244")]
fn submission_roots(arguments: &ArgMatches, resolved: &[PathBuf]) -> Vec<PathBuf> {
    let explicit = paths(arguments, "module");
    if !explicit.is_empty() {
        return explicit;
    }
    let mut roots = resolved.to_vec();
    if let Ok(installed) = crate::profile::module_roots() {
        for module in installed {
            if !roots.contains(&module.root) {
                roots.push(module.root);
            }
        }
    }
    roots
}

fn diagnostic(error: &DossierError) -> Diagnostic {
    Diagnostic {
        code: error.code().as_str().to_owned(),
        message: error.message().to_owned(),
        context: error.context().clone(),
    }
}

/// The payload member that marks a report `emit` prints even though the exit
/// status is not 0 or 1. Only this command sets it: exit 3 and 4 name the
/// failed source or the quire failure in the report (FR-191), and every other
/// command's refusal still prints nothing on stdout.
pub(crate) const FAILURE_REPORT: &str = "failureReport";

/// A response whose stdout is the report: JSON when asked for, otherwise nothing.
fn report_response(
    report: &Report,
    json: bool,
    outcome: Outcome,
    diagnostics: Vec<Diagnostic>,
) -> Result<Response, String> {
    let payload = if json {
        let rendered = canonical_json(report).map_err(|error| error.to_string())?;
        serde_json::json!({ "rendered": rendered, FAILURE_REPORT: !outcome.carries_payload() })
    } else {
        serde_json::Value::Null
    };
    Ok(Response {
        payload,
        diagnostics,
        outcome,
    })
}

fn finish(
    mode: Mode,
    json: bool,
    result: Result<Report, DossierError>,
) -> Result<Response, String> {
    let report = match result {
        Ok(report) => report,
        Err(error) => {
            let diagnostics = vec![diagnostic(&error)];
            return match error.source_failure() {
                Some(failure) => {
                    let report = Report {
                        source_failure: Some(failure.clone()),
                        ..Report::default()
                    };
                    report_response(&report, json, error.outcome(), diagnostics)
                }
                None => Ok(Response {
                    payload: serde_json::Value::Null,
                    diagnostics,
                    outcome: error.outcome(),
                }),
            };
        }
    };
    if let Some(quire) = &report.quire {
        let error = DossierError::quire_failed(quire);
        let diagnostics = vec![diagnostic(&error)];
        return report_response(&report, json, error.outcome(), diagnostics);
    }
    let mut diagnostics = Vec::new();
    if mode == Mode::Export {
        for id in report.differing() {
            diagnostics.push(diagnostic(&DossierError::export_stale(id)));
        }
    }
    let outcome = report.outcome();
    if json {
        return report_response(&report, true, outcome, diagnostics);
    }
    Ok(Response {
        payload: serde_json::json!({ "rendered": render_text(mode, &report) }),
        diagnostics,
        outcome,
    })
}

fn render_text(mode: Mode, report: &Report) -> String {
    let mut lines = Vec::new();
    if let Some(failure) = &report.export_currency_failure {
        lines.push(format!(
            "export currency check could not resolve HEAD: {failure}"
        ));
    }
    for document in &report.documents {
        let status = match document.status {
            Status::Complete => "complete".to_owned(),
            Status::Incomplete => format!("incomplete, {} gap(s)", document.gaps.len()),
        };
        let comparison = match document.comparison {
            Some(Comparison::Matches) => " matches",
            Some(Comparison::Differs) => " differs",
            None => "",
        };
        let verb = if mode == Mode::Generate { "wrote " } else { "" };
        lines.push(format!(
            "{verb}{} {} ({status}){comparison}",
            document.id, document.path
        ));
    }
    lines.join("\n")
}

/// The matrix `quoin matrix` prints, built through the same
/// [`crate::matrix::build`] path in this process.
struct CliMatrix;

impl MatrixSource for CliMatrix {
    fn matrix(&self, inputs: &Inputs) -> Result<MatrixOutput, SourceFailure> {
        let failure = |detail: String| SourceFailure {
            source: "matrix".to_owned(),
            detail,
        };
        let repo = inputs
            .scope
            .to_str()
            .ok_or_else(|| failure("the scope path is not UTF-8".to_owned()))?;
        let modules = inputs
            .modules
            .iter()
            .map(|module| {
                module
                    .to_str()
                    .map(str::to_owned)
                    .ok_or_else(|| failure("a module path is not UTF-8".to_owned()))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let options = AuditOptions::for_modules(modules);
        let host = crate::analysis_evidence::HostInputs::default();
        let response = match crate::matrix::build(&options, repo, &host).map_err(failure)? {
            Built::Matrix(built) => built.response,
            Built::Declined(response) => response,
        };
        if !response.outcome.carries_payload() {
            let messages: Vec<&str> = response
                .diagnostics
                .iter()
                .map(|diagnostic| diagnostic.message.as_str())
                .collect();
            return Err(failure(format!(
                "the matrix was not built: {}",
                messages.join("; ")
            )));
        }
        serde_json::from_value(response.payload)
            .map_err(|error| failure(format!("the matrix payload is malformed: {error}")))
    }
}

/// Use discharge's own structured operations, never its Markdown renderer.
fn rmm_source(inputs: &Inputs) -> Result<quoin_dossier::RmmSource, quoin_dossier::SourceFailure> {
    let result = (|| {
        let as_of = inputs
            .as_of
            .as_deref()
            .ok_or_else(|| "--as-of is required for rmm".to_owned())?;
        let repo = inputs.scope.display().to_string();
        let read = |operation: &str,
                    request: &serde_json::Value,
                    field: &str|
         -> Result<serde_json::Value, String> {
            let response = crate::core_runtime::invoke(operation, request)?;
            if !response.outcome.carries_payload() {
                return Err(format!(
                    "discharge source declined: {:?}",
                    response.diagnostics
                ));
            }
            response
                .payload
                .get(field)
                .cloned()
                .ok_or_else(|| format!("{operation} omitted {field}"))
        };
        if let Some(pack) = &inputs.pack {
            let report = read(
                "evidence.pack_requirements_matrix",
                &serde_json::json!({"pack": pack, "repo": repo, "asOf": as_of, "offline": true}),
                "report",
            )?;
            return serde_json::from_value(report)
                .map(quoin_dossier::RmmSource::Pack)
                .map_err(|error| error.to_string());
        }
        let mut matrices = Vec::new();
        for path in &inputs.clause_bindings {
            let binding =
                crate::discharge::json_input(&path.display().to_string(), "clause binding")?;
            let matrix = read(
                "evidence.requirements_matrix",
                &serde_json::json!({"repo": repo, "binding": binding, "asOf": as_of, "offline": true}),
                "matrix",
            )?;
            matrices.push(serde_json::from_value(matrix).map_err(|error| error.to_string())?);
        }
        Ok(quoin_dossier::RmmSource::Bindings(matrices))
    })();
    result.map_err(|detail| quoin_dossier::SourceFailure {
        source: "discharge".to_owned(),
        detail,
    })
}

/// Use FR-144's shared builder with the host's runtime configuration.
fn soup_source(inputs: &Inputs) -> Result<quoin_soup::DossierSource, quoin_dossier::SourceFailure> {
    let result = (|| {
        let binding = inputs
            .soup_binding
            .as_deref()
            .ok_or_else(|| "--soup-binding is required".to_owned())?;
        let as_of = inputs
            .as_of
            .as_deref()
            .ok_or_else(|| "--as-of is required".to_owned())?;
        quoin_soup::dossier_source(
            &inputs.scope,
            inputs.soup_records.as_deref(),
            binding,
            as_of,
            inputs.soup_support.as_deref(),
            &crate::core_runtime::settings(),
        )
        .map_err(|error| error.message().to_owned())
    })();
    result.map_err(|detail| quoin_dossier::SourceFailure {
        source: "quoin soup report".to_owned(),
        detail,
    })
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]
mod tests {
    use super::*;
    use ix_trace_rs::trace;
    use quoin_dossier::DossierErrorCode;

    #[trace("FR-191")]
    #[test]
    fn a_registry_that_cannot_be_built_is_exit_2_with_a_diagnostic_and_writes_nothing() {
        let work = tempfile::tempdir().unwrap();
        let out = work.path().join("dossier");
        let matches = command()
            .try_get_matches_from([
                "dossier",
                "generate",
                "--version",
                "1",
                "--out",
                out.to_str().unwrap(),
            ])
            .unwrap();
        let conflict = DossierError::new(
            DossierErrorCode::RegistryConflict,
            "document srs (DOS-SRS) conflicts with registered srs (DOS-SRS)",
        );
        let response = run_with(Err(conflict), &matches, Ok(Vec::new())).unwrap();
        assert_eq!(response.outcome.code(), 2);
        assert_eq!(response.diagnostics[0].code, "DOSSIER_REGISTRY_CONFLICT");
        assert!(!out.exists());
    }

    #[trace("FR-253-AC-6")]
    #[test]
    fn trace_matrix_profile_selector_is_shared_and_requires_matrix_selection() {
        for (command_name, mode) in [
            ("generate", Mode::Generate),
            ("check", Mode::Check),
            ("export", Mode::Export),
        ] {
            let mut args = vec![
                "dossier",
                command_name,
                "--version",
                "1",
                "--trace-matrix-profile",
                "fda-design-controls",
                "--doc",
                "srs",
            ];
            if command_name == "export" {
                args.extend(["--to", "pdf", "--output", "report.pdf"]);
            }
            let matches = command().try_get_matches_from(args).unwrap();
            let (_, selected) = matches.subcommand().unwrap();
            let error = execute(&Registry::new(), mode, selected, Vec::new()).unwrap_err();
            assert!(
                error
                    .message()
                    .contains("requires the trace-matrix document to be selected"),
                "{command_name}: {error}"
            );
        }
    }

    #[trace("FR-253-AC-2", "FR-253-AC-6", "FR-253-AC-7")]
    #[test]
    fn trace_matrix_mapping_is_reused_by_two_submission_profiles() {
        use serde_json::json;
        use std::sync::Arc;

        struct EmptyMatrix;
        impl quoin_dossier::MatrixSource for EmptyMatrix {
            fn matrix(
                &self,
                _inputs: &quoin_dossier::Inputs,
            ) -> Result<quoin_assurance::matrix::MatrixOutput, quoin_dossier::SourceFailure>
            {
                serde_json::from_value(json!({
                    "requirements": [],
                    "parented_target_groups": [],
                    "reason": "no requirements"
                }))
                .map_err(|error| quoin_dossier::SourceFailure {
                    source: "test matrix".to_owned(),
                    detail: error.to_string(),
                })
            }
        }

        let work = tempfile::tempdir().unwrap();
        let scope = work.path().join("scope");
        std::fs::create_dir_all(scope.join("spec")).unwrap();
        let git = |args: &[&str]| {
            let output = std::process::Command::new("git")
                .args(args)
                .current_dir(&scope)
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
        };
        git(&["init", "-q"]);
        git(&["config", "user.name", "Profile test"]);
        git(&["config", "user.email", "profile-test@example.invalid"]);
        let module = work.path().join("module");
        std::fs::create_dir_all(module.join("trace-matrices")).unwrap();
        std::fs::create_dir_all(module.join("submissions")).unwrap();
        std::fs::write(
            module.join("manifest.yaml"),
            "name: profile-test\nartifact_types:\n  - name: FR\n    grammar_ref: iso-spec-core\n  - name: NFR\n    grammar_ref: iso-spec-core\n  - name: StR\n    grammar_ref: iso-spec-core\n  - name: Review\n    grammar_ref: iso-spec-core\n",
        )
        .unwrap();
        std::fs::write(
            module.join("trace-matrices/fda.yaml"),
            r#"schemaVersion: trace-matrix-profile-v1
name: fda
roles:
  userNeed: {label: User need, source: records, recordKinds: [StR]}
  designInput: {label: Design input, source: records, recordKinds: [FR, NFR]}
  designOutput: {label: Design output, source: matrix_design_elements}
  verification: {label: Verification, source: matrix_criteria, recordKinds: [FR, NFR]}
  validation: {label: Validation, source: matrix_criteria, recordKinds: [StR]}
  designReview: {label: Design review, source: records, recordKinds: [Review]}
  designTransfer: {label: Design transfer, source: release_snapshot}
relationships: []
"#,
        )
        .unwrap();
        for (name, title, bundle_id, clause_id) in [
            ("one", "Submission One", "ONE", "CL-ONE"),
            ("two", "Submission Two", "TWO", "CL-TWO"),
        ] {
            std::fs::write(
                module.join(format!("submissions/{name}.yaml")),
                format!(
                    "schemaVersion: submission-profile-v1\nname: {name}\ntitle: {title}\nbundleId: {bundle_id}\ndescription: test\nsections:\n  - id: section\n    title: {title} section\n    clauses:\n      - set: {{authority: example-authority, id: example-set, version: \"1\"}}\n        ids: [{clause_id}]\n    documents: [trace-matrix]\n"
                ),
            )
            .unwrap();
        }
        std::fs::write(
            module.join("submissions/no-trace.yaml"),
            "schemaVersion: submission-profile-v1\nname: no-trace\ntitle: No trace matrix\nbundleId: NO-TRACE\ndescription: test\nsections:\n  - id: section\n    title: Section\n    documents: [srs]\n",
        )
        .unwrap();
        let matrix: Arc<dyn quoin_dossier::MatrixSource> = Arc::new(EmptyMatrix);
        let refused_out = scope.join("refused-output");
        let refused_matches = command()
            .try_get_matches_from([
                "dossier",
                "generate",
                "--scope",
                scope.to_str().unwrap(),
                "--module",
                module.to_str().unwrap(),
                "--submission",
                "no-trace",
                "--trace-matrix-profile",
                "fda",
                "--version",
                "1",
                "--out",
                refused_out.to_str().unwrap(),
            ])
            .unwrap();
        let refused_registry = builtin_registry(quoin_dossier::Sources {
            matrix: Arc::clone(&matrix),
            rmm: rmm_source,
            soup: soup_source,
            policy: policy_source,
            threat_model: threat_model_source,
            records_of_processing: records_of_processing_source,
            security_controls: security_controls_source,
            incidents: incidents_source,
        });
        let refused =
            run_with(refused_registry, &refused_matches, Ok(vec![module.clone()])).unwrap();
        assert_eq!(refused.outcome.code(), 2);
        assert!(!refused_out.exists());
        std::fs::write(
            module.join("trace-matrices/invalid.yaml"),
            "schemaVersion: trace-matrix-profile-v1\nname: invalid\nroles: {}\nrelationships: []\n",
        )
        .unwrap();
        let invalid_out = scope.join("invalid-profile-output");
        let invalid_matches = command()
            .try_get_matches_from([
                "dossier",
                "generate",
                "--scope",
                scope.to_str().unwrap(),
                "--module",
                module.to_str().unwrap(),
                "--submission",
                "one",
                "--trace-matrix-profile",
                "invalid",
                "--version",
                "1",
                "--out",
                invalid_out.to_str().unwrap(),
            ])
            .unwrap();
        let invalid_registry = builtin_registry(quoin_dossier::Sources {
            matrix: Arc::clone(&matrix),
            rmm: rmm_source,
            soup: soup_source,
            policy: policy_source,
            threat_model: threat_model_source,
            records_of_processing: records_of_processing_source,
            security_controls: security_controls_source,
            incidents: incidents_source,
        });
        let invalid =
            run_with(invalid_registry, &invalid_matches, Ok(vec![module.clone()])).unwrap();
        assert_eq!(invalid.outcome.code(), 2);
        assert!(
            invalid
                .diagnostics
                .iter()
                .any(|diagnostic| { diagnostic.code == "DOSSIER_INVALID_TRACE_MATRIX_PROFILE" })
        );
        assert!(!invalid_out.exists());
        let invalid_release = scope.join("invalid-release-verify.json");
        std::fs::write(&invalid_release, "{ not valid JSON").unwrap();
        let invalid_snapshot = scope.join("invalid-snapshot.json");
        std::fs::write(&invalid_snapshot, "{ not valid JSON").unwrap();
        for (kind, evidence_path, label) in [
            ("--release-verify", invalid_release, "invalid-release"),
            (
                "--release-verify",
                scope.join("missing-release-verify.json"),
                "missing-release-verify",
            ),
            ("--snapshot", invalid_snapshot, "invalid-snapshot"),
            (
                "--snapshot",
                scope.join("missing-snapshot.json"),
                "missing-snapshot",
            ),
        ] {
            let out = scope.join(format!("{label}-trace-output"));
            let args = [
                "dossier",
                "generate",
                "--scope",
                scope.to_str().unwrap(),
                "--module",
                module.to_str().unwrap(),
                "--doc",
                "trace-matrix",
                "--trace-matrix-profile",
                "fda",
                "--version",
                "1",
                kind,
                evidence_path.to_str().unwrap(),
                "--out",
                out.to_str().unwrap(),
            ];
            let matches = command().try_get_matches_from(args).unwrap();
            let registry = builtin_registry(quoin_dossier::Sources {
                matrix: Arc::clone(&matrix),
                rmm: rmm_source,
                soup: soup_source,
                policy: policy_source,
                threat_model: threat_model_source,
                records_of_processing: records_of_processing_source,
                security_controls: security_controls_source,
                incidents: incidents_source,
            });
            let response = run_with(registry, &matches, Ok(vec![module.clone()])).unwrap();
            assert_eq!(
                response.outcome.code(),
                3,
                "{label}: {:?}",
                response.diagnostics
            );
            assert!(response.diagnostics.iter().any(|diagnostic| {
                diagnostic.code == "DOSSIER_SOURCE_FAILED"
                    && diagnostic.message.contains(evidence_path.to_str().unwrap())
            }));
            assert!(!out.exists(), "{label} wrote dossier output");
        }
        for (name, title, bundle_id, clause_id) in [
            ("one", "Submission One", "ONE", "CL-ONE"),
            ("two", "Submission Two", "TWO", "CL-TWO"),
        ] {
            let registry = builtin_registry(quoin_dossier::Sources {
                matrix: Arc::clone(&matrix),
                rmm: rmm_source,
                soup: soup_source,
                policy: policy_source,
                threat_model: threat_model_source,
                records_of_processing: records_of_processing_source,
                security_controls: security_controls_source,
                incidents: incidents_source,
            });
            let out = scope.join(format!("dossier-{name}"));
            let matches = command()
                .try_get_matches_from([
                    "dossier",
                    "generate",
                    "--scope",
                    scope.to_str().unwrap(),
                    "--module",
                    module.to_str().unwrap(),
                    "--submission",
                    name,
                    "--trace-matrix-profile",
                    "fda",
                    "--version",
                    "1",
                    "--out",
                    out.to_str().unwrap(),
                ])
                .unwrap();
            let response = run_with(registry, &matches, Ok(vec![module.clone()])).unwrap();
            assert!(
                !response.diagnostics.iter().any(|diagnostic| {
                    diagnostic.code == "DOSSIER_INVALID_TRACE_MATRIX_PROFILE"
                })
            );
            let package = std::fs::read_to_string(out.join("DOS-PKG.md")).unwrap();
            assert!(package.contains(title));
            assert!(package.contains(clause_id));
            assert!(!package.contains(if clause_id == "CL-ONE" {
                "CL-TWO"
            } else {
                "CL-ONE"
            }));
            let mapped_trace_matrix = std::fs::read_dir(&out)
                .unwrap()
                .filter_map(Result::ok)
                .filter_map(|entry| std::fs::read_to_string(entry.path()).ok())
                .any(|body| body.contains("User need"));
            assert!(
                mapped_trace_matrix,
                "{name} did not apply the shared mapping"
            );
            assert!(package.contains(bundle_id));
            let check_args = vec![
                "dossier",
                "check",
                "--scope",
                scope.to_str().unwrap(),
                "--module",
                module.to_str().unwrap(),
                "--submission",
                name,
                "--trace-matrix-profile",
                "fda",
                "--version",
                "1",
                "--out",
                out.to_str().unwrap(),
            ];
            let check_matches = command().try_get_matches_from(&check_args).unwrap();
            let check_registry = builtin_registry(quoin_dossier::Sources {
                matrix: Arc::clone(&matrix),
                rmm: rmm_source,
                soup: soup_source,
                policy: policy_source,
                threat_model: threat_model_source,
                records_of_processing: records_of_processing_source,
                security_controls: security_controls_source,
                incidents: incidents_source,
            });
            let checked =
                run_with(check_registry, &check_matches, Ok(vec![module.clone()])).unwrap();
            assert!(
                checked.outcome.code() <= 1,
                "check failed: {:?}",
                checked.diagnostics
            );
            assert!(checked.payload.to_string().contains("matches"));
        }

        let default_out = scope.join("dossier-default");
        let default_matches = command()
            .try_get_matches_from([
                "dossier",
                "generate",
                "--scope",
                scope.to_str().unwrap(),
                "--module",
                module.to_str().unwrap(),
                "--doc",
                "trace-matrix",
                "--version",
                "1",
                "--out",
                default_out.to_str().unwrap(),
            ])
            .unwrap();
        let default_registry = builtin_registry(quoin_dossier::Sources {
            matrix: Arc::clone(&matrix),
            rmm: rmm_source,
            soup: soup_source,
            policy: policy_source,
            threat_model: threat_model_source,
            records_of_processing: records_of_processing_source,
            security_controls: security_controls_source,
            incidents: incidents_source,
        });
        let default_result =
            run_with(default_registry, &default_matches, Ok(vec![module.clone()])).unwrap();
        assert!(
            !default_result
                .diagnostics
                .iter()
                .any(|diagnostic| { diagnostic.code == "DOSSIER_INVALID_TRACE_MATRIX_PROFILE" })
        );
        let default_document = std::fs::read_to_string(default_out.join("DOS-TRACE.md")).unwrap();
        assert!(default_document.contains("# Trace matrix\n"));
        assert!(!default_document.contains("# fda\n"));

        git(&["add", "dossier-one", "dossier-two", "dossier-default"]);
        git(&["commit", "-qm", "generated dossier profiles"]);
        let script = work.path().join("fake-quire");
        quoin_test_support::write_script(
            &script,
            b"#!/bin/sh\noutput=\nwhile [ $# -gt 0 ]; do\n  if [ \"$1\" = --output ]; then output=$2; fi\n  shift\ndone\nprintf 'bundle' > \"$output\"\n",
        )
        .unwrap();
        let export_output = scope.join("submission.pdf");
        let export_matches = command()
            .try_get_matches_from([
                "dossier",
                "export",
                "--scope",
                scope.to_str().unwrap(),
                "--module",
                module.to_str().unwrap(),
                "--submission",
                "one",
                "--trace-matrix-profile",
                "fda",
                "--version",
                "1",
                "--out",
                scope.join("dossier-one").to_str().unwrap(),
                "--to",
                "pdf",
                "--output",
                export_output.to_str().unwrap(),
                "--quire",
                script.to_str().unwrap(),
            ])
            .unwrap();
        let export_registry = builtin_registry(quoin_dossier::Sources {
            matrix: Arc::clone(&matrix),
            rmm: rmm_source,
            soup: soup_source,
            policy: policy_source,
            threat_model: threat_model_source,
            records_of_processing: records_of_processing_source,
            security_controls: security_controls_source,
            incidents: incidents_source,
        });
        let exported = run_with(export_registry, &export_matches, Ok(vec![module])).unwrap();
        assert!(
            exported.outcome.code() <= 1,
            "export failed: {:?}",
            exported.diagnostics
        );
        assert_eq!(std::fs::read_to_string(export_output).unwrap(), "bundle");
    }
}
