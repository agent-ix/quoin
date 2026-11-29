// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `quoin evidence release-provenance`: write what a tagged release job signs
//! and retains (FR-186): the Test Matrix, the version-2 predicate and the
//! producing-run identity.

use std::path::{Path, PathBuf};

use clap::{Arg, ArgAction, ArgMatches, Command};
use ix_trace_rs::implements;
use quoin_core::protocol::Response;
use quoin_evidence::export::provenance::build_release_predicate;
use serde_json::{Value, json};

use super::required;

fn argument(name: &'static str, value: &'static str, help: &'static str) -> Arg {
    Arg::new(name)
        .long(name)
        .value_name(value)
        .help(help)
        .required(true)
}

pub(super) fn command() -> Command {
    Command::new("release-provenance")
        .about("Write the signed-release matrix, predicate and run identity")
        .arg(argument("matrix", "FILE", "Output of quoin matrix --json"))
        .arg(
            Arg::new("record")
                .long("record")
                .value_name("FILE")
                .action(ArgAction::Append)
                .help("The run record this job produced; omit when it produced none"),
        )
        .arg(
            Arg::new("evidence-dir")
                .long("evidence-dir")
                .value_name("DIR")
                .default_value("spec/evidence")
                .help("Evidence store"),
        )
        .arg(argument("source-revision", "SHA", "The tagged commit"))
        .arg(argument("tag", "TAG", "The release tag"))
        .arg(argument("workflow-run-id", "ID", "Producing run"))
        .arg(argument(
            "workflow-run-attempt",
            "N",
            "Producing run attempt",
        ))
        .arg(argument("workflow-name", "NAME", "Producing workflow"))
        .arg(
            argument("evidence-exit-code", "CODE", "Exit code of the suite run")
                .value_parser(clap::value_parser!(i32))
                .allow_negative_numbers(true),
        )
        .arg(argument("predicate-out", "FILE", "Predicate to sign"))
}

fn read(path: &Path) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|error| format!("cannot read {}: {error}", path.display()))
}

fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    std::fs::write(path, bytes).map_err(|error| format!("cannot write {}: {error}", path.display()))
}

#[implements("FR-186-AC-5", "FR-186-AC-7", "FR-186-AC-8")]
pub(super) fn run(arguments: &ArgMatches) -> Result<Response, String> {
    let evidence = PathBuf::from(required(arguments, "evidence-dir")?);
    let matrix_path = PathBuf::from(required(arguments, "matrix")?);
    let matrix: Value = serde_json::from_slice(&read(&matrix_path)?)
        .map_err(|error| format!("release_provenance_matrix_invalid: {error}"))?;
    let records = arguments
        .get_many::<String>("record")
        .into_iter()
        .flatten()
        .map(PathBuf::from)
        .collect::<Vec<_>>();
    let record = match records.as_slice() {
        [] => None,
        [path] => {
            let relative = path
                .strip_prefix(&evidence)
                .ok()
                .and_then(Path::to_str)
                .ok_or_else(|| {
                    format!(
                        "release_provenance_run_population_invalid: {} is not under {}",
                        path.display(),
                        evidence.display()
                    )
                })?;
            Some((relative.to_owned(), read(path)?))
        }
        _ => {
            return Err(
                "release_provenance_run_population_invalid: more than one run record".to_owned(),
            );
        }
    };
    let predicate = build_release_predicate(
        &matrix,
        &read(&evidence.join("suites.md"))?,
        &required(arguments, "source-revision")?,
        record
            .as_ref()
            .map(|(path, bytes)| (path.as_str(), bytes.as_slice())),
    )
    .map_err(|error| error.to_string())?;
    let rows = predicate
        .get("testMatrix")
        .ok_or("release_provenance_matrix_invalid")?;
    let mut rows = serde_json::to_vec(rows).map_err(|error| error.to_string())?;
    rows.push(b'\n');
    write(&evidence.join("test-matrix.json"), &rows)?;
    let predicate_out = PathBuf::from(required(arguments, "predicate-out")?);
    write(
        &predicate_out,
        &serde_json::to_vec(&predicate).map_err(|error| error.to_string())?,
    )?;
    let exit_code = arguments
        .get_one::<i32>("evidence-exit-code")
        .ok_or("--evidence-exit-code is required")?;
    let identity = json!({
        "tag": required(arguments, "tag")?,
        "sourceRevision": required(arguments, "source-revision")?,
        "workflowRunId": required(arguments, "workflow-run-id")?,
        "workflowRunAttempt": required(arguments, "workflow-run-attempt")?,
        "workflowName": required(arguments, "workflow-name")?,
        "evidenceExitCode": exit_code,
    });
    write(
        &evidence.join("release-provenance.json"),
        &serde_json::to_vec(&identity).map_err(|error| error.to_string())?,
    )?;
    Ok(Response::ok(json!({
        "rendered": format!("Wrote release provenance predicate {}", predicate_out.display())
    })))
}
