// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Rust adapters for retained evidence-store commands (quoin#373, Stage 8).

use std::io::Read as _;
use std::path::Path;

use clap::{Arg, ArgAction, ArgMatches, Command};
use ix_trace_rs::implements;
use quoin_core::protocol::Response;
use quoin_evidence::adapters::{
    AdapterSelection, CEDAR_ANALYSIS, FindingParser, is_canonical_semver, matches_declared_tool,
    osv_advisory_artifact, refuse_artifact, select_finding_adapter,
};
use quoin_evidence::types::InspectedTests;
use quoin_evidence::work_tree::last_written;
use quoin_evidence::{CLOCK_SKEW_MINUTES, is_ahead_of};
use time::OffsetDateTime;

use crate::core_runtime::{invoke, invoke_with_composed_proof_verifier};

pub(crate) use quoin_cli_support::evidence::{
    audit, canonical_timestamp, json_arg, repo_arg, request_signature, required,
};
mod coverage;
mod mcdc;
mod monitor;
mod monitor_rule;
mod normal_suite;
mod release_provenance;
mod test_result;

const DESCRIPTION: &str = "The artifact of record for verification (FR-030). quoin TRANSCRIBES; the\nconsumer's CI executes — nothing here runs a test. `monitor` runs fsl.\n\nLayout, under spec/evidence/:\n\n  suites.md        authored suite registry     (validated corpus document)\n  inspections.md   authored inspection acts    (validated corpus document)\n  bindings.json    obligation -> evidence\n  runs/<SUITE-N>/<timestamp>.json  one file = one run of one suite\n  coverage/<SUITE-N>/<timestamp>.json  line and branch coverage of one run\n  customer-artifacts/<artifact-id>.json  customer-supplied record or document\n  experiments/<recordId>.json      experiment records\n  operational/<recordId>.json       operational evidence\n\nSubcommands:\n  quoin evidence record     transcribe a suite run\n  quoin evidence coverage   show line and branch coverage records\n  quoin evidence mcdc       report MC/DC coverage per decision and requirement\n  quoin evidence monitor    run fsl monitor on numbered events and record the session\n  quoin evidence monitor-rule  write the monitor rule of a data-flow rule, or check it\n  quoin evidence record-lean-proofs  retain a signed Lean proof report\n  quoin evidence lean-proofs  show authenticated Lean proof evidence\n  quoin evidence trust      record a use-specific producer trust decision\n  quoin evidence record-experiment  publish an immutable experiment record\n  quoin evidence record-operational publish immutable operational evidence\n  quoin evidence record-customer-artifact  retain a record or document the customer supplied\n  quoin evidence suite-context  capture tool context and the expected test inventory\n  quoin evidence retain-suite  retain a suite run with its matrix for release reporting
  quoin evidence audit      read the store and report\n  quoin evidence request-signature  write the request to sign an inspection\n  quoin evidence gc         drop run records superseded by a newer one\n  quoin evidence export-test-result  export runs as an in-toto Test Result statement";

#[implements("FR-030-AC-17")]
fn validate_tool_identity(tool: &str) -> Result<(), String> {
    if ["afl++", "aflplusplus", "afl-fuzz"]
        .iter()
        .any(|alias| matches_declared_tool(tool, alias))
    {
        return Ok(());
    }
    let (name, version) = tool.rsplit_once(' ').ok_or_else(|| {
        "--tool must be a tool name followed by an exact semantic version".to_owned()
    })?;
    if name.trim().is_empty() || name.trim() != name || version.is_empty() {
        return Err("--tool must be a tool name followed by an exact semantic version".to_owned());
    }
    if !is_canonical_semver(version) {
        return Err(
            "--tool must use the canonical exact semantic version (without a v prefix)".to_owned(),
        );
    }
    Ok(())
}

/// The evidence commands whose inputs need no Quire-derived obligation set.
pub(crate) fn command() -> Command {
    Command::new("evidence")
        .about("Record and maintain verification evidence")
        .long_about(DESCRIPTION)
        .subcommand(
            Command::new("gc")
                .about("Drop superseded run and scan records, naming any unreadable record it keeps")
                .arg(repo_arg())
                .arg(
                    Arg::new("dry-run")
                        .long("dry-run")
                        .action(ArgAction::SetTrue),
                )
                .arg(json_arg()),
        )
        .subcommand(
            Command::new("trust")
                .about("Record a use-specific evidence-producer trust decision; a changed decision needs a new id and an id already holding a different decision is refused")
                .arg(Arg::new("decision").long("decision").required(true))
                .arg(repo_arg())
                .arg(json_arg()),
        )
        .subcommand(crate::lean_proofs::intake::record_command())
        .subcommand(crate::lean_proofs::intake::view_command())
        .subcommand(record_command(
            "record-experiment",
            "experiment-record-v1 JSON path",
        ))
        .subcommand(record_command(
            "record-operational",
            "operational-evidence-record-v1 JSON path",
        ))
        .subcommand(
            Command::new("record-customer-artifact")
                .about("Retain one record or document the customer supplied, as a description and a locator; the artifact itself is never read")
                .arg(
                    Arg::new("artifact")
                        .long("artifact")
                        .help("customer artifact JSON path, or - for stdin")
                        .required(true),
                )
                .arg(repo_arg())
                .arg(json_arg()),
        )
        .subcommand(
            Command::new("inspect-mocks")
                .about("Inspect test source and record explicit mock substitutions")
                .arg(Arg::new("suite").long("suite").required(true))
                .arg(repo_arg())
                .arg(Arg::new("timestamp").long("timestamp"))
                .arg(
                    Arg::new("dry-run")
                        .long("dry-run")
                        .action(ArgAction::SetTrue),
                )
                .arg(json_arg()),
        )
        .subcommand(
            Command::new("record")
                .about("Transcribe one suite run into the evidence store")
                .long_about("Transcribe one suite run into the evidence store.\n\nRecords one run of one suite, then binds every obligation that run discharged. This command runs no test and judges no result. The record states the Git object ids of the files that the run covered: what spec/evidence/footprints.yaml declares for the suite, the tests, and their requirements. Record the results before you change these files. --results takes normalized entries:\n\n{\"entries\": [{\"symbol\": \"tests::tc001\", \"outcome\": \"pass\", \"traceIds\": [\"FR-001-AC-1\"]}]}\n\nMutation reports (cargo-mutants, stryker, mutmut, gremlins): record each in a suite of its own with --measured-suite naming the suite of the tests it ran, one mutation suite for each test suite. `mutmut results --all true` states no total, so a text cut at the end of a line is accepted, and a survivor lost by it raises the score. Write the output to a file directly and compare its number of lines with the `total` of `mutmut export-cicd-stats`.\n\nCoverage reports (lcov, cobertura): kept under coverage/ as counts per file; they discharge nothing. An lcov tracefile cut between two files is accepted, because the format states no number of files. Lost line records of llvm-cov cannot be noticed, because llvm-cov counts a line once for each function that holds it. Record a coverage.py project with more than one source directory with `coverage lcov`. Record a Go workspace with `gcov2lcov`, or one report for each module.")
                .arg(Arg::new("suite").long("suite").required(true).help("Suite id from spec/evidence/suites.md."))
                .arg(Arg::new("tool").long("tool").required(true).help("Tool name followed by its exact semantic version."))
                .arg(Arg::new("kind").long("kind").help("Evidence kind this run produced (Unit, Property, Static, Manual, ...)."))
                .arg(Arg::new("lineage").long("lineage").help("JSON file naming profile-relevant evidence lineage."))
                .arg(Arg::new("discharges").long("discharges").help("Obligation ids this recording discharges, comma-separated, for finding-shaped, sbom, differential-report and fsl-monitor-session recordings."))
                .arg(Arg::new("adapter").long("adapter").help(adapter_help()))
                .arg(Arg::new("measured-suite").long("measured-suite").value_name("SUITE").help("Suite whose tests this mutation run measured. Records the mutation run in its own suite so its scores reach the mutation floor of the criteria bound to SUITE. Every entry must be a mutation score without a trace id; refused with --discharges and when SUITE is the run's own suite."))
                .arg(
                    Arg::new("run-kind")
                        .long("run-kind")
                        .value_parser(["analysis", "formal_rule"])
                        .help("The kind of run recorded."),
                )
                .arg(Arg::new("formal-rule-selection").long("formal-rule-selection").help("Selection written by formal-rules status --select-out."))
                .arg(Arg::new("policy").long("policy").help("licence-policy-v1 file; required by the licence-policy adapter and refused by every other."))
                .arg(Arg::new("results").long("results").required(true).help("Run results; - reads stdin. For osv-scanner, the engineering-assurance producer-execute result line."))
                .arg(Arg::new("log").long("log").help("Observation log paired with the fsl-monitor summary; refused by every other adapter. Record each part of a split log under its own suite. A clause that holds over a log without an access is recorded as skipped and exits 1. Supply both from one run: a summary of another log with the same line count is not detected, and the exit status is not seen."))
                .arg(Arg::new("capability-root").long("capability-root").value_name("DIR").help("capabilityRoot of the producer request, where the advisory-report artifact is read; required by the osv-scanner adapter and refused by every other."))
                .arg(Arg::new("imported").long("imported").action(ArgAction::SetTrue).help("The results come from another checkout, so the record says that their source is not known."))
                .arg(Arg::new("test-run").long("test-run").value_name("SUITE@TIMESTAMP").help("The recorded run of the tests that produced an MC/DC export; required by the llvm-cov-mcdc adapter and refused by every other."))
                .arg(Arg::new("lockfile").long("lockfile").value_name("FILE").help("The Cargo.lock that the scan read; with it the cargo-audit and cargo-deny adapters record which packages the scan covered. Refused by every other adapter."))
                .arg(repo_arg().help("Repository root."))
                .arg(Arg::new("module").long("module").help("Module directory supplying the traceability model."))
                .arg(Arg::new("timestamp").long("timestamp").help("ISO-8601 run time. Defaults to now."))
                .arg(json_arg().help("Emit the outcome as JSON.")),
        )
        .subcommand(
            Command::new("record-composed-proof")
                .about("Retain a QSL planner pair after its trusted producer admits it")
                .arg(Arg::new("input").long("input").required(true).help("JSON object with producerIdentity, sourceClaimId and pair; - reads stdin"))
                .arg(Arg::new("producer-verifier").long("producer-verifier").required(true).value_name("EXECUTABLE").help("Explicit trusted producer executable implementing --verify"))
                .arg(repo_arg())
                .arg(json_arg()),
        )
        .subcommand(
            Command::new("composed-proofs")
                .about("Inspect retained pairs, admission, freshness and obligation matches")
                .arg(repo_arg())
                .arg(Arg::new("module").long("module").action(ArgAction::Append).help("Module directory supplying the current obligation set"))
                .arg(Arg::new("producer-verifier").long("producer-verifier").value_name("EXECUTABLE").help("Trusted producer executable used to recheck admission; without it, admission is unavailable"))
                .arg(Arg::new("current-requests").long("current-requests").help("JSON array of complete requests with source_claim_id and request"))
                .arg(json_arg()),
        )
        .subcommand(coverage::command())
        .subcommand(mcdc::command())
        .subcommand(monitor::command())
        .subcommand(monitor_rule::command())
        .subcommand(normal_suite::context_command())
        .subcommand(normal_suite::retain_command())
        .subcommand(test_result::command())
        .subcommand(release_provenance::command())
        .subcommand(audit::command())
        .subcommand(request_signature::command())
}

/// The `--adapter` help, listing every name the adapter registry takes.
#[implements("FR-102-AC-8", "FR-278-AC-7", "FR-276-AC-6")]
fn adapter_help() -> String {
    format!(
        "Format reader for --results: {}. {CEDAR_ANALYSIS}: {} Defaults to the adapter claiming --tool, else the normalized shape. Security envelopes: pen-test-evidence-v1 requires schemaVersion, scope, tester, independent, startedAt, endedAt and findings; each finding requires findingId, vulnerabilityRef and retest. fuzzing-evidence-v1 requires schemaVersion, target, harness, durationSeconds, corpus, anomalyRefs and output; each anomalyRefs item requires artifact and anomalyRef. FR-278 documents the complete examples.",
        quoin_evidence::adapters::adapter_names().join(", "),
        quoin_evidence::adapters::ADAPTERS
            .iter()
            .find(|adapter| adapter.name == CEDAR_ANALYSIS)
            .map_or("", |adapter| adapter.summary)
    )
}

fn record_command(name: &'static str, help: &'static str) -> Command {
    Command::new(name)
        .about("Publish one evidence record")
        .arg(Arg::new("input").long("input").help(help).required(true))
        .arg(repo_arg())
        .arg(json_arg())
}

/// Execute a parsed evidence command.
pub(crate) fn run(matches: &ArgMatches) -> Result<Response, String> {
    let Some((name, arguments)) = matches.subcommand() else {
        return Ok(Response::ok(serde_json::json!({ "rendered": DESCRIPTION })));
    };
    match name {
        "gc" => gc(arguments),
        "record-lean-proofs" => crate::lean_proofs::intake::record(arguments),
        "lean-proofs" => crate::lean_proofs::intake::view(arguments),
        "trust" => trust(arguments),
        "record-experiment" => record(arguments, "evidence.record_experiment"),
        "record-operational" => record(arguments, "evidence.record_operational"),
        "record-customer-artifact" => record_customer_artifact(arguments),
        "record-composed-proof" => record_composed_proof(arguments),
        "composed-proofs" => composed_proofs(arguments),
        "inspect-mocks" => inspect_mocks(arguments),
        "record" => record_run(arguments),
        "coverage" => coverage::run(arguments),
        "mcdc" => mcdc::run(arguments),
        "monitor" => monitor::run(arguments),
        "monitor-rule" => monitor_rule::run(arguments),
        "suite-context" => normal_suite::context(arguments),
        "retain-suite" => normal_suite::retain_suite(arguments),
        "export-test-result" => test_result::run(arguments),
        "release-provenance" => release_provenance::run(arguments),
        "audit" => audit::run(arguments),
        "request-signature" => request_signature::run(arguments),
        _ => Err("an unknown evidence command reached dispatch".to_owned()),
    }
}

#[implements("FR-030-AC-28", "FR-277-AC-6", "FR-277-AC-7")]
#[implements("FR-030-AC-18", "FR-030-AC-49")]
fn record_run(arguments: &ArgMatches) -> Result<Response, String> {
    validate_tool_identity(&required(arguments, "tool")?)?;
    let repo = required(arguments, "repo")?;
    let modules = arguments
        .get_one::<String>("module")
        .map_or_else(Vec::new, |module| vec![module.clone()]);
    let coverage = invoke(
        "quire.coverage",
        &serde_json::json!({ "scope": repo, "modules": modules }),
    )?;
    if !coverage.outcome.carries_payload() {
        return Ok(coverage);
    }
    let results_written = results_written_at(&required(arguments, "results")?);
    let (results_name, results) = read_results(arguments)?;
    let log = arguments
        .get_one::<String>("log")
        .map(|path| {
            String::from_utf8(bounded_input(path, MAX_RECORD_RESULTS_BYTES)?)
                .map_err(|error| format!("observation log is not UTF-8: {error}"))
        })
        .transpose()?;
    let formal_rule_selection = read_formal_rule_selection(arguments)?;
    let policy = read_text(arguments, "policy")?;
    let lockfile = read_text(arguments, "lockfile")?;
    let artifact = read_producer_artifact(arguments, &results)?;
    let lineage = arguments
        .get_one::<String>("lineage")
        .map(|source| json_input(source))
        .transpose()?;
    let timestamp = arguments
        .get_one::<String>("timestamp")
        .cloned()
        .map_or_else(|| canonical_timestamp(OffsetDateTime::now_utc()), Ok)?;
    refuse_time_ahead(&timestamp, OffsetDateTime::now_utc())?;
    let discharges = arguments
        .get_one::<String>("discharges")
        .map_or_else(Vec::new, |value| {
            value
                .split(',')
                .map(str::trim)
                .filter(|id| !id.is_empty())
                .map(str::to_owned)
                .collect()
        });
    let mut response = invoke(
        "evidence.record",
        &serde_json::json!({
            "repo": repo, "suite": required(arguments, "suite")?, "tool": required(arguments, "tool")?,
            "kind": arguments.get_one::<String>("kind"), "lineage": lineage, "timestamp": timestamp, "adapter": arguments.get_one::<String>("adapter"), "results_name": results_name, "policy": policy, "artifact": artifact, "lockfile": lockfile, "results": results, "log": log, "discharges": discharges, "obligations": audit::list::<serde_json::Value>(&coverage.payload, "obligations")?,
            "results_written": results_written, "imported": arguments.get_flag("imported"),
            "run_kind": arguments.get_one::<String>("run-kind"), "formal_rule_selection": formal_rule_selection,
            "test_run": arguments.get_one::<String>("test-run"),
            "measured_suite": arguments.get_one::<String>("measured-suite"),
            "coverage_matrix": audit::list::<serde_json::Value>(&coverage.payload, "coverage_matrix")?, "nested_tests": audit::list::<serde_json::Value>(&coverage.payload, "nested_tests")?, "source_symbols": audit::list::<serde_json::Value>(&coverage.payload, "source_symbols")?, "unreadable_sources": audit::list::<serde_json::Value>(&coverage.payload, "unreadable_sources")?,
            "declared_ids": audit::list::<String>(&coverage.payload, "declared_ids")?,
        }),
    )
    .map_err(|error| {
        naming_policy(arguments.get_one::<String>("policy"), policy.as_deref(), error)
    })?;
    let source = audit::source_diagnostics(&coverage);
    response.diagnostics.extend(source);
    render(response, |payload| {
        if arguments.get_flag("json") {
            return serde_json::to_string_pretty(payload).map_err(|error| error.to_string());
        }
        recorded_answer(&required(arguments, "suite")?, payload)
    })
}

/// `error`, with the path of the policy file when it is the refusal of its YAML.
/// The record operation has the text of the policy and not its path.
#[implements("FR-291-AC-9")]
fn naming_policy(path: Option<&String>, policy: Option<&str>, error: String) -> String {
    match (path, policy.map(quoin_yaml::from_str)) {
        (Some(path), Some(Err(cause))) if error.ends_with(&cause.to_string()) => {
            format!("{path}: {error}")
        }
        _ => error,
    }
}

/// The human answer: where the record is, and what of the results is not in it
/// or stays open.
#[implements("FR-034-AC-30", "FR-034-AC-35", "FR-030-AC-75")]
fn recorded_answer(suite: &str, payload: &serde_json::Value) -> Result<String, String> {
    match payload.get("kind").and_then(serde_json::Value::as_str) {
        Some("coverage") => Ok(format!(
            "recorded coverage {suite} → {} ({} files)",
            payload
                .get("coverage_path")
                .and_then(serde_json::Value::as_str)
                .unwrap_or(""),
            payload
                .get("files")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(0)
        )),
        Some(kind @ ("scan" | "run")) => {
            let (what, path) = if kind == "scan" {
                ("recorded scan", "scan_path")
            } else {
                ("recorded", "run_path")
            };
            let recorded = format!(
                "{what} {suite} → {}",
                payload
                    .get(path)
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("")
            );
            let named = payload
                .get("unrepresented")
                .and_then(serde_json::Value::as_array)
                .into_iter()
                .flatten()
                .map(|item| {
                    let field = |name| item.get(name).and_then(serde_json::Value::as_str);
                    format!(
                        "  not transcribed — {} reported {}: {}",
                        field("symbol").unwrap_or(""),
                        field("state").unwrap_or(""),
                        field("reason").unwrap_or("")
                    )
                });
            let notes = payload
                .get("notes")
                .and_then(serde_json::Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(serde_json::Value::as_str)
                .map(|note| format!("  note — {note}"));
            Ok(std::iter::once(recorded)
                .chain(named)
                .chain(notes)
                .chain(declared_lines(payload))
                .chain(source_lines(payload.get("source")))
                .collect::<Vec<_>>()
                .join("\n"))
        }
        _ => Err("evidence.record returned an unknown payload kind".to_owned()),
    }
}

/// The trace ids that the specification declares and that bind no criterion, one line
/// each.
#[implements("FR-030-AC-75")]
fn declared_lines(payload: &serde_json::Value) -> impl Iterator<Item = String> {
    let ids = payload
        .get("declared")
        .and_then(serde_json::Value::as_array);
    ids.into_iter()
        .flatten()
        .filter_map(serde_json::Value::as_str)
        .map(|id| format!("  declared, binds no criterion: {id}"))
}

/// When the results at `path` were written, if a file holds them. It is asked before
/// the content is read, so a file replaced meanwhile looks older.
fn results_written_at(path: &str) -> Option<u64> {
    std::fs::metadata(path)
        .ok()
        .filter(|metadata| path != "-" && metadata.is_file())
        .and_then(|metadata| last_written(&metadata))
}

/// The text of the results input, and the name it is refused by.
fn read_results(arguments: &ArgMatches) -> Result<(String, String), String> {
    let path = required(arguments, "results")?;
    let bytes = bounded_input(&path, MAX_RECORD_RESULTS_BYTES)?;
    let name = if path == "-" {
        "stdin".to_owned()
    } else {
        path
    };
    let text = String::from_utf8(bytes).map_err(|error| not_utf8(&name, &error))?;
    Ok((name, text))
}

/// Where a results file stops being UTF-8, so the reader can find the byte.
#[implements("FR-033-AC-19")]
fn not_utf8(name: &str, error: &std::string::FromUtf8Error) -> String {
    let valid = error.utf8_error().valid_up_to();
    let before = error.as_bytes().get(..valid).unwrap_or_default();
    let line = before.split(|byte| *byte == b'\n').count();
    let column = before
        .rsplit(|byte| *byte == b'\n')
        .next()
        .map_or(0, <[u8]>::len)
        .saturating_add(1);
    format!(
        "results file {name} is not UTF-8 at line {line}, column {column} (byte {valid}); \
         nothing was recorded"
    )
}

/// What a run could not say about its source, one line each.
#[implements("FR-296-AC-15")]
fn source_lines(source: Option<&serde_json::Value>) -> Vec<String> {
    let member = |name: &str| source.and_then(|source| source.get(name));
    let whole = member("reason").and_then(serde_json::Value::as_str);
    let whole = whole.map(|reason| format!("  source not known: {reason}"));
    let paths = member("unstated").and_then(serde_json::Value::as_object);
    let paths = paths.into_iter().flatten().map(|(path, reason)| {
        let reason = reason.as_str().unwrap_or("");
        format!("  source not stated: {path} ({reason})")
    });
    let tests = member("unstatedTests").and_then(serde_json::Value::as_object);
    let tests = tests.into_iter().flatten().map(|(test, reason)| {
        let reason = reason.as_str().unwrap_or("");
        format!("  source not stated: test {test} ({reason})")
    });
    whole.into_iter().chain(paths).chain(tests).collect()
}

fn read_formal_rule_selection(arguments: &ArgMatches) -> Result<Option<serde_json::Value>, String> {
    arguments
        .get_one::<String>("formal-rule-selection")
        .map(|path| {
            let bytes = bounded_input(path, MAX_RECORD_RESULTS_BYTES)?;
            serde_json::from_slice(&bytes)
                .map_err(|error| format!("formal-rule-selection is not JSON: {error}"))
        })
        .transpose()
}

/// The text of the file that the option `name` gives.
fn read_text(arguments: &ArgMatches, name: &str) -> Result<Option<String>, String> {
    arguments
        .get_one::<String>(name)
        .map(|path| {
            String::from_utf8(bounded_input(path, MAX_RECORD_RESULTS_BYTES)?)
                .map_err(|error| format!("{name} is not UTF-8: {error}"))
        })
        .transpose()
}

/// The report a producer result names, read under `--capability-root`.
#[implements("FR-149-AC-15")]
fn read_producer_artifact(arguments: &ArgMatches, results: &str) -> Result<Option<String>, String> {
    let Some(root) = arguments.get_one::<String>("capability-root") else {
        return Ok(None);
    };
    let tool = required(arguments, "tool")?;
    let adapter = select_finding_adapter(AdapterSelection {
        adapter: arguments.get_one::<String>("adapter").map(String::as_str),
        tool: Some(&tool),
    });
    if !adapter.is_some_and(|adapter| matches!(adapter.parse, FindingParser::ProducerResult(_))) {
        return Err(
            refuse_artifact(adapter.map_or("evidence record", |adapter| adapter.name)).to_string(),
        );
    }
    let artifact = osv_advisory_artifact(results).map_err(|error| error.to_string())?;
    let path = Path::new(root).join(&artifact.path);
    let path = path
        .to_str()
        .ok_or_else(|| "the report artifact path is not UTF-8".to_owned())?;
    String::from_utf8(bounded_input(path, MAX_RECORD_RESULTS_BYTES)?)
        .map(Some)
        .map_err(|error| format!("{path} is not UTF-8: {error}"))
}

#[implements("FR-030-AC-28")]
fn inspect_mocks(arguments: &ArgMatches) -> Result<Response, String> {
    let timestamp = arguments
        .get_one::<String>("timestamp")
        .cloned()
        .map_or_else(|| canonical_timestamp(OffsetDateTime::now_utc()), Ok)?;
    let suite = required(arguments, "suite")?;
    let dry_run = arguments.get_flag("dry-run");
    let response = invoke(
        "evidence.inspect_mocks",
        &serde_json::json!({
            "repo": required(arguments, "repo")?, "suite": suite,
            "tool": concat!("quoin mock-inspection ", env!("CARGO_PKG_VERSION")),
            "timestamp": timestamp, "dry_run": dry_run,
        }),
    )?;
    render(response, |payload| {
        let path = payload
            .get("path")
            .cloned()
            .unwrap_or(serde_json::Value::Null);
        let injections = payload
            .get("injections")
            .cloned()
            .ok_or_else(|| "evidence.inspect_mocks did not return injections".to_owned())?;
        let tests = payload
            .get("tests")
            .cloned()
            .ok_or_else(|| "evidence.inspect_mocks did not return tests".to_owned())?;
        if arguments.get_flag("json") {
            return serde_json::to_string_pretty(
                &serde_json::json!({ "path": path, "injections": injections, "tests": tests }),
            )
            .map_err(|error| error.to_string());
        }
        let tests: InspectedTests = serde_json::from_value(tests)
            .map_err(|error| format!("evidence.inspect_mocks tests are malformed: {error}"))?;
        let count = injections.as_array().map_or(0, Vec::len);
        Ok(format!(
            "{} {suite}{}\n  injections: {count}\n{}",
            if dry_run {
                "inspected"
            } else {
                "recorded mock inspection"
            },
            path.as_str().map_or_else(
                || " (dry run; wrote nothing)".to_owned(),
                |path| format!(" -> {path}")
            ),
            inspected_lines(&tests)
        ))
    })
}

/// The tests an inspection answers for, as text.
#[implements("FR-032-AC-38")]
fn inspected_lines(tests: &InspectedTests) -> String {
    const MAX_LISTED: usize = 20;
    if tests.run.is_none() {
        return "  NOT INSPECTED: the suite has no readable run, so no test was compared. Record \
                the run first, then run this command again."
            .to_owned();
    }
    let missed = tests.not_inspected.len();
    let total = tests.inspected.len() + missed;
    if total == 0 {
        return "  tests inspected: none; the newest run holds no result of a test function"
            .to_owned();
    }
    let mut lines = vec![format!(
        "  tests inspected: {} of {total}",
        tests.inspected.len()
    )];
    if missed > 0 {
        lines.push(format!(
            "  NOT INSPECTED: {missed} test(s). The audit reports their mocked-confirmation check \
             as not evaluated."
        ));
        let listed = tests.not_inspected.iter().take(MAX_LISTED);
        lines.extend(listed.map(|test| format!("  - {test}")));
        if missed > MAX_LISTED {
            lines.push(format!(
                "  - and {} more; --json lists all",
                missed - MAX_LISTED
            ));
        }
    }
    lines.join("\n")
}

fn gc(arguments: &ArgMatches) -> Result<Response, String> {
    let dry_run = arguments.get_flag("dry-run");
    let response = invoke(
        "evidence.gc",
        &serde_json::json!({ "repo": required(arguments, "repo")?, "dry_run": dry_run }),
    )?;
    render(response, |payload| {
        let deleted = payload
            .get("deleted")
            .and_then(serde_json::Value::as_array)
            .ok_or_else(|| "evidence.gc did not return deleted".to_owned())?;
        let skipped = payload
            .get("skipped")
            .and_then(serde_json::Value::as_array)
            .ok_or_else(|| "evidence.gc did not return skipped".to_owned())?;
        if arguments.get_flag("json") {
            return serde_json::to_string_pretty(
                &serde_json::json!({ "deleted": deleted, "skipped": skipped, "dryRun": dry_run }),
            )
            .map_err(|error| error.to_string());
        }
        let mut lines: Vec<String> = deleted
            .iter()
            .filter_map(serde_json::Value::as_str)
            .map(|path| {
                format!(
                    "{} {path}",
                    if dry_run { "would delete" } else { "deleted" }
                )
            })
            .collect();
        lines.extend(
            skipped
                .iter()
                .filter_map(serde_json::Value::as_str)
                .map(|path| format!("kept unreadable {path}")),
        );
        if lines.is_empty() {
            return Ok("nothing to collect".to_owned());
        }
        Ok(lines.join("\n"))
    })
}

fn trust(arguments: &ArgMatches) -> Result<Response, String> {
    let decision = json_input(&required(arguments, "decision")?)?;
    let response = invoke(
        "evidence.trust_decision",
        &serde_json::json!({ "repo": required(arguments, "repo")?, "decision": decision }),
    )?;
    render(response, |payload| {
        if arguments.get_flag("json") {
            return serde_json::to_string_pretty(payload).map_err(|error| error.to_string());
        }
        let path = payload
            .get("path")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| "evidence.trust_decision did not return path".to_owned())?;
        let assessment = payload
            .get("assessment")
            .and_then(serde_json::Value::as_object)
            .ok_or_else(|| "evidence.trust_decision did not return assessment".to_owned())?;
        let id = assessment
            .get("id")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        let use_id = assessment
            .get("useId")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        let status = assessment
            .get("status")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        Ok(format!("{id} ({use_id}): {status}\n  {path}"))
    })
}

#[implements("FR-048-AC-7")]
fn record(arguments: &ArgMatches, operation: &str) -> Result<Response, String> {
    let document = json_input(&required(arguments, "input")?)?;
    let response = invoke(
        operation,
        &serde_json::json!({ "repo": required(arguments, "repo")?, "document": document }),
    )?;
    render(response, |payload| {
        if arguments.get_flag("json") {
            return serde_json::to_string_pretty(payload).map_err(|error| error.to_string());
        }
        let record = payload
            .get("record")
            .and_then(serde_json::Value::as_object)
            .ok_or_else(|| format!("{operation} did not return record"))?;
        let id = record
            .get("recordId")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        let path = payload
            .get("path")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        let state = if payload
            .get("created")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false)
        {
            "created"
        } else {
            "exists"
        };
        Ok(format!("{id} {state} {path}"))
    })
}

fn record_customer_artifact(arguments: &ArgMatches) -> Result<Response, String> {
    let operation = "evidence.record_customer_artifact";
    let source = required(arguments, "artifact")?;
    let bytes = bounded_input(&source, MAX_CUSTOMER_ARTIFACT_INPUT_BYTES)?;
    let document: serde_json::Value =
        serde_json::from_slice(&bytes).map_err(|error| format!("input is not JSON: {error}"))?;
    let response = invoke(
        operation,
        &serde_json::json!({ "repo": required(arguments, "repo")?, "document": document }),
    )?;
    render(response, |payload| {
        if arguments.get_flag("json") {
            return serde_json::to_string_pretty(payload).map_err(|error| error.to_string());
        }
        let text = |value: Option<&serde_json::Value>| {
            value
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
                .to_owned()
        };
        let id = text(payload.pointer("/record/artifactId"));
        let state = if payload
            .get("created")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false)
        {
            "created"
        } else {
            "exists"
        };
        Ok(format!("{id} {state} {}", text(payload.get("path"))))
    })
}

#[implements("FR-030-AC-82", "FR-030-AC-83", "FR-030-AC-85")]
fn record_composed_proof(arguments: &ArgMatches) -> Result<Response, String> {
    let input_path = required(arguments, "input")?;
    let input_bytes = bounded_input(
        &input_path,
        quoin_core::ops::evidence::MAX_COMPOSED_PROOF_BYTES as u64,
    )?;
    let input: serde_json::Value = serde_json::from_slice(&input_bytes)
        .map_err(|error| format!("input is not JSON: {error}"))?;
    let executable = required(arguments, "producer-verifier")?;
    let repo = required(arguments, "repo")?;
    let response = invoke_with_composed_proof_verifier(
        "evidence.record_composed_proof",
        &serde_json::json!({
            "repo": repo,
            "producer_identity": input.get("producerIdentity"),
            "source_claim_id": input.get("sourceClaimId"),
            "pair": input.get("pair"),
            "record_id": input.get("recordId"),
        }),
        Path::new(&executable),
    )?;
    render(response, |payload| {
        if arguments.get_flag("json") {
            return serde_json::to_string_pretty(payload).map_err(|error| error.to_string());
        }
        let record = payload.get("record").ok_or("record payload is missing")?;
        let id = record
            .get("recordId")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("unknown");
        let state = if payload
            .get("created")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false)
        {
            "created"
        } else {
            "exists"
        };
        Ok(format!(
            "{id} {state} {}",
            payload.get("path").unwrap_or(&serde_json::Value::Null)
        ))
    })
}

#[implements("FR-040-AC-22", "FR-040-AC-23", "FR-040-AC-24", "FR-040-AC-25")]
fn composed_proofs(arguments: &ArgMatches) -> Result<Response, String> {
    let repo = required(arguments, "repo")?;
    let modules = arguments
        .get_many::<String>("module")
        .map_or_else(Vec::new, |values| values.cloned().collect::<Vec<_>>());
    let coverage = invoke(
        "quire.coverage",
        &serde_json::json!({ "scope": repo, "modules": modules }),
    )?;
    if !coverage.outcome.carries_payload() {
        return Ok(coverage);
    }
    let obligations = audit::list::<serde_json::Value>(&coverage.payload, "obligations")?
        .iter()
        .filter_map(|obligation| obligation.get("id").and_then(serde_json::Value::as_str))
        .map(str::to_owned)
        .collect::<Vec<_>>();
    let current_requests = arguments
        .get_one::<String>("current-requests")
        .map(|path| json_input(path))
        .transpose()?
        .map(|value| {
            serde_json::from_value::<Vec<quoin_core::ops::evidence::CurrentPlannerRequest>>(value)
                .map_err(|error| format!("current-requests is malformed: {error}"))
        })
        .transpose()?
        .unwrap_or_default();
    let request = serde_json::json!({
        "repo": repo,
        "obligation_ids": obligations,
        "current_requests": current_requests,
    });
    let response = if let Some(executable) = arguments.get_one::<String>("producer-verifier") {
        invoke_with_composed_proof_verifier(
            "evidence.composed_proofs",
            &request,
            Path::new(executable),
        )?
    } else {
        invoke("evidence.composed_proofs", &request)?
    };
    render(response, |payload| {
        render_composed_proofs_payload(payload, arguments.get_flag("json"))
    })
}

#[implements("FR-040-AC-25", "FR-040-AC-27")]
fn render_composed_proofs_payload(
    payload: &serde_json::Value,
    json_output: bool,
) -> Result<String, String> {
    if json_output {
        return serde_json::to_string_pretty(payload).map_err(|error| error.to_string());
    }
    let mut lines = Vec::new();
    let records = audit::list::<serde_json::Value>(payload, "records")?;
    for row in records {
        let record = row.get("record").ok_or("view row has no record")?;
        let text = |name| {
            record
                .get(name)
                .and_then(serde_json::Value::as_str)
                .unwrap_or("unknown")
        };
        let id = text("recordId");
        let source_claim = text("sourceClaimId");
        let producer = text("producerIdentity");
        let admission = row
            .get("admission")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("unavailable");
        let currentness = row
            .get("currentness")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("unavailable");
        let obligation_match = row
            .get("obligationMatch")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("ambiguous");
        lines.push(format!(
            "{id}: producer={producer} source={source_claim} admission={admission} currentness={currentness} obligation={obligation_match}"
        ));
        if let Some(detail) = row
            .get("admissionDetail")
            .and_then(serde_json::Value::as_str)
        {
            lines.push(format!("  admission detail: {detail}"));
        }
        if let Some(discharges) = row.get("discharges").and_then(serde_json::Value::as_array) {
            for discharge in discharges {
                let slot = discharge
                    .get("slot")
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or_default();
                let guarantee = discharge
                    .get("guaranteeIndex")
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or_default();
                let request_index = discharge
                    .get("producerRequestIndex")
                    .and_then(serde_json::Value::as_u64)
                    .map_or_else(|| "unknown".to_owned(), |value| value.to_string());
                let slot_role = discharge
                    .pointer("/slotRecord/role")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("unknown");
                let subject = discharge
                    .pointer("/subject/identity")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("not supplied");
                let outcome = discharge
                    .get("outcome")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("not supplied");
                let certification = discharge
                    .get("certification")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("not supplied");
                let producer_identity = discharge
                    .get("producerClaimIdentity")
                    .map(serde_json::to_string)
                    .transpose()
                    .map_err(|error| error.to_string())?
                    .unwrap_or_else(|| "not supplied".to_owned());
                lines.push(format!("  discharge slot {slot} ({slot_role}) -> guarantee {guarantee}, producer request {request_index}"));
                lines.push(format!("    subject: {subject}"));
                lines.push(format!(
                    "    producer claim identity/conclusion: {producer_identity}"
                ));
                lines.push(format!(
                    "    outcome: {outcome}; certification: {certification}"
                ));
                for field in ["externalAssumptions", "fairness", "extent", "slotResult"] {
                    if let Some(value) = discharge.get(field) {
                        let rendered =
                            serde_json::to_string(value).map_err(|error| error.to_string())?;
                        lines.push(format!("    {field}: {rendered}"));
                    }
                }
            }
        }
        let pair = record.get("pair").ok_or("record pair is missing")?;
        let rendered_pair =
            serde_json::to_string_pretty(pair).map_err(|error| error.to_string())?;
        lines.push(format!(
            "  original pair:\n{}",
            rendered_pair
                .lines()
                .map(|line| format!("    {line}"))
                .collect::<Vec<_>>()
                .join("\n")
        ));
    }
    let unreadable = audit::list::<String>(payload, "unreadable")?;
    if unreadable.is_empty() {
        lines.push("unreadable records: none".to_owned());
    } else {
        for path in unreadable {
            lines.push(format!("unreadable record: {path}"));
        }
    }
    if lines.is_empty() {
        lines.push("no composed-proof records".to_owned());
    }
    Ok(lines.join("\n"))
}

fn json_input(source: &str) -> Result<serde_json::Value, String> {
    serde_json::from_slice(&input(source)?).map_err(|error| format!("input is not JSON: {error}"))
}
/// The largest `--artifact` document `evidence record-customer-artifact` reads: the
/// core's own bound on the whole request.
const MAX_CUSTOMER_ARTIFACT_INPUT_BYTES: u64 =
    quoin_core::ops::evidence::MAX_CUSTOMER_ARTIFACT_BYTES as u64;

/// The largest `--results` document `evidence record` reads, in bytes: the
/// core's own bound on the whole request, since the results are the bulk of it.
const MAX_RECORD_RESULTS_BYTES: u64 = quoin_core::ops::evidence::MAX_RECORD_BYTES as u64;

/// Read `source` (a path, or `-` for stdin) up to `limit` bytes, refusing a
/// longer document without reading the rest of it.
fn bounded_input(source: &str, limit: u64) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    let read = if source == "-" {
        std::io::stdin().take(limit + 1).read_to_end(&mut bytes)
    } else {
        std::fs::File::open(source)
            .map_err(|error| format!("cannot read {source}: {error}"))?
            .take(limit + 1)
            .read_to_end(&mut bytes)
    };
    read.map_err(|error| format!("cannot read {source}: {error}"))?;
    if bytes.len() as u64 > limit {
        return Err(format!("{source} is larger than {limit} bytes"));
    }
    Ok(bytes)
}
fn input(source: &str) -> Result<Vec<u8>, String> {
    if source != "-" {
        return std::fs::read(source).map_err(|error| format!("cannot read {source}: {error}"));
    }
    let mut bytes = Vec::new();
    std::io::stdin()
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    Ok(bytes)
}
fn render(
    response: Response,
    text: impl FnOnce(&serde_json::Value) -> Result<String, String>,
) -> Result<Response, String> {
    if !response.outcome.carries_payload() {
        return Ok(response);
    }
    // The warning rides beside the rendering: `emit` writes it to stderr.
    let mut payload = serde_json::json!({ "rendered": text(&response.payload)? });
    // Lines about the results file come first; they change no exit status.
    let warnings: Vec<&str> = response
        .payload
        .get("report_warnings")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .chain(response.payload.get("warning"))
        .filter_map(serde_json::Value::as_str)
        .collect();
    if let (false, Some(fields)) = (warnings.is_empty(), payload.as_object_mut()) {
        fields.insert("warning".to_owned(), warnings.join("\n").into());
    }
    Ok(Response {
        payload,
        diagnostics: response.diagnostics,
        outcome: response.outcome,
    })
}

/// A run dated ahead of the clock would stay the newest of its suite and hide
/// every failure recorded after it. A text that is no time is left to the store,
/// which refuses it.
#[implements("FR-030-AC-78")]
fn refuse_time_ahead(timestamp: &str, now: OffsetDateTime) -> Result<(), String> {
    if is_ahead_of(timestamp, now) {
        return Err(format!(
            "--timestamp {timestamp} is more than {CLOCK_SKEW_MINUTES} minutes ahead of this machine's clock; \
             correct the clock or the timestamp"
        ));
    }
    Ok(())
}

#[cfg(test)]
#[allow(
    clippy::expect_used,
    clippy::unwrap_used,
    reason = "test fixtures may panic"
)]
mod tests {
    use super::{
        DESCRIPTION, canonical_timestamp, command, refuse_time_ahead,
        render_composed_proofs_payload, run,
    };
    use ix_trace_rs::trace;
    use time::OffsetDateTime;

    #[test]
    #[ix_trace_rs::trace("FR-030-AC-78")]
    fn a_time_is_refused_only_past_five_minutes_ahead() {
        let now = OffsetDateTime::from_unix_timestamp(1_800_000_000).expect("fixed time");
        let at = |seconds: i64| {
            let time = now + time::Duration::seconds(seconds);
            refuse_time_ahead(&canonical_timestamp(time).expect("timestamp formats"), now)
        };
        assert_eq!(at(300), Ok(()));
        assert_eq!(at(-400_000_000), Ok(()));
        assert!(at(301).is_err_and(|error| error.contains("ahead of")));
    }

    #[trace("FR-030", "FR-062", "FR-102")]
    #[test]
    fn tc_373_evidence_without_a_subcommand_keeps_the_retained_description() {
        let matches = command()
            .try_get_matches_from(["evidence"])
            .expect("the retained parent command parses");
        let response = run(&matches).expect("the parent description renders");
        assert_eq!(
            response
                .payload
                .get("rendered")
                .and_then(serde_json::Value::as_str),
            Some(DESCRIPTION)
        );
    }

    #[trace("FR-030", "FR-030-AC-36")]
    #[test]
    fn tc_373_evidence_store_command_grammar_is_retained() {
        assert!(
            command()
                .try_get_matches_from(["evidence", "gc", "--dry-run"])
                .is_ok()
        );
        assert!(
            command()
                .try_get_matches_from(["evidence", "trust"])
                .is_err()
        );
        assert!(
            command()
                .try_get_matches_from(["evidence", "record-experiment", "--input", "record.json"])
                .is_ok()
        );
        let artifact = command()
            .try_get_matches_from([
                "evidence",
                "record-customer-artifact",
                "--repo",
                "r",
                "--artifact",
                "-",
            ])
            .unwrap();
        assert_eq!(
            artifact
                .subcommand_matches("record-customer-artifact")
                .and_then(|m| m.get_one::<String>("artifact"))
                .map(String::as_str),
            Some("-")
        );
        assert!(
            command()
                .try_get_matches_from(["evidence", "record-customer-artifact"])
                .is_err(),
            "--artifact is required"
        );
        assert!(
            command()
                .try_get_matches_from([
                    "evidence", "audit", "--module", "first", "--module", "second", "--strict",
                ])
                .is_ok()
        );
    }

    #[trace("FR-030-AC-83")]
    #[test]
    fn composed_proof_intake_requires_a_trusted_verifier_and_inspection_can_report_unavailable() {
        assert!(
            command()
                .try_get_matches_from([
                    "evidence",
                    "record-composed-proof",
                    "--input",
                    "pair.json",
                    "--repo",
                    "repo",
                ])
                .is_err()
        );
        assert!(
            command()
                .try_get_matches_from([
                    "evidence",
                    "record-composed-proof",
                    "--input",
                    "pair.json",
                    "--producer-verifier",
                    "trusted-producer",
                    "--repo",
                    "repo",
                ])
                .is_ok()
        );
        assert!(
            command()
                .try_get_matches_from(["evidence", "composed-proofs", "--repo", "repo"])
                .is_ok()
        );
    }

    #[trace("FR-040-AC-23", "FR-040-AC-25", "FR-040-AC-27")]
    #[test]
    fn composed_proof_human_and_json_views_keep_staleness_out_of_the_original_result() {
        let payload = serde_json::json!({
            "records": [{
                "record": {
                    "recordId":"123e4567-e89b-12d3-a456-426614174000",
                    "producerIdentity":"reference-producer",
                    "sourceClaimId":"FR-030-AC-82",
                    "pair": {
                        "format":"quire.planner-result/v1",
                        "request":{"format":"filament.planner-settlement/v1"},
                        "result":{"format":"filament.planner-result/v1","value":"inconclusive","cause":{"type":"undecided-successor"}}
                    }
                },
                "admission":"verified",
                "currentness":"stale",
                "obligationMatch":"matched",
                "admissionDetail":null,
                "discharges":[{
                    "slot":3,
                    "slotRecord":{"role":"premise"},
                    "guaranteeIndex":1,
                    "producerRequestIndex":7,
                    "producerClaimIdentity":{"package":"producer@1","path":["claim"]},
                    "subject":{"identity":"Producer using Orders"},
                    "conclusion":{"node":{"package":"producer@1","path":["claim"]}},
                    "externalAssumptions":[{"assumption":"external premise"}],
                    "fairness":[{"kind":"weak","operation":"send"}],
                    "outcome":"proved",
                    "certification":"certified",
                    "extent":{"classification":"unbounded"},
                    "slotResult":{"slot":3,"value":"proved"}
                }],
                "unreadable":[]
            }]
        });
        let human = render_composed_proofs_payload(&payload, false).expect("human view renders");
        assert!(human.contains("currentness=stale"));
        assert!(human.contains("outcome: proved"));
        assert!(human.contains("unreadable records: none"));
        assert!(human.contains("externalAssumptions"));
        assert!(human.contains("fairness"));
        assert!(human.contains("\"value\": \"inconclusive\""));
        assert!(human.contains("\"classification\": \"unbounded\""));
        assert!(human.contains("original pair:"));
        assert!(!human.contains("refuted"));

        let structured =
            render_composed_proofs_payload(&payload, true).expect("structured JSON view renders");
        let value: serde_json::Value =
            serde_json::from_str(&structured).expect("JSON view is parseable");
        assert_eq!(value, payload);
        assert_eq!(value["records"][0]["currentness"], "stale");
        assert_eq!(
            value["records"][0]["record"]["pair"]["result"]["value"],
            "inconclusive"
        );
    }

    #[trace("FR-030-AC-28")]
    #[test]
    fn generated_evidence_timestamps_are_exact_milliseconds() {
        let now = OffsetDateTime::from_unix_timestamp_nanos(1_123_456_789)
            .expect("fixed timestamp is in range");
        assert_eq!(
            canonical_timestamp(now).expect("timestamp formats"),
            "1970-01-01T00:00:01.123Z"
        );
    }
}
