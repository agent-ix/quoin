// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `quoin dossier evidence-check`: the missing, unconfirmed and stale items
//! of a submission report and the tracker actions for them (FR-265).

use std::collections::BTreeMap;

use clap::{Arg, ArgMatches, Command};
use ix_cli_kit::exit::Outcome;
use quoin_core::protocol::{Diagnostic, Response, canonical_json};
use quoin_evidence_check::{CheckError, check, items_from_impact, items_from_report, open_issues};

/// The largest input read, in bytes.
const MAX_INPUT_BYTES: u64 = 16 * 1024 * 1024;

fn one(name: &'static str, value: &'static str, help: &'static str) -> Arg {
    Arg::new(name).long(name).value_name(value).help(help)
}

pub(crate) fn command() -> Command {
    Command::new("evidence-check")
        .about("List a submission report's missing, unconfirmed and stale items and the tracker issues to open or close")
        .arg(one("submission", "NAME", "The submission profile name, written into each issue").required(true))
        .arg(one("report", "FILE", "The `dossier check --submission ... --json` report").required(true))
        .arg(one("impact", "FILE", "A `quoin impact --json` report whose stale and missing clauses are added"))
        .arg(one("open", "FILE", "JSON list of {key, id} for the tracker issues already open"))
}

fn read(path: &str) -> Result<String, CheckError> {
    let size = std::fs::metadata(path)
        .map_err(|error| CheckError::BadInput(format!("{path}: {error}")))?
        .len();
    if size > MAX_INPUT_BYTES {
        return Err(CheckError::BadInput(format!(
            "{path}: over {MAX_INPUT_BYTES} bytes"
        )));
    }
    std::fs::read_to_string(path).map_err(|error| CheckError::BadInput(format!("{path}: {error}")))
}

fn evaluate(arguments: &ArgMatches) -> Result<String, CheckError> {
    let text = |name: &str| arguments.get_one::<String>(name).map(String::as_str);
    let mut items = items_from_report(&read(text("report").unwrap_or_default())?)?;
    if let Some(path) = text("impact") {
        items.extend(items_from_impact(&read(path)?)?);
    }
    let open = match text("open") {
        Some(path) => open_issues(&read(path)?)?,
        None => Vec::new(),
    };
    let result = check(text("submission").unwrap_or_default(), items, &open);
    canonical_json(&result)
        .map(|json| format!("{json}\n"))
        .map_err(|error| CheckError::BadInput(error.to_string()))
}

pub(crate) fn run(arguments: &ArgMatches) -> Response {
    match evaluate(arguments) {
        Ok(rendered) => Response::ok(serde_json::json!({ "rendered": rendered })),
        Err(error) => Response {
            payload: serde_json::Value::Null,
            diagnostics: vec![Diagnostic {
                code: error.code().to_owned(),
                message: error.to_string(),
                context: BTreeMap::new(),
            }],
            outcome: Outcome::Refused,
        },
    }
}
