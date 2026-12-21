// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `quoin events`: the records created, changed or removed between two
//! revisions, for a workflow engine (FR-247, FR-248).

use std::collections::BTreeMap;
use std::path::PathBuf;

use clap::{Arg, ArgMatches, Command};
use ix_cli_kit::exit::Outcome;
use quoin_core::protocol::{Diagnostic, Response, canonical_json};
use quoin_events::{Request, compute};

/// The one-line summary, shared by the grammar and the root help catalogue.
pub(crate) const ABOUT: &str =
    "Report the records created, changed or removed between two revisions.";

pub(crate) fn command() -> Command {
    Command::new("events")
        .about(ABOUT)
        .arg(
            Arg::new("repo")
                .long("repo")
                .value_name("DIR")
                .default_value(".")
                .help("The checkout to read"),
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
                .help("The repository identity written into the envelope"),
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
        Ok(envelope) => {
            let text = canonical_json(&envelope).map_err(|error| error.to_string())?;
            Ok(Response::ok(
                serde_json::json!({ "rendered": format!("{text}\n") }),
            ))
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
