// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Offline FR-270 entitlement history and comparison command.

use std::path::{Path, PathBuf};

use clap::{Arg, ArgAction, ArgMatches, Command, value_parser};
use ix_trace_rs::implements;
use quoin_core::effective_access::{AccessRequest, ConditionInput};
use quoin_core::entitlement_snapshots::{
    Comparison, EXPORT_SCHEMA, History, PreviousPoint, Snapshot, Source, compare,
};
use quoin_core::protocol::Response;
use quoin_quire::paths::{Corpus, SnapshotRoot, UtcTime};
use quoin_quire::{ModuleRoot, ModuleSelection, PayloadLimit, ScopeRoot, payload};
use serde::Deserialize;

pub(crate) const ABOUT: &str = "Compare dated customer entitlements with approved access.";
const MAX_EXPORT_FILES: usize = 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    evaluation: AccessRequest,
    known_at: String,
    sources: Vec<Source>,
    exports: Vec<PathBuf>,
    approved_members: Vec<SnapshotRoot>,
    previous: Option<Previous>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Previous {
    as_of: String,
    known_at: String,
    approved_members: Option<Vec<SnapshotRoot>>,
    #[serde(default)]
    conditions: Vec<ConditionInput>,
}

pub(crate) fn command() -> Command {
    Command::new("entitlement-snapshots")
        .about(ABOUT)
        .arg(
            Arg::new("request")
                .long("request")
                .value_name("FILE")
                .value_parser(value_parser!(PathBuf))
                .required_unless_present("schema")
                .help("Local JSON request naming dated exports and approved member roots"),
        )
        .arg(
            Arg::new("module")
                .long("module")
                .value_name("DIR")
                .value_parser(value_parser!(PathBuf))
                .action(ArgAction::Append)
                .required_unless_present("schema")
                .help("Exact module root. Repeat for Governance, Security and their dependencies"),
        )
        .arg(
            Arg::new("schema")
                .long("schema")
                .action(ArgAction::SetTrue)
                .conflicts_with_all(["request", "module"])
                .help("Print the v1 customer export JSON Schema"),
        )
        .after_long_help(concat!(
            "REQUEST\n",
            "  evaluation: { scope, as_of, query, limits, conditions? } as in effective-access\n",
            "  known_at: UTC capture cutoff\n",
            "  sources: [{ source_authority, source_kind }]\n",
            "  exports: [JSON file path]\n",
            "  approved_members: [{ snapshot: { repo, revision, coverage }, root? }]\n",
            "  previous?: { as_of, known_at, approved_members?, conditions? }\n",
            "  Sources must name every supplied directory authority for the requested tenant.\n",
            "  Relative paths use the request directory. Inputs must stay within that directory.\n",
            "  Omit previous.approved_members to reuse the current approved declarations.",
        ))
}

#[implements("FR-270-AC-6")]
pub(crate) fn run(arguments: &ArgMatches) -> Result<Response, String> {
    if arguments.get_flag("schema") {
        return Ok(rendered(EXPORT_SCHEMA.trim_end()));
    }
    let path = arguments
        .get_one::<PathBuf>("request")
        .ok_or("missing request file")?;
    let path = path
        .canonicalize()
        .map_err(|error| format!("{}: {error}", path.display()))?;
    let directory = path
        .parent()
        .ok_or("request file has no parent directory")?;
    let scope = ScopeRoot::open(directory).map_err(|error| error.to_string())?;
    let authority: Request = payload::from_file("entitlement query", &path, PayloadLimit::DEFAULT)
        .map_err(|error| error.to_string())?;
    let modules = ModuleSelection::Closed(
        arguments
            .get_many::<PathBuf>("module")
            .ok_or("missing module roots")?
            .map(ModuleRoot::open)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| error.to_string())?,
    );
    let history = history(directory, &authority.exports)?;
    let approved = corpus(&scope, &modules, authority.approved_members)?;
    let known_at = time(&authority.known_at)?;
    let earlier_members = authority
        .previous
        .as_ref()
        .and_then(|previous| previous.approved_members.clone())
        .map(|members| corpus(&scope, &modules, members))
        .transpose()?;
    let earlier_times = authority
        .previous
        .as_ref()
        .map(|previous| Ok::<_, String>((time(&previous.as_of)?, time(&previous.known_at)?)))
        .transpose()?;
    let previous = authority.previous.as_ref().zip(earlier_times.as_ref()).map(
        |(previous, (as_of, known_at))| PreviousPoint {
            as_of,
            known_at,
            approved: earlier_members.as_ref().unwrap_or(&approved),
            conditions: &previous.conditions,
        },
    );
    let report = compare(
        &history,
        &Comparison {
            scope: &scope,
            modules: &modules,
            sources: &authority.sources,
            evaluation: &authority.evaluation,
            known_at: &known_at,
            approved: &approved,
            previous,
        },
    )
    .map_err(|error| error.to_string())?;
    let json = payload::encode("entitlement drift report", &report, PayloadLimit::DEFAULT)
        .map_err(|error| error.to_string())?;
    Ok(rendered(&json))
}

fn rendered(json: &str) -> Response {
    Response::ok(serde_json::json!({ "rendered": json }))
}

fn time(input: &str) -> Result<UtcTime, String> {
    UtcTime::parse(input).ok_or_else(|| "invalid_entitlement_query: expected UTC time".to_owned())
}

fn within(directory: &Path, input: &Path) -> Result<PathBuf, String> {
    let path = directory
        .join(input)
        .canonicalize()
        .map_err(|error| format!("{}: {error}", input.display()))?;
    if !path.starts_with(directory) {
        return Err(format!(
            "entitlement input escapes the request directory: {}",
            input.display()
        ));
    }
    Ok(path)
}

fn corpus(
    scope: &ScopeRoot,
    modules: &ModuleSelection,
    mut members: Vec<SnapshotRoot>,
) -> Result<Corpus, String> {
    for member in &mut members {
        if let Some(root) = &mut member.root {
            *root = within(scope.as_path(), root)?;
        }
    }
    Corpus::open(modules, scope, members).map_err(|error| error.to_string())
}

fn history(directory: &Path, exports: &[PathBuf]) -> Result<History, String> {
    if exports.len() > MAX_EXPORT_FILES {
        return Err(format!(
            "entitlement query exceeds {MAX_EXPORT_FILES} export files"
        ));
    }
    let mut history = History::default();
    let mut remaining = PayloadLimit::DEFAULT.get();
    for file in exports {
        let path = within(directory, file)?;
        let limit = PayloadLimit::bytes(remaining)
            .ok_or("entitlement exports exceed the total byte limit")?;
        let bytes = payload::read_bounded(&path, limit).map_err(|error| error.to_string())?;
        let length = u64::try_from(bytes.len()).map_err(|error| error.to_string())?;
        remaining = remaining
            .checked_sub(length)
            .ok_or("entitlement exports exceed the total byte limit")?;
        let snapshot: Snapshot = serde_json::from_slice(&bytes)
            .map_err(|error| format!("{}: {error}", path.display()))?;
        history
            .ingest(snapshot)
            .map_err(|error| error.to_string())?;
    }
    Ok(history)
}
