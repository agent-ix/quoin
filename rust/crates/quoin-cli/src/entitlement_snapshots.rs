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
use serde::de::DeserializeOwned;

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

/// An earlier point, as a request names it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Previous {
    as_of: String,
    known_at: String,
    approved_members: Option<Vec<SnapshotRoot>>,
    #[serde(default)]
    conditions: Vec<ConditionInput>,
}

/// The dated evidence and the approved declarations that a request names.
pub(crate) struct Evidence {
    pub(crate) history: History,
    pub(crate) approved: Corpus,
    pub(crate) known_at: UtcTime,
    /// The earlier times, with the earlier declarations when they differ.
    earlier: Option<(UtcTime, UtcTime, Option<Corpus>, Vec<ConditionInput>)>,
}

impl Evidence {
    pub(crate) fn read(
        (scope, modules): (&ScopeRoot, &ModuleSelection),
        exports: &[PathBuf],
        approved: Vec<SnapshotRoot>,
        known_at: &str,
        previous: Option<Previous>,
    ) -> Result<Self, String> {
        let earlier = |previous: Previous| {
            let members = previous.approved_members;
            let approved = members.map(|members| corpus(scope, modules, members));
            let approved = approved.transpose()?;
            let (as_of, known_at) = (time(&previous.as_of)?, time(&previous.known_at)?);
            Ok::<_, String>((as_of, known_at, approved, previous.conditions))
        };
        Ok(Self {
            history: history(scope.as_path(), exports)?,
            approved: corpus(scope, modules, approved)?,
            known_at: time(known_at)?,
            earlier: previous.map(earlier).transpose()?,
        })
    }

    pub(crate) fn previous(&self) -> Option<PreviousPoint<'_>> {
        let (as_of, known_at, approved, conditions) = self.earlier.as_ref()?;
        Some(PreviousPoint {
            as_of,
            known_at,
            approved: approved.as_ref(),
            conditions,
        })
    }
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
            "  The answer covers these sources only. List every system that gives access: Quoin cannot\n",
            "  know of one that is not here.\n",
            "  exports: [JSON file path]\n",
            "  approved_members: [{ snapshot: { repo, revision, coverage }, observation?, root? }]\n",
            "  An observation is { observed_at, fresh_until }: when the source was in this state, and the\n",
            "  end of the time for which its records count. Without one, or for a time outside it, every\n",
            "  approved decision is unknown.\n",
            "  previous?: { as_of, known_at, approved_members?, conditions? }\n",
            "  Every export must be of the requested tenant and of one of the sources.\n",
            "  An export later than as_of or known_at is not used. The report names it.\n",
            "  Relative paths use the request directory. Inputs must stay within that directory.\n",
            "  Omit previous.approved_members to reuse the current approved declarations. A loss of\n",
            "  access through a group of another tenant is then unproven, and stderr says so.",
        ))
}

#[implements("FR-270-AC-6", "FR-270-AC-13")]
pub(crate) fn run(arguments: &ArgMatches) -> Result<Response, String> {
    if arguments.get_flag("schema") {
        return Ok(rendered(EXPORT_SCHEMA.trim_end()));
    }
    let (scope, modules, authority) = open::<Request>(arguments, "entitlement query")?;
    let evidence = Evidence::read(
        (&scope, &modules),
        &authority.exports,
        authority.approved_members,
        &authority.known_at,
        authority.previous,
    )?;
    let report = compare(
        &evidence.history,
        &Comparison {
            scope: &scope,
            modules: &modules,
            sources: &authority.sources,
            evaluation: &authority.evaluation,
            known_at: &evidence.known_at,
            approved: &evidence.approved,
            previous: evidence.previous(),
        },
    )
    .map_err(|error| error.to_string())?;
    let json = payload::encode("entitlement drift report", &report, PayloadLimit::DEFAULT)
        .map_err(|error| error.to_string())?;
    Ok(Response {
        diagnostics: report.advice(),
        ..rendered(&json)
    })
}

/// Read the request file, its directory and the module set.
pub(crate) fn open<R: DeserializeOwned>(
    arguments: &ArgMatches,
    subject: &'static str,
) -> Result<(ScopeRoot, ModuleSelection, R), String> {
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
    let request = payload::from_file(subject, &path, PayloadLimit::DEFAULT)
        .map_err(|error| error.to_string())?;
    let modules = ModuleSelection::Closed(
        arguments
            .get_many::<PathBuf>("module")
            .ok_or("missing module roots")?
            .map(ModuleRoot::open)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| error.to_string())?,
    );
    Ok((scope, modules, request))
}

pub(crate) fn rendered(json: &str) -> Response {
    Response::ok(serde_json::json!({ "rendered": json }))
}

pub(crate) fn time(input: &str) -> Result<UtcTime, String> {
    UtcTime::parse(input).ok_or_else(|| "invalid_entitlement_query: expected UTC time".to_owned())
}

pub(crate) fn within(directory: &Path, input: &Path) -> Result<PathBuf, String> {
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
