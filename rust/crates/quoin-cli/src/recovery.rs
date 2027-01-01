// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! CLI entry point for the recovery query (FR-305).

use std::path::PathBuf;

use clap::{Arg, ArgAction, ArgMatches, Command, value_parser};
use ix_trace_rs::implements;
use quoin_core::protocol::Response;
use quoin_core::recovery::{draft_recovery, recover};
use quoin_quire::paths::{Corpus, Coverage, QueryMember, SnapshotRoot};
use quoin_quire::{ModuleRoot, ModuleSelection, PayloadLimit, ScopeRoot, payload};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

pub(crate) const ABOUT: &str = "Report what is needed to recover a system, in restore order.";

pub(crate) fn command() -> Command {
    arguments(Command::new("recovery").about(ABOUT))
        .arg(
            Arg::new("draft")
                .long("draft")
                .action(ArgAction::SetTrue)
                .help("Draft a recovery plan from the named source records"),
        )
        .after_long_help(concat!(
        "RESULT\n",
        "  JSON: restore_order holds the system and every system that depends_on or runs_on it,\n",
        "  each after what it needs, with its owners, recovery_targets, last_good_backup,\n",
        "  runbooks and last_drill. prerequisites holds what they need and is not restored.\n",
        "  What is missing or cannot be trusted is in the gaps of the system, or of the answer.\n",
        "  complete is true only without any gap. A date given to --as-of is 00:00 UTC.\n",
        "  With --draft, JSON holds source values, an initial order, questions and draft Markdown.",
    ))
}

/// The arguments that the commands about a system take.
pub(crate) fn arguments(command: Command) -> Command {
    subject_arguments(
        command,
        "SYSTEM",
        "The system: an ix:// address, or an id that one record has",
    )
}

/// The arguments of a question about the one record that `SUBJECT` names.
pub(crate) fn subject_arguments(
    command: Command,
    name: &'static str,
    help: &'static str,
) -> Command {
    command
        .arg(
            Arg::new("subject")
                .value_name(name)
                .required(true)
                .help(help),
        )
        .arg(
            Arg::new("repo")
                .long("repo")
                .value_name("ORG/NAME=DIR")
                .action(ArgAction::Append)
                .required(true)
                .help("A repository of records. Repeat for each one"),
        )
        .arg(
            Arg::new("module")
                .long("module")
                .value_name("DIR")
                .value_parser(value_parser!(PathBuf))
                .action(ArgAction::Append)
                .help("Exact module root. Repeat. Without it the installed modules are used"),
        )
        .arg(
            Arg::new("as-of")
                .long("as-of")
                .value_name("TIME")
                .help("A date or a date-time with an offset. Without it, now"),
        )
}

#[implements("FR-305-AC-1", "FR-305-AC-7", "FR-305-AC-9")]
pub(crate) fn run(arguments: &ArgMatches) -> Result<Response, String> {
    let (corpus, system, as_of) = question(arguments)?;
    let rendered = if arguments.get_flag("draft") {
        let draft = draft_recovery(&corpus, &system, &as_of).map_err(|error| error.to_string())?;
        payload::encode("recovery draft", &draft, PayloadLimit::DEFAULT)
    } else {
        let report = recover(&corpus, &system, &as_of).map_err(|error| error.to_string())?;
        payload::encode("recovery report", &report, PayloadLimit::DEFAULT)
    }
    .map_err(|error| error.to_string())?;
    Ok(Response::ok(serde_json::json!({ "rendered": rendered })))
}

/// The records, the subject and the time that a recovery command asks about.
pub(crate) fn question(arguments: &ArgMatches) -> Result<(Corpus, String, String), String> {
    let subject = arguments
        .get_one::<String>("subject")
        .ok_or("missing subject")?;
    let as_of = match arguments.get_one::<String>("as-of") {
        Some(time) => time.clone(),
        None => OffsetDateTime::now_utc()
            .format(&Rfc3339)
            .map_err(|error| error.to_string())?,
    };
    let members = arguments
        .get_many::<String>("repo")
        .ok_or("missing --repo")?
        .map(|value| member(value))
        .collect::<Result<Vec<_>, _>>()?;
    let modules = match arguments.get_many::<PathBuf>("module") {
        Some(roots) => ModuleSelection::Closed(
            roots
                .map(ModuleRoot::open)
                .collect::<Result<Vec<_>, _>>()
                .map_err(|error| error.to_string())?,
        ),
        None => ModuleSelection::Ambient(
            arguments
                .get_one::<String>("config_root")
                .map(PathBuf::from),
        ),
    };
    let here = std::env::current_dir().map_err(|error| error.to_string())?;
    let scope = ScopeRoot::open(&here).map_err(|error| error.to_string())?;
    let corpus = Corpus::open(&modules, &scope, members).map_err(|error| error.to_string())?;
    Ok((corpus, subject.clone(), as_of))
}

fn member(value: &str) -> Result<SnapshotRoot, String> {
    let (repo, directory) = value
        .split_once('=')
        .filter(|(repo, directory)| !repo.is_empty() && !directory.is_empty())
        .ok_or_else(|| format!("--repo `{value}` is not ORG/NAME=DIR"))?;
    Ok(SnapshotRoot {
        snapshot: QueryMember {
            repo: repo.to_owned(),
            revision: "working-tree".to_owned(),
            coverage: Coverage::Complete,
        },
        observation: None,
        root: Some(PathBuf::from(directory)),
    })
}
