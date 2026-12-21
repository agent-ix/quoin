// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

#![forbid(unsafe_code)]

//! The first Rust-owned `quoin` command slice (FR-062, FR-102).
//!
//! This binary owns syntax and rendering only. The graph analysis remains in
//! `quoin-graph-analysis`; `quoin-core` owns its request validation, response
//! envelope, diagnostics, and exit taxonomy. Keeping that split means the
//! shell cannot acquire a second interpretation of graph inputs while the
//! oclif shell remains published during the staged cutover.

mod advise;
mod analysis_evidence;
mod analysis_package;
mod anomaly;
mod assurance;
mod catalog;
mod change_assurance;
mod ci_collector;
mod class_obligations;
mod completeness;
mod config;
mod core_runtime;
mod discharge;
mod dossier;
mod effective_access;
mod entitlement_snapshots;
mod events;
mod evidence;
mod field_lineage;
mod flow;
mod formal_rules;
mod formal_rules_coverage;
mod formalization_records;
mod help;
mod intake_order;
mod invocation;
mod lean_proofs;
mod manual_acts;
mod matrix;
mod measurement;
mod module;
mod observe;
mod plugin;
mod profile;
mod release;
mod report;
mod reqif_import;
mod risk;
mod run_observation;
mod selftest;
mod semantic;
mod soup;
mod update;
mod validate;
mod validation;
mod write;

use ix_trace_rs::implements;
use std::ffi::OsString;
use std::io::Write as _;

use clap::{Arg, ArgAction, ArgMatches, Command, error::ErrorKind};
use ix_cli_kit::exit::Outcome;
use quoin_core::capabilities::Capabilities;
use quoin_core::ops::graph::{change_impact, fan_out};
use quoin_core::protocol::{Diagnostic, Response, canonical_json};
use quoin_graph_analysis::OsGraphInputReader;

const EXIT_INVALID: u8 = Outcome::Invalid.code();
const EXIT_INTERNAL: u8 = Outcome::Internal.code();
const EXIT_UNKNOWN_COMMAND: u8 = Outcome::Refused.code();
const EXIT_COMMAND_FAILURE: u8 = 1;
/// FR-068 reserves exit 1 on the change-assurance surface for a receipt that
/// verified `invalid` or `incomplete`. A document the surface refuses — a
/// usage, parse, or integrity error — exits 2, so a consumer can tell a
/// refused document from a verified-and-rejected one.
const EXIT_DOCUMENT_REFUSED: u8 = Outcome::Refused.code();
const GRAPH_DESCRIPTION: &str = "Analyze an existing, accepted Quire assurance export together with retained\nQuoin evidence and an existing FR-032 audit. These commands run no producer,\nsuite, Quire, Git, or network operation and write nothing.\n\nSubcommands:\n  quoin graph fan-out\n  quoin graph change-impact";

#[derive(Debug)]
struct ShellError {
    message: String,
    exit: u8,
    stream: ShellOutput,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ShellOutput {
    Stdout,
    Stderr,
}

impl ShellError {
    /// Retained command implementations surface their own validation and
    /// operational errors as oclif command failures, distinct from parser
    /// rejections produced before a command is selected.
    fn command(message: impl Into<String>) -> Self {
        Self {
            message: format!("    Error: {}", message.into()),
            exit: EXIT_COMMAND_FAILURE,
            stream: ShellOutput::Stderr,
        }
    }

    /// A parsed command could not contact one of its required host tools.
    pub(crate) fn unavailable(message: impl Into<String>) -> Self {
        Self {
            message: format!("    Error: {}", message.into()),
            exit: Outcome::Refused.code(),
            stream: ShellOutput::Stderr,
        }
    }

    /// A host tool or its document operation failed under a contract that
    /// reserves exit 3 for refusal/unavailability.
    pub(crate) fn unavailable_invalid(message: impl Into<String>) -> Self {
        Self {
            message: format!("    Error: {}", message.into()),
            exit: EXIT_INVALID,
            stream: ShellOutput::Stderr,
        }
    }

    /// A command option combination is not valid for its usage contract.
    pub(crate) fn usage(message: impl Into<String>) -> Self {
        Self {
            message: format!("    Error: {}", message.into()),
            exit: EXIT_INVALID,
            stream: ShellOutput::Stderr,
        }
    }

    /// A command-specific usage refusal whose contract uses the shell's
    /// refusal status rather than its general invalid-document status.
    pub(crate) fn usage_refused(message: impl Into<String>) -> Self {
        Self {
            message: format!("    Error: {}", message.into()),
            exit: Outcome::Refused.code(),
            stream: ShellOutput::Stderr,
        }
    }

    /// A change-assurance document the surface refused (FR-068).
    ///
    /// Identical to [`Self::command`] apart from the status: the message text
    /// is the refusal the engine stated, and only the exit number carries the
    /// distinction between a refused document and a rejected receipt.
    #[implements("FR-068")]
    fn document_refused(message: impl Into<String>) -> Self {
        Self {
            message: format!("    Error: {}", message.into()),
            exit: EXIT_DOCUMENT_REFUSED,
            stream: ShellOutput::Stderr,
        }
    }
}

fn main() -> std::process::ExitCode {
    let arguments = std::env::args_os().collect::<Vec<_>>();
    if matches!(arguments.as_slice(), [_, command] if command == "workflow-invariants") {
        return std::process::ExitCode::from(flow::provider::serve(
            std::io::stdin().lock(),
            std::io::stdout().lock(),
            std::io::stderr().lock(),
        ));
    }
    if is_version_request(&arguments) {
        return emit_version();
    }
    if is_root_help_request(&arguments) {
        // Oclif terminates the root help page with its final blank line.  The
        // root renderer owns that page rather than Clap, so preserve that byte
        // contract here as well (quoin#520).
        let _ = writeln!(std::io::stdout(), "{}\n", root_usage());
        return std::process::ExitCode::SUCCESS;
    }
    if let Some(rendered) = help::retained_help(&arguments, build_version()) {
        let _ = write!(std::io::stdout(), "{rendered}");
        return std::process::ExitCode::SUCCESS;
    }
    match run(arguments) {
        Ok(response) => emit(&response),
        Err(error) => emit_error(&error),
    }
}

fn emit_error(error: &ShellError) -> std::process::ExitCode {
    emit_error_to(
        error,
        &mut std::io::stdout().lock(),
        &mut std::io::stderr().lock(),
    )
}

fn emit_error_to<'a>(
    error: &ShellError,
    stdout: &'a mut dyn std::io::Write,
    stderr: &'a mut dyn std::io::Write,
) -> std::process::ExitCode {
    let stream = match error.stream {
        ShellOutput::Stdout => stdout,
        ShellOutput::Stderr => stderr,
    };
    let _ = writeln!(stream, "{}", error.message);
    std::process::ExitCode::from(error.exit)
}

/// No command, `--help`, or help for a command that does not exist. The global
/// configuration flags do not name a command.
#[implements("FR-003-AC-1", "FR-003-AC-3")]
fn is_root_help_request(arguments: &[OsString]) -> bool {
    let is_help = |flag: &&OsString| *flag == "--help" || *flag == "-h";
    let mut words = Vec::new();
    let mut rest = arguments.iter().skip(1);
    while let Some(word) = rest.next() {
        if word == "--config-root" {
            // Without its value this is a usage error, not a help request.
            if rest.next().is_none() {
                return false;
            }
        } else if word != "--no-project-config"
            && !word.as_encoded_bytes().starts_with(b"--config-root=")
        {
            words.push(word);
        }
    }
    match words.as_slice() {
        [] => true,
        [flag] => is_help(flag),
        [name, flag] if is_help(flag) => name.to_str().is_some_and(|name| {
            !name.starts_with('-') && command().find_subcommand(name).is_none()
        }),
        _ => false,
    }
}

fn run(args: impl IntoIterator<Item = OsString>) -> Result<Response, ShellError> {
    let args = args.into_iter().collect::<Vec<_>>();
    let family = routed_family(&args);
    let change_assurance = family.as_deref() == Some("change-assurance");
    // FR-169: a malformed `risk-summary` flag is a usage error, exit 2.
    // FR-191: a malformed `dossier` flag is a usage error, exit 2.
    let formal_rules = family.as_deref() == Some("formal-rules");
    let usage_refused = change_assurance
        || matches!(family.as_deref(), Some("risk-summary" | "dossier"))
        || formal_rules;
    let matches = command().try_get_matches_from(&args).map_err(|error| {
        let rendered_error = error.to_string();
        let is_help = matches!(
            error.kind(),
            ErrorKind::DisplayHelp | ErrorKind::DisplayVersion
        );
        let invalid_subcommand = error.kind() == ErrorKind::InvalidSubcommand;
        let missing_required = error.kind() == ErrorKind::MissingRequiredArgument;
        ShellError {
            message: if invalid_subcommand {
                help::unknown_command(&unknown_command_path(&args))
            } else if missing_required {
                help::missing_required_flags(&rendered_error).unwrap_or(rendered_error)
            } else {
                rendered_error
            },
            exit: if is_help {
                0
            } else if (invalid_subcommand || missing_required) && !formal_rules {
                EXIT_UNKNOWN_COMMAND
            } else if usage_refused {
                // A malformed flag is the "usage error" arm of FR-068's
                // grammar, and it is refused here rather than at dispatch.
                // Without this the surface answered 2 for everything the
                // engine refused and 3 for everything the parser did.
                if formal_rules {
                    EXIT_INVALID
                } else {
                    EXIT_DOCUMENT_REFUSED
                }
            } else {
                EXIT_INVALID
            },
            stream: if is_help {
                ShellOutput::Stdout
            } else {
                ShellOutput::Stderr
            },
        }
    })?;
    let invocation = invocation::Invocation::from_matches(&matches);
    let failure = if change_assurance {
        ShellError::document_refused
    } else {
        ShellError::command
    };
    invocation::with_current(invocation, || {
        if let Some((name @ ("formalize" | "review" | "to-plan" | "design-gate"), arguments)) =
            matches.subcommand()
        {
            flow::run(name, arguments)
        } else if let Some(("dossier", arguments)) = matches.subcommand() {
            dossier::run(arguments).map_err(failure)
        } else if let Some(("formal-rules", arguments)) = matches.subcommand() {
            formal_rules::run(arguments)
        } else {
            dispatch(&matches).map_err(failure)
        }
    })
}

/// The command family an invocation names, answered even when the invocation
/// does not parse.
///
/// FR-068's 0/1/2 grammar is a property of the change-assurance surface, so
/// which family was named has to be known before the parser's own refusal is
/// given a status. Clap's error-tolerant pass answers that without a second,
/// hand-rolled argv grammar: a scan for the first non-flag token disagrees
/// with the real parser about global flags and their values, and would read
/// `--config-root change-assurance` as the change-assurance surface.
#[implements("FR-068")]
fn routed_family(args: &[OsString]) -> Option<String> {
    command()
        .ignore_errors(true)
        .try_get_matches_from(args)
        .ok()?
        .subcommand_name()
        .map(str::to_owned)
}

/// Preserve oclif's colon-separated command identity for an unresolved path.
/// Options belong to invocation syntax, not the missing command identifier.
fn unknown_command_path(arguments: &[OsString]) -> String {
    let path = arguments
        .iter()
        .skip(1)
        .take_while(|argument| !argument.to_string_lossy().starts_with('-'))
        .map(|argument| argument.to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    if path.is_empty() {
        "<non-UTF-8 command>".to_owned()
    } else {
        path.join(":")
    }
}

fn root_usage() -> String {
    help::root_usage(build_version())
}

fn dispatch(matches: &ArgMatches) -> Result<Response, String> {
    if let Some(result) = dispatch_primary(matches) {
        return result;
    }
    if let Some(("validation", validation)) = matches.subcommand() {
        return validation::run(validation);
    }
    if let Some(("semantic", semantic)) = matches.subcommand() {
        return semantic::run(semantic);
    }
    if let Some(("risk", risk)) = matches.subcommand() {
        return risk::run(risk);
    }
    if let Some(("risk-summary", summary)) = matches.subcommand() {
        return risk::run_summary(summary);
    }
    if let Some(("soup", soup)) = matches.subcommand() {
        return soup::run(soup);
    }
    if let Some(("selftest", selftest)) = matches.subcommand() {
        return selftest::run(selftest);
    }
    if let Some(("validate", validate)) = matches.subcommand() {
        return validate::run(validate);
    }
    if let Some(("write", write)) = matches.subcommand() {
        return write::run(write);
    }
    if let Some(("update", update)) = matches.subcommand() {
        return update::run(update);
    }
    if let Some(("matrix", arguments)) = matches.subcommand() {
        return matrix::run(arguments);
    }
    if let Some(("module", module)) = matches.subcommand() {
        return module::run(module);
    }
    if let Some(("observe", observe)) = matches.subcommand() {
        return observe::run(observe);
    }
    if let Some(("profile", profile)) = matches.subcommand() {
        return profile::run(profile);
    }
    if let Some(("measurement", measurement)) = matches.subcommand() {
        return measurement::run(measurement);
    }
    if let Some(("plugin", plugin)) = matches.subcommand() {
        return plugin::run(plugin);
    }
    if let Some(("release", release)) = matches.subcommand() {
        return release::run(release);
    }
    if let Some(("report", report)) = matches.subcommand() {
        return report::run(report);
    }
    if let Some(("change-assurance", change_assurance)) = matches.subcommand() {
        return change_assurance::run(change_assurance);
    }
    if let Some(("evidence", evidence)) = matches.subcommand() {
        return evidence::run(evidence);
    }
    if let Some(("discharge", discharge)) = matches.subcommand() {
        return discharge::run(discharge);
    }
    let graph = matches
        .subcommand_matches("graph")
        .ok_or_else(|| "an unknown command reached dispatch".to_owned())?;
    let Some((view, arguments)) = graph.subcommand() else {
        return Ok(Response::ok(serde_json::json!({
            "rendered": GRAPH_DESCRIPTION
        })));
    };
    let request = request(arguments, view)?;
    let reader = OsGraphInputReader;
    let capabilities = Capabilities::with_graph(&reader);
    let response = match view {
        "fan-out" => fan_out(&request, &capabilities),
        "change-impact" => change_impact(&request, &capabilities),
        _ => Err(quoin_core::error::CoreError::new(
            quoin_core::error::CoreErrorCode::BadUsage,
            "an unknown graph view reached command dispatch",
        )),
    };
    Ok(trim_graph_rendering(response.unwrap_or_else(|error| {
        Response {
            payload: serde_json::Value::Null,
            diagnostics: vec![Diagnostic::from(&error)],
            outcome: error.outcome(),
        }
    })))
}

fn dispatch_primary(matches: &ArgMatches) -> Option<Result<Response, String>> {
    if let Some(("field-lineage", lineage)) = matches.subcommand() {
        return Some(field_lineage::run(lineage));
    }
    if let Some(("entitlement-snapshots", snapshots)) = matches.subcommand() {
        return Some(entitlement_snapshots::run(snapshots));
    }
    if let Some(("effective-access", access)) = matches.subcommand() {
        return Some(effective_access::run(access));
    }
    if let Some(("class", class)) = matches.subcommand() {
        return Some(class_obligations::run(class));
    }
    if let Some(("catalog", catalog)) = matches.subcommand() {
        return Some(catalog::run(catalog));
    }
    if let Some(("advise", advise)) = matches.subcommand() {
        return Some(advise::run(advise));
    }
    if let Some(("events", events)) = matches.subcommand() {
        return Some(events::run(events));
    }
    if let Some(("import", import)) = matches.subcommand() {
        return Some(reqif_import::run(import));
    }
    if let Some(("anomaly", anomaly)) = matches.subcommand() {
        return Some(anomaly::run(anomaly));
    }
    if let Some(("assurance", assurance)) = matches.subcommand() {
        return Some(assurance::run(assurance));
    }
    if let Some(("config", config)) = matches.subcommand() {
        return Some(config::run(config));
    }
    if let Some(("completeness", completeness)) = matches.subcommand() {
        return Some(completeness::run(completeness));
    }
    None
}

/// Match the retained graph command's `askGraph(...).trimEnd()` boundary.
///
/// The graph engine owns a complete rendered document and terminates that
/// document with a newline. Oclif's `this.log` then supplies the command-line
/// newline after trimming the engine's terminator. Without this adapter the
/// native shell wrote both terminators, leaving every human and JSON graph
/// report one blank line longer than the still-retained command (quoin#424).
fn trim_graph_rendering(mut response: Response) -> Response {
    if let Some(payload) = response.payload.as_object_mut()
        && let Some(rendered) = payload
            .get("rendered")
            .and_then(serde_json::Value::as_str)
            .map(str::trim_end)
            .map(str::to_owned)
    {
        payload.insert("rendered".to_owned(), serde_json::Value::String(rendered));
    }
    response
}

#[implements("FR-102-CON-3")]
fn command() -> Command {
    Command::new("quoin")
        .about("Quoin assurance tooling")
        // Oclif accepts `--help` but does not add a synthetic `help` command
        // to Quoin's published command inventory.
        .disable_help_subcommand(true)
        .version(build_version())
        .arg(
            Arg::new("config_root")
                .long("config-root")
                .value_name("DIR")
                .global(true)
                .help("Override the IX configuration and module home"),
        )
        .arg(
            Arg::new("no_project_config")
                .long("no-project-config")
                .global(true)
                .action(ArgAction::SetTrue)
                .help("Ignore the project-local .ix configuration layer"),
        )
        .subcommand_required(true)
        .arg_required_else_help(true)
        .subcommand(catalog::command())
        .subcommand(class_obligations::command())
        .subcommand(advise::command())
        .subcommand(anomaly::command())
        .subcommand(events::command())
        .subcommand(effective_access::command())
        .subcommand(entitlement_snapshots::command())
        .subcommand(reqif_import::command())
        .subcommand(assurance::command())
        .subcommand(config::command())
        .subcommand(completeness::command())
        .subcommand(validation::command())
        .subcommand(change_assurance::command())
        .subcommand(evidence::command())
        .subcommand(field_lineage::command())
        .subcommand(discharge::command())
        .subcommand(dossier::command())
        .subcommand(module::command())
        .subcommand(observe::command())
        .subcommand(profile::command())
        .subcommand(measurement::command())
        .subcommand(plugin::command())
        .subcommand(release::command())
        .subcommand(formal_rules::command())
        .subcommand(report::command())
        .subcommand(semantic::command())
        .subcommand(selftest::command())
        .subcommand(risk::command())
        .subcommand(risk::summary_command())
        .subcommand(soup::command())
        .subcommand(validate::command())
        .subcommand(write::command())
        .subcommand(update::command())
        .subcommand(
            Command::new("workflow-invariants")
                .hide(true)
                .about("Evaluate Quoin workflow invariants over bounded JSON on stdin"),
        )
        .subcommand(flow::command("formalize"))
        .subcommand(flow::command("review"))
        .subcommand(matrix::command())
        .subcommand(flow::command("to-plan"))
        .subcommand(flow::command("design-gate"))
        .subcommand(
            Command::new("graph")
                .about("Read-only evidence graph views")
                .subcommand(graph_view("fan-out"))
                .subcommand(
                    graph_view("change-impact")
                        .arg(
                            Arg::new("requirement")
                                .long("requirement")
                                .value_name("ID")
                                .help("Changed requirement id; repeat to add seeds")
                                .required(true)
                                .action(ArgAction::Append),
                        )
                        .arg(
                            Arg::new("relation")
                                .long("relation")
                                .value_name("KIND")
                                .help("Relationship kind; repeat to replace defaults")
                                .action(ArgAction::Append),
                        ),
                ),
        )
}

fn build_version() -> &'static str {
    env!("QUOIN_VERSION")
}

fn is_version_request(arguments: &[OsString]) -> bool {
    arguments
        .get(1)
        .is_some_and(|argument| matches!(argument.to_str(), Some("--version" | "-v" | "version")))
}

fn emit_version() -> std::process::ExitCode {
    if writeln!(std::io::stdout(), "{}", build_version()).is_ok() {
        std::process::ExitCode::SUCCESS
    } else {
        std::process::ExitCode::from(EXIT_INTERNAL)
    }
}

fn graph_view(name: &'static str) -> Command {
    Command::new(name)
        .arg(
            Arg::new("repo")
                .long("repo")
                .value_name("PATH")
                .default_value(".")
                .help("Repository root for retained Quoin state"),
        )
        .arg(
            Arg::new("export")
                .long("export")
                .value_name("JSON")
                .required(true)
                .help("Existing Quire assurance-v1 JSON artifact"),
        )
        .arg(
            Arg::new("premises")
                .long("premises")
                .value_name("JSON")
                .required(true)
                .help("Accepted assurance format/module/schema premises JSON"),
        )
        .arg(
            Arg::new("audit")
                .long("audit")
                .value_name("JSON")
                .required(true)
                .help("FR-032 audit-envelope JSON"),
        )
        .arg(
            Arg::new("json")
                .long("json")
                .help("Emit canonical JSON")
                .action(ArgAction::SetTrue),
        )
}

fn request(arguments: &ArgMatches, view: &str) -> Result<serde_json::Value, String> {
    let required = |name| {
        arguments
            .get_one::<String>(name)
            .cloned()
            .ok_or_else(|| format!("--{name} is required"))
    };
    let mut fields = serde_json::Map::from_iter([
        ("repo".to_owned(), serde_json::json!(required("repo")?)),
        (
            "export_path".to_owned(),
            serde_json::json!(required("export")?),
        ),
        (
            "premises_path".to_owned(),
            serde_json::json!(required("premises")?),
        ),
        (
            "audit_path".to_owned(),
            serde_json::json!(required("audit")?),
        ),
        (
            "json".to_owned(),
            serde_json::json!(arguments.get_flag("json")),
        ),
    ]);
    if view == "change-impact" {
        let requirements = arguments
            .get_many::<String>("requirement")
            .ok_or_else(|| "--requirement is required".to_owned())?
            .cloned()
            .collect::<Vec<_>>();
        fields.insert("requirements".to_owned(), serde_json::json!(requirements));
        if let Some(relations) = arguments.get_many::<String>("relation") {
            fields.insert(
                "relations".to_owned(),
                serde_json::json!(relations.cloned().collect::<Vec<_>>()),
            );
        }
    }
    Ok(serde_json::Value::Object(fields))
}

/// Whether a response at a status that carries no payload still asks for its
/// report to be printed.
fn is_failure_report(payload: &serde_json::Value) -> bool {
    payload
        .get(dossier::FAILURE_REPORT)
        .and_then(serde_json::Value::as_bool)
        == Some(true)
}

fn emit(response: &Response) -> std::process::ExitCode {
    if let Some(warning) = response
        .payload
        .get("warning")
        .and_then(serde_json::Value::as_str)
        && writeln!(std::io::stderr(), "{warning}").is_err()
    {
        return std::process::ExitCode::from(EXIT_INTERNAL);
    }
    // FR-191: `dossier --json` states its report on stdout at exit 3 and 4 too,
    // where it names the failed source or the quire failure. Only a response
    // that marks itself does this; another command's refusal prints nothing.
    if response.outcome.carries_payload() || is_failure_report(&response.payload) {
        let Some(rendered) = response
            .payload
            .get("rendered")
            .and_then(serde_json::Value::as_str)
        else {
            let _ = writeln!(
                std::io::stderr(),
                "quoin graph response carried no rendered report"
            );
            return std::process::ExitCode::from(EXIT_INTERNAL);
        };
        let stream = response
            .payload
            .get("renderedStream")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("stdout");
        // Oclif's `this.log()` is not called for an empty listing, so an empty
        // human catalog has no terminal bytes. `writeln!` would manufacture a
        // newline and turn "no modules" into a distinct command contract.
        if !rendered.is_empty() {
            let write = if stream == "stderr" {
                writeln!(std::io::stderr(), "{rendered}")
            } else {
                writeln!(std::io::stdout(), "{rendered}")
            };
            if write.is_err() {
                return std::process::ExitCode::from(EXIT_INTERNAL);
            }
        }
    }
    if !response.diagnostics.is_empty() {
        match canonical_json(&response.diagnostics) {
            Ok(diagnostics) => {
                let _ = writeln!(std::io::stderr(), "{diagnostics}");
            }
            Err(_) => return std::process::ExitCode::from(EXIT_INTERNAL),
        }
    }
    std::process::ExitCode::from(response.outcome.code())
}

#[cfg(test)]
mod tests;
