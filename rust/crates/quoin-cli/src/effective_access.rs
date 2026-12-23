// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

use clap::{Arg, ArgAction, ArgMatches, Command, value_parser};
use ix_trace_rs::implements;
use quoin_core::effective_access::{AccessRequest, evaluate, review};
use quoin_core::protocol::Response;
use quoin_quire::paths::{Corpus, SnapshotRoot};
use quoin_quire::{ModuleRoot, ModuleSelection, PayloadLimit, ScopeRoot, payload};
use serde::Deserialize;
use std::path::PathBuf;

pub(crate) const ABOUT: &str =
    "Explain effective access and its administrators at a specified time.";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    evaluation: AccessRequest,
    members: Vec<SnapshotRoot>,
}

pub(crate) fn command() -> Command {
    Command::new("effective-access")
        .about(ABOUT)
        .arg(
            Arg::new("request")
                .long("request")
                .value_name("FILE")
                .value_parser(value_parser!(PathBuf))
                .required(true)
                .help("JSON request with evaluation and named snapshot members"),
        )
        .arg(
            Arg::new("module")
                .long("module")
                .value_name("DIR")
                .value_parser(value_parser!(PathBuf))
                .action(ArgAction::Append)
                .required(true)
                .help("Exact module root. Repeat for Governance, Security and their dependencies"),
        )
        .after_long_help(concat!(
            "REQUEST\n",
            "  evaluation: { scope, as_of, query, limits, conditions? }\n",
            "  query: { kind: \"from_principal\", principal } or { kind: \"to_resource\", resource }\n",
            "         or { kind: \"administrators\", target, action }\n",
            "  limits: { max_depth, max_paths, max_work } for each Quire traversal\n",
            "  members: [{ snapshot: { repo, revision, coverage }, observation?, root? }]\n",
            "  An observation is { observed_at, fresh_until }: when the source was in this state, and the\n",
            "  end of the time for which its records count. Without one, or for a time outside it, every\n",
            "  decision is unknown.\n",
            "  Use qualified ix:// addresses and YYYY-MM-DDTHH:MM:SSZ for as_of.\n",
            "  Omit root for unavailable snapshots. Relative roots are resolved from the request file.\n",
            "  A repository that a declaration names and the members leave out is a gap, and so is a\n",
            "  record file that cannot be read in full. The answer is then unknown, not denied.\n",
            "RESULT\n",
            "  approval_findings names each allow grant with no approver, or whose approver gets the access.",
        ))
}

#[implements("FR-268-AC-7", "FR-268-AC-15")]
pub(crate) fn run(arguments: &ArgMatches) -> Result<Response, String> {
    let path = arguments
        .get_one::<PathBuf>("request")
        .ok_or("missing request file")?;
    let request_path = path
        .canonicalize()
        .map_err(|error| format!("{}: {error}", path.display()))?;
    let directory = request_path
        .parent()
        .ok_or("request file has no parent directory")?;
    let mut request: Request = payload::from_file(
        "effective access request",
        &request_path,
        PayloadLimit::DEFAULT,
    )
    .map_err(|error| error.to_string())?;
    for member in &mut request.members {
        if let Some(root) = &mut member.root
            && root.is_relative()
        {
            *root = directory.join(&*root);
        }
    }
    let modules = arguments
        .get_many::<PathBuf>("module")
        .ok_or("missing module roots")?
        .map(ModuleRoot::open)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())?;
    let scope = ScopeRoot::open(directory).map_err(|error| error.to_string())?;
    let corpus = Corpus::open(&ModuleSelection::Closed(modules), &scope, request.members)
        .map_err(|error| error.to_string())?;
    let report = evaluate(&corpus, &request.evaluation).map_err(|error| error.to_string())?;
    let reviewed = review(&corpus, report);
    let rendered = payload::encode("effective access report", &reviewed, PayloadLimit::DEFAULT)
        .map_err(|error| error.to_string())?;
    Ok(Response::ok(serde_json::json!({ "rendered": rendered })))
}
