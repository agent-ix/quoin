// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Evidence command arguments and record formatting shared by Quoin consumers (FR-030).

use clap::{Arg, ArgAction, ArgMatches};
use ix_trace_rs::implements;
use time::OffsetDateTime;

pub mod audit;
pub(crate) mod external;
pub mod request_signature;

/// Select the repository whose evidence is read or written.
#[must_use]
pub fn repo_arg() -> Arg {
    Arg::new("repo").long("repo").default_value(".")
}
/// Request the command's JSON output.
#[must_use]
pub fn json_arg() -> Arg {
    Arg::new("json").long("json").action(ArgAction::SetTrue)
}
/// Read a required string argument, or describe the missing flag.
///
/// # Errors
///
/// Returns an error when the named string argument is absent.
pub fn required(arguments: &ArgMatches, name: &str) -> Result<String, String> {
    arguments
        .get_one::<String>(name)
        .cloned()
        .ok_or_else(|| format!("--{name} is required"))
}

/// Format evidence timestamps in UTC with millisecond precision.
///
/// # Errors
///
/// Returns an error if the timestamp cannot be formatted.
#[implements("FR-030-AC-28")]
pub fn canonical_timestamp(now: OffsetDateTime) -> Result<String, String> {
    let milliseconds = (now.nanosecond() / 1_000_000) * 1_000_000;
    let timestamp = now
        .replace_nanosecond(milliseconds)
        .map_err(|error| error.to_string())?;
    let format = time::format_description::parse_borrowed::<3>(
        "[year]-[month]-[day]T[hour]:[minute]:[second].[subsecond digits:3]Z",
    )
    .map_err(|error| error.to_string())?;
    timestamp
        .to_offset(time::UtcOffset::UTC)
        .format(&format)
        .map_err(|error| error.to_string())
}
