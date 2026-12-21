// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Offline ReqIF 1.2 import into existing FR records (FR-250, PLAT-2435).
//!
//! The command never opens a network connection. It validates a complete
//! bounded interchange batch before writing records and retains criterion
//! identities in a small versioned repository state file.

use clap::{Arg, ArgAction, ArgMatches, Command};
use ix_cli_kit::exit::Outcome;
use ix_trace_rs::implements;
use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};
use quoin_core::protocol::{Diagnostic, Response};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::Path;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

/// Root-help description for the `import` command family.
pub(crate) const ABOUT: &str = "Import offline ReqIF requirements into source-owned FR records.";

const MAPPING_SCHEMA: &str = "quoin-reqif-import-mapping/v1";
const STATE_SCHEMA: &str = "quoin-reqif-import-state/v1";
const STATE_RELATIVE_PATH: &str = ".quoin/reqif-import-state.json";
const START_MARKER: &str = "<!-- quoin-reqif-source-projection-v1 -->";
const END_MARKER: &str = "<!-- /quoin-reqif-source-projection-v1 -->";
const MAX_INPUT_BYTES: usize = 16 * 1024 * 1024;
const MAX_MAPPING_BYTES: usize = 256 * 1024;
const MAX_OBJECTS: usize = 10_000;
const MAX_XML_DEPTH: usize = 64;
const MAX_ATTRIBUTE_BYTES: usize = 64 * 1024;

const REQUIRED_ATTRIBUTES: &[&str] = &[
    "IX_SOURCE_NAMESPACE",
    "IX_REQUIREMENT_KIND",
    "IX_REQUIREMENT_TITLE",
    "IX_REQUIREMENT_DESCRIPTION",
    "IX_REQUIREMENT_WHY",
    "IX_REQUIREMENT_DEPENDENCIES",
    "IX_CRITERIA_JSON",
];
const OPTIONAL_ATTRIBUTES: &[&str] = &[
    "IX_SOURCE_ITEM_ID",
    "IX_SOURCE_REVISION",
    "IX_SOURCE_LAST_CHANGED",
];

/// The `quoin import` command and its ReqIF subcommand.
pub(crate) fn command() -> Command {
    Command::new("import")
        .about(ABOUT)
        .subcommand_required(true)
        .arg_required_else_help(true)
        .subcommand(
            Command::new("reqif")
                .about("Import a local ReqIF 1.2 file as functional-requirement records")
                .arg(
                    Arg::new("input")
                        .long("input")
                        .value_name("FILE")
                        .required(true)
                        .help("Regular local ReqIF 1.2 XML input file"),
                )
                .arg(
                    Arg::new("scope")
                        .long("scope")
                        .value_name("DIR")
                        .required(true)
                        .help("Repository root whose spec/functional records are updated"),
                )
                .arg(
                    Arg::new("module")
                        .long("module")
                        .value_name("DIR")
                        .required(true)
                        .help("Compatible spec-artifacts-iso module root"),
                )
                .arg(
                    Arg::new("mapping")
                        .long("mapping")
                        .value_name("FILE")
                        .required(true)
                        .help(
                            "Closed JSON mapping of semantic IX_* fields to ReqIF definition ids",
                        ),
                )
                .arg(
                    Arg::new("accept-unversioned-change")
                        .long("accept-unversioned-change")
                        .action(ArgAction::SetTrue)
                        .help("Accept changed content when the input revision cannot be ordered"),
                )
                .arg(
                    Arg::new("json")
                        .long("json")
                        .action(ArgAction::SetTrue)
                        .help("Emit the import summary as JSON"),
                ),
        )
}

/// Run a parsed ReqIF import command.
pub(crate) fn run(arguments: &ArgMatches) -> Result<Response, String> {
    let Some(("reqif", selected)) = arguments.subcommand() else {
        return Err("an unknown import command reached dispatch".to_owned());
    };
    let input = required(selected, "input")?;
    let scope = required(selected, "scope")?;
    let module = required(selected, "module")?;
    let mapping = required(selected, "mapping")?;
    let accept_unversioned_change = selected.get_flag("accept-unversioned-change");
    let json = selected.get_flag("json");

    match import_reqif(
        Path::new(input),
        Path::new(scope),
        Path::new(module),
        Path::new(mapping),
        accept_unversioned_change,
    ) {
        Ok(result) => Ok(result.response(json)),
        Err(error) => Ok(refused(error)),
    }
}

fn required<'a>(matches: &'a ArgMatches, key: &str) -> Result<&'a str, String> {
    matches
        .get_one::<String>(key)
        .map(String::as_str)
        .ok_or_else(|| format!("missing required --{key}"))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct MappingFile {
    #[serde(rename = "schemaVersion")]
    schema_version: String,
    #[serde(rename = "attributeDefinitions")]
    attribute_definitions: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Criterion {
    key: String,
    text: String,
    verification: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Projection {
    source_namespace: String,
    item_id: String,
    requirement_kind: String,
    title: String,
    description: String,
    why: String,
    dependencies: Vec<String>,
    criteria: Vec<Criterion>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredProjection {
    revision: String,
    last_changed: Option<String>,
    pulled_at: String,
    digest: String,
    content: Projection,
    criterion_ids: BTreeMap<String, u32>,
    criterion_history: BTreeMap<String, Criterion>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StateEntry {
    source_namespace: String,
    item_id: String,
    local_id: String,
    relative_path: String,
    current: Option<StoredProjection>,
    pending: Option<StoredProjection>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ImportState {
    #[serde(rename = "schemaVersion")]
    schema_version: String,
    items: Vec<StateEntry>,
}

#[derive(Clone, Debug)]
struct RawObject {
    reqif_id: String,
    last_changed: Option<String>,
    values: BTreeMap<String, String>,
}

#[derive(Clone, Debug)]
struct SourceItem {
    content: Projection,
    revision: Option<String>,
    last_changed: Option<String>,
}

#[derive(Debug)]
struct ImportFailure {
    code: &'static str,
    detail: String,
}

impl ImportFailure {
    fn refused(code: &'static str, detail: impl Into<String>) -> Self {
        Self {
            code,
            detail: detail.into(),
        }
    }
}

#[derive(Default)]
struct ImportResult {
    imported: usize,
    updated: usize,
    unchanged: usize,
    diagnostics: Vec<Diagnostic>,
}

impl ImportResult {
    fn response(self, json: bool) -> Response {
        let rendered = format!(
            "ReqIF import: {} created, {} updated, {} unchanged",
            self.imported, self.updated, self.unchanged
        );
        let outcome = if self.diagnostics.is_empty() {
            Outcome::Ok
        } else {
            Outcome::Partial
        };
        Response {
            payload: if json {
                serde_json::json!({
                    "created": self.imported,
                    "updated": self.updated,
                    "unchanged": self.unchanged,
                    "rendered": rendered,
                })
            } else {
                serde_json::json!({ "rendered": rendered })
            },
            diagnostics: self.diagnostics,
            outcome,
        }
    }
}

fn refused(error: ImportFailure) -> Response {
    Response {
        payload: Value::Null,
        diagnostics: vec![Diagnostic {
            code: error.code.to_owned(),
            message: error.detail,
            context: BTreeMap::new(),
        }],
        outcome: Outcome::Refused,
    }
}

#[implements(
    "FR-250-AC-1",
    "FR-250-AC-2",
    "FR-250-AC-4",
    "FR-250-AC-5",
    "FR-250-AC-8"
)]
fn import_reqif(
    input_path: &Path,
    scope_path: &Path,
    module_path: &Path,
    mapping_path: &Path,
    accept_unversioned_change: bool,
) -> Result<ImportResult, ImportFailure> {
    validate_module(module_path)?;
    let mapping = read_mapping(mapping_path)?;
    let input = read_bounded_regular(input_path, MAX_INPUT_BYTES, "ReqIF input")?;
    let items = parse_source_items(&input, &mapping)?;
    if items.is_empty() {
        return Err(ImportFailure::refused(
            "reqif.empty-batch",
            "ReqIF input contains no importable SPEC-OBJECT records",
        ));
    }

    let scope = fs::canonicalize(scope_path).map_err(|error| {
        ImportFailure::refused(
            "reqif.scope-unreadable",
            format!("{}: {error}", scope_path.display()),
        )
    })?;
    if !scope.is_dir() {
        return Err(ImportFailure::refused(
            "reqif.scope-not-directory",
            format!("scope {} is not a directory", scope.display()),
        ));
    }
    let records_dir = scope.join("spec/functional");
    if !records_dir.is_dir() {
        return Err(ImportFailure::refused(
            "reqif.records-directory-missing",
            format!("{} does not contain spec/functional", scope.display()),
        ));
    }
    let state_path = scope.join(STATE_RELATIVE_PATH);
    let mut state = read_state(&state_path)?;
    reconcile_pending(&scope, &state_path, &mut state)?;
    ensure_existing_imports_have_state(&records_dir, &state)?;
    let present: BTreeSet<(String, String)> = items
        .iter()
        .map(|item| {
            (
                item.content.source_namespace.clone(),
                item.content.item_id.clone(),
            )
        })
        .chain(
            state
                .items
                .iter()
                .map(|entry| (entry.source_namespace.clone(), entry.item_id.clone())),
        )
        .collect();
    for item in &items {
        for dependency in &item.content.dependencies {
            if !present.contains(&(item.content.source_namespace.clone(), dependency.clone())) {
                return Err(ImportFailure::refused(
                    "reqif.dependency-unresolved",
                    format!(
                        "{} depends on missing source item {dependency}",
                        item.content.item_id
                    ),
                ));
            }
        }
        if let Some(timestamp) = item.last_changed.as_deref() {
            OffsetDateTime::parse(timestamp, &Rfc3339).map_err(|error| {
                ImportFailure::refused("reqif.timestamp-invalid", error.to_string())
            })?;
        }
    }

    let mut result = ImportResult::default();
    let mut seen = BTreeSet::new();
    let mut new_items = items;
    new_items.sort_by(|left, right| {
        (&left.content.source_namespace, &left.content.item_id)
            .cmp(&(&right.content.source_namespace, &right.content.item_id))
    });
    let mut next_local_number =
        highest_fr_number(&records_dir)?
            .checked_add(1)
            .ok_or_else(|| {
                ImportFailure::refused("reqif.id-space-exhausted", "FR id space exhausted")
            })?;

    for item in new_items {
        let identity = identity_key(&item.content.source_namespace, &item.content.item_id);
        if !seen.insert(identity.clone()) {
            return Err(ImportFailure::refused(
                "reqif.duplicate-source-identity",
                format!(
                    "batch repeats source identity ({}, {})",
                    item.content.source_namespace, item.content.item_id
                ),
            ));
        }
        let digest = content_digest(&item.content)?;
        let requested_revision = item.revision.clone().unwrap_or_else(|| digest.clone());
        if item.revision.is_none() {
            result.diagnostics.push(Diagnostic {
                code: "reqif.unversioned-source".to_owned(),
                message: format!(
                    "{} uses its canonical content digest as revision",
                    item.content.item_id
                ),
                context: BTreeMap::new(),
            });
        }
        let existing_index = state.items.iter().position(|entry| {
            entry.source_namespace == item.content.source_namespace
                && entry.item_id == item.content.item_id
        });
        let (local_id, relative_path, criterion_ids, history) = if let Some(index) = existing_index
        {
            let entry = state.items.get(index).ok_or_else(|| {
                ImportFailure::refused("reqif.state-invalid", "source state index is inconsistent")
            })?;
            let current = entry.current.as_ref().ok_or_else(|| {
                ImportFailure::refused(
                    "reqif.pending-state",
                    format!("{} has unresolved import state", entry.local_id),
                )
            })?;
            verify_record_matches_state(&scope, entry, current)?;
            compare_version(
                current,
                &requested_revision,
                item.last_changed.as_deref(),
                &digest,
                accept_unversioned_change,
                &item.content.item_id,
            )?;
            let (ids, criteria_history) =
                update_criterion_history(current, &item.content.criteria)?;
            (
                entry.local_id.clone(),
                entry.relative_path.clone(),
                ids,
                criteria_history,
            )
        } else {
            let id_number = next_local_number;
            next_local_number = next_local_number.checked_add(1).ok_or_else(|| {
                ImportFailure::refused("reqif.id-space-exhausted", "FR id space exhausted")
            })?;
            let local_id = format!("FR-{id_number:03}");
            let relative_path = format!(
                "spec/functional/{local_id}-{}.md",
                slug(&item.content.title)
            );
            let mut criterion_ids = BTreeMap::new();
            let mut history = BTreeMap::new();
            for (index, criterion) in item.content.criteria.iter().enumerate() {
                let number = u32::try_from(index + 1).map_err(|_| {
                    ImportFailure::refused("reqif.criteria-limit", "too many criteria in a record")
                })?;
                criterion_ids.insert(criterion.key.clone(), number);
                history.insert(criterion.key.clone(), criterion.clone());
            }
            (local_id, relative_path, criterion_ids, history)
        };
        let no_change = existing_index.is_some_and(|index| {
            state
                .items
                .get(index)
                .and_then(|entry| entry.current.as_ref())
                .is_some_and(|current| {
                    current.digest == digest && current.revision == requested_revision
                })
        });
        if no_change {
            result.unchanged += 1;
            continue;
        }
        let pulled_at = now_rfc3339()?;
        let stored = stored_projection(
            item.content.clone(),
            requested_revision,
            item.last_changed.clone(),
            pulled_at,
            digest,
            criterion_ids,
            history,
        )?;
        if let Some(index) = existing_index {
            let entry = state.items.get_mut(index).ok_or_else(|| {
                ImportFailure::refused("reqif.state-invalid", "source state index is inconsistent")
            })?;
            entry.pending = Some(stored);
            result.updated += 1;
        } else {
            state.items.push(StateEntry {
                source_namespace: item.content.source_namespace.clone(),
                item_id: item.content.item_id.clone(),
                local_id,
                relative_path,
                current: None,
                pending: Some(stored),
            });
            result.imported += 1;
        }
    }

    if state.items.iter().any(|entry| entry.pending.is_some()) {
        write_state(&scope, &state_path, &state)?;
        reconcile_pending(&scope, &state_path, &mut state)?;
    }
    Ok(result)
}

fn read_bounded_regular(path: &Path, limit: usize, label: &str) -> Result<Vec<u8>, ImportFailure> {
    let metadata = fs::symlink_metadata(path).map_err(|error| {
        ImportFailure::refused(
            "reqif.input-unreadable",
            format!("{}: {error}", path.display()),
        )
    })?;
    if !metadata.file_type().is_file() || metadata.len() > limit as u64 {
        return Err(ImportFailure::refused(
            "reqif.input-invalid",
            format!("{label} must be a regular file no larger than {limit} bytes"),
        ));
    }
    let file = File::open(path).map_err(|error| {
        ImportFailure::refused(
            "reqif.input-unreadable",
            format!("{}: {error}", path.display()),
        )
    })?;
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.take((limit + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|error| ImportFailure::refused("reqif.input-unreadable", error.to_string()))?;
    if bytes.len() > limit {
        return Err(ImportFailure::refused(
            "reqif.input-too-large",
            format!("{label} exceeds {limit} bytes"),
        ));
    }
    Ok(bytes)
}

fn read_mapping(path: &Path) -> Result<MappingFile, ImportFailure> {
    let bytes = read_bounded_regular(path, MAX_MAPPING_BYTES, "mapping")?;
    let mapping: MappingFile = serde_json::from_slice(&bytes)
        .map_err(|error| ImportFailure::refused("reqif.mapping-invalid", error.to_string()))?;
    if mapping.schema_version != MAPPING_SCHEMA {
        return Err(ImportFailure::refused(
            "reqif.mapping-version",
            "mapping schemaVersion must be quoin-reqif-import-mapping/v1",
        ));
    }
    let known: BTreeSet<&str> = REQUIRED_ATTRIBUTES
        .iter()
        .chain(OPTIONAL_ATTRIBUTES.iter())
        .copied()
        .collect();
    if mapping
        .attribute_definitions
        .keys()
        .any(|key| !known.contains(key.as_str()))
        || REQUIRED_ATTRIBUTES
            .iter()
            .any(|key| !mapping.attribute_definitions.contains_key(*key))
    {
        return Err(ImportFailure::refused(
            "reqif.mapping-fields",
            "mapping must contain all required semantic keys and no unknown keys",
        ));
    }
    let mut ids = BTreeSet::new();
    if mapping
        .attribute_definitions
        .values()
        .any(|id| id.trim().is_empty() || !ids.insert(id))
    {
        return Err(ImportFailure::refused(
            "reqif.mapping-ids",
            "mapped ReqIF definition ids must be nonempty and unique",
        ));
    }
    Ok(mapping)
}

fn parse_source_items(
    bytes: &[u8],
    mapping: &MappingFile,
) -> Result<Vec<SourceItem>, ImportFailure> {
    let text = std::str::from_utf8(bytes)
        .map_err(|_| ImportFailure::refused("reqif.xml-utf8", "ReqIF XML must be UTF-8"))?;
    let mut reader = Reader::from_str(text);
    reader.config_mut().check_end_names = true;
    reader.config_mut().trim_text(false);
    let mut depth = 0usize;
    let mut definitions = BTreeSet::new();
    let mut objects = Vec::<RawObject>::new();
    let mut current: Option<RawObject> = None;
    let mut in_definitions = false;
    let mut in_objects = false;
    let mut root_seen = false;
    loop {
        match reader
            .read_event()
            .map_err(|error| ImportFailure::refused("reqif.xml-invalid", error.to_string()))?
        {
            Event::Start(start) => {
                depth += 1;
                if depth > MAX_XML_DEPTH {
                    return Err(ImportFailure::refused(
                        "reqif.xml-depth",
                        "XML nesting exceeds 64 elements",
                    ));
                }
                let name = start.local_name();
                match name.as_ref() {
                    "ATTRIBUTE-DEFINITION-STRING" => {
                        let attrs = xml_attrs(&start, reader.decoder())?;
                        if let Some(id) = attrs.get("IDENTIFIER") {
                            if !definitions.insert(id.clone()) {
                                return Err(ImportFailure::refused(
                                    "reqif.duplicate-definition",
                                    format!("duplicate attribute definition {id}"),
                                ));
                            }
                        }
                    }
                    "SPEC-OBJECT" => {
                        let attrs = xml_attrs(&start, reader.decoder())?;
                        if objects.len() >= MAX_OBJECTS {
                            return Err(ImportFailure::refused(
                                "reqif.object-limit",
                                "ReqIF has more than 10000 SPEC-OBJECT records",
                            ));
                        }
                        current = Some(RawObject {
                            reqif_id: attrs.get("IDENTIFIER").cloned().unwrap_or_default(),
                            last_changed: attrs.get("LAST-CHANGE").cloned(),
                            values: BTreeMap::new(),
                        });
                    }
                    "ATTRIBUTE-VALUE-STRING" => {
                        let attrs = xml_attrs(&start, reader.decoder())?;
                        if let (Some(def), Some(value), Some(object)) = (
                            attrs.get("THE-ATTRIBUTE-DEFINITION-STRING-REF"),
                            attrs.get("THE-VALUE"),
                            current.as_mut(),
                        ) {
                            if value.len() > MAX_ATTRIBUTE_BYTES {
                                return Err(ImportFailure::refused(
                                    "reqif.attribute-limit",
                                    "selected attribute value exceeds 64 KiB",
                                ));
                            }
                            if mapping.attribute_definitions.values().any(|id| id == def) {
                                if object.values.insert(def.clone(), value.clone()).is_some() {
                                    return Err(ImportFailure::refused(
                                        "reqif.duplicate-attribute",
                                        "SPEC-OBJECT repeats a mapped attribute",
                                    ));
                                }
                            }
                        }
                    }
                    "SPEC-OBJECT-REF" => {}
                    "SPEC-OBJECTS" => in_objects = true,
                    "ATTRIBUTE-DEFINITIONS" => in_definitions = true,
                    "REQ-IF" => {
                        if depth != 1 || root_seen {
                            return Err(ImportFailure::refused(
                                "reqif.xml-root",
                                "XML must have one REQ-IF document root",
                            ));
                        }
                        root_seen = true;
                    }
                    _ => {}
                }
            }
            Event::Empty(start) => {
                let name = start.local_name();
                if name.as_ref() == "ATTRIBUTE-DEFINITION-STRING" {
                    let attrs = xml_attrs(&start, reader.decoder())?;
                    if let Some(id) = attrs.get("IDENTIFIER") {
                        if !definitions.insert(id.clone()) {
                            return Err(ImportFailure::refused(
                                "reqif.duplicate-definition",
                                format!("duplicate attribute definition {id}"),
                            ));
                        }
                    }
                } else if name.as_ref() == "SPEC-OBJECT" {
                    let attrs = xml_attrs(&start, reader.decoder())?;
                    objects.push(RawObject {
                        reqif_id: attrs.get("IDENTIFIER").cloned().unwrap_or_default(),
                        last_changed: attrs.get("LAST-CHANGE").cloned(),
                        values: BTreeMap::new(),
                    });
                } else if name.as_ref() == "ATTRIBUTE-VALUE-STRING" {
                    let attrs = xml_attrs(&start, reader.decoder())?;
                    if let (Some(def), Some(value), Some(object)) = (
                        attrs.get("THE-ATTRIBUTE-DEFINITION-STRING-REF"),
                        attrs.get("THE-VALUE"),
                        current.as_mut(),
                    ) {
                        if value.len() > MAX_ATTRIBUTE_BYTES {
                            return Err(ImportFailure::refused(
                                "reqif.attribute-limit",
                                "selected attribute value exceeds 64 KiB",
                            ));
                        }
                        if mapping.attribute_definitions.values().any(|id| id == def)
                            && object.values.insert(def.clone(), value.clone()).is_some()
                        {
                            return Err(ImportFailure::refused(
                                "reqif.duplicate-attribute",
                                "SPEC-OBJECT repeats a mapped attribute",
                            ));
                        }
                    }
                }
            }
            Event::End(end) => {
                match end.local_name().as_ref() {
                    "SPEC-OBJECT" => {
                        if let Some(object) = current.take() {
                            objects.push(object);
                        }
                    }
                    "SPEC-OBJECTS" => in_objects = false,
                    "ATTRIBUTE-DEFINITIONS" => in_definitions = false,
                    _ => {}
                }
                depth = depth.saturating_sub(1);
            }
            Event::DocType(_) => {
                return Err(ImportFailure::refused(
                    "reqif.xml-dtd",
                    "DTD declarations and external entities are not accepted",
                ));
            }
            Event::Eof => break,
            _ => {}
        }
        let _ = (&in_definitions, &in_objects);
    }
    if !root_seen {
        return Err(ImportFailure::refused(
            "reqif.xml-root",
            "XML root must be REQ-IF",
        ));
    }
    let expected: BTreeSet<&String> = mapping.attribute_definitions.values().collect();
    if expected.iter().any(|id| !definitions.contains(*id)) {
        return Err(ImportFailure::refused(
            "reqif.mapping-definition-missing",
            "a mapped attribute definition is absent or is not a string definition",
        ));
    }
    let mut result = Vec::new();
    for object in objects {
        let get = |semantic: &str| -> Result<&str, ImportFailure> {
            let def = mapping.attribute_definitions.get(semantic).ok_or_else(|| {
                ImportFailure::refused("reqif.mapping-fields", format!("mapping lacks {semantic}"))
            })?;
            object.values.get(def).map(String::as_str).ok_or_else(|| {
                ImportFailure::refused(
                    "reqif.attribute-missing",
                    format!("SPEC-OBJECT {} lacks {semantic}", object.reqif_id),
                )
            })
        };
        let item_id = mapping
            .attribute_definitions
            .get("IX_SOURCE_ITEM_ID")
            .and_then(|def| object.values.get(def))
            .filter(|value| !value.is_empty())
            .cloned()
            .unwrap_or_else(|| object.reqif_id.clone());
        let dependency_text = get("IX_REQUIREMENT_DEPENDENCIES")?;
        let dependencies: Vec<String> = if dependency_text.trim().eq_ignore_ascii_case("none") {
            Vec::new()
        } else {
            serde_json::from_str(dependency_text).map_err(|error| {
                ImportFailure::refused("reqif.dependencies-invalid", error.to_string())
            })?
        };
        let mut criteria: Vec<Criterion> = serde_json::from_str(get("IX_CRITERIA_JSON")?)
            .map_err(|error| ImportFailure::refused("reqif.criteria-invalid", error.to_string()))?;
        criteria.sort_by(|left, right| left.key.cmp(&right.key));
        if criteria
            .iter()
            .any(|criterion| criterion.key.trim().is_empty())
            || criteria.windows(2).any(|pair| pair[0].key == pair[1].key)
        {
            return Err(ImportFailure::refused(
                "reqif.criteria-invalid",
                "criterion keys must be nonempty and unique",
            ));
        }
        let mut dependencies = dependencies;
        dependencies.sort();
        dependencies.dedup();
        let content = Projection {
            source_namespace: get("IX_SOURCE_NAMESPACE")?.to_owned(),
            item_id,
            requirement_kind: get("IX_REQUIREMENT_KIND")?.to_owned(),
            title: get("IX_REQUIREMENT_TITLE")?.to_owned(),
            description: get("IX_REQUIREMENT_DESCRIPTION")?.to_owned(),
            why: get("IX_REQUIREMENT_WHY")?.to_owned(),
            dependencies,
            criteria,
        };
        if content.source_namespace.trim().is_empty()
            || content.item_id.trim().is_empty()
            || content.title.trim().is_empty()
        {
            return Err(ImportFailure::refused(
                "reqif.identity-invalid",
                "source namespace, item id, and title must be nonempty",
            ));
        }
        if content.requirement_kind != "FR" {
            return Err(ImportFailure::refused(
                "reqif.kind-invalid",
                "v1 ReqIF import accepts only FR requirements",
            ));
        }
        if content.criteria.iter().any(|criterion| {
            criterion.text.trim().is_empty() || criterion.verification.trim().is_empty()
        }) {
            return Err(ImportFailure::refused(
                "reqif.criteria-invalid",
                "criterion text and verification must be nonempty",
            ));
        }
        let revision = mapping
            .attribute_definitions
            .get("IX_SOURCE_REVISION")
            .and_then(|def| object.values.get(def))
            .cloned();
        let last_changed = mapping
            .attribute_definitions
            .get("IX_SOURCE_LAST_CHANGED")
            .and_then(|def| object.values.get(def))
            .cloned()
            .or(object.last_changed);
        result.push(SourceItem {
            content,
            revision,
            last_changed,
        });
    }
    Ok(result)
}

fn xml_attrs(
    start: &BytesStart<'_>,
    decoder: quick_xml::encoding::Decoder,
) -> Result<BTreeMap<String, String>, ImportFailure> {
    let mut result = BTreeMap::new();
    for item in start.attributes() {
        let item =
            item.map_err(|error| ImportFailure::refused("reqif.xml-attribute", error.to_string()))?;
        let key = item.key.as_ref().to_owned();
        let value = item
            .decode_and_unescape_value(decoder)
            .map_err(|error| ImportFailure::refused("reqif.xml-attribute", error.to_string()))?
            .into_owned();
        result.insert(key, value);
    }
    Ok(result)
}

fn validate_module(module: &Path) -> Result<(), ImportFailure> {
    let schema_path = module.join("schemas/FR.json");
    let schema_bytes = read_bounded_regular(&schema_path, 1024 * 1024, "FR schema")?;
    let schema: Value = serde_json::from_slice(&schema_bytes).map_err(|error| {
        ImportFailure::refused("reqif.module-schema-invalid", error.to_string())
    })?;
    if schema
        .pointer("/properties/externalSource/$ref")
        .and_then(Value::as_str)
        .is_none()
    {
        return Err(ImportFailure::refused(
            "reqif.module-incompatible",
            "module FR schema lacks externalSource",
        ));
    }
    let mappings_path = module.join("mappings.yaml");
    let mapping_text = fs::read_to_string(&mappings_path).map_err(|error| {
        ImportFailure::refused("reqif.module-mapping-unreadable", error.to_string())
    })?;
    let mapping: Value = quoin_yaml::from_str_without_aliases(&mapping_text).map_err(|error| {
        ImportFailure::refused("reqif.module-mapping-invalid", error.to_string())
    })?;
    if mapping
        .pointer("/models/FR/properties/externalSource/kind")
        .and_then(Value::as_str)
        != Some("frontmatter")
        || mapping
            .pointer("/models/FR/properties/externalSource/source/key")
            .and_then(Value::as_str)
            != Some("external_source")
        || mapping
            .pointer("/models/FR/properties/externalSource/lossless")
            .and_then(Value::as_bool)
            != Some(false)
    {
        return Err(ImportFailure::refused(
            "reqif.module-incompatible",
            "module mapping does not preserve external_source frontmatter",
        ));
    }
    Ok(())
}
fn read_state(path: &Path) -> Result<ImportState, ImportFailure> {
    if !path.exists() {
        return Ok(ImportState {
            schema_version: STATE_SCHEMA.to_owned(),
            items: Vec::new(),
        });
    }
    let bytes = read_bounded_regular(path, 8 * 1024 * 1024, "import state")?;
    let state: ImportState = serde_json::from_slice(&bytes)
        .map_err(|error| ImportFailure::refused("reqif.state-invalid", error.to_string()))?;
    if state.schema_version != STATE_SCHEMA {
        return Err(ImportFailure::refused(
            "reqif.state-version",
            "unsupported import state version",
        ));
    }
    for entry in &state.items {
        let path = Path::new(&entry.relative_path);
        if !entry.relative_path.starts_with("spec/functional/")
            || path
                .components()
                .any(|component| !matches!(component, std::path::Component::Normal(_)))
        {
            return Err(ImportFailure::refused(
                "reqif.state-path",
                "import state contains a path outside spec/functional",
            ));
        }
    }
    Ok(state)
}
fn reconcile_pending(
    scope: &Path,
    state_path: &Path,
    state: &mut ImportState,
) -> Result<(), ImportFailure> {
    let mut recovered = false;
    for entry in &mut state.items {
        if let Some(pending) = entry.pending.clone() {
            let path = scope.join(&entry.relative_path);
            let existing = fs::read_to_string(&path).unwrap_or_default();
            let suffix = managed_suffix(&existing).unwrap_or_default();
            let body = render_body(
                &entry.local_id,
                &pending.content,
                &pending.criterion_ids,
                &pending.criterion_history,
            );
            let record = render_record(entry, &pending, &body, &suffix);
            atomic_write(&path, record.as_bytes())?;
            entry.current = Some(pending);
            entry.pending = None;
            recovered = true;
        }
    }
    if recovered {
        write_state(scope, state_path, state)?;
    }
    Ok(())
}
fn ensure_existing_imports_have_state(
    records_dir: &Path,
    state: &ImportState,
) -> Result<(), ImportFailure> {
    let known: BTreeSet<&str> = state
        .items
        .iter()
        .map(|entry| entry.relative_path.as_str())
        .collect();
    for item in fs::read_dir(records_dir)
        .map_err(|error| ImportFailure::refused("reqif.records-unreadable", error.to_string()))?
    {
        let item = item.map_err(|error| {
            ImportFailure::refused("reqif.records-unreadable", error.to_string())
        })?;
        let path = item.path();
        if path.extension().and_then(|value| value.to_str()) != Some("md") {
            continue;
        }
        let text = fs::read_to_string(&path).map_err(|error| {
            ImportFailure::refused("reqif.record-unreadable", error.to_string())
        })?;
        if text.lines().any(|line| line.trim() == "external_source:") {
            let relative = path
                .strip_prefix(
                    records_dir
                        .parent()
                        .and_then(Path::parent)
                        .unwrap_or(records_dir),
                )
                .unwrap_or(&path)
                .to_string_lossy();
            if !known.contains(relative.as_ref()) {
                return Err(ImportFailure::refused(
                    "reqif.unmanaged-source-record",
                    format!(
                        "{} has external_source but no importer state",
                        path.display()
                    ),
                ));
            }
        }
    }
    for entry in &state.items {
        if !records_dir
            .join(
                Path::new(&entry.relative_path)
                    .file_name()
                    .unwrap_or_default(),
            )
            .is_file()
        {
            return Err(ImportFailure::refused(
                "reqif.record-missing",
                format!("{} is missing", entry.relative_path),
            ));
        }
    }
    Ok(())
}
fn highest_fr_number(records_dir: &Path) -> Result<u32, ImportFailure> {
    let mut highest = 0;
    for item in fs::read_dir(records_dir)
        .map_err(|error| ImportFailure::refused("reqif.records-unreadable", error.to_string()))?
    {
        let item = item.map_err(|error| {
            ImportFailure::refused("reqif.records-unreadable", error.to_string())
        })?;
        if let Some(stem) = item.path().file_stem().and_then(|value| value.to_str()) {
            if let Some(number) = stem
                .strip_prefix("FR-")
                .and_then(|value| value.split('-').next())
                .and_then(|value| value.parse::<u32>().ok())
            {
                highest = highest.max(number);
            }
        }
    }
    Ok(highest)
}
fn identity_key(namespace: &str, item_id: &str) -> String {
    format!("{namespace}\0{item_id}")
}
fn content_digest(content: &Projection) -> Result<String, ImportFailure> {
    let bytes = serde_json::to_vec(content)
        .map_err(|error| ImportFailure::refused("reqif.digest-failed", error.to_string()))?;
    let mut hash = Sha256::new();
    hash.update(bytes);
    Ok(format!("sha256:{:x}", hash.finalize()))
}
fn compare_version(
    current: &StoredProjection,
    revision: &str,
    last_changed: Option<&str>,
    digest: &str,
    accept: bool,
    item_id: &str,
) -> Result<(), ImportFailure> {
    if current.revision == revision && current.digest != digest {
        return Err(ImportFailure::refused(
            "reqif.equal-revision-conflict",
            format!("{item_id} has changed content at the same source revision"),
        ));
    }
    if current.digest == digest {
        return Ok(());
    }
    if let (Ok(old), Ok(new)) = (current.revision.parse::<u64>(), revision.parse::<u64>()) {
        if new < old {
            return Err(ImportFailure::refused(
                "reqif.stale-revision",
                format!("{item_id} source revision moved backwards"),
            ));
        }
        return Ok(());
    }
    if let (Some(old), Some(new)) = (current.last_changed.as_deref(), last_changed) {
        let old_time = OffsetDateTime::parse(old, &Rfc3339).map_err(|error| {
            ImportFailure::refused("reqif.state-timestamp-invalid", error.to_string())
        })?;
        let new_time = OffsetDateTime::parse(new, &Rfc3339).map_err(|error| {
            ImportFailure::refused("reqif.timestamp-invalid", error.to_string())
        })?;
        if new_time < old_time {
            return Err(ImportFailure::refused(
                "reqif.stale-revision",
                format!("{item_id} source timestamp moved backwards"),
            ));
        }
        return Ok(());
    }
    if accept {
        Ok(())
    } else {
        Err(ImportFailure::refused(
            "reqif.unordered-revision",
            format!(
                "{item_id} changed content with an opaque or missing revision; pass --accept-unversioned-change"
            ),
        ))
    }
}
fn verify_record_matches_state(
    scope: &Path,
    entry: &StateEntry,
    stored: &StoredProjection,
) -> Result<(), ImportFailure> {
    let path = scope.join(&entry.relative_path);
    let text = fs::read_to_string(&path)
        .map_err(|error| ImportFailure::refused("reqif.record-unreadable", error.to_string()))?;
    let suffix = managed_suffix(&text).ok_or_else(|| {
        ImportFailure::refused(
            "reqif.local-edit",
            format!("{} lost its managed source markers", entry.local_id),
        )
    })?;
    let expected_body = render_body(
        &entry.local_id,
        &stored.content,
        &stored.criterion_ids,
        &stored.criterion_history,
    );
    let expected = render_record(entry, stored, &expected_body, &suffix);
    if text != expected {
        return Err(ImportFailure::refused(
            "reqif.local-edit",
            format!(
                "{} has local edits inside source-owned fields",
                entry.local_id
            ),
        ));
    }
    Ok(())
}
fn update_criterion_history(
    current: &StoredProjection,
    criteria: &[Criterion],
) -> Result<(BTreeMap<String, u32>, BTreeMap<String, Criterion>), ImportFailure> {
    let mut ids = current.criterion_ids.clone();
    let mut history = current.criterion_history.clone();
    let mut next = ids.values().copied().max().unwrap_or(0).saturating_add(1);
    for criterion in criteria {
        if !ids.contains_key(&criterion.key) {
            ids.insert(criterion.key.clone(), next);
            next = next.saturating_add(1);
        }
        history.insert(criterion.key.clone(), criterion.clone());
    }
    Ok((ids, history))
}
fn stored_projection(
    content: Projection,
    revision: String,
    last_changed: Option<String>,
    pulled_at: String,
    digest: String,
    criterion_ids: BTreeMap<String, u32>,
    criterion_history: BTreeMap<String, Criterion>,
) -> Result<StoredProjection, ImportFailure> {
    Ok(StoredProjection {
        revision,
        last_changed,
        pulled_at,
        digest,
        content,
        criterion_ids,
        criterion_history,
    })
}
fn render_body(
    local_id: &str,
    content: &Projection,
    ids: &BTreeMap<String, u32>,
    history: &BTreeMap<String, Criterion>,
) -> String {
    let mut out = format!(
        "{START_MARKER}\n## Description\n{}\n\n### Rationale\n{}\n\n## Dependencies\n",
        markdown_text(&content.description),
        markdown_text(&content.why)
    );
    if content.dependencies.is_empty() {
        out.push_str("None\n");
    } else {
        for dep in &content.dependencies {
            out.push_str(&format!("- {}\n", markdown_text(dep)));
        }
    }
    out.push_str(
        "\n## Acceptance Criteria\n| Criterion | Statement | Verification |\n|---|---|---|\n",
    );
    for (key, id) in ids {
        if let Some(item) = history.get(key) {
            let active = content
                .criteria
                .iter()
                .any(|criterion| criterion.key == *key);
            out.push_str(&format!(
                "| {local_id}-AC-{id} | {} | {} |\n",
                markdown_cell(if active { &item.text } else { "Withdrawn" }),
                markdown_cell(if active {
                    &item.verification
                } else {
                    "Withdrawn"
                })
            ));
        }
    }
    out.push_str(END_MARKER);
    out.push('\n');
    out
}
fn write_state(scope: &Path, path: &Path, state: &ImportState) -> Result<(), ImportFailure> {
    let parent = path
        .parent()
        .ok_or_else(|| ImportFailure::refused("reqif.state-path", "invalid state path"))?;
    fs::create_dir_all(parent)
        .map_err(|error| ImportFailure::refused("reqif.write-failed", error.to_string()))?;
    let bytes = serde_json::to_vec_pretty(state)
        .map_err(|error| ImportFailure::refused("reqif.state-serialize", error.to_string()))?;
    atomic_write(path, &bytes)?;
    let _ = scope;
    Ok(())
}
fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), ImportFailure> {
    let parent = path
        .parent()
        .ok_or_else(|| ImportFailure::refused("reqif.write-path", "invalid output path"))?;
    fs::create_dir_all(parent)
        .map_err(|error| ImportFailure::refused("reqif.write-failed", error.to_string()))?;
    let tmp = parent.join(format!(".reqif-{}.tmp", std::process::id()));
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(&tmp)
        .map_err(|error| ImportFailure::refused("reqif.write-failed", error.to_string()))?;
    file.write_all(bytes)
        .and_then(|_| file.sync_all())
        .map_err(|error| ImportFailure::refused("reqif.write-failed", error.to_string()))?;
    fs::rename(&tmp, path)
        .map_err(|error| ImportFailure::refused("reqif.write-failed", error.to_string()))
}
fn markdown_cell(text: &str) -> String {
    markdown_text(text)
        .replace('|', "\\|")
        .replace('\n', " ")
        .replace('\r', " ")
}
fn markdown_text(text: &str) -> String {
    let mut rendered = String::with_capacity(text.len());
    for character in text.chars() {
        if matches!(
            character,
            '\\' | '`'
                | '*'
                | '_'
                | '{'
                | '}'
                | '['
                | ']'
                | '('
                | ')'
                | '#'
                | '+'
                | '-'
                | '.'
                | '!'
                | '>'
        ) {
            rendered.push('\\');
        }
        if character == '\n' {
            rendered.push_str("<br>");
        } else if character != '\r' {
            rendered.push(character);
        }
    }
    rendered
}
fn managed_suffix(text: &str) -> Option<String> {
    let end = text.find(END_MARKER)? + END_MARKER.len();
    Some(text[end..].to_owned())
}
fn render_record(
    entry: &StateEntry,
    stored: &StoredProjection,
    body: &str,
    suffix: &str,
) -> String {
    let content = &stored.content;
    format!(
        "---\nid: {}\ntitle: {}\ntype: {}\nrelationships: []\nexternal_source:\n  sourceNamespace: {}\n  itemId: {}\n  revision: {}\n  pulledAt: {}\n  digest: {}\n---\n\n# {}: {}\n\n{}{}",
        entry.local_id,
        serde_json::to_string(&content.title).unwrap_or_else(|_| "\"invalid\"".to_owned()),
        content.requirement_kind,
        serde_json::to_string(&content.source_namespace).unwrap_or_default(),
        serde_json::to_string(&content.item_id).unwrap_or_default(),
        serde_json::to_string(&stored.revision).unwrap_or_default(),
        serde_json::to_string(&stored.pulled_at).unwrap_or_default(),
        stored.digest,
        entry.local_id,
        markdown_text(&content.title),
        body,
        suffix
    )
}
fn now_rfc3339() -> Result<String, ImportFailure> {
    OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .map_err(|error| ImportFailure::refused("reqif.clock", error.to_string()))
}
fn slug(title: &str) -> String {
    let value: String = title
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    value
        .split('-')
        .filter(|part| !part.is_empty())
        .take(8)
        .collect::<Vec<_>>()
        .join("-")
}

#[cfg(test)]
mod tests {
    use super::*;
    use ix_trace_rs::trace;

    fn mapping() -> MappingFile {
        let attribute_definitions = REQUIRED_ATTRIBUTES
            .iter()
            .map(|key| ((*key).to_owned(), format!("def-{key}")))
            .collect();
        MappingFile {
            schema_version: MAPPING_SCHEMA.to_owned(),
            attribute_definitions,
        }
    }

    fn xml() -> String {
        let mapping = mapping();
        let defs = mapping
            .attribute_definitions
            .values()
            .map(|id| format!("<ATTRIBUTE-DEFINITION-STRING IDENTIFIER=\"{id}\"/>"))
            .collect::<String>();
        let values = [("IX_SOURCE_NAMESPACE", "vendor/project"), ("IX_REQUIREMENT_KIND", "FR"), ("IX_REQUIREMENT_TITLE", "A requirement"), ("IX_REQUIREMENT_DESCRIPTION", "Description"), ("IX_REQUIREMENT_WHY", "Rationale"), ("IX_REQUIREMENT_DEPENDENCIES", "[]"), ("IX_CRITERIA_JSON", "[]")].iter().map(|(key, value)| format!("<ATTRIBUTE-VALUE-STRING THE-ATTRIBUTE-DEFINITION-STRING-REF=\"{}\" THE-VALUE=\"{value}\"/>", mapping.attribute_definitions[*key])).collect::<String>();
        format!(
            "<REQ-IF><ATTRIBUTE-DEFINITIONS>{defs}</ATTRIBUTE-DEFINITIONS><SPEC-OBJECTS><SPEC-OBJECT IDENTIFIER=\"item-1\">{values}</SPEC-OBJECT></SPEC-OBJECTS></REQ-IF>"
        )
    }

    #[test]
    #[trace("FR-250-AC-1", "FR-250-AC-2")]
    fn parses_mapped_reqif_and_uses_identifier_fallback() {
        let result = parse_source_items(xml().as_bytes(), &mapping()).expect("valid ReqIF parses");
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].content.item_id, "item-1");
        assert_eq!(result[0].content.title, "A requirement");
    }

    #[test]
    #[trace("FR-250-AC-3")]
    fn rejects_dtd_before_projecting_records() {
        let source = xml().replacen(
            "<REQ-IF>",
            "<!DOCTYPE REQ-IF [<!ENTITY ext SYSTEM 'file:///etc/passwd'>]><REQ-IF>",
            1,
        );
        assert!(parse_source_items(source.as_bytes(), &mapping()).is_err());
    }
}
