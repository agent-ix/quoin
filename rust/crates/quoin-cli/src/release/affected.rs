// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `quoin release affected`: which shipped releases contain a vulnerable
//! component, read from each release commit's snapshot (FR-261).

use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::PathBuf;

use clap::{Arg, ArgAction, ArgMatches, Command};
use ix_cli_kit::exit::Outcome;
use quoin_affected::{
    AffectedError, AffectedPackage, Query, Request, answer, base_purl, query_from_osv,
    render_markdown, verifications_from,
};
use quoin_core::protocol::{Diagnostic, Response, canonical_json};

/// The largest advisory or release-verify file read, in bytes.
const MAX_INPUT_BYTES: u64 = 8 * 1024 * 1024;

pub(crate) fn command() -> Command {
    Command::new("affected")
        .about("List the release tags whose release snapshot ships a vulnerable component")
        .arg(
            Arg::new("repo")
                .long("repo")
                .value_name("DIR")
                .default_value(".")
                .help("The checkout whose release tags are read"),
        )
        .arg(
            Arg::new("tags")
                .long("tags")
                .value_name("PATTERN")
                .default_value("*")
                .help("A `git tag --list` pattern selecting the release tags"),
        )
        .arg(
            Arg::new("advisory")
                .long("advisory")
                .value_name("FILE")
                .conflicts_with("purl")
                .required_unless_present("purl")
                .help("An OSV advisory JSON file naming the affected packages and versions"),
        )
        .arg(
            Arg::new("purl")
                .long("purl")
                .value_name("PURL")
                .requires("version")
                .help("A package purl to look for, instead of --advisory"),
        )
        .arg(
            Arg::new("version")
                .long("version")
                .value_name("VERSION")
                .action(ArgAction::Append)
                .help("An affected version of --purl; repeat for each"),
        )
        .arg(
            Arg::new("release-verify")
                .long("release-verify")
                .value_name("FILE")
                .action(ArgAction::Append)
                .help("An engineering-assurance release-verify result, or an array of them"),
        )
        .arg(
            Arg::new("as-of")
                .long("as-of")
                .value_name("INSTANT")
                .required(true)
                .help("The instant the answer is given for, stated as supplied"),
        )
        .arg(
            Arg::new("repository")
                .long("repository")
                .value_name("OWNER/NAME")
                .help("The repository identity written into the answer"),
        )
        .arg(Arg::new("out").long("out").value_name("PATH").help(
            "Also write the quoin.affected-releases/v1 answer to this file; it must not exist",
        ))
        .arg(
            Arg::new("json")
                .long("json")
                .action(ArgAction::SetTrue)
                .help("Print the answer as JSON instead of Markdown"),
        )
}

pub(crate) fn run(arguments: &ArgMatches) -> Result<Response, String> {
    match answer_for(arguments) {
        Ok(rendered) => Ok(Response::ok(serde_json::json!({ "rendered": rendered }))),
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

fn read_input(path: &str) -> Result<String, AffectedError> {
    let bad = |detail: String| AffectedError::BadInput(format!("{path}: {detail}"));
    let size = std::fs::metadata(path)
        .map_err(|error| bad(error.to_string()))?
        .len();
    if size > MAX_INPUT_BYTES {
        return Err(bad(format!("over {MAX_INPUT_BYTES} bytes")));
    }
    std::fs::read_to_string(path).map_err(|error| bad(error.to_string()))
}

fn answer_for(arguments: &ArgMatches) -> Result<String, AffectedError> {
    let text = |name: &str| arguments.get_one::<String>(name).map(String::as_str);
    let query = match (text("advisory"), text("purl")) {
        (Some(path), _) => query_from_osv(&read_input(path)?)?,
        (None, Some(purl)) => Query {
            advisory: None,
            aliases: Vec::new(),
            packages: vec![AffectedPackage {
                purl: base_purl(purl),
                versions: arguments
                    .get_many::<String>("version")
                    .into_iter()
                    .flatten()
                    .cloned()
                    .collect(),
                ranges: Vec::new(),
            }],
        },
        (None, None) => return Err(AffectedError::EmptyQuery),
    };
    let mut verifications = BTreeMap::new();
    for path in arguments
        .get_many::<String>("release-verify")
        .into_iter()
        .flatten()
    {
        for result in verifications_from(&read_input(path)?)? {
            verifications.insert(result.tag.clone(), result);
        }
    }
    let repo = PathBuf::from(text("repo").unwrap_or("."));
    let result = answer(&Request {
        repo: &repo,
        tag_pattern: text("tags").unwrap_or("*"),
        query,
        verifications,
        as_of: text("as-of").unwrap_or_default(),
        repository: text("repository"),
    })?;
    let json =
        canonical_json(&result).map_err(|error| AffectedError::BadInput(error.to_string()))?;
    if let Some(out) = text("out") {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(out)
            .map_err(|error| AffectedError::BadInput(format!("{out}: {error}")))?;
        file.write_all(format!("{json}\n").as_bytes())
            .map_err(|error| AffectedError::BadInput(format!("{out}: {error}")))?;
    }
    Ok(if arguments.get_flag("json") {
        format!("{json}\n")
    } else {
        render_markdown(&result)
    })
}
