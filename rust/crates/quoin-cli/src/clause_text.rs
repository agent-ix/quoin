// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The private reader is the only command that opens clause overlays.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::Arc;

use clap::{Arg, ArgMatches, Command};
use ix_trace_rs::implements;
use quoin_cli_support::core_runtime::config_root;
use quoin_core::protocol::Response;
use quoin_modules::{IxHome, ModuleRegistry};
use quoin_quire::clauses::{
    ClauseSet, TextOverlay, TextRights, apply_text_overlay, load_modules, parse_text_overlay,
};

mod storage;

#[implements("FR-242")]
pub(crate) fn command() -> Command {
    let action = |name: &'static str| {
        Command::new(name).arg(
            Arg::new("set")
                .long("set")
                .value_name("AUTHORITY/ID@VERSION")
                .required(true),
        )
    };
    Command::new("clauses")
        .about("Read clauses from an installed set")
        .subcommand_required(true)
        .subcommand(
            Command::new("text")
                .about("Manage your private clause text")
                .subcommand_required(true)
                .subcommand(action("init").about("Create a blank overlay outside Git work trees"))
                .subcommand(
                    action("show")
                        .about("Print private text locally")
                        .arg(Arg::new("clause").long("clause")),
                )
                .subcommand(
                    action("check")
                        .about("Report unknown and empty clauses without printing their text"),
                ),
        )
}

struct Key<'a> {
    authority: &'a str,
    id: &'a str,
    version: &'a str,
}

#[implements("FR-242-AC-2")]
fn key(raw: &str) -> Option<Key<'_>> {
    let (authority, tail) = raw.split_once('/')?;
    let (id, version) = tail.split_once('@')?;
    for part in [authority, id, version] {
        if part.trim().is_empty()
            || part.ends_with(['.', ' '])
            || part.contains(['@', '/', '\\', ':'])
            || part.chars().any(char::is_control)
        {
            return None;
        }
    }
    Some(Key {
        authority,
        id,
        version,
    })
}

#[implements("FR-242-AC-2")]
fn installed(home: &IxHome, key: &Key<'_>) -> Result<Arc<ClauseSet>, &'static str> {
    let registry =
        ModuleRegistry::read(&home.registry_path()).map_err(|_| "cannot read module registry")?;
    let directory = home.modules_dir();
    let locations = registry
        .plugins
        .iter()
        .map(|item| item.name.dir_under(&directory))
        .collect::<Vec<_>>();
    let roots = locations.iter().map(PathBuf::as_path).collect::<Vec<_>>();
    let modules = load_modules(&roots).map_err(|_| "cannot load installed modules")?;
    let mut matches = modules
        .into_iter()
        .flat_map(|module| module.clause_sets)
        .filter(|set| {
            set.authority == key.authority && set.id == key.id && set.version == key.version
        });
    let set = matches.next().ok_or("set is not installed")?;
    if matches.next().is_some() {
        return Err("set is installed more than once");
    }
    if set.rights.text != TextRights::None {
        return Err("requires rights.text: none");
    }
    Ok(set)
}

#[implements("FR-242-AC-1")]
fn template(raw: &str, set: &ClauseSet) -> String {
    // JSON string literals are valid quoted YAML scalars. Emit rows directly
    // so that no map serializer sorts the installed set's clause ids.
    let mut yaml = format!(
        "schemaVersion: clause-text-overlay-v1\nset: {}\nentries:",
        serde_json::json!(raw)
    );
    if set.clauses.is_empty() {
        yaml.push_str(" {}");
    }
    for clause in &set.clauses {
        let _ = write!(
            yaml,
            "\n  {}:\n    title: \"\"\n    text: \"\"",
            serde_json::json!(clause.id)
        );
    }
    yaml.push('\n');
    yaml
}

#[implements("FR-242-AC-4")]
fn check(set: &ClauseSet, overlay: &TextOverlay) -> String {
    let mut entries: BTreeMap<_, _> = overlay.coverage().collect();
    let missing = set
        .clauses
        .iter()
        .filter(|clause| entries.remove(clause.id.as_str()) != Some(true))
        .count();
    let mut report = format!("Clauses without text: {missing}");
    for id in entries.keys() {
        let _ = write!(report, "\nUnknown clause: {id:?}");
    }
    report
}

#[implements("FR-242-AC-3")]
fn show(
    set: &ClauseSet,
    overlay: &TextOverlay,
    selected: Option<&String>,
) -> Result<String, String> {
    let view = apply_text_overlay(set, overlay).map_err(|error| error.to_string())?;
    let mut rows = Vec::new();
    for clause in view.clauses() {
        if selected.is_some_and(|id| id != clause.id) {
            continue;
        }
        let title = clause.title.unwrap_or_default();
        let text = clause
            .text
            .filter(|value| !value.trim().is_empty())
            .unwrap_or("[no text]");
        rows.push(format!("{} {title}\n{text}", clause.id));
    }
    if rows.is_empty()
        && let Some(id) = selected
    {
        return Err(format!("Unknown clause: {id:?}"));
    }
    Ok(rows.join("\n\n"))
}

#[implements("FR-242")]
pub(crate) fn run(matches: &ArgMatches) -> Result<Response, String> {
    let (action, args) = matches
        .subcommand_matches("text")
        .and_then(ArgMatches::subcommand)
        .ok_or("expected clauses text init, show or check")?;
    let raw = args.get_one::<String>("set").ok_or("missing set key")?;
    let key = key(raw).ok_or("expected authority/id@version")?;
    let home = config_root()
        .map(IxHome::new)
        .unwrap_or_else(|| IxHome::resolve(None, std::env::home_dir().as_deref()));
    let set = installed(&home, &key).map_err(|reason| format!("{raw}: {reason}"))?;
    let file = format!("{}@{}.yaml", key.id, key.version);
    let rendered = if action == "init" {
        storage::create(home.as_path(), key.authority, &file, &template(raw, &set)).map_err(
            |_| {
                format!(
                    "{raw}: cannot create private overlay outside Git without overwriting a file"
                )
            },
        )?;
        format!("Created clause-text/{}/{file}", key.authority)
    } else {
        let bytes = storage::read(home.as_path(), key.authority, &file)
            .map_err(|_| format!("{raw}: cannot read private overlay"))?;
        let overlay = parse_text_overlay(&bytes, false)
            .map_err(|_| format!("{raw}: invalid private overlay"))?;
        if overlay.set() != raw {
            return Err(format!("{raw}: overlay set mismatch"));
        }
        if action == "check" {
            check(&set, &overlay)
        } else {
            show(&set, &overlay, args.get_one("clause"))?
        }
    };
    Ok(Response::ok(serde_json::json!({"rendered":rendered})))
}
