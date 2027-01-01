// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

use std::io::Read;

use clap::{ArgMatches, Command};
use ix_trace_rs::implements;
use quoin_core::error::{CoreError, CoreErrorCode};
use quoin_core::protocol::{Response, canonical_json};

const REQUEST_BYTES: usize = 32 * 1024;

pub(crate) fn command() -> Command {
    Command::new("design-approval")
        .about("Submit and read exact M02 specification and design events")
        .subcommand_required(true)
        .subcommand(
            Command::new("submit")
                .about("Submit an original enrolled Git input from JSON on stdin"),
        )
        .subcommand(
            Command::new("apply")
                .about("Apply an original Board event identified by JSON on stdin"),
        )
        .subcommand(
            Command::new("current")
                .about("Read the current governing revision identified by JSON on stdin"),
        )
        .subcommand(
            Command::new("receipt")
                .about("Read an immutable input or outcome identified by JSON on stdin"),
        )
        .subcommand(
            Command::new("reconcile")
                .about("Resume the original attempt or complete retirement from JSON on stdin"),
        )
}

#[implements("FR-311-AC-2")]
pub(crate) fn run(arguments: &ArgMatches, input: impl Read) -> Response {
    result(arguments, input).unwrap_or_else(|error| Response::refusal(&error))
}

fn result(arguments: &ArgMatches, input: impl Read) -> Result<Response, CoreError> {
    let operation = match arguments.subcommand_name() {
        Some("submit") => "design_approval.submit",
        Some("apply") => "design_approval.apply",
        Some("current") => "design_approval.current",
        Some("receipt") => "design_approval.receipt",
        Some("reconcile") => "design_approval.reconcile",
        _ => {
            return Err(CoreError::new(
                CoreErrorCode::BadUsage,
                "expected a design-approval operation",
            ));
        }
    };
    let mut bytes = Vec::new();
    input
        .take(u64::try_from(REQUEST_BYTES + 1).unwrap_or(u64::MAX))
        .read_to_end(&mut bytes)
        .map_err(|error| CoreError::new(CoreErrorCode::Io, error.to_string()))?;
    if bytes.len() > REQUEST_BYTES {
        return Err(CoreError::new(
            CoreErrorCode::Refused,
            "design-approval request exceeds 32 KiB",
        ));
    }
    let parsed = quoin_core::runtime::design_approval::parse_request(&bytes)?;
    let mut response = quoin_core::runtime::dispatch(
        operation,
        &parsed,
        &quoin_cli_support::core_runtime::settings(),
    )?;
    if response.outcome.carries_payload() {
        response.payload = serde_json::json!({ "rendered": canonical_json(&response.payload)? });
    }
    Ok(response)
}
