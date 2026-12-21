// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `quoin clock`: the reports a CRA, NIS2 or CIP-008 case asks for, when each
//! is due and what each must contain (FR-262).

use std::collections::BTreeMap;

use clap::{Arg, ArgAction, ArgMatches, Command};
use ix_cli_kit::exit::Outcome;
use quoin_clock::{RecordStatus, read_record_with_pack_root, render_markdown};
use quoin_core::protocol::{Diagnostic, Response, canonical_json};

/// The one-line summary, shared by the grammar and the root help catalogue.
pub(crate) const ABOUT: &str =
    "List the reports a CRA, NIS2 or CIP-008 case asks for and when each is due.";

/// The largest case or incident file read, in bytes.
const MAX_INPUT_BYTES: u64 = 1024 * 1024;

pub(crate) fn command() -> Command {
    Command::new("clock")
        .about(ABOUT)
        .arg(
            Arg::new("case")
                .value_name("INCIDENT")
                .index(1)
                .required(true)
                .help("Incident id; reads spec/incidents/<id>.md from the current directory"),
        )
        .arg(
            Arg::new("incident")
                .long("incident")
                .value_name("FILE")
                .help("Incident record file (defaults to spec/incidents/<id>.md)"),
        )
        .arg(
            Arg::new("pack-module")
                .long("pack-module")
                .value_name("DIR")
                .help("Module installation root (defaults to IX_FILAMENT_MODULES_PATH or IX_HOME)"),
        )
        .arg(
            Arg::new("as-of").long("as-of").value_name("INSTANT").help(
                "Override the read instant, YYYY-MM-DDTHH:MM[:SS]Z (defaults to current UTC)",
            ),
        )
        .arg(
            Arg::new("json")
                .long("json")
                .action(ArgAction::SetTrue)
                .help("Emit the quoin.reporting-clock/v1 result as JSON instead of Markdown"),
        )
}

fn refused(code: &str, message: String) -> Response {
    Response {
        payload: serde_json::Value::Null,
        diagnostics: vec![Diagnostic {
            code: code.to_owned(),
            message,
            context: BTreeMap::new(),
        }],
        outcome: Outcome::Refused,
    }
}

fn read_file(path: &str) -> Result<String, String> {
    let size = std::fs::metadata(path)
        .map_err(|error| format!("{path}: {error}"))?
        .len();
    if size > MAX_INPUT_BYTES {
        return Err(format!("{path}: over {MAX_INPUT_BYTES} bytes"));
    }
    std::fs::read_to_string(path).map_err(|error| format!("{path}: {error}"))
}

pub(crate) fn run(arguments: &ArgMatches) -> Result<Response, String> {
    let text = |name: &str| arguments.get_one::<String>(name).map(String::as_str);
    let incident_id = text("case").unwrap_or_default();
    let default_path = format!("spec/incidents/{incident_id}.md");
    let incident_path = text("incident").unwrap_or(&default_path);
    let record_text = match read_file(incident_path) {
        Ok(text) => text,
        Err(message) => return Ok(refused("clock.bad_input", message)),
    };
    let as_of = text("as-of").map(str::to_owned).unwrap_or_else(current_utc);
    let pack_module = text("pack-module").map(std::path::Path::new);
    match read_record_with_pack_root(&record_text, &as_of, pack_module) {
        Ok(result) => {
            if result.incident != incident_id {
                return Ok(refused(
                    "clock.bad_input",
                    format!(
                        "requested incident {incident_id}, but {incident_path} contains {}",
                        result.incident
                    ),
                ));
            }
            if result.status == RecordStatus::Unresolved {
                let rendered = if arguments.get_flag("json") {
                    format!(
                        "{}\n",
                        canonical_json(&result).map_err(|error| error.to_string())?
                    )
                } else {
                    format!(
                        "# Reporting clock for {}\n\nUnresolved: {}. Record the regime applicability decision, decision maker, and aware-at time in `## Reporting clock`.\n",
                        result.incident,
                        result.unresolved.join(", ")
                    )
                };
                return Ok(Response::ok(serde_json::json!({ "rendered": rendered })));
            }
            let rendered = if arguments.get_flag("json") {
                format!(
                    "{}\n",
                    canonical_json(&result).map_err(|error| error.to_string())?
                )
            } else {
                result
                    .clock
                    .as_ref()
                    .map(render_markdown)
                    .unwrap_or_default()
            };
            Ok(Response::ok(serde_json::json!({ "rendered": rendered })))
        }
        Err(error) => Ok(refused(error.code(), error.to_string())),
    }
}

fn current_utc() -> String {
    let now = time::OffsetDateTime::now_utc();
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        now.year(),
        u8::from(now.month()),
        now.day(),
        now.hour(),
        now.minute(),
        now.second()
    )
}
