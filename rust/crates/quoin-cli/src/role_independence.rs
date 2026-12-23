// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `quoin role-independence` (FR-299): the arguments and the two renderings of
//! the report of `agent-ix-role-independence`.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use agent_ix_role_independence::{
    ApprovalTrail, IndependencePolicy, ReleaseRoles, Report, evaluate,
};
use clap::{Arg, ArgAction, ArgMatches, Command, value_parser};
use ix_cli_kit::exit::Outcome;
use ix_trace_rs::implements;
use quoin_cli_support::core_runtime::settings;
use quoin_core::protocol::Response;
use quoin_quire::role_records::{self, RoleRecords};
use quoin_quire::{ModuleRoot, ModuleSelection};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::{ShellError, ShellOutput};

pub(crate) const ABOUT: &str =
    "Report who held each role in a release and which independence rules are not met.";

/// The most bytes read from one approval trail.
const MAX_TRAIL_BYTES: u64 = 8 * 1024 * 1024;

pub(crate) fn command() -> Command {
    let path = |name: &'static str, value: &'static str| {
        Arg::new(name)
            .long(name)
            .value_name(value)
            .value_parser(value_parser!(PathBuf))
    };
    Command::new("role-independence")
        .about(ABOUT)
        .arg(
            Arg::new("document")
                .value_name("DOCUMENT")
                .value_parser(value_parser!(PathBuf))
                .required(true)
                .help("The release_roles document, below spec/ of the scope"),
        )
        .arg(path("scope", "DIR").help("Repository that holds the records [default: .]"))
        .arg(
            path("trail", "FILE")
                .action(ArgAction::Append)
                .help("An approval-trail result of Engineering Assurance. Repeat for each record"),
        )
        .arg(
            path("module", "DIR")
                .action(ArgAction::Append)
                .help("Exact module root. Repeat for each module [default: the installed modules]"),
        )
        .arg(
            Arg::new("json")
                .long("json")
                .action(ArgAction::SetTrue)
                .help("Print the report as JSON"),
        )
        .arg(
            Arg::new("strict")
                .long("strict")
                .action(ArgAction::SetTrue)
                .help("Exit 1 unless the outcome is met"),
        )
        .after_long_help(concat!(
            "The document references its independence_policy with one `references`\n",
            "relationship. Exit 2 and no report: a document or a trail is refused.\n",
            "The report shows the digest of each approved record and cannot tell that a\n",
            "trail belongs to another release.",
        ))
}

/// The inputs give no report.
fn refused(message: &str) -> ShellError {
    ShellError {
        message: format!("    Error: {message}"),
        exit: Outcome::Refused.code(),
        stream: ShellOutput::Stderr,
    }
}

#[implements("FR-299-AC-1", "FR-299-AC-2", "FR-299-AC-3")]
pub(crate) fn run(matches: &ArgMatches) -> Result<Response, ShellError> {
    let document = matches
        .get_one::<PathBuf>("document")
        .ok_or_else(|| refused("a release_roles document is required"))?;
    let scope = matches
        .get_one::<PathBuf>("scope")
        .map_or_else(|| Path::new("."), PathBuf::as_path);
    let modules = matches
        .get_many::<PathBuf>("module")
        .into_iter()
        .flatten()
        .map(ModuleRoot::open)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| refused(&error.to_string()))?;
    let selection = if modules.is_empty() {
        ModuleSelection::ScopeOrAmbient(settings().ix_home)
    } else {
        ModuleSelection::Closed(modules)
    };
    let repository =
        quoin_config::package_from_git_config(scope).unwrap_or_else(|| "local/local".to_owned());
    let records = role_records::read(scope, &selection, &repository, document)
        .map_err(|error| refused(&error.to_string()))?;
    let trails = matches
        .get_many::<PathBuf>("trail")
        .into_iter()
        .flatten()
        .map(|path| trail(path))
        .collect::<Result<Vec<_>, _>>()?;
    let report = report(&records, &trails)?;
    let rendered = if matches.get_flag("json") {
        serde_json::to_string_pretty(&report).map_err(|error| refused(&error.to_string()))?
    } else {
        text(&report, &records)
    };
    let mut response = Response::ok(serde_json::json!({ "rendered": rendered }));
    if matches.get_flag("strict") && report.outcome != agent_ix_role_independence::Outcome::Met {
        response.outcome = Outcome::Partial;
    }
    Ok(response)
}

fn trail(path: &Path) -> Result<ApprovalTrail, ShellError> {
    let shown = path.display();
    let bytes = quoin_store::read_regular_file_bounded(path, MAX_TRAIL_BYTES)
        .map_err(|error| refused(&format!("{shown}: {error}")))?;
    serde_json::from_slice(&bytes).map_err(|error| refused(&format!("{shown}: {error}")))
}

fn typed<T: DeserializeOwned>(record: &serde_json::Value, path: &Path) -> Result<T, ShellError> {
    T::deserialize(record).map_err(|error| refused(&format!("{}: {error}", path.display())))
}

#[implements("FR-299-AC-5")]
fn report(records: &RoleRecords, trails: &[ApprovalTrail]) -> Result<Report, ShellError> {
    let policy: IndependencePolicy = typed(&records.policy, &records.policy_path)?;
    let roles: ReleaseRoles = typed(&records.roles, &records.roles_path)?;
    evaluate(&policy, &roles, trails).map_err(|error| {
        refused(&format!(
            "{}: {error}",
            snake_case(&format!("{:?}", error.code()))
        ))
    })
}

/// `RepeatedTrail` as `repeated_trail`, the form of the finding codes.
fn snake_case(name: &str) -> String {
    name.char_indices()
        .flat_map(|(index, letter)| {
            (index > 0 && letter.is_uppercase())
                .then_some('_')
                .into_iter()
                .chain(letter.to_lowercase())
        })
        .collect()
}

/// The serialized name of a code, a result or a kind of separation.
fn name<T: Serialize>(value: &T) -> String {
    serde_json::to_value(value)
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned))
        .unwrap_or_default()
}

#[implements("FR-299-AC-4")]
fn text(report: &Report, records: &RoleRecords) -> String {
    let mut out = String::new();
    // Writing to a `String` cannot fail.
    let _ = writeln!(
        out,
        "Role independence: {} {}\nOutcome: {}\nRecord: {}\nPolicy: {}\nBasis: {}",
        report.release.product,
        report.release.release,
        name(&report.outcome),
        records.roles_path.display(),
        records.policy_path.display(),
        report.basis.statement,
    );
    for item in &report.items {
        let _ = writeln!(
            out,
            "\n{} ({}): {}\n  Holders:",
            item.item,
            item.level,
            name(&item.outcome)
        );
        for holder in &item.holders {
            let _ = writeln!(
                out,
                "    {}: {} ({}, {})",
                holder.role,
                holder.person,
                holder.organisation.as_deref().unwrap_or("not listed"),
                holder.unit.as_deref().unwrap_or("not listed"),
            );
            if let Some(approval) = &holder.approval {
                let _ = writeln!(
                    out,
                    "      approval {} {}",
                    approval.record_id,
                    approval.record_digest.as_deref().unwrap_or("no trail"),
                );
                for signed in &approval.signed {
                    let _ = writeln!(
                        out,
                        "        signed {} {}: {}",
                        signed.tag.as_deref().unwrap_or("no tag"),
                        signed.claimed_at.as_deref().unwrap_or("no time"),
                        signed.meaning.join(", "),
                    );
                }
            }
        }
        let _ = writeln!(out, "  Rules:");
        for rule in &item.rules {
            let _ = writeln!(
                out,
                "    {}: {} / {}, {} [{}]",
                name(&rule.outcome),
                rule.role,
                rule.separate_from,
                name(&rule.separation),
                rule.sources.join(", "),
            );
        }
        let _ = writeln!(
            out,
            "  Findings:{}",
            if item.findings.is_empty() {
                " none"
            } else {
                ""
            }
        );
        for finding in &item.findings {
            let _ = writeln!(
                out,
                "    {} ({}): {}",
                name(&finding.code),
                name(&finding.code.outcome()),
                finding.message,
            );
        }
    }
    let _ = writeln!(out, "\nSources:");
    for source in &report.sources {
        let _ = writeln!(
            out,
            "  {}: {}, {}, read {}",
            source.source, source.publisher, source.address, source.read_on
        );
    }
    out.push_str(
        "\nThis report says which rules of the policy are met. It does not say that a person is independent.",
    );
    out
}
