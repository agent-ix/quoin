// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `quoin crosswalk`: crosswalks between installed clause sets, listed and
//! used to suggest mappings a person confirms or rejects (FR-243, FR-264).
//! A crosswalk never counts as evidence.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use clap::{Arg, ArgAction, ArgMatches, Command};
use ix_cli_kit::exit::Outcome;
use quoin_core::protocol::{Diagnostic, Response, canonical_json};
use quoin_crosswalk::{
    CrosswalkError, Rejection, confirm, escape, load, mapped_records, read_rejections, reject,
    render_suggestions, suggest,
};

/// The one-line summary, shared by the grammar and the root help catalogue.
pub(crate) const ABOUT: &str =
    "List crosswalks between clause sets and suggest mappings for a person to confirm.";

fn module_arg() -> Arg {
    Arg::new("module")
        .long("module")
        .value_name("DIR")
        .action(ArgAction::Append)
        .help("A module root whose clause sets are read; repeat to add. Without it the installed modules are read")
}

fn json_arg() -> Arg {
    Arg::new("json")
        .long("json")
        .action(ArgAction::SetTrue)
        .help("Emit JSON instead of Markdown")
}

fn one(name: &'static str, value: &'static str, help: &'static str) -> Arg {
    Arg::new(name).long(name).value_name(value).help(help)
}

pub(crate) fn command() -> Command {
    Command::new("crosswalk")
        .about(ABOUT)
        .subcommand_required(true)
        .subcommand(
            Command::new("list")
                .about("List every crosswalk entry of the clause sets, with whether both ends resolve")
                .arg(module_arg())
                .arg(one("set", "KEY", "Only entries from or to this authority/id@version"))
                .arg(json_arg()),
        )
        .subcommand(
            Command::new("suggest")
                .about("Suggest mappings that crosswalks relate to the mappings records already hold")
                .arg(module_arg())
                .arg(one("repo", "DIR", "The repository").default_value("."))
                .arg(one("scope", "DIR", "The records directory inside the repository").default_value("spec"))
                .arg(json_arg()),
        )
        .subcommand(
            Command::new("confirm")
                .about("Add a mapping row to a record's Mappings table; it then needs its own evidence")
                .arg(one("record", "FILE", "The record file").required(true))
                .arg(one("set", "KEY", "The clause set key").required(true))
                .arg(one("clause", "ID", "The clause id").required(true)),
        )
        .subcommand(
            Command::new("reject")
                .about("Record that a person rejected a suggested mapping")
                .arg(one("repo", "DIR", "The repository").default_value("."))
                .arg(one("record", "ID", "The record id").required(true))
                .arg(one("set", "KEY", "The clause set key").required(true))
                .arg(one("clause", "ID", "The clause id").required(true))
                .arg(one("by", "NAME", "Who rejects it").required(true))
                .arg(one("reason", "TEXT", "Why").required(true)),
        )
}

fn refused(error: &CrosswalkError) -> Response {
    Response {
        payload: serde_json::Value::Null,
        diagnostics: vec![Diagnostic {
            code: error.code().to_owned(),
            message: error.to_string(),
            context: BTreeMap::new(),
        }],
        outcome: Outcome::Refused,
    }
}

fn roots(arguments: &ArgMatches) -> Vec<PathBuf> {
    let named = arguments
        .get_many::<String>("module")
        .into_iter()
        .flatten()
        .map(PathBuf::from)
        .collect::<Vec<_>>();
    if !named.is_empty() {
        return named;
    }
    let home = std::env::var_os("IX_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".ix")));
    let Some(Ok(entries)) = home.map(|home| std::fs::read_dir(home.join("filament/modules")))
    else {
        return Vec::new();
    };
    let mut paths = entries
        .flatten()
        .map(|entry| entry.path())
        .collect::<Vec<_>>();
    paths.sort_unstable();
    paths
}

fn text<'a>(arguments: &'a ArgMatches, name: &str) -> &'a str {
    arguments.get_one::<String>(name).map_or("", String::as_str)
}

pub(crate) fn run(arguments: &ArgMatches) -> Result<Response, String> {
    let outcome = match arguments.subcommand() {
        Some(("list", selected)) => list(selected),
        Some(("suggest", selected)) => suggestions(selected),
        Some(("confirm", selected)) => confirmed(selected),
        Some(("reject", selected)) => rejected(selected),
        _ => return Err("an unknown crosswalk command reached dispatch".to_owned()),
    };
    match outcome {
        Ok(rendered) => Ok(Response::ok(serde_json::json!({ "rendered": rendered }))),
        Err(error) => Ok(refused(&error)),
    }
}

fn list(arguments: &ArgMatches) -> Result<String, CrosswalkError> {
    let crosswalks = load(&roots(arguments))?;
    let set = arguments.get_one::<String>("set");
    let entries = crosswalks
        .entries
        .into_iter()
        .filter(|entry| set.is_none_or(|set| &entry.from_set == set || &entry.to_set == set))
        .collect::<Vec<_>>();
    if arguments.get_flag("json") {
        return canonical_json(&entries)
            .map(|json| format!("{json}\n"))
            .map_err(|error| CrosswalkError::BadInput(error.to_string()));
    }
    let mut out = String::from(
        "# Crosswalks\n\nCrosswalks relate clauses for reading; they never count as evidence for either clause.\n\n",
    );
    if entries.is_empty() {
        out.push_str("No crosswalks.\n");
        return Ok(out);
    }
    out.push_str("| From set | Clause | To set | Clause | Relation | Resolution |\n|---|---|---|---|---|---|\n");
    for entry in &entries {
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} | {} | {} |",
            escape(&entry.from_set),
            escape(&entry.from_clause),
            escape(&entry.to_set),
            escape(&entry.to_clause),
            escape(&entry.relation),
            escape(&entry.resolution)
        );
    }
    Ok(out)
}

fn suggestions(arguments: &ArgMatches) -> Result<String, CrosswalkError> {
    let crosswalks = load(&roots(arguments))?;
    let repo = PathBuf::from(text(arguments, "repo"));
    let records = mapped_records(&repo.join(text(arguments, "scope")))?;
    let rejections = read_rejections(&repo)?;
    let mut found = suggest(&records, &crosswalks, &rejections);
    for suggestion in &mut found {
        if let Ok(relative) = Path::new(&suggestion.path).strip_prefix(&repo) {
            suggestion.path = relative.display().to_string();
        }
    }
    if arguments.get_flag("json") {
        return canonical_json(&found)
            .map(|json| format!("{json}\n"))
            .map_err(|error| CrosswalkError::BadInput(error.to_string()));
    }
    Ok(render_suggestions(&found))
}

fn confirmed(arguments: &ArgMatches) -> Result<String, CrosswalkError> {
    let path = PathBuf::from(text(arguments, "record"));
    let before = std::fs::read_to_string(&path)
        .map_err(|error| CrosswalkError::BadInput(format!("{}: {error}", path.display())))?;
    let after = confirm(&before, text(arguments, "set"), text(arguments, "clause"))?;
    std::fs::write(&path, after)
        .map_err(|error| CrosswalkError::BadInput(format!("{}: {error}", path.display())))?;
    Ok(format!(
        "Added {} {} to the Mappings of {}. Record its evidence and an attested discharge fact before it counts.\n",
        text(arguments, "set"),
        text(arguments, "clause"),
        path.display()
    ))
}

fn rejected(arguments: &ArgMatches) -> Result<String, CrosswalkError> {
    let repo = PathBuf::from(text(arguments, "repo"));
    reject(
        &repo,
        Rejection {
            record: text(arguments, "record").to_owned(),
            set: text(arguments, "set").to_owned(),
            clause: text(arguments, "clause").to_owned(),
            by: text(arguments, "by").to_owned(),
            reason: text(arguments, "reason").to_owned(),
        },
    )?;
    Ok(format!("Recorded in {}\n", quoin_crosswalk::REJECTIONS))
}
