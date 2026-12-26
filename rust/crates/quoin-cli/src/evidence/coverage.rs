// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `quoin evidence coverage`: the newest coverage record of each suite
//! (FR-290). It runs no tool and writes nothing.

use std::fmt::Write as _;
use std::path::Path;

use clap::{Arg, ArgMatches, Command};
use ix_trace_rs::implements;
use quoin_core::protocol::Response;
use quoin_evidence::DiskEvidence;
use quoin_evidence::SuiteId;
use quoin_evidence::store::{latest_coverage, latest_coverages};
use quoin_evidence::types::{Branches, Count, CoverageRecord};

use super::{json_arg, repo_arg, required};

pub(crate) fn command() -> Command {
    Command::new("coverage")
        .about("Show the newest line and branch coverage record of each suite")
        .arg(Arg::new("suite").long("suite").help("Show one suite only."))
        .arg(repo_arg().help("Repository root."))
        .arg(json_arg().help("Print the stored records."))
}

#[implements("FR-290-AC-13", "FR-290-CON-3")]
pub(crate) fn run(arguments: &ArgMatches) -> Result<Response, String> {
    let repo = required(arguments, "repo")?;
    let store = DiskEvidence::new(Path::new(&repo));
    let mut skipped = Vec::new();
    let records = match arguments.get_one::<String>("suite") {
        Some(suite) => {
            let record = latest_coverage(&store, &SuiteId::new(suite), &mut skipped)
                .map_err(|error| error.to_string())?;
            if record.is_none() && skipped.is_empty() {
                return Err(format!("suite {suite} has no coverage record"));
            }
            record.into_iter().collect()
        }
        None => latest_coverages(&store, &mut skipped).map_err(|error| error.to_string())?,
    };
    if !skipped.is_empty() {
        return Err(format!(
            "unreadable coverage records: {}",
            skipped.join(", ")
        ));
    }
    let rendered = if arguments.get_flag("json") {
        serde_json::to_string_pretty(&records).map_err(|error| error.to_string())?
    } else {
        human(&records)
    };
    Ok(Response::ok(serde_json::json!({ "rendered": rendered })))
}

fn of(count: Count) -> String {
    format!("{} of {}", count.covered, count.valid)
}

fn human(records: &[CoverageRecord]) -> String {
    if records.is_empty() {
        return "no coverage record".to_owned();
    }
    let mut text = String::new();
    for record in records {
        let _ = writeln!(
            text,
            "{} {} ({})",
            record.suite, record.timestamp, record.tool
        );
        let mut lines = Count::default();
        let mut branches = Count::default();
        for file in &record.files {
            let found = match file.branches {
                Branches::Measured(count) => {
                    branches.covered = branches.covered.saturating_add(count.covered);
                    branches.valid = branches.valid.saturating_add(count.valid);
                    of(count)
                }
                Branches::NotMeasured => "not measured".to_owned(),
            };
            lines.covered = lines.covered.saturating_add(file.lines.covered);
            lines.valid = lines.valid.saturating_add(file.lines.valid);
            let _ = writeln!(
                text,
                "  {}  lines {}  branches {found}",
                file.path,
                of(file.lines)
            );
        }
        let totals = record.stated_totals.unwrap_or_default();
        for (kind, stated, counted) in [
            ("lines", totals.lines, lines),
            ("branches", totals.branches, branches),
        ] {
            if let Some(stated) = stated {
                let _ = writeln!(
                    text,
                    "  total {kind}: stated {}, counted {}",
                    of(stated),
                    of(counted)
                );
            }
        }
    }
    text.truncate(text.trim_end().len());
    text
}
