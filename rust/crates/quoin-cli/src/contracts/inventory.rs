// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Shared FR-271 inventory, source availability and reference resolution.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use ix_trace_rs::implements;
use serde::Serialize;
use serde_json::Value;

use super::{git, json, proto};

const MAX_CANDIDATES: usize = 4096;
const MAX_RECORDS: usize = 20_000;
const MAX_REFERENCES: usize = 64_000;
const MAX_EXPANDED_EDGES: usize = 64_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Format {
    OpenApi,
    Protobuf,
    JsonSchema,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub(super) struct Id {
    pub(super) format: Format,
    pub(super) path: String,
    pub(super) locator: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Kind {
    Operation,
    Component,
    Service,
    Message,
    Enum,
    Schema,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub(super) struct Record {
    pub(super) id: Id,
    pub(super) kind: Kind,
    pub(super) service: Option<String>,
    pub(super) definition: Value,
    #[serde(skip)]
    pub(super) declared: BTreeSet<Reference>,
    pub(super) references: Vec<ResolvedReference>,
}

impl Record {
    pub(super) fn new(
        format: Format,
        path: &str,
        locator: String,
        kind: Kind,
        definition: Value,
    ) -> Self {
        Self {
            id: Id {
                format,
                path: path.to_owned(),
                locator,
            },
            kind,
            service: None,
            definition,
            declared: BTreeSet::new(),
            references: Vec::new(),
        }
    }
}

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Reference {
    Json {
        raw: String,
        resource_base: bool,
    },
    /// A value of `discriminator.mapping`: a schema name or a reference.
    Mapping {
        raw: String,
        resource_base: bool,
    },
    /// The `operationId` that a Link names.
    Operation(String),
    Proto {
        name: String,
        scope: String,
    },
    Import(String),
}

impl Reference {
    fn text(&self) -> &str {
        match self {
            Self::Json { raw, .. } | Self::Mapping { raw, .. } => raw,
            Self::Proto { name, .. } | Self::Import(name) | Self::Operation(name) => name,
        }
    }
}

/// Why a JSON or YAML source gives no records.
pub(super) enum Refusal {
    /// The text is no JSON or YAML that Quoin can read.
    Unreadable(String),
    /// The text is a contract that Quoin does not analyse.
    Unsupported(String),
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub(super) struct ResolvedReference {
    pub(super) declared: String,
    pub(super) targets: Vec<Id>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum GapCode {
    TreeUnavailable,
    SourceUnavailable,
    InputLimit,
    ReferenceUnresolved,
    WrittenUnavailable,
    RecordNotAnalysed,
    SourceNotAnalysed,
    TraceIncomplete,
    UnlinkedRequirement,
    WrittenLinkUnresolved,
    GraphUnavailable,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub(super) struct Gap {
    pub(super) code: GapCode,
    pub(super) path: String,
    pub(super) detail: String,
}

pub(super) fn gap(code: GapCode, path: impl Into<String>, detail: impl Into<String>) -> Gap {
    Gap {
        code,
        path: path.into(),
        detail: detail.into(),
    }
}

pub(super) struct Parsed {
    pub(super) records: Vec<Record>,
    pub(super) json: Option<Value>,
    pub(super) imports: BTreeSet<String>,
    pub(super) public_imports: BTreeSet<String>,
}

impl From<Vec<Record>> for Parsed {
    fn from(records: Vec<Record>) -> Self {
        Self {
            records,
            json: None,
            imports: BTreeSet::new(),
            public_imports: BTreeSet::new(),
        }
    }
}

#[derive(Default)]
pub(super) struct Inventory {
    pub(super) tree_available: bool,
    pub(super) unavailable: BTreeSet<String>,
    /// Sources that were read and hold no contract.
    pub(super) without_contract: BTreeSet<String>,
    /// Sources that could not be read and whose name promises no contract, with
    /// the reason. They matter to a comparison that changes them.
    pub(super) unread: BTreeMap<String, String>,
    pub(super) parsed_paths: BTreeSet<String>,
    pub(super) records: BTreeMap<Id, Record>,
    pub(super) gaps: Vec<Gap>,
}

enum Source {
    Parsed(Parsed),
    Unrecognized,
    Unread(String),
    Unavailable(String),
}

struct SourceBudget {
    bytes: usize,
    records: usize,
    references: usize,
}

impl SourceBudget {
    fn new() -> Self {
        Self {
            bytes: git::MAX_INPUT_BYTES,
            records: 0,
            references: 0,
        }
    }

    fn admit(&mut self, source: &Parsed) -> bool {
        self.records += source.records.len();
        self.references += source
            .records
            .iter()
            .map(|record| record.declared.len())
            .sum::<usize>();
        self.records <= MAX_RECORDS && self.references <= MAX_REFERENCES
    }
}

#[implements("FR-271-AC-1", "FR-271-AC-2", "FR-271-AC-3", "FR-272-AC-2")]
pub(super) fn import(repo: &Path, tree: &git::Tree) -> Inventory {
    let entries = match &tree.entries {
        Ok(entries) => entries,
        Err(error) => {
            return Inventory {
                gaps: vec![gap(GapCode::TreeUnavailable, "", error.to_string())],
                ..Inventory::default()
            };
        }
    };
    let mut inventory = Inventory {
        tree_available: true,
        ..Inventory::default()
    };
    let mut inputs = BTreeMap::new();
    let mut budget = SourceBudget::new();
    let mut failed = BTreeSet::new();
    for (index, (path, entry)) in entries
        .iter()
        .filter(|(path, _)| candidate(path))
        .enumerate()
    {
        if index >= MAX_CANDIDATES || budget.bytes == 0 {
            inventory.tree_available = false;
            inventory.gaps.push(gap(
                GapCode::InputLimit,
                path,
                "contract source discovery limit",
            ));
            break;
        }
        match read(repo, path, entry, &mut budget.bytes) {
            Source::Parsed(source) => {
                if !budget.admit(&source) {
                    inventory.tree_available = false;
                    inventory.gaps.push(gap(
                        GapCode::InputLimit,
                        path,
                        "inventory record or reference limit",
                    ));
                    break;
                }
                inputs.insert(path.clone(), source);
            }
            Source::Unavailable(reason) => {
                failed.insert(path.clone());
                inventory.unavailable.insert(path.clone());
                inventory
                    .gaps
                    .push(gap(GapCode::SourceUnavailable, path, reason));
            }
            Source::Unrecognized => {
                inventory.unavailable.insert(path.clone());
                inventory.without_contract.insert(path.clone());
            }
            Source::Unread(reason) => {
                inventory.unavailable.insert(path.clone());
                inventory.unread.insert(path.clone(), reason);
            }
        }
    }
    if inventory.tree_available {
        load_fragments(
            repo,
            entries,
            &mut inputs,
            failed,
            &mut budget,
            &mut inventory,
        );
    }
    let mut references = resolve_references(&inputs, &mut inventory.gaps);
    for (path, source) in inputs {
        inventory.parsed_paths.insert(path.clone());
        for mut record in source.records {
            record.references = references.remove(&record.id).unwrap_or_default();
            inventory.records.insert(record.id.clone(), record);
        }
    }
    inventory.gaps.sort();
    inventory
}

fn fragment_paths<'a>(path: &'a str, source: &'a Parsed) -> impl Iterator<Item = String> + 'a {
    source
        .records
        .iter()
        .flat_map(|record| &record.declared)
        .filter_map(move |reference| {
            if let Reference::Json { raw, resource_base }
            | Reference::Mapping { raw, resource_base } = reference
            {
                let (target, _) = json::reference_location(path, raw, *resource_base)?;
                let extension = Path::new(&target).extension()?.to_str()?;
                if target != path && matches!(extension, "json" | "yaml" | "yml") {
                    return Some(target);
                }
            }
            None
        })
}

#[implements("FR-271-AC-2", "FR-272-AC-2")]
fn load_fragments(
    repo: &Path,
    entries: &BTreeMap<String, git::Entry>,
    inputs: &mut BTreeMap<String, Parsed>,
    mut seen: BTreeSet<String>,
    budget: &mut SourceBudget,
    inventory: &mut Inventory,
) {
    let mut pending: BTreeSet<_> = inputs
        .iter()
        .flat_map(|(path, source)| fragment_paths(path, source))
        .collect();
    let mut opened = 0;
    while let Some(path) = pending.pop_first() {
        if inputs.contains_key(&path) || !seen.insert(path.clone()) {
            continue;
        }
        let Some(entry) = entries.get(&path) else {
            continue;
        };
        if opened >= MAX_CANDIDATES || budget.bytes == 0 {
            inventory.tree_available = false;
            inventory.gaps.push(gap(
                GapCode::InputLimit,
                path,
                "referenced source discovery limit",
            ));
            break;
        }
        opened += 1;
        let source = git::blob(repo, entry, &mut budget.bytes)
            .map_err(|error| error.to_string())
            .and_then(|text| json::fragment(&path, &text));
        match source {
            Ok(source) if budget.admit(&source) => {
                pending.extend(fragment_paths(&path, &source));
                inventory.unavailable.remove(&path);
                inputs.insert(path, source);
            }
            Ok(_) => {
                inventory.tree_available = false;
                inventory.gaps.push(gap(
                    GapCode::InputLimit,
                    path,
                    "inventory record or reference limit",
                ));
                break;
            }
            Err(error) => {
                inventory.unavailable.insert(path.clone());
                inventory.without_contract.remove(&path);
                inventory
                    .gaps
                    .push(gap(GapCode::SourceUnavailable, path, error));
            }
        }
    }
}

pub(super) fn candidate(path: &str) -> bool {
    Path::new(path)
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| matches!(extension, "proto" | "json" | "yaml" | "yml"))
}

fn read(repo: &Path, path: &str, entry: &git::Entry, budget: &mut usize) -> Source {
    let hint = json::format_hint(path);
    let result = git::blob(repo, entry, budget);
    if Path::new(path)
        .extension()
        .is_some_and(|extension| extension == "proto")
    {
        return parsed(
            result
                .map_err(|error| error.to_string())
                .and_then(|text| proto::parse(path, &text)),
        );
    }
    let text = match result {
        Ok(text) => text,
        Err(error) if hint.is_some() => return Source::Unavailable(error.to_string()),
        Err(error) => return Source::Unread(error.to_string()),
    };
    let sure = hint.is_some() || json::names_openapi(&text);
    if !sure && !json::may_hold_contract(&text) {
        return Source::Unrecognized;
    }
    match json::parse(path, &text, hint) {
        Ok(Some(source)) => Source::Parsed(source),
        Ok(None) => Source::Unrecognized,
        Err(Refusal::Unreadable(error)) if !sure => Source::Unread(error),
        Err(Refusal::Unreadable(error) | Refusal::Unsupported(error)) => Source::Unavailable(error),
    }
}

fn parsed(result: Result<Parsed, String>) -> Source {
    match result {
        Ok(source) => Source::Parsed(source),
        Err(error) => Source::Unavailable(error),
    }
}

fn resolve_references(
    inputs: &BTreeMap<String, Parsed>,
    gaps: &mut Vec<Gap>,
) -> BTreeMap<Id, Vec<ResolvedReference>> {
    let symbols = proto::symbol_index(inputs);
    let names = json::Names::of(inputs);
    let mut remaining = MAX_EXPANDED_EDGES;
    let mut capped = false;
    inputs
        .iter()
        .flat_map(|(path, source)| {
            source
                .records
                .iter()
                .filter(|record| !record.declared.is_empty())
                .map(move |record| (path, record))
        })
        .map(|(path, record)| {
            let mut resolved = Vec::new();
            for reference in &record.declared {
                let targets = match reference {
                    Reference::Json { raw, resource_base } => {
                        json::resolve(inputs, path, raw, *resource_base, remaining)
                    }
                    Reference::Mapping { raw, resource_base } => {
                        json::resolve_mapping((inputs, &names), path, raw, *resource_base, remaining)
                    }
                    Reference::Operation(name) => {
                        json::resolve_operation(&names, path, name, remaining)
                    }
                    Reference::Proto { name, scope } => {
                        let targets = proto::resolve(inputs, &symbols, path, name, scope);
                        if targets.as_ref().is_some_and(|targets| targets.len() > remaining) {
                            Err(())
                        } else {
                            Ok(targets)
                        }
                    }
                    Reference::Import(import) => Ok(inputs
                        .get(import)
                        .filter(|source| source.json.is_none())
                        .map(|_| Vec::new())),
                };
                match targets {
                    Ok(Some(targets)) => {
                        remaining -= targets.len();
                        resolved.push(ResolvedReference {
                            declared: reference.text().to_owned(),
                            targets,
                        });
                    }
                    Ok(None) => gaps.push(gap(
                        GapCode::ReferenceUnresolved,
                        path,
                        format!("{}: {}", record.id.locator, reference.text()),
                    )),
                    Err(()) if !capped => {
                        capped = true;
                        gaps.push(gap(GapCode::InputLimit, path, format!(
                            "expanded dependency edge limit ({MAX_EXPANDED_EDGES}); omitted targets for {}: {}",
                            record.id.locator, reference.text()
                        )));
                    }
                    Err(()) => (),
                }
            }
            resolved.sort_unstable();
            (record.id.clone(), resolved)
        })
        .collect()
}
