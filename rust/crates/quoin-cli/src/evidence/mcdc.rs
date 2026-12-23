// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `quoin evidence mcdc`: which conditions of each decision are covered (FR-298).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use clap::{Arg, ArgAction, ArgMatches, Command};
use ix_trace_rs::implements;
use quoin_core::error::{CoreError, CoreErrorCode};
use quoin_core::protocol::Response;
use quoin_evidence::mcdc::report::{MarkedCode, report};
use quoin_evidence::store::read_scans;
use quoin_evidence::types::RunSource;
use quoin_evidence::work_tree::read_source;
use quoin_evidence::{DiskEvidence, SuiteId};
use quoin_quire::modules::ModuleSelection;
use quoin_quire::{ModuleRoot, ScopeRoot};

use quoin_cli_support::core_runtime::settings;

use super::{json_arg, repo_arg, required};

pub(crate) fn command() -> Command {
    Command::new("mcdc")
        .about("Report MC/DC coverage per decision and requirement; exits 1 when data is missing or a condition is uncovered")
        .arg(Arg::new("suite").long("suite").required(true).help("Suite whose newest MC/DC scan is reported."))
        .arg(Arg::new("requirement").long("requirement").help("Report one requirement or criterion only."))
        .arg(repo_arg().help("Repository root."))
        .arg(
            Arg::new("module")
                .long("module")
                .action(ArgAction::Append)
                .help("Module directory supplying the traceability model."),
        )
        .arg(json_arg())
}

#[implements("FR-298-AC-5", "FR-298-AC-6")]
pub(crate) fn run(arguments: &ArgMatches) -> Result<Response, String> {
    let repo = required(arguments, "repo")?;
    let repo = Path::new(&repo);
    let suite = SuiteId::new(required(arguments, "suite")?);
    let store = DiskEvidence::new(repo);
    let mut skipped = Vec::new();
    let scans = read_scans(&store, &suite, &mut skipped).map_err(|error| error.to_string())?;
    if !skipped.is_empty() {
        return Err(format!("unreadable scan records: {}", skipped.join(", ")));
    }
    let evidence = scans
        .into_iter()
        .rev()
        .find_map(|scan| scan.structural_coverage);
    let current = evidence.as_ref().map_or_else(BTreeMap::new, |evidence| {
        let paths: BTreeSet<String> = evidence.objects.keys().cloned().collect();
        match read_source(repo, &paths, u64::MAX) {
            RunSource::Read { objects, .. } => objects,
            RunSource::NotKnown { .. } => BTreeMap::new(),
        }
    });
    let report = report(
        evidence.as_ref(),
        &current,
        &marked_code(arguments, repo)?,
        arguments
            .get_one::<String>("requirement")
            .map(String::as_str),
    );
    let complete = report.is_complete();
    let rendered = if arguments.get_flag("json") {
        serde_json::to_string_pretty(&report).map_err(|error| error.to_string())?
    } else {
        report.render()
    };
    let payload = serde_json::json!({ "rendered": rendered });
    Ok(if complete {
        Response::ok(payload)
    } else {
        Response::partial(
            payload,
            &CoreError::new(
                CoreErrorCode::Rejected,
                "MC/DC coverage is missing or incomplete",
            ),
        )
    })
}

fn marked_code(arguments: &ArgMatches, repo: &Path) -> Result<Vec<MarkedCode>, String> {
    let modules = arguments
        .get_many::<String>("module")
        .into_iter()
        .flatten()
        .map(|module| ModuleRoot::open(Path::new(module)))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())?;
    let modules = if modules.is_empty() {
        ModuleSelection::ScopeOrAmbient(settings().ix_home)
    } else {
        ModuleSelection::Closed(modules)
    };
    let request = quoin_quire::coverage::Request {
        scope: ScopeRoot::open(repo).map_err(|error| error.to_string())?,
        modules,
    };
    let marked = quoin_quire::coverage::marked(&request).map_err(|error| error.to_string())?;
    Ok(marked
        .into_iter()
        .map(|code| MarkedCode {
            requirement: code.requirement,
            path: code.path,
            symbol: code.symbol,
            line: code.line,
            end_line: code.end_line,
        })
        .collect())
}
