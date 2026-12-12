// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Producer shell for one signed-in-CI Lean observation.

use std::fs::File;
use std::io::Read as _;
use std::path::Path;

use clap::{Arg, ArgMatches, Command, value_parser};
use ix_trace_rs::implements;
use quoin_core::protocol::{Response, canonical_json};
use quoin_evidence::lean_proofs::{
    MAX_REPORT_BYTES, ProofObservation, ProofReport, ProofReportSchema, ProofResult,
    ProofUnavailability, parse_report, parse_selections,
};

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
    let selections = parse_selections(&read_selection(path("selection")?)?)
        .map_err(|error| error.to_string())?;
    let repo = path("repo")?
        .canonicalize()
        .map_err(|error| error.to_string())?;
    let revision =
        snapshot::head(&repo).ok_or("lean proof producer needs a committed Git checkout")?;
    let toolchain = tools::Toolchain::observe(path("toolchain-dir")?);
    let workspace = snapshot::Snapshot::materialize(&repo, &revision);
    let prepared = toolchain.available().and_then(|tools| {
        let workspace = workspace
            .as_ref()
            .map_err(|_| ProofUnavailability::EnvironmentUnavailable)?;
        tools.prepare(workspace)
    });
    let observations = selections
        .selections
        .into_iter()
        .map(|selection| {
            let result = match &prepared {
                Ok(prepared) => prepared.check(&selection),
                Err(reason) => ProofResult::Unavailable { reason: *reason },
            };
            ProofObservation { selection, result }
        })
        .collect();

    let report = ProofReport {
        schema: ProofReportSchema::V1,
        revision,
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

fn read_selection(path: &Path) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|file| {
            file.take(MAX_REPORT_BYTES as u64 + 1)
                .read_to_end(&mut bytes)
        })
        .map_err(|error| format!("cannot read Lean selection: {error}"))?;
    Ok(bytes)
}
