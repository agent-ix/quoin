// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Rust adapters for `quoin change-assurance` (quoin#373, Stage 8).
//!
//! The core runtime owns strict document parsing, evidence storage, and
//! schema assets. This module owns only the retained command
//! grammar and presentation.

use std::fmt::Write as _;
use std::io::{Read as _, Write as _};

use clap::{Arg, ArgAction, ArgMatches, Command};
use ix_trace_rs::implements;
use quoin_core::ops::change_assurance::{MAX_EXPORT_BYTES, MAX_EXTERNAL_BASELINE_BYTES};
use quoin_core::protocol::Response;

use crate::core_runtime::invoke;

mod render;
use render::receipt_text;

const DESCRIPTION: &str = "Producer-facing surface over the FR-063 record, FR-064 proof attestation,\nretained-output intake, and FR-065 verification receipt contracts (FR-068).\n\nThese commands transcribe and verify what a producer supplies. None of them\nruns the command an attestation describes, invokes Git, or performs a network\nrequest. The only process any of them starts is the quoin-core engine that\ndecides the FR-063..FR-065 contracts (FR-096). Records are addressed by record id and revision and\nattestations by attestation id; recorded actor labels are attribution only, and\nnothing here establishes authorization or non-repudiation, and no output is a\ncertification.\n\nSubcommands:\n  quoin change-assurance write-record\n  quoin change-assurance prepare-attestation\n  quoin change-assurance intake\n  quoin change-assurance receipt\n  quoin change-assurance verify-receipt\n  quoin change-assurance schema\n  quoin change-assurance record-digest\n  quoin change-assurance recover\n  quoin change-assurance import-baseline\n\nExit status: 0 for a valid receipt, 1 for an invalid or incomplete one, and 2\nfor a usage, parse, or integrity error.";

/// The change-assurance command grammar.
pub(crate) fn command() -> Command {
    Command::new("change-assurance")
        .about("Form, retain, and verify explicit change-assurance evidence")
        .subcommand(
            Command::new("recover")
                .about("Remove interrupted intake staging directories")
                .arg(repo_arg())
                .arg(json_arg()),
        )
        .subcommand(import_baseline_command())
        .subcommand(
            Command::new("record-digest")
                .about("Report the record digest of a stored record revision")
                .arg(
                    Arg::new("record")
                        .long("record")
                        .required(true)
                        .value_name("RECORD_ID"),
                )
                .arg(
                    Arg::new("revision")
                        .long("revision")
                        .required(true)
                        .value_parser(clap::value_parser!(u64)),
                )
                .arg(repo_arg())
                .arg(json_arg()),
        )
        .subcommand(
            Command::new("schema")
                .about("Emit a packaged change-assurance JSON Schema asset")
                .arg(Arg::new("name").long("name").value_name("NAME"))
                .arg(json_arg()),
        )
        .subcommand(
            Command::new("write-record")
                .about("Write an explicit change-assurance record and retain it")
                .arg(Arg::new("input").long("input").required(true))
                .arg(repo_arg())
                .arg(json_arg()),
        )
        .subcommand(
            Command::new("prepare-attestation")
                .about("Prepare a proof attestation over an existing result file")
                .arg(Arg::new("input").long("input").required(true))
                .arg(Arg::new("output").long("output").required(true))
                .arg(Arg::new("media-type").long("media-type").required(true))
                .arg(json_arg()),
        )
        .subcommand(
            Command::new("intake")
                .about("Retain an exact attestation and its result bytes")
                .arg(Arg::new("attestation").long("attestation").required(true))
                .arg(Arg::new("output").long("output").required(true))
                .arg(repo_arg())
                .arg(json_arg()),
        )
        .subcommand(
            receipt_inputs_args(
                Command::new("verify-receipt")
                    .about(
                        "Re-derive a receipt from its retained inputs and compare it byte for byte",
                    )
                    .arg(Arg::new("input").long("input").required(true)),
            )
            .arg(json_arg()),
        )
        .subcommand(
            receipt_inputs_args(
                Command::new("receipt")
                    .about("Verify a candidate from retained inputs and emit its receipt"),
            )
            .arg(json_arg()),
        )
}

fn import_baseline_command() -> Command {
    let file = |name: &'static str, help: &'static str| {
        Arg::new(name)
            .long(name)
            .required(true)
            .value_name("FILE")
            .help(help)
    };
    Command::new("import-baseline")
        .about("Form an external baseline from an outside system's CSV or JSON export")
        .arg(file("mapping", "Which export columns hold which members"))
        .arg(file("export", "The export; leave secret values out of it"))
        .arg(
            Arg::new("revision")
                .long("revision")
                .required(true)
                .value_parser(clap::value_parser!(u64))
                .help("Revision of the baseline"),
        )
        .arg(
            Arg::new("captured-at")
                .long("captured-at")
                .required(true)
                .value_name("TIME")
                .help("When the export was taken, such as 2026-03-01T10:00:00Z"),
        )
        .arg(
            Arg::new("fresh-until")
                .long("fresh-until")
                .value_name("TIME")
                .help("When the export stops counting as fresh; without it the source is partial"),
        )
        .arg(
            Arg::new("completeness")
                .long("completeness")
                .value_parser(["complete", "partial"])
                .help("Whether the export holds the whole scope; without it the source is partial"),
        )
        .arg(file("out", "The manifest file to write"))
        .arg(json_arg())
}

/// The retained inputs a receipt is derived from, shared by `receipt` and
/// `verify-receipt`.
fn receipt_inputs_args(command: Command) -> Command {
    command
        .arg(
            Arg::new("record")
                .long("record")
                .required(true)
                .value_name("RECORD_ID"),
        )
        .arg(
            Arg::new("revision")
                .long("revision")
                .required(true)
                .value_parser(clap::value_parser!(u64)),
        )
        .arg(
            Arg::new("candidate-revision")
                .long("candidate-revision")
                .required(true),
        )
        .arg(
            Arg::new("select")
                .long("select")
                .action(ArgAction::Append)
                .value_name("PROOF_ID=ATTESTATION_ID"),
        )
        .arg(Arg::new("decisions").long("decisions").required(true))
        .arg(Arg::new("audits").long("audits"))
        .arg(
            Arg::new("prior-external-baseline")
                .long("prior-external-baseline")
                .value_name("FILE")
                .help("Retained prior external configuration manifest"),
        )
        .arg(
            Arg::new("candidate-external-baseline")
                .long("candidate-external-baseline")
                .value_name("FILE")
                .help("Retained candidate external configuration manifest"),
        )
        .arg(
            Arg::new("diff-path")
                .long("diff-path")
                .action(ArgAction::Append)
                .help(
                    "A repository-relative path the candidate change's diff touches \
                     (repeatable); caller-supplied, not computed from git (FR-111)",
                ),
        )
        .arg(Arg::new("plan").long("plan").value_name("PLAN_ID").help(
            "The MeasurementPlan id to check the change against, resolved through \
             quoin-measurement's own plan intake (FR-111)",
        ))
        .arg(repo_arg())
}

/// Execute a parsed change-assurance command.
pub(crate) fn run(matches: &ArgMatches) -> Result<Response, String> {
    let Some((subcommand, arguments)) = matches.subcommand() else {
        return Ok(Response::ok(serde_json::json!({ "rendered": DESCRIPTION })));
    };
    match subcommand {
        "recover" => recover(arguments),
        "import-baseline" => import_baseline(arguments),
        "record-digest" => record_digest(arguments),
        "schema" => schema(arguments),
        "write-record" => write_record(arguments),
        "prepare-attestation" => prepare_attestation(arguments),
        "intake" => intake(arguments),
        "verify-receipt" => verify_receipt(arguments),
        "receipt" => receipt(arguments),
        _ => Err("an unknown change-assurance command reached dispatch".to_owned()),
    }
}

fn repo_arg() -> Arg {
    Arg::new("repo")
        .long("repo")
        .value_name("PATH")
        .default_value(".")
}

fn json_arg() -> Arg {
    Arg::new("json")
        .long("json")
        .action(ArgAction::SetTrue)
        .help("Emit canonical JSON")
}

fn recover(arguments: &ArgMatches) -> Result<Response, String> {
    let repo = required(arguments, "repo")?;
    let response = invoke(
        "change_assurance.recover",
        &serde_json::json!({ "repo": repo }),
    )?;
    render(response, arguments.get_flag("json"), |payload| {
        let removed = payload
            .get("removed")
            .and_then(serde_json::Value::as_u64)
            .ok_or_else(|| "change_assurance.recover did not return removed".to_owned())?;
        if arguments.get_flag("json") {
            Ok(
                serde_json::to_string(&serde_json::json!({ "removed": removed }))
                    .map_err(|error| error.to_string())?,
            )
        } else {
            Ok(format!(
                "removed {removed} interrupted intake staging director{}",
                if removed == 1 { "y" } else { "ies" }
            ))
        }
    })
}

/// Form a manifest and write it to `--out`, or write nothing.
#[implements("FR-294-AC-3", "FR-294-AC-7", "FR-294-AC-8")]
fn import_baseline(arguments: &ArgMatches) -> Result<Response, String> {
    let export = required(arguments, "export")?;
    let export = bytes_within(&export, MAX_EXPORT_BYTES)?;
    let mapping = bytes_of(&required(arguments, "mapping")?)?;
    let out = required(arguments, "out")?;
    let response = invoke(
        "change_assurance.import_baseline",
        &serde_json::json!({
            "mapping_hex": hex_of(&mapping),
            "export_hex": hex_of(&export),
            "revision": arguments.get_one::<u64>("revision"),
            "captured_at": required(arguments, "captured-at")?,
            "fresh_until": arguments.get_one::<String>("fresh-until"),
            "completeness": arguments.get_one::<String>("completeness"),
        }),
    )?;
    render(response, arguments.get_flag("json"), |payload| {
        let mut report = payload
            .as_object()
            .cloned()
            .ok_or("change_assurance.import_baseline returned no object")?;
        let manifest = report.remove("manifest");
        let manifest = manifest
            .as_ref()
            .and_then(serde_json::Value::as_str)
            .ok_or("change_assurance.import_baseline did not return manifest")?;
        write_new(&out, manifest.as_bytes())?;
        report.insert("path".to_owned(), out.clone().into());
        if arguments.get_flag("json") {
            serde_json::to_string(&report).map_err(|error| error.to_string())
        } else {
            render::import_text(&report)
        }
    })
}

/// Create `path` with `bytes`. A file with the same bytes is left as it is, and
/// a file with other bytes is an error.
fn write_new(path: &str, bytes: &[u8]) -> Result<(), String> {
    let failed = |error: std::io::Error| format!("cannot write {path}: {error}");
    let mut file = match std::fs::File::create_new(path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            return if std::fs::read(path).is_ok_and(|existing| existing == bytes) {
                Ok(())
            } else {
                Err(format!("{path} exists with other content"))
            };
        }
        Err(error) => return Err(failed(error)),
    };
    file.write_all(bytes).map_err(|error| {
        // Half a manifest must not stay behind under the requested name.
        let _ = std::fs::remove_file(path);
        failed(error)
    })
}

fn schema(arguments: &ArgMatches) -> Result<Response, String> {
    let name = arguments.get_one::<String>("name");
    let response = invoke(
        "change_assurance.schema",
        &serde_json::json!({ "name": name }),
    )?;
    render(response, arguments.get_flag("json"), |payload| {
        if let Some(name) = name {
            return payload
                .get("schema")
                .and_then(serde_json::Value::as_str)
                .map(|schema| schema.trim_end_matches('\n').to_owned())
                .ok_or_else(|| format!("change_assurance.schema did not return {name}"));
        }
        let schemas = payload
            .get("schemas")
            .and_then(serde_json::Value::as_array)
            .ok_or_else(|| "change_assurance.schema did not return schemas".to_owned())?;
        if arguments.get_flag("json") {
            return serde_json::to_string(&serde_json::json!({ "schemas": schemas }))
                .map_err(|error| error.to_string());
        }
        Ok(schemas
            .iter()
            .filter_map(serde_json::Value::as_str)
            .collect::<Vec<_>>()
            .join("\n"))
    })
}

fn record_digest(arguments: &ArgMatches) -> Result<Response, String> {
    let repo = required(arguments, "repo")?;
    let record_id = required(arguments, "record")?;
    let revision = arguments
        .get_one::<u64>("revision")
        .copied()
        .ok_or("--revision is required")?;
    let response = invoke(
        "change_assurance.record_digest",
        &serde_json::json!({ "repo": repo, "record_id": record_id, "revision": revision }),
    )?;
    render(response, arguments.get_flag("json"), |payload| {
        let digest = payload
            .get("record_digest")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| {
                "change_assurance.record_digest did not return record_digest".to_owned()
            })?;
        if arguments.get_flag("json") {
            serde_json::to_string(&serde_json::json!({
                "record_digest": digest, "record_id": record_id, "revision": revision,
            }))
            .map_err(|error| error.to_string())
        } else {
            Ok(digest.to_owned())
        }
    })
}

fn write_record(arguments: &ArgMatches) -> Result<Response, String> {
    let input = bytes_of(&required(arguments, "input")?)?;
    let repo = required(arguments, "repo")?;
    let response = invoke(
        "change_assurance.write_record",
        &serde_json::json!({ "repo": repo, "record_hex": hex_of(&input) }),
    )?;
    render(response, true, |payload| {
        let record = payload
            .get("record")
            .and_then(serde_json::Value::as_object)
            .ok_or_else(|| "change_assurance.write_record did not return record".to_owned())?;
        let record_id = record
            .get("record_id")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| "written record has no record_id".to_owned())?;
        let revision = record
            .get("revision")
            .and_then(serde_json::Value::as_u64)
            .ok_or_else(|| "written record has no revision".to_owned())?;
        let path = payload
            .get("path")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| "change_assurance.write_record did not return path".to_owned())?;
        let digest = payload
            .get("record_digest")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| {
                "change_assurance.write_record did not return record_digest".to_owned()
            })?;
        if arguments.get_flag("json") {
            return serde_json::to_string(&serde_json::json!({
                "path": path, "record_digest": digest, "record_id": record_id, "revision": revision,
            }))
            .map_err(|error| error.to_string());
        }
        Ok(format!(
            "wrote {record_id} revision {revision}\n  retained: {path}\n  record digest: {digest}"
        ))
    })
}

fn prepare_attestation(arguments: &ArgMatches) -> Result<Response, String> {
    let input = bytes_of(&required(arguments, "input")?)?;
    let output = bytes_of(&required(arguments, "output")?)?;
    let media_type = required(arguments, "media-type")?;
    let response = invoke(
        "change_assurance.prepare_attestation",
        &serde_json::json!({
            "attestation_hex": hex_of(&input), "output_hex": hex_of(&output), "media_type": media_type,
        }),
    )?;
    render(response, true, |payload| {
        serde_json::to_string(payload.get("attestation").ok_or_else(|| {
            "change_assurance.prepare_attestation did not return attestation".to_owned()
        })?)
        .map_err(|error| error.to_string())
    })
}

fn intake(arguments: &ArgMatches) -> Result<Response, String> {
    let attestation = bytes_of(&required(arguments, "attestation")?)?;
    let output = bytes_of(&required(arguments, "output")?)?;
    let repo = required(arguments, "repo")?;
    let response = invoke(
        "change_assurance.intake",
        &serde_json::json!({
            "repo": repo, "attestation_hex": hex_of(&attestation), "output_hex": hex_of(&output),
        }),
    )?;
    render(response, arguments.get_flag("json"), |payload| {
        let directory = payload
            .get("directory")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| "change_assurance.intake did not return directory".to_owned())?;
        let size = payload
            .get("size_bytes")
            .and_then(serde_json::Value::as_u64)
            .ok_or_else(|| "change_assurance.intake did not return size_bytes".to_owned())?;
        if arguments.get_flag("json") {
            serde_json::to_string(
                &serde_json::json!({ "directory": directory, "size_bytes": size }),
            )
            .map_err(|error| error.to_string())
        } else {
            Ok(format!(
                "retained attestation → {directory}\n  output bytes: {size}"
            ))
        }
    })
}

fn verify_receipt(arguments: &ArgMatches) -> Result<Response, String> {
    let input = bytes_of(&required(arguments, "input")?)?;
    let response = invoke(
        "change_assurance.verify_receipt",
        &serde_json::json!({
            "receipt_hex": hex_of(&input),
            "inputs": receipt_inputs(arguments)?,
        }),
    )?;
    receipt_response(response, arguments.get_flag("json"), true)
}

fn receipt(arguments: &ArgMatches) -> Result<Response, String> {
    let response = invoke("change_assurance.receipt", &receipt_inputs(arguments)?)?;
    receipt_response(response, arguments.get_flag("json"), false)
}

/// The request body naming the retained inputs a receipt is derived from.
#[implements("FR-273-AC-6")]
fn receipt_inputs(arguments: &ArgMatches) -> Result<serde_json::Value, String> {
    let decisions = bytes_of(&required(arguments, "decisions")?)?;
    let audits = arguments
        .get_one::<String>("audits")
        .map(|source| bytes_of(source))
        .transpose()?;
    let selections = arguments
        .get_many::<String>("select")
        .into_iter()
        .flatten()
        .map(|selection| parse_selection(selection))
        .collect::<Result<Vec<_>, _>>()?;
    let diff_paths: Option<Vec<String>> = arguments
        .get_many::<String>("diff-path")
        .map(|values| values.cloned().collect());
    let manifest_hex = |name| -> Result<Option<String>, String> {
        arguments
            .get_one::<String>(name)
            .map(|path| baseline_hex(path))
            .transpose()
            .map(Option::flatten)
    };
    Ok(serde_json::json!({
        "repo": required(arguments, "repo")?,
        "record_id": required(arguments, "record")?,
        "revision": arguments.get_one::<u64>("revision").copied().ok_or("--revision is required")?,
        "candidate_revision": required(arguments, "candidate-revision")?,
        "selections": selections,
        "decisions_hex": hex_of(&decisions),
        "audits_hex": audits.as_deref().map(hex_of),
        "prior_external_baseline_hex": manifest_hex("prior-external-baseline")?,
        "candidate_external_baseline_hex": manifest_hex("candidate-external-baseline")?,
        "diff_paths": diff_paths,
        "plan": arguments.get_one::<String>("plan"),
    }))
}

#[implements("FR-068-AC-5", "FR-068-AC-6", "FR-273-AC-3")]
fn baseline_hex(path: &str) -> Result<Option<String>, String> {
    if path.is_empty() || path == "-" {
        return Err("an external baseline requires a file path".to_owned());
    }
    if !std::fs::metadata(path).is_ok_and(|metadata| metadata.is_file()) {
        return Ok(None);
    }
    let Ok(file) = std::fs::File::open(path) else {
        return Ok(None);
    };
    if !file.metadata().is_ok_and(|metadata| metadata.is_file()) {
        return Ok(None);
    }
    let mut bytes = Vec::new();
    if file
        .take(u64::try_from(MAX_EXTERNAL_BASELINE_BYTES + 1).unwrap_or(u64::MAX))
        .read_to_end(&mut bytes)
        .is_err()
    {
        return Ok(None);
    }
    if bytes.len() > MAX_EXTERNAL_BASELINE_BYTES {
        return Err(format!(
            "external baseline {path} exceeds {MAX_EXTERNAL_BASELINE_BYTES} bytes"
        ));
    }
    Ok(Some(hex_of(&bytes)))
}

fn parse_selection(raw: &str) -> Result<serde_json::Value, String> {
    let usage = || format!("--select {raw} must be <proof-id>=<attestation-id>");
    let Some((proof_id, attestation_id)) = raw.split_once('=') else {
        return Err(usage());
    };
    let proof_id = proof_id.trim();
    let attestation_id = attestation_id.trim();
    if proof_id.is_empty() || attestation_id.is_empty() {
        return Err(usage());
    }
    Ok(serde_json::json!({ "proof_id": proof_id, "attestation_id": attestation_id }))
}

#[implements("FR-065-AC-24", "FR-068-AC-6", "FR-273-AC-6")]
fn receipt_response(response: Response, json: bool, verified: bool) -> Result<Response, String> {
    if !response.outcome.carries_payload() {
        return Ok(response);
    }
    let receipt = response
        .payload
        .get("receipt")
        .ok_or_else(|| "change-assurance receipt operation did not return receipt".to_owned())?;
    let outcome = receipt
        .get("outcome")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| "receipt has no outcome".to_owned())?;
    let text = if json {
        if verified {
            let fields = [
                "record_id",
                "record_revision",
                "candidate_revision",
                "outcome",
                "reasons",
                "proofs",
                "external_configuration",
            ];
            let mut output = serde_json::Map::new();
            for field in fields {
                if let Some(value) = receipt.get(field) {
                    output.insert(field.to_owned(), value.clone());
                }
            }
            serde_json::to_string(&output).map_err(|error| error.to_string())?
        } else {
            serde_json::to_string(receipt).map_err(|error| error.to_string())?
        }
    } else {
        receipt_text(receipt, verified)?
    };
    Ok(Response {
        payload: serde_json::json!({ "rendered": text }),
        diagnostics: response.diagnostics,
        outcome: if outcome == "valid" {
            response.outcome
        } else {
            ix_cli_kit::exit::Outcome::Partial
        },
    })
}

fn render(
    response: Response,
    _json: bool,
    text: impl FnOnce(&serde_json::Value) -> Result<String, String>,
) -> Result<Response, String> {
    if !response.outcome.carries_payload() {
        return Ok(response);
    }
    Ok(Response {
        payload: serde_json::json!({ "rendered": text(&response.payload)? }),
        diagnostics: response.diagnostics,
        outcome: response.outcome,
    })
}

fn required(arguments: &ArgMatches, name: &str) -> Result<String, String> {
    arguments
        .get_one::<String>(name)
        .cloned()
        .ok_or_else(|| format!("--{name} is required"))
}

fn bytes_of(source: &str) -> Result<Vec<u8>, String> {
    if source != "-" {
        return std::fs::read(source).map_err(|error| format!("cannot read {source}: {error}"));
    }
    let mut bytes = Vec::new();
    std::io::stdin()
        .read_to_end(&mut bytes)
        .map_err(|error| format!("cannot read standard input: {error}"))?;
    Ok(bytes)
}

/// The bytes of the file `path`, refusing more than `limit`.
fn bytes_within(path: &str, limit: usize) -> Result<Vec<u8>, String> {
    let failed = |error: std::io::Error| format!("cannot read {path}: {error}");
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .map_err(failed)?
        .take(u64::try_from(limit + 1).unwrap_or(u64::MAX))
        .read_to_end(&mut bytes)
        .map_err(failed)?;
    if bytes.len() > limit {
        return Err(format!("{path} exceeds {limit} bytes"));
    }
    Ok(bytes)
}

fn hex_of(bytes: &[u8]) -> String {
    let mut hex = String::with_capacity(bytes.len().saturating_mul(2));
    for byte in bytes {
        let _ = write!(hex, "{byte:02x}");
    }
    hex
}

#[cfg(test)]
#[allow(
    clippy::expect_used,
    clippy::unwrap_used,
    reason = "test fixtures may panic"
)]
mod tests {
    use super::{DESCRIPTION, command, run};
    use ix_trace_rs::trace;

    #[trace("FR-062", "FR-068", "FR-102")]
    #[test]
    fn tc_373_change_assurance_without_a_subcommand_keeps_its_description() {
        let matches = command()
            .try_get_matches_from(["change-assurance"])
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

    #[trace("FR-068")]
    #[test]
    fn tc_373_change_assurance_schema_and_recover_preserve_their_grammar() {
        assert!(
            command()
                .try_get_matches_from(["change-assurance", "schema"])
                .is_ok()
        );
        assert!(
            command()
                .try_get_matches_from([
                    "change-assurance",
                    "schema",
                    "--name",
                    "proof-attestation-v2.schema.json",
                    "--json",
                ])
                .is_ok()
        );
        assert!(
            command()
                .try_get_matches_from(["change-assurance", "recover", "--repo", "candidate"])
                .is_ok()
        );
        assert!(
            command()
                .try_get_matches_from(["change-assurance", "write-record"])
                .is_err()
        );
        assert!(
            command()
                .try_get_matches_from([
                    "change-assurance",
                    "prepare-attestation",
                    "--input",
                    "body.json",
                    "--output",
                    "result.xml",
                    "--media-type",
                    "application/xml",
                ])
                .is_ok()
        );
        assert!(
            command()
                .try_get_matches_from([
                    "change-assurance",
                    "receipt",
                    "--record",
                    "change-1",
                    "--revision",
                    "1",
                    "--candidate-revision",
                    "revision",
                    "--decisions",
                    "decisions.json",
                    "--select",
                    "proof=attestation-1",
                ])
                .is_ok()
        );
        assert!(
            command()
                .try_get_matches_from(["change-assurance", "seal-record"])
                .is_err()
        );
    }
}
