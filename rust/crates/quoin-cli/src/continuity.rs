// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! CLI entry point for the continuity query (FR-308).

use clap::{ArgMatches, Command};
use ix_trace_rs::implements;
use quoin_core::protocol::Response;
use quoin_core::recovery::keep_going;
use quoin_quire::{PayloadLimit, payload};

use crate::recovery::{question, subject_arguments};

pub(crate) const ABOUT: &str =
    "Report what is needed to keep a process going while its systems are down.";

pub(crate) fn command() -> Command {
    subject_arguments(
        Command::new("continuity").about(ABOUT),
        "PROCESS",
        "The process: an ix:// address, or an id that one record has",
    )
    .after_long_help(concat!(
        "RESULT\n",
        "  JSON: plans holds each complete recovery plan that continues the process, with the\n",
        "  systems that are down, the workaround, its last try and steps, the work sites, the\n",
        "  minimum staff and the contacts. What is missing or cannot be trusted is in gaps, such\n",
        "  as no workaround, or a contact list that is kept only on a system that is down.\n",
        "  complete is true only without any gap. A date given to --as-of is 00:00 UTC.",
    ))
}

#[implements("FR-308-AC-1", "FR-308-AC-7")]
pub(crate) fn run(arguments: &ArgMatches) -> Result<Response, String> {
    let (corpus, process, as_of) = question(arguments)?;
    let report = keep_going(&corpus, &process, &as_of).map_err(|error| error.to_string())?;
    let rendered = payload::encode("continuity report", &report, PayloadLimit::DEFAULT)
        .map_err(|error| error.to_string())?;
    Ok(Response::ok(serde_json::json!({ "rendered": rendered })))
}
