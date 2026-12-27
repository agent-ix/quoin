// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `quoin role-independence` (FR-299): the arguments and the two renderings of
//! the report of `agent-ix-role-independence`.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::fs::OpenOptions;
use std::io::Write as IoWrite;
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
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::core_runtime::invoke;
use crate::{ShellError, ShellOutput};

pub(crate) const ABOUT: &str =
    "Report who held each role in a release and which independence rules are not met.";

/// The most bytes read from one approval trail or release history.
const MAX_INPUT_BYTES: u64 = 8 * 1024 * 1024;

const HISTORY_PROTOCOL: &str = "engineering-assurance.release-history/v1";

/// The members of a release history that say which record revisions were
/// merged for this release.
#[derive(Deserialize, Serialize)]
struct ReleaseHistory {
    protocol: String,
    records: Vec<ReleasedRecord>,
}

#[derive(Deserialize, Serialize)]
struct ReleasedRecord {
    record_id: String,
    revision: u64,
}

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
        .arg(path("release-history", "FILE").help(
            "A release-history result of Engineering Assurance. Needed when a role names an approval",
        ))
        .arg(path("evidence", "FILE").help(
            "Write a typed role_independence_report record when the outcome is met",
        ))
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
            "relationship. Exit 2 and no report: a document or a trail is refused, or an\n",
            "approval is not of the newest stored revision of a record in the release\n",
            "history.",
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

#[implements("FR-299-AC-1", "FR-299-AC-2", "FR-299-AC-3", "FR-299-AC-15")]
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
    let trail_paths: Vec<PathBuf> = matches
        .get_many::<PathBuf>("trail")
        .into_iter()
        .flatten()
        .cloned()
        .collect();
    let trails = trail_paths
        .iter()
        .map(|path| input::<ApprovalTrail>(path))
        .collect::<Result<Vec<_>, _>>()?;
    let history_path = matches.get_one::<PathBuf>("release-history");
    let history = history_path.map(|path| release_history(path)).transpose()?;
    let policy: IndependencePolicy = typed(&records.policy, &records.policy_path)?;
    let roles: ReleaseRoles = typed(&records.roles, &records.roles_path)?;
    let report = report(&policy, &roles, &trails)?;
    check_approvals(scope, &roles, &trails, history.as_ref())?;
    if let Some(destination) = matches.get_one::<PathBuf>("evidence")
        && report.outcome == agent_ix_role_independence::Outcome::Met
    {
        write_evidence(
            destination,
            scope,
            &repository,
            &records,
            &report,
            &trails,
            &trail_paths,
            history.as_ref(),
            history_path,
        )?;
    }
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

/// Write a typed record only for a report that satisfies its policy.
#[implements("FR-299-AC-15")]
fn write_evidence(
    destination: &Path,
    scope: &Path,
    repository: &str,
    records: &RoleRecords,
    report: &Report,
    trails: &[ApprovalTrail],
    trail_paths: &[PathBuf],
    history: Option<&ReleaseHistory>,
    history_path: Option<&PathBuf>,
) -> Result<(), ShellError> {
    let source = |path: &Path| -> Result<(String, String), ShellError> {
        let shown = path.display().to_string();
        let bytes = quoin_store::read_regular_file_bounded(&scope.join(path), 1024 * 1024)
            .map_err(|error| refused(&format!("{shown}: {error}")))?;
        if shown.chars().any(|c| ['|', '\n', '\r'].contains(&c)) {
            return Err(refused(&format!(
                "{shown}: source cannot be represented in the typed report"
            )));
        }
        Ok((shown, quoin_store::attachment::sha256_hex(&bytes)))
    };
    let (roles_path, roles_digest) = source(&records.roles_path)?;
    let (policy_path, policy_digest) = source(&records.policy_path)?;
    let trail_sources = trail_paths
        .iter()
        .map(|path| retained_source(scope, path))
        .collect::<Result<Vec<_>, _>>()?;
    let history_source = history_path
        .map(|path| retained_source(scope, path))
        .transpose()?;
    let roles_id = semantic_id(repository, &records.roles_id)?;
    let policy_id = semantic_id(repository, &records.policy_id)?;
    let report_json = serde_json::to_string(report).map_err(|error| refused(&error.to_string()))?;
    let approval_trails: Vec<_> = trails
        .iter()
        .map(|trail| {
            serde_json::json!({
                "protocol": trail.protocol,
                "record_id": trail.record_id,
                "record_digest": trail.record_digest,
                "complete": trail.complete,
                "entries": trail.entries.iter().map(|entry| serde_json::json!({
                    "status": entry.status,
                    "tag": entry.tag,
                    "approver": entry.approver,
                    "claimed_at": entry.claimed_at,
                    "meaning": entry.meaning,
                })).collect::<Vec<_>>(),
            })
        })
        .collect();
    let input_json = serde_json::to_string(&serde_json::json!({
        "release_roles": records.roles,
        "independence_policy": records.policy,
        "approval_trails": approval_trails,
        "trail_sources": trail_sources,
        "release_history": history,
        "release_history_source": history_source,
    }))
    .map_err(|error| refused(&error.to_string()))?;
    let identity = format!("{roles_id}:{roles_digest}:{policy_id}:{policy_digest}");
    let report_id = format!(
        "ROLE-INDEPENDENCE-REPORT-{}",
        quoin_store::attachment::sha256_hex(identity.as_bytes())
    );
    let frontmatter = serde_json::to_string_pretty(&serde_json::json!({
        "id": report_id,
        "title": "Role independence report",
        "type": "role_independence_report",
        "object": "role_independence_report",
        "outcome": "met",
        "release_roles": {
            "record": roles_id,
            "path": roles_path,
            "sha256": roles_digest,
        },
        "independence_policy": {
            "record": policy_id,
            "path": policy_path,
            "sha256": policy_digest,
        },
        "input_json": input_json,
        "report_json": report_json,
        "relationships": [
            {"target": roles_id, "type": "references"},
            {"target": policy_id, "type": "references"},
        ],
    }))
    .map_err(|error| refused(&error.to_string()))?;
    let markdown = format!(
        "---\n{frontmatter}\n---\n# [{report_id}] Role independence report\n\n## Properties\n\n| Field | Type | Multiplicity | Constraints |\n| --- | --- | --- | --- |\n| record_id | UUID | 1..1 | identity |\n"
    );
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(destination)
        .map_err(|error| refused(&format!("{}: {error}", destination.display())))?;
    if let Err(error) = file.write_all(markdown.as_bytes()) {
        let _ = std::fs::remove_file(destination);
        return Err(refused(&format!("{}: {error}", destination.display())));
    }
    Ok(())
}

/// Qualify a document's local id with the owning repository so typed source
/// references use the `SemanticId` form required by the safety module.
fn semantic_id(repository: &str, record_id: &str) -> Result<String, ShellError> {
    let id = format!("ix://{repository}/{record_id}");
    let Some((owner, path)) = id
        .strip_prefix("ix://")
        .and_then(|value| value.split_once('/'))
    else {
        return Err(refused("the source repository cannot form a semantic id"));
    };
    let mut owner_chars = owner.chars();
    let owner_start = owner_chars
        .next()
        .is_some_and(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit());
    let owner_rest = owner_chars
        .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || matches!(ch, '.' | '_' | '-'));
    let mut path_chars = path.chars();
    let path_start = path_chars
        .next()
        .is_some_and(|ch| ch.is_ascii_alphanumeric());
    let path_rest = path_chars
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '~' | ':' | '/' | '-'));
    if !owner_start || !owner_rest || !path_start || !path_rest {
        let message = format!("source id {record_id:?} cannot be represented as a semantic id");
        return Err(refused(&message));
    }
    Ok(id)
}

/// Keep every decision input tied to a repository file that Dossier can read
/// at the same commit as the two role records.
fn retained_source(scope: &Path, path: &Path) -> Result<serde_json::Value, ShellError> {
    let root = scope
        .canonicalize()
        .map_err(|error| refused(&format!("{}: {error}", scope.display())))?;
    let absolute = if path.is_absolute() {
        path.canonicalize()
    } else {
        scope.join(path).canonicalize()
    }
    .map_err(|error| refused(&format!("{}: {error}", path.display())))?;
    let relative = absolute
        .strip_prefix(&root)
        .map_err(|_| refused("decision input must be inside the repository scope"))?;
    let relative = relative
        .to_str()
        .ok_or_else(|| refused("decision input path is not UTF-8"))?
        .replace('\\', "/");
    if !relative.starts_with("spec/")
        || relative
            .split('/')
            .any(|part| matches!(part, "" | "." | ".."))
        || relative.chars().any(char::is_control)
    {
        return Err(refused("decision input must be a retained spec/ file"));
    }
    let bytes = quoin_store::read_regular_file_bounded(&absolute, MAX_INPUT_BYTES)
        .map_err(|error| refused(&format!("{relative}: {error}")))?;
    Ok(serde_json::json!({
        "path": relative,
        "sha256": quoin_store::attachment::sha256_hex(&bytes),
    }))
}

fn input<T: DeserializeOwned>(path: &Path) -> Result<T, ShellError> {
    let shown = path.display();
    let bytes = quoin_store::read_regular_file_bounded(path, MAX_INPUT_BYTES)
        .map_err(|error| refused(&format!("{shown}: {error}")))?;
    serde_json::from_slice(&bytes).map_err(|error| refused(&format!("{shown}: {error}")))
}

fn release_history(path: &Path) -> Result<ReleaseHistory, ShellError> {
    let history: ReleaseHistory = input(path)?;
    if history.protocol != HISTORY_PROTOCOL {
        return Err(refused(&format!(
            "{}: the protocol is {}, not {HISTORY_PROTOCOL}",
            path.display(),
            history.protocol
        )));
    }
    Ok(history)
}

/// Refuse an approval that is not of the newest stored revision of a change
/// record that was merged for this release.
#[implements("FR-299-AC-8", "FR-299-AC-9", "FR-299-AC-14")]
fn check_approvals(
    scope: &Path,
    roles: &ReleaseRoles,
    trails: &[ApprovalTrail],
    history: Option<&ReleaseHistory>,
) -> Result<(), ShellError> {
    let approvals: BTreeSet<&str> = roles
        .roles
        .iter()
        .map(|holder| holder.approval.as_str())
        .filter(|approval| !approval.trim().eq_ignore_ascii_case("none"))
        .collect();
    // Every record and digest first, so that an absent history hides neither.
    let mut stored = Vec::new();
    for record in approvals {
        let revision = newest_revision(scope, record)?.ok_or_else(|| {
            refused(&format!(
                "record_not_stored: {record} has no revision below spec/evidence/change-assurance/records/"
            ))
        })?;
        let digest = record_digest(scope, record, revision)?;
        if let Some(trail) = trails
            .iter()
            .find(|trail| trail.record_id == record && trail.record_digest != digest)
        {
            return Err(refused(&format!(
                "record_digest_mismatch: the trail of {record} is over {}, and revision {revision}, the newest stored, is {digest}",
                trail.record_digest
            )));
        }
        stored.push((record, revision));
    }
    for (record, revision) in stored {
        let history = history.ok_or_else(|| {
            refused(&format!(
                "release_history_missing: a role names {record}; pass --release-history"
            ))
        })?;
        // The release holds what its history lists, so this checkout is older.
        if let Some(newer) = history
            .records
            .iter()
            .filter(|released| released.record_id == record && released.revision > revision)
            .map(|released| released.revision)
            .max()
        {
            return Err(refused(&format!(
                "stored_record_outdated: the release history lists revision {newer} of {record}, and the newest stored is revision {revision}"
            )));
        }
        if !history
            .records
            .iter()
            .any(|released| released.record_id == record && released.revision == revision)
        {
            return Err(refused(&format!(
                "approval_not_in_release: the release history does not list revision {revision} of {record}"
            )));
        }
    }
    Ok(())
}

/// The highest revision of `record` stored below `scope`.
fn newest_revision(scope: &Path, record: &str) -> Result<Option<u64>, ShellError> {
    let first = quoin_store::store::record_path(scope, record, 1);
    let Some(directory) = first.parent() else {
        return Ok(None);
    };
    let failed = |error: std::io::Error| refused(&format!("{}: {error}", directory.display()));
    let entries = match std::fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(failed(error)),
    };
    let mut newest = None;
    for entry in entries {
        let name = entry.map_err(failed)?.file_name();
        let revision = name
            .to_str()
            .and_then(|name| name.strip_suffix(".json"))
            .and_then(|stem| {
                stem.parse::<u64>()
                    .ok()
                    .filter(|revision| *revision > 0 && revision.to_string() == stem)
            });
        newest = newest.max(revision);
    }
    Ok(newest)
}

fn record_digest(scope: &Path, record: &str, revision: u64) -> Result<String, ShellError> {
    let response = invoke(
        "change_assurance.record_digest",
        &serde_json::json!({ "repo": scope, "record_id": record, "revision": revision }),
    )
    .map_err(|error| refused(&format!("{record}: {error}")))?;
    response
        .payload
        .get("record_digest")
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| refused(&format!("{record}: no record digest")))
}

fn typed<T: DeserializeOwned>(record: &serde_json::Value, path: &Path) -> Result<T, ShellError> {
    T::deserialize(record).map_err(|error| refused(&format!("{}: {error}", path.display())))
}

#[implements("FR-299-AC-5")]
fn report(
    policy: &IndependencePolicy,
    roles: &ReleaseRoles,
    trails: &[ApprovalTrail],
) -> Result<Report, ShellError> {
    evaluate(policy, roles, trails).map_err(|error| {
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
