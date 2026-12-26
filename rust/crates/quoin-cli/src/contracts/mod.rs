// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Native, offline contract inventory and pull request summary (FR-271/FR-272).

mod changed;
mod git;
mod impact;
mod inventory;
mod json;
mod names;
mod proto;
mod shared_tests;
mod summary;
mod written;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use clap::{Arg, ArgAction, ArgMatches, Command, value_parser};
use ix_cli_kit::exit::Outcome;
use ix_trace_rs::implements;
use quoin_core::protocol::{Diagnostic, Response, canonical_json};
use quoin_graph_analysis::{
    ArtifactId, GraphInputReader, GraphLoadOptions, analyze_change_impact,
    load_graph_analysis_input,
};
use serde::Serialize;
use serde_json::Value;

use self::inventory::{Gap, GapCode, Inventory, Record, gap};
use self::names::{Named, Names};

const INVENTORY_VERSION: &str = "quoin-contract-inventory/v1";
const IMPACT_VERSION: &str = "quoin-contract-impact/v1";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
enum Side {
    Base,
    Head,
}

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
struct Site {
    side: Side,
    revision: String,
    path: String,
}

impl Site {
    fn at(side: Side, revision: &str, path: &str) -> Self {
        Self {
            side,
            revision: revision.to_owned(),
            path: path.to_owned(),
        }
    }
}

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
struct LocatedGap {
    side: Option<Side>,
    revision: Option<String>,
    #[serde(flatten)]
    gap: Gap,
}

impl LocatedGap {
    fn new(side: Side, revision: &str, gap: Gap) -> Self {
        Self {
            side: Some(side),
            revision: Some(revision.to_owned()),
            gap,
        }
    }

    fn comparison(gap: Gap) -> Self {
        Self {
            side: None,
            revision: None,
            gap,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Attribution {
    Agent,
    Other,
    Unknown,
}

impl Attribution {
    fn label(self) -> &'static str {
        match self {
            Self::Agent => "coding agent",
            Self::Other => "other account",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Serialize)]
struct InventoryOutput<'a> {
    schema_version: &'static str,
    revision: &'a str,
    complete: bool,
    records: Vec<&'a Record>,
    gaps: &'a [Gap],
}

#[derive(Serialize)]
struct Report<'a> {
    schema_version: &'static str,
    base_revision: &'a str,
    head_revision: &'a str,
    actor_id: Option<u64>,
    attribution: Attribution,
    complete: bool,
    contracts: BTreeSet<impact::Hit>,
    written: BTreeSet<written::Hit>,
    /// Changed files that can carry neither a contract nor a trace marker.
    set_aside: BTreeSet<String>,
    gaps: Vec<LocatedGap>,
}

pub(crate) fn import_args() -> Command {
    Command::new("contracts")
        .about("Import API and schema records from a Git revision")
        .arg(repo_arg())
        .arg(
            Arg::new("revision")
                .long("revision")
                .value_name("COMMIT")
                .default_value("HEAD"),
        )
}

pub(crate) fn impact_args() -> Command {
    Command::new("impact")
        .about("Report pull request impact on contracts, requirements and services")
        .arg(repo_arg())
        .arg(
            Arg::new("base")
                .long("base")
                .value_name("COMMIT")
                .required(true),
        )
        .arg(
            Arg::new("head")
                .long("head")
                .value_name("COMMIT")
                .required(true),
        )
        .arg(
            Arg::new("merge_base")
                .long("merge-base")
                .action(ArgAction::SetTrue)
                .help("Compare against the common ancestor of base and head"),
        )
        .arg(
            Arg::new("namespace")
                .long("namespace")
                .value_name("OWNER/REPO")
                .default_value("local/repository")
                .value_parser(namespace),
        )
        .arg(
            Arg::new("actor_id")
                .long("actor-id")
                .value_name("ACCOUNT-ID")
                .value_parser(actor_id),
        )
        .arg(
            Arg::new("agent_ids")
                .long("agent-ids")
                .value_name("ACCOUNT-IDS")
                .value_parser(agent_ids),
        )
        .arg(
            Arg::new("markdown")
                .long("markdown")
                .action(ArgAction::SetTrue),
        )
        .arg(graph_arg(
            "graph-export",
            ["graph-premises", "graph-audit", "graph-revision"],
        ))
        .arg(graph_arg(
            "graph-premises",
            ["graph-export", "graph-audit", "graph-revision"],
        ))
        .arg(graph_arg(
            "graph-audit",
            ["graph-export", "graph-premises", "graph-revision"],
        ))
        .arg(
            Arg::new("graph-revision")
                .long("graph-revision")
                .value_name("COMMIT")
                .requires_all(["graph-export", "graph-premises", "graph-audit"]),
        )
}

fn repo_arg() -> Arg {
    Arg::new("repo")
        .long("repo")
        .value_name("DIR")
        .default_value(".")
        .value_parser(value_parser!(PathBuf))
}

fn graph_arg(id: &'static str, others: [&'static str; 3]) -> Arg {
    Arg::new(id)
        .long(id)
        .value_name("FILE")
        .value_parser(value_parser!(PathBuf))
        .requires_all(others)
}

fn namespace(value: &str) -> Result<String, &'static str> {
    let valid = |part: &str| {
        !part.is_empty()
            && part.len() <= 100
            && part != "."
            && part != ".."
            && part
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
    };
    if value
        .split_once('/')
        .is_some_and(|(owner, repo)| valid(owner) && valid(repo))
    {
        Ok(value.to_owned())
    } else {
        Err("expected an owner/repository qualified namespace")
    }
}

fn agent_ids(value: &str) -> Result<BTreeSet<u64>, &'static str> {
    if value.len() > 4096 {
        return Err("agent account list exceeds 4096 bytes");
    }
    value
        .split(',')
        .filter(|id| !id.trim().is_empty())
        .map(|id| {
            id.trim()
                .parse()
                .ok()
                .filter(|id| *id != 0)
                .ok_or("agent accounts must be positive numeric GitHub account IDs")
        })
        .collect()
}

fn actor_id(value: &str) -> Result<Option<u64>, &'static str> {
    if value.is_empty() {
        return Ok(None);
    }
    value
        .parse()
        .ok()
        .filter(|id| *id != 0)
        .map(Some)
        .ok_or("actor account must be a positive numeric GitHub account ID")
}

fn attribution(actor: Option<u64>, accounts: Option<&BTreeSet<u64>>) -> Attribution {
    match (actor, accounts) {
        (Some(actor), Some(list)) if list.contains(&actor) => Attribution::Agent,
        (Some(_), Some(list)) if !list.is_empty() => Attribution::Other,
        _ => Attribution::Unknown,
    }
}

pub(crate) fn run(operation: &str, args: &ArgMatches) -> Result<Response, String> {
    let repo = args
        .get_one::<PathBuf>("repo")
        .map_or_else(|| Path::new("."), PathBuf::as_path);
    match operation {
        "contracts" => run_inventory(repo, args),
        "impact" => run_impact(repo, args),
        _ => Err("an unknown contract import command reached dispatch".to_owned()),
    }
}

#[implements("FR-271-AC-1", "FR-271-AC-3", "FR-271-AC-5")]
fn run_inventory(repo: &Path, args: &ArgMatches) -> Result<Response, String> {
    let revision = args
        .get_one::<String>("revision")
        .map_or("HEAD", String::as_str);
    let tree = match git::tree(repo, revision) {
        Ok(tree) => tree,
        Err(error) => return Ok(refused(error)),
    };
    let mut inventory = inventory::import(repo, &tree);
    // The inventory is the whole answer here, so a file that could not be read
    // leaves it open whether it holds a contract.
    inventory
        .gaps
        .extend(
            std::mem::take(&mut inventory.unread)
                .into_iter()
                .map(|(path, reason)| {
                    let detail = format!("the file could not be read: {reason}");
                    gap(GapCode::SourceNotAnalysed, path, detail)
                }),
        );
    inventory.gaps.sort();
    let output = InventoryOutput {
        schema_version: INVENTORY_VERSION,
        revision: &tree.revision,
        complete: inventory.gaps.is_empty(),
        records: inventory.records.values().collect(),
        gaps: &inventory.gaps,
    };
    Ok(response(
        canonical_json(&output).map_err(|error| error.to_string())?,
        output.complete,
    ))
}

#[implements("FR-272-AC-1", "FR-272-AC-2", "FR-272-AC-3", "FR-272-AC-4")]
fn run_impact(repo: &Path, args: &ArgMatches) -> Result<Response, String> {
    let base = args
        .get_one::<String>("base")
        .ok_or("missing comparison base")?;
    let head = args
        .get_one::<String>("head")
        .ok_or("missing comparison head")?;
    let (base, head) = match (git::tree(repo, base), git::tree(repo, head)) {
        (Ok(base), Ok(head)) => (base, head),
        (Err(error), _) | (_, Err(error)) => return Ok(refused(error)),
    };
    let base = if args.get_flag("merge_base") && base.revision != head.revision {
        match git::merge_base(repo, &base, &head) {
            Ok(common) => common,
            Err(error) => return Ok(refused(error)),
        }
    } else {
        base
    };
    let actor_id = args.get_one::<Option<u64>>("actor_id").copied().flatten();
    let namespace = args
        .get_one::<String>("namespace")
        .ok_or("missing specification namespace")?;
    let (mut before, mut after) = (
        inventory::import(repo, &base),
        inventory::import(repo, &head),
    );
    let mut gaps = Vec::new();
    let contracts = impact::compare(
        &impact::Comparison {
            base: &before,
            head: &after,
            base_revision: &base.revision,
            head_revision: &head.revision,
        },
        &mut gaps,
    );
    gaps.extend(collect_gaps(
        &mut before,
        &mut after,
        &base.revision,
        &head.revision,
    ));
    let mut report = Report {
        schema_version: IMPACT_VERSION,
        base_revision: &base.revision,
        head_revision: &head.revision,
        actor_id,
        attribution: attribution(actor_id, args.get_one("agent_ids")),
        complete: false,
        contracts,
        written: BTreeSet::new(),
        set_aside: BTreeSet::new(),
        gaps,
    };
    add_written_impact(
        repo,
        args,
        namespace,
        (&base, &head),
        (&before, &after),
        &mut report,
    );
    report.gaps.sort_unstable();
    report.gaps.dedup();
    report.complete = report.gaps.is_empty();
    let rendered = if args.get_flag("markdown") {
        summary::render(&report)
    } else {
        canonical_json(&report).map_err(|error| error.to_string())?
    };
    Ok(response(rendered, report.complete))
}

fn add_written_impact(
    repo: &Path,
    args: &ArgMatches,
    namespace: &str,
    trees: (&git::Tree, &git::Tree),
    inventories: (&Inventory, &Inventory),
    report: &mut Report<'_>,
) {
    let (base, head) = trees;
    let (before, after) = inventories;
    let mut base_catalog = written::catalog(repo, base);
    let mut head_catalog = written::catalog(repo, head);
    let model = written::declare_ids(
        repo,
        [
            (Side::Base, &base.revision, &mut base_catalog),
            (Side::Head, &head.revision, &mut head_catalog),
        ],
        &mut report.gaps,
    );
    let base_names = Names::new(&base_catalog, before, namespace);
    let head_names = Names::new(&head_catalog, after, namespace);
    let mut seeds = written::seeds(&written::Input {
        repo,
        base,
        head,
        base_catalog: &base_catalog,
        head_catalog: &head_catalog,
        base_names: &base_names,
        head_names: &head_names,
        model: &model,
    });
    report.gaps.append(&mut seeds.gaps);
    let mut account = changed::account(
        &changed::Snapshot {
            side: Side::Base,
            tree: base,
            inventory: before,
            catalog: &base_catalog,
        },
        &changed::Snapshot {
            side: Side::Head,
            tree: head,
            inventory: after,
            catalog: &head_catalog,
        },
    );
    report.gaps.append(&mut account.gaps);
    report.set_aside = account.set_aside;
    written::seed_native_links(
        &base_catalog,
        &base_names,
        Side::Base,
        &report.contracts,
        &mut seeds.base,
    );
    written::seed_native_links(
        &head_catalog,
        &head_names,
        Side::Head,
        &report.contracts,
        &mut seeds.head,
    );
    expand_graph(
        repo,
        args,
        &head.revision,
        &head_names,
        &mut seeds.head,
        &mut report.gaps,
    );
    for (side, revision, inventory, catalog, names, seeds) in [
        (
            Side::Base,
            base.revision.as_str(),
            before,
            &base_catalog,
            &base_names,
            &seeds.base,
        ),
        (
            Side::Head,
            head.revision.as_str(),
            after,
            &head_catalog,
            &head_names,
            &seeds.head,
        ),
    ] {
        let mut linked = BTreeMap::new();
        written::join(
            &written::Join {
                catalog,
                names,
                namespace,
                revision,
                side,
            },
            seeds,
            &mut report.written,
            &mut linked,
            &mut report.gaps,
        );
        impact::linked(inventory, side, revision, linked, &mut report.contracts);
    }
}

fn collect_gaps(
    base: &mut Inventory,
    head: &mut Inventory,
    base_revision: &str,
    head_revision: &str,
) -> Vec<LocatedGap> {
    [
        (Side::Base, base_revision, std::mem::take(&mut base.gaps)),
        (Side::Head, head_revision, std::mem::take(&mut head.gaps)),
    ]
    .into_iter()
    .flat_map(|(side, revision, gaps)| {
        gaps.into_iter()
            .map(move |gap| LocatedGap::new(side, revision, gap))
    })
    .collect()
}

struct BoundedGraphReader;

impl GraphInputReader for BoundedGraphReader {
    fn read(&self, path: &Path) -> std::io::Result<String> {
        use std::io::Read;
        let limit = git::MAX_INPUT_BYTES;
        let mut data = Vec::new();
        std::fs::File::open(path)?
            .take(u64::try_from(limit).unwrap_or(u64::MAX - 1) + 1)
            .read_to_end(&mut data)?;
        if data.len() > limit {
            return Err(std::io::Error::other("graph input exceeds 32 MiB"));
        }
        String::from_utf8(data).map_err(std::io::Error::other)
    }
}

#[implements("FR-272-AC-4")]
fn expand_graph(
    repo: &Path,
    args: &ArgMatches,
    head: &str,
    names: &Names<'_>,
    seeds: &mut BTreeMap<String, BTreeSet<String>>,
    gaps: &mut Vec<LocatedGap>,
) {
    let (Some(export), Some(premises), Some(audit), Some(revision)) = (
        args.get_one::<PathBuf>("graph-export"),
        args.get_one::<PathBuf>("graph-premises"),
        args.get_one::<PathBuf>("graph-audit"),
        args.get_one::<String>("graph-revision"),
    ) else {
        return;
    };
    let mut unavailable = |detail: &str| {
        gaps.push(LocatedGap::new(
            Side::Head,
            head,
            gap(GapCode::GraphUnavailable, "", detail),
        ));
    };
    if revision != head {
        unavailable("FR-062 graph revision does not match the exact head");
        return;
    }
    let options = GraphLoadOptions {
        repo: repo.to_owned(),
        export_path: export.clone(),
        premises_path: premises.clone(),
        audit_path: audit.clone(),
    };
    let result = load_graph_analysis_input(&BoundedGraphReader, &options).and_then(|input| {
        let requested: Vec<_> = seeds.keys().map(|id| ArtifactId::new(id.clone())).collect();
        analyze_change_impact(&input, &requested, None)
    });
    match result {
        Ok(report) => {
            for item in report.rows.into_iter().filter(|row| row.depth > 0) {
                let id = item.requirement.as_str();
                let Named::Record(local) = names.resolve(id) else {
                    unavailable(&format!(
                        "FR-062 reaches requirement {id}, which names no analysed record of the head"
                    ));
                    continue;
                };
                let reason = quoin_core::protocol::canonical_json(&item.path)
                    .unwrap_or_else(|_| "FR-062 dependency path".to_owned());
                seeds
                    .entry(local.to_owned())
                    .or_default()
                    .insert(format!("FR-062 dependency reached: {reason}"));
            }
            for gap in report.base.gaps {
                unavailable(&canonical_json(&gap).unwrap_or_else(|_| format!("{gap:?}")));
            }
        }
        Err(error) => unavailable(&error.to_string()),
    }
}

fn refused(error: git::ReadError) -> Response {
    Response {
        payload: Value::Null,
        diagnostics: vec![Diagnostic {
            code: "CONTRACT_REVISION_UNAVAILABLE".to_owned(),
            message: error.to_string(),
            context: BTreeMap::new(),
        }],
        outcome: Outcome::Refused,
    }
}

fn response(rendered: String, complete: bool) -> Response {
    Response {
        payload: Value::Object(serde_json::Map::from_iter([(
            "rendered".to_owned(),
            Value::String(rendered),
        )])),
        diagnostics: Vec::new(),
        outcome: if complete {
            Outcome::Ok
        } else {
            Outcome::Partial
        },
    }
}

/// How the `OpenAPI` reader broke its rule on a document made from `bytes`.
#[cfg(fuzzing)]
pub(crate) fn openapi_rules(bytes: &[u8]) -> Option<String> {
    json::rules::check(bytes).broken
}

/// Give the `OpenAPI` reader the text itself.
#[cfg(fuzzing)]
pub(crate) fn openapi_raw(text: &str) {
    json::rules::raw(text);
}

/// How the JSON Schema reader broke its rule on a document made from `bytes`.
#[cfg(fuzzing)]
pub(crate) fn json_schema_rules(bytes: &[u8]) -> Option<String> {
    json::schema_rules::check(bytes).broken
}

/// Give the JSON Schema reader the text itself.
#[cfg(fuzzing)]
pub(crate) fn json_schema_raw(text: &str) {
    json::schema_rules::raw(text);
}

/// How the protobuf reader broke its rule on a file made from `bytes`.
#[cfg(fuzzing)]
pub(crate) fn protobuf_rules(bytes: &[u8]) -> Option<String> {
    proto::rules::check(bytes).broken
}

/// Give the protobuf reader the text itself.
#[cfg(fuzzing)]
pub(crate) fn protobuf_raw(text: &str) {
    proto::rules::raw(text);
}
