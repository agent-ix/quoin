// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `quoin impact`: the records, clauses and evidence a change between two
//! revisions reaches (FR-260).

use std::collections::BTreeMap;
use std::path::PathBuf;

use clap::{Arg, ArgAction, ArgMatches, Command};
use ix_cli_kit::exit::Outcome;
use quoin_core::protocol::{Diagnostic, Response, canonical_json};
use quoin_impact::{Request, compute, render_markdown};

/// The one-line summary, shared by the grammar and the root help catalogue.
pub(crate) const ABOUT: &str =
    "List the clauses and stale or missing evidence a change between two revisions reaches.";

pub(crate) fn command() -> Command {
    Command::new("impact")
        .about(ABOUT)
        .arg(
            Arg::new("repo")
                .long("repo")
                .value_name("DIR")
                .default_value(".")
                .help("The checkout to read; its evidence store is read from the work tree"),
        )
        .arg(
            Arg::new("base")
                .long("base")
                .value_name("REV")
                .required(true)
                .help("The base revision"),
        )
        .arg(
            Arg::new("head")
                .long("head")
                .value_name("REV")
                .default_value("HEAD")
                .help("The head revision"),
        )
        .arg(
            Arg::new("scope")
                .long("scope")
                .value_name("DIR")
                .default_value("spec")
                .help("The directory inside the checkout that holds the records"),
        )
        .arg(
            Arg::new("repository")
                .long("repository")
                .value_name("OWNER/NAME")
                .help("The repository identity written into the report"),
        )
        .arg(
            Arg::new("json")
                .long("json")
                .action(ArgAction::SetTrue)
                .help("Emit the quoin.change-impact/v1 report as JSON instead of Markdown"),
        )
}

pub(crate) fn run(arguments: &ArgMatches) -> Result<Response, String> {
    let text = |name: &str| arguments.get_one::<String>(name).map(String::as_str);
    let repo = text("repo").map_or_else(|| PathBuf::from("."), PathBuf::from);
    let request = Request {
        repo: &repo,
        base: text("base").unwrap_or_default(),
        head: text("head").unwrap_or("HEAD"),
        scope: text("scope").unwrap_or("spec"),
        repository: text("repository"),
    };
    match compute(&request) {
        Ok(report) => {
            let rendered = if arguments.get_flag("json") {
                format!(
                    "{}\n",
                    canonical_json(&report).map_err(|error| error.to_string())?
                )
            } else {
                render_markdown(&report)
            };
            Ok(Response::ok(serde_json::json!({ "rendered": rendered })))
        }
        Err(error) => Ok(Response {
            payload: serde_json::Value::Null,
            diagnostics: vec![Diagnostic {
                code: error.code().to_owned(),
                message: error.to_string(),
                context: BTreeMap::new(),
            }],
            outcome: Outcome::Refused,
        }),
    }
}
