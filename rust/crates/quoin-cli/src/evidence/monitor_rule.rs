// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `quoin evidence monitor-rule`: write the monitor rule of one data-flow rule,
//! or say whether the written files are still the ones that the model gives
//! (FR-281). `agent_ix_flow_monitor` decides both; this handles the files.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use agent_ix_flow_monitor::{Date, REQUEST_FILE, RULE_FILE, check, generate};
use clap::{Arg, ArgAction, ArgMatches, Command};
use ix_cli_kit::exit::Outcome;
use ix_trace_rs::implements;
use quoin_core::protocol::Response;
use serde_json::json;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use super::{bounded_input, required};

/// The most bytes of a flow report.
const LARGEST_REPORT: u64 = 80 * 1024 * 1024;

const ABOUT: &str = "Write the monitor rule of a data-flow rule, or check that it is up to date";
const LONG_ABOUT: &str = "Write the monitor rule of a data-flow rule, or check that it is up to date.

Reads the output of `quire relations --flow --json` for a model and writes the two files that `quoin evidence monitor --record sink-write` needs for one rule in it: rule.fsl and request.json. The files hold facts of the model. Write them again when the model changes.

A control that the rule of the report does not accept on the evaluation date, such as a rejected or expired one, gives no safeguard. The date is that of --evaluation-date, or else the current day in UTC. A file written for an earlier day can differ with --check on a later one.

Exit code 0: the files were written or, with --check, are up to date. Exit code 1: with --check, a file is missing or differs; or the command refused, and says why on stderr. A refusal writes nothing.";

pub(super) fn command() -> Command {
    let argument = |name: &'static str, value: &'static str, help: &'static str| {
        Arg::new(name)
            .long(name)
            .value_name(value)
            .help(help)
            .required(true)
    };
    Command::new("monitor-rule")
        .about(ABOUT)
        .long_about(LONG_ABOUT)
        .arg(argument(
            "flow-report",
            "FILE",
            "Output of `quire relations --flow --json`. With -, it comes from stdin.",
        ))
        .arg(argument(
            "rule",
            "NAME",
            "Name of the data-flow rule in the report.",
        ))
        .arg(argument(
            "out",
            "DIR",
            "Directory of rule.fsl and request.json, one directory for each rule.",
        ))
        .arg(
            Arg::new("check")
                .long("check")
                .action(ArgAction::SetTrue)
                .help("Write nothing. Exit 1 when a file is missing or differs."),
        )
        .arg(
            Arg::new("evaluation-date")
                .long("evaluation-date")
                .value_name("YYYY-MM-DD")
                .help("Day, in UTC, on which a control has to be in force to count. Without it, today."),
        )
}

/// Write the two files, or compare them.
#[implements("FR-281-AC-1", "FR-281-AC-2", "FR-281-AC-3", "FR-281-AC-6")]
pub(super) fn run(arguments: &ArgMatches) -> Result<Response, String> {
    let source = required(arguments, "flow-report")?;
    let name = required(arguments, "rule")?;
    let out = PathBuf::from(required(arguments, "out")?);
    let on = evaluation_date(arguments.get_one::<String>("evaluation-date"))?;
    let report = String::from_utf8(bounded_input(&source, LARGEST_REPORT)?)
        .map_err(|_| format!("--flow-report {source}: no UTF-8 text"))?;
    if !arguments.get_flag("check") {
        let files = generate(&report, &name, on).map_err(|error| error.to_string())?;
        let files = [(RULE_FILE, files.rule), (REQUEST_FILE, files.request)];
        write(&out, &files).map_err(|error| format!("--out {}: {error}", out.display()))?;
        return Ok(said(&out, &[RULE_FILE, REQUEST_FILE], "wrote", Outcome::Ok));
    }
    let (rule, request) = (existing(&out, RULE_FILE)?, existing(&out, REQUEST_FILE)?);
    let differing = check(&report, &name, on, rule.as_deref(), request.as_deref())
        .map_err(|error| error.to_string())?;
    if differing.is_empty() {
        let rendered = format!("up to date: {}", out.display());
        return Ok(Response::ok(json!({ "rendered": rendered })));
    }
    Ok(said(
        &out,
        &differing,
        "missing or not what the model gives now:",
        Outcome::Partial,
    ))
}

/// The day of `--evaluation-date`, or the current day in UTC.
fn evaluation_date(stated: Option<&String>) -> Result<Date, String> {
    let Some(day) = stated else {
        return Ok(OffsetDateTime::now_utc().date());
    };
    OffsetDateTime::parse(&format!("{day}T00:00:00Z"), &Rfc3339)
        .map(OffsetDateTime::date)
        .map_err(|_| format!("--evaluation-date {day}: no date as YYYY-MM-DD"))
}

/// A line for each file.
fn said(out: &Path, files: &[&str], what: &str, outcome: Outcome) -> Response {
    let lines: Vec<String> = files
        .iter()
        .map(|file| format!("{what} {}", out.join(file).display()))
        .collect();
    Response {
        outcome,
        ..Response::ok(json!({ "rendered": lines.join("\n") }))
    }
}

/// Write each file beside its place and move it there, so that nobody reads half
/// of one. A directory in the place of either is refused before anything is written.
fn write(out: &Path, files: &[(&str, String)]) -> std::io::Result<()> {
    for (name, _) in files {
        if std::fs::symlink_metadata(out.join(name)).is_ok_and(|found| found.is_dir()) {
            let cause = format!("{name} is a directory");
            return Err(std::io::Error::new(ErrorKind::IsADirectory, cause));
        }
    }
    std::fs::create_dir_all(out)?;
    let staging = tempfile::Builder::new()
        .prefix(".monitor-rule-")
        .tempdir_in(out)?;
    for (name, text) in files {
        std::fs::write(staging.path().join(name), text)?;
    }
    for (name, _) in files {
        std::fs::rename(staging.path().join(name), out.join(name))?;
    }
    Ok(())
}

/// The bytes of a file, or `None` where there is none.
fn existing(out: &Path, name: &str) -> Result<Option<Vec<u8>>, String> {
    let path = out.join(name);
    match std::fs::read(&path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("cannot read {}: {error}", path.display())),
    }
}
