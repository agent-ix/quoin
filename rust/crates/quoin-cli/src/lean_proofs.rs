// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Producer shell for one signed-in-CI Lean observation.

use clap::{Arg, ArgMatches, Command, value_parser};
use ix_trace_rs::implements;
use quoin_core::protocol::{Response, canonical_json};
use quoin_evidence::lean_proofs::{
    ProofObservation, ProofReport, ProofReportSchema, ProofResult, ProofUnavailability,
    parse_report, parse_selections, validate_selection_path,
};

pub(crate) mod intake;
mod snapshot;
mod tools;

pub(crate) fn command() -> Command {
    Command::new("lean-proofs")
        .about("Check selected Lean proofs in an isolated copy of the committed source")
        .arg(
            Arg::new("repo")
                .long("repo")
                .value_parser(value_parser!(std::path::PathBuf))
                .default_value("."),
        )
        .arg(
            Arg::new("selection")
                .long("selection")
                .help("Repository-relative path of the committed selection JSON")
                .value_parser(value_parser!(std::path::PathBuf))
                .required(true),
        )
        .arg(
            Arg::new("toolchain-dir")
                .long("toolchain-dir")
                .value_parser(value_parser!(std::path::PathBuf))
                .required(true),
        )
}

#[implements("FR-240-AC-1", "FR-240-AC-4", "FR-240-AC-5", "FR-240-AC-7")]
pub(crate) fn run(arguments: &ArgMatches) -> Result<Response, String> {
    let path = |id: &str| {
        arguments
            .get_one::<std::path::PathBuf>(id)
            .map(std::path::PathBuf::as_path)
            .ok_or_else(|| format!("missing --{id}"))
    };
    let selection_path = path("selection")?
        .to_str()
        .ok_or("selection path must be UTF-8")?;
    validate_selection_path(selection_path).map_err(|error| error.to_string())?;
    let repo = path("repo")?
        .canonicalize()
        .map_err(|error| error.to_string())?;
    let revision =
        snapshot::head(&repo).ok_or("lean proof producer needs a committed Git checkout")?;
    let selection = snapshot::committed_selection(&repo, &revision, selection_path)
        .ok_or("Lean proof selection is absent from this revision or exceeds the input ceiling")?;
    let selections = parse_selections(&selection).map_err(|error| error.to_string())?;
    let toolchain = tools::Toolchain::observe(path("toolchain-dir")?);
    let tools = toolchain.available();
    let workspace = tools
        .as_ref()
        .ok()
        .and_then(|_| snapshot::Snapshot::materialize(&repo, &revision));
    let mut prepared = tools.and_then(|tools| {
        let workspace = workspace
            .as_ref()
            .ok_or(ProofUnavailability::EnvironmentUnavailable)?;
        tools.prepare(workspace)
    });
    let mut observations: Vec<_> = selections
        .selections
        .into_iter()
        .map(|selection| {
            let result = match &mut prepared {
                Ok(prepared) => prepared.check(&selection),
                Err(reason) => ProofResult::Unavailable { reason: *reason },
            };
            ProofObservation { selection, result }
        })
        .collect();
    if prepared.is_ok()
        && workspace
            .as_ref()
            .is_some_and(|workspace| !workspace.source_dependencies())
    {
        for observation in &mut observations {
            observation.result = ProofResult::Unavailable {
                reason: ProofUnavailability::EnvironmentUnavailable,
            };
        }
    }

    let report = ProofReport {
        schema: ProofReportSchema::V1,
        revision,
        selection_path: selection_path.to_owned(),
        toolchain: toolchain.identity,
        observations,
    };
    let rendered = canonical_json(&report).map_err(|error| error.to_string())?;
    parse_report(rendered.as_bytes()).map_err(|error| error.to_string())?;
    Ok(Response {
        outcome: if report
            .observations
            .iter()
            .all(|entry| entry.result.is_checked())
        {
            ix_cli_kit::exit::Outcome::Ok
        } else {
            ix_cli_kit::exit::Outcome::Partial
        },
        payload: serde_json::json!({"rendered": rendered}),
        diagnostics: Vec::new(),
    })
}
