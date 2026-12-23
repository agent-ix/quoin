// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Quoin adapters for formal-rule status and coverage (FR-188, FR-190).

use clap::{Arg, ArgAction, ArgMatches, Command};
use quoin_core::protocol::Response;

pub(crate) use quoin_cli_support::formal_rules::status_report_with_modules;
use quoin_cli_support::formal_rules::{run_status, status_command, trust_arguments};

pub(crate) fn command() -> Command {
    Command::new("formal-rules")
        .about("Read formal-rule approval state from signed git commits")
        .subcommand_required(true)
        .subcommand(status_command())
        .subcommand(
            crate::formal_rules_coverage::command()
                .args(trust_arguments())
                .arg(Arg::new("module").long("module").action(ArgAction::Append))
                .arg(
                    Arg::new("run-observation")
                        .long("run-observation")
                        .action(ArgAction::Append)
                        .num_args(1)
                        .value_name("FILE"),
                )
                .args(crate::analysis_evidence::host_arguments())
                .arg(crate::analysis_evidence::signet_signer_argument()),
        )
}

pub(crate) fn run(matches: &ArgMatches) -> Result<Response, crate::ShellError> {
    match matches.subcommand() {
        Some(("status", args)) => run_status(args).map_err(|error| crate::ShellError {
            message: format!("    Error: {error}"),
            exit: error.outcome().code(),
            stream: crate::ShellOutput::Stderr,
        }),
        Some(("coverage", args)) => {
            crate::formal_rules_coverage::run(args).map_err(crate::ShellError::unavailable_invalid)
        }
        _ => Err(crate::ShellError::usage(
            "an unknown formal-rules command reached dispatch",
        )),
    }
}
