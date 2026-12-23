// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! CLI entry point for comparing reported actions with approved access (FR-293).

use std::path::{Path, PathBuf};

use clap::{Arg, ArgAction, ArgMatches, Command, value_parser};
use ix_trace_rs::implements;
use quoin_core::access_comparison::{ComparisonRequest, LOG_SCHEMA, compare};
use quoin_core::error::{CoreError, CoreErrorCode};
use quoin_core::protocol::Response;
use quoin_quire::paths::Corpus;
use quoin_quire::{ModuleRoot, ModuleSelection, PayloadLimit, ScopeRoot, payload};

pub(crate) const ABOUT: &str = "Compare reported actions with the access approved for them.";

pub(crate) fn command() -> Command {
    Command::new("access-comparison")
        .about(ABOUT)
        .arg(
            Arg::new("request")
                .long("request")
                .value_name("FILE")
                .value_parser(value_parser!(PathBuf))
                .required_unless_present("schema")
                .help("JSON request with the window, the approved access and the logs"),
        )
        .arg(
            Arg::new("module")
                .long("module")
                .value_name("DIR")
                .value_parser(value_parser!(PathBuf))
                .action(ArgAction::Append)
                .required_unless_present("schema")
                .help("Exact module root. Repeat for Architecture, Security, Governance and dependencies"),
        )
        .arg(
            Arg::new("json")
                .long("json")
                .action(ArgAction::SetTrue)
                .help("Write the typed report instead of tables"),
        )
        .arg(
            Arg::new("schema")
                .long("schema")
                .action(ArgAction::SetTrue)
                .conflicts_with_all(["request", "module", "json"])
                .help("Print the JSON Schema for one line of an activity log"),
        )
        .after_long_help(concat!(
            "REQUEST\n",
            "  scope: tenant\n",
            "  window: { start, end }\n",
            "  limits: { max_depth, max_paths, max_work } for each query\n",
            "  approved: [{ in_force: { start, end }, members, conditions? }]\n",
            "  members: [{ snapshot: { repo, revision, coverage }, root? }] as in effective-access\n",
            "  names: { actors, items, destinations?: { word: ix:// address },\n",
            "           actions: { word: { verb, sends_data } } }\n",
            "  flows?: [{ asset, verb, field }]\n",
            "  sources: [{ name, items: [word], clock_tolerance_seconds, logs: [file] }]\n",
            "  Relative paths are resolved from the request file. List each source that should\n",
            "  report, also one that sent no log.\n",
            "RESULT\n",
            "  The rows of a log are statements of its source. Quoin observes nothing here.\n",
            "  Exit 0: every reported action is allowed, or denied and not done, and the logs cover\n",
            "  the window. Exit 1: the report has a finding, an open question or a period without\n",
            "  log data. Exit 2: refused. Exit 3: invalid request.",
        ))
}

#[implements("FR-293-AC-12", "FR-293-AC-13")]
pub(crate) fn run(arguments: &ArgMatches) -> Result<Response, String> {
    if arguments.get_flag("schema") {
        return Ok(Response::ok(rendered(LOG_SCHEMA.trim_end())));
    }
    let path = arguments
        .get_one::<PathBuf>("request")
        .ok_or("missing request file")?;
    let modules: Vec<&PathBuf> = arguments
        .get_many::<PathBuf>("module")
        .ok_or("missing module roots")?
        .collect();
    let answer = answer(path, &modules, arguments.get_flag("json"));
    Ok(answer.unwrap_or_else(|error| Response::refusal(&error)))
}

fn answer(path: &Path, modules: &[&PathBuf], json: bool) -> Result<Response, CoreError> {
    let bytes = payload::read_bounded(path, PayloadLimit::DEFAULT).map_err(invalid)?;
    let request = ComparisonRequest::read(std::str::from_utf8(&bytes).map_err(invalid)?)?;
    let path = path.canonicalize().map_err(invalid)?;
    let directory = path.parent().unwrap_or(&path);

    let modules = (modules.iter())
        .map(ModuleRoot::open)
        .collect::<Result<_, _>>()
        .map_err(refused)?;
    let modules = ModuleSelection::Closed(modules);
    let scope = ScopeRoot::open(directory).map_err(refused)?;
    let approved = (request.approved.iter())
        .map(|period| {
            let mut members = period.members.clone();
            for root in members.iter_mut().filter_map(|member| member.root.as_mut()) {
                *root = directory.join(&*root);
            }
            Corpus::open(&modules, &scope, members).map_err(refused)
        })
        .collect::<Result<Vec<_>, _>>()?;
    let logs = logs(&request, directory)?;
    let report = compare(&request, &approved, &logs)?;

    let text = if json {
        payload::encode("access comparison report", &report, PayloadLimit::DEFAULT)
            .map_err(refused)?
    } else {
        report.to_markdown()
    };
    Ok(match report.qualification() {
        None => Response::ok(rendered(&text)),
        Some(finding) => Response::partial(rendered(&text), &finding),
    })
}

/// The content of every listed log, under one limit for all of them.
fn logs(request: &ComparisonRequest, directory: &Path) -> Result<Vec<Vec<Vec<u8>>>, CoreError> {
    let mut remaining = PayloadLimit::DEFAULT.get();
    let mut read = |log: &PathBuf| -> Result<Vec<u8>, CoreError> {
        let limit = PayloadLimit::bytes(remaining)
            .ok_or_else(|| refused("the logs are larger than the limit for all of them"))?;
        let bytes = payload::read_bounded(directory.join(log), limit).map_err(refused)?;
        let length = u64::try_from(bytes.len()).map_err(refused)?;
        remaining = remaining.saturating_sub(length);
        Ok(bytes)
    };
    (request.sources.iter())
        .map(|source| source.logs.iter().map(&mut read).collect())
        .collect()
}

fn rendered(text: &str) -> serde_json::Value {
    serde_json::json!({ "rendered": text })
}

fn invalid(error: impl std::fmt::Display) -> CoreError {
    CoreError::new(CoreErrorCode::BadRequest, error.to_string())
}

fn refused(error: impl std::fmt::Display) -> CoreError {
    CoreError::new(CoreErrorCode::Refused, error.to_string())
}
