// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Producer shell for one signed-in-CI Lean observation.

use clap::{Arg, ArgMatches, Command, value_parser};
use ix_trace_rs::implements;
use quoin_core::protocol::{Response, canonical_json};
use quoin_evidence::lean_proofs::{
    ProofReport, ProofReportSchema, parse_report, validate_modules_path,
};
use quoin_quire::coverage::{LeanManifest, is_lean_module_name};

pub(crate) mod intake;
mod snapshot;
mod tools;

pub(crate) fn command() -> Command {
    Command::new("lean-proofs")
        .about("Check attributed Lean theorems in an isolated copy of the committed source")
        .arg(
            Arg::new("repo")
                .long("repo")
                .value_parser(value_parser!(std::path::PathBuf))
                .default_value("."),
        )
        .arg(
            Arg::new("modules")
                .long("modules")
                .help("Repository-relative path of the committed Lean module list")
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
    let modules_path = path("modules")?
        .to_str()
        .ok_or("module list path must be UTF-8")?;
    validate_modules_path(modules_path).map_err(|error| error.to_string())?;
    let repo = path("repo")?
        .canonicalize()
        .map_err(|error| error.to_string())?;
    let revision =
        snapshot::head(&repo).ok_or("lean proof producer needs a committed Git checkout")?;
    let names = committed_modules(&repo, &revision, modules_path)?;
    let toolchain = tools::Toolchain::observe(path("toolchain-dir")?);
    let tools = toolchain
        .available()
        .map_err(|reason| format!("lean-proof-toolchain: {reason:?}"))?;
    let workspace = snapshot::Snapshot::materialize(&repo, &revision)
        .ok_or("lean-proof-source: cannot establish a clean isolated source snapshot")?;
    let prepared = tools.prepare(&workspace)?;
    let exported = prepared.export(&names, &revision)?;
    let results = prepared.check(&exported)?;
    let outcome = if results
        .iter()
        .all(quoin_evidence::lean_proofs::ProofResult::is_checked)
    {
        ix_cli_kit::exit::Outcome::Ok
    } else {
        ix_cli_kit::exit::Outcome::Partial
    };
    let report = ProofReport {
        schema: ProofReportSchema::V2,
        modules_path: modules_path.to_owned(),
        manifest: exported.manifest,
        results,
    };
    let rendered = canonical_json(&report).map_err(|error| error.to_string())?;
    parse_observation(rendered.as_bytes(), &revision)?;
    Ok(Response {
        outcome,
        payload: serde_json::json!({"rendered": rendered}),
        diagnostics: Vec::new(),
    })
}

#[implements("FR-240-AC-1", "FR-240-AC-7", "FR-241-AC-3")]
fn committed_modules(
    repo: &std::path::Path,
    revision: &str,
    path: &str,
) -> Result<Vec<String>, String> {
    let bytes = snapshot::committed_configuration(repo, revision, path).ok_or(
        "lean-proof-modules: module list is absent from the revision or exceeds the byte ceiling",
    )?;
    quoin_evidence::lean_proofs::parse_modules(&bytes, is_lean_module_name)
        .map(|list| list.modules)
        .map_err(|error| error.to_string())
}

#[implements("FR-240-AC-6", "FR-241-AC-1")]
fn parse_observation(bytes: &[u8], revision: &str) -> Result<ProofReport<LeanManifest>, String> {
    let report = parse_report(bytes).map_err(|error| error.to_string())?;
    let manifest = LeanManifest::parse(report.manifest.get().as_bytes(), revision)
        .map_err(|error| format!("lean-proof-manifest: {error}"))?;
    let count = manifest
        .modules()
        .iter()
        .map(|module| module.bindings.len())
        .sum::<usize>();
    if count != report.results.len() {
        return Err(
            "lean-proof-outcome: result count differs from exported binding count".to_owned(),
        );
    }
    Ok(ProofReport {
        schema: report.schema,
        modules_path: report.modules_path,
        manifest,
        results: report.results,
    })
}
