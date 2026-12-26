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
use quoin_quire_types::{CoverageMatrixRequirement, Recognition};
use serde_json::{Value, json};

use super::required;
use crate::core_runtime::invoke;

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
        .arg(
            Arg::new("repo")
                .long("repo")
                .value_name("DIR")
                .default_value(".")
                .help("Checkout of the tagged commit, whose spec the matrix must hold"),
        )
        .arg(
            Arg::new("module")
                .long("module")
                .value_name("DIR")
                .action(ArgAction::Append),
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

/// The refusal code of a matrix that is not that of the whole spec at the tagged
/// commit.
const INCOMPLETE: &str = "release_provenance_matrix_incomplete";

/// Refuse a matrix that does not hold every criterion of the spec at
/// `revision`: a statement signed over a part of them reads as a pass of all.
#[implements("FR-186-AC-11")]
fn require_whole_matrix(
    arguments: &ArgMatches,
    matrix: &Value,
    revision: &str,
) -> Result<(), String> {
    let repo = required(arguments, "repo")?;
    require_checkout(&repo, revision)?;
    let modules: Vec<&String> = arguments
        .get_many::<String>("module")
        .into_iter()
        .flatten()
        .collect();
    let coverage = invoke(
        "quire.coverage",
        &json!({ "scope": repo, "modules": modules }),
    )?;
    if !coverage.outcome.carries_payload() {
        return Err(format!(
            "{INCOMPLETE}: the spec of {repo} could not be read"
        ));
    }
    if let Some(unread) = coverage
        .diagnostics
        .iter()
        .find(|diagnostic| diagnostic.code == "document-unreadable")
    {
        return Err(format!("{INCOMPLETE}: {}", unread.message));
    }
    let recognition: Recognition = member(&coverage.payload, "recognition")?;
    let unrecognized = recognition
        .unrecognized
        .iter()
        .chain(&recognition.own_types)
        .next();
    if let Some(criterion) = unrecognized {
        return Err(format!(
            "{INCOMPLETE}: no loaded module reads {} of {}",
            criterion.id, criterion.document
        ));
    }
    let stated: Vec<CoverageMatrixRequirement> = member(&coverage.payload, "coverage_matrix")?;
    let held: Vec<&Value> = matrix
        .get("requirements")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|requirement| requirement.get("criteria")?.as_array())
        .flatten()
        .collect();
    let is_held = |id: &str, method: Option<&str>, is_retired: bool| {
        held.iter().any(|row| {
            let text = |name: &str| row.get(name).and_then(Value::as_str);
            text("id") == Some(id)
                && text("method") == method
                && (text("static_status") == Some("retired")) == is_retired
        })
    };
    // The matrix holds the documents below `spec/` only (FR-115-AC-29).
    let missing: Vec<&str> = stated
        .iter()
        .filter(|requirement| requirement.document.starts_with("spec/"))
        .flat_map(|requirement| &requirement.criteria)
        .filter(|criterion| {
            !is_held(
                &criterion.id,
                criterion.method.as_deref(),
                criterion.status == "retired",
            )
        })
        .map(|criterion| criterion.id.as_str())
        .collect();
    if missing.is_empty() {
        return Ok(());
    }
    Err(format!(
        "{INCOMPLETE}: the matrix lacks or changes {} criteria of the spec, the first: {}",
        missing.len(),
        missing
            .iter()
            .take(10)
            .copied()
            .collect::<Vec<_>>()
            .join(", ")
    ))
}

fn member<T: serde::de::DeserializeOwned + Default>(
    payload: &Value,
    name: &str,
) -> Result<T, String> {
    payload.get(name).map_or_else(
        || Ok(T::default()),
        |value| {
            serde_json::from_value(value.clone())
                .map_err(|error| format!("quire.coverage {name} is malformed: {error}"))
        },
    )
}

/// `repo` is checked out at `revision`, and its spec is that of the commit. The
/// evidence store is written by the release job and is left out.
fn require_checkout(repo: &str, revision: &str) -> Result<(), String> {
    let git = |args: &[&str]| -> Result<String, String> {
        let output = std::process::Command::new("git")
            .args(["-C", repo])
            .args(args)
            .output()
            .map_err(|error| format!("{INCOMPLETE}: git did not start: {error}"))?;
        if !output.status.success() {
            return Err(format!(
                "{INCOMPLETE}: git cannot read {repo}: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    };
    let head = git(&["rev-parse", "HEAD"])?;
    if head != revision {
        return Err(format!(
            "{INCOMPLETE}: {repo} is at {head}, not at --source-revision {revision}"
        ));
    }
    let changed = git(&[
        "status",
        "--porcelain",
        "--untracked-files=all",
        "--",
        "spec",
        ":(exclude)spec/evidence",
    ])?;
    if !changed.is_empty() {
        return Err(format!(
            "{INCOMPLETE}: spec/ of {repo} differs from the commit:\n{changed}"
        ));
    }
    Ok(())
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
    require_whole_matrix(arguments, &matrix, &required(arguments, "source-revision")?)?;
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
