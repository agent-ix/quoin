// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Offline `ReqIF` 1.2 import into existing FR records (FR-254, PLAT-2435).
//!
//! The command never opens a network connection. It validates a complete
//! bounded interchange batch before writing records and retains criterion
//! identities in a small versioned repository state file.

mod absence;
#[cfg(any(test, fuzzing))]
#[path = "reqif_import/rules.rs"]
pub(crate) mod rules;

use clap::{Arg, ArgAction, ArgMatches, Command};
use ix_cli_kit::exit::Outcome;
use ix_trace_rs::implements;
use quick_xml::Reader;
use quick_xml::events::{BytesRef, BytesStart, BytesText, Event};
use quoin_core::protocol::{Diagnostic, Response};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write as _};
use std::path::{Path, PathBuf};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

/// Root-help description for the `import` command family.
pub(crate) const ABOUT: &str = "Import source-owned requirements and API contracts.";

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
const MAX_STATE_BYTES: usize = 8 * 1024 * 1024;
const REQIF_NAMESPACE: &str = "http://www.omg.org/spec/ReqIF/20110401/reqif.xsd";
const VERIFICATION_METHODS: &[&str] = &["Analysis", "Demonstration", "Inspection", "Test"];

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

/// The `quoin import` command and its `ReqIF` subcommand.
pub(crate) fn command() -> Command {
    Command::new("import")
        .about(ABOUT)
        .subcommand_required(true)
        .arg_required_else_help(true)
        .subcommand(crate::contracts::import_args())
        .subcommand(crate::contracts::impact_args())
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

/// Run a parsed `ReqIF` import command.
pub(crate) fn run(arguments: &ArgMatches) -> Result<Response, String> {
    if let Some((operation @ ("contracts" | "impact"), args)) = arguments.subcommand() {
        return crate::contracts::run(operation, args);
    }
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
        |_| {},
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

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct MappingFile {
    #[serde(rename = "schemaVersion")]
    schema_version: String,
    #[serde(rename = "attributeDefinitions")]
    attribute_definitions: BTreeMap<String, String>,
    #[serde(
        rename = "revisionKind",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    revision_kind: Option<RevisionKind>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum RevisionKind {
    Opaque,
    Integer,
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
    revision_kind: Option<RevisionKind>,
    last_changed: Option<String>,
    pulled_at: String,
    digest: String,
    content: Projection,
    criterion_ids: BTreeMap<String, u32>,
    criterion_history: BTreeMap<String, Criterion>,
}

/// The source version a record is compared by and stored under.
#[derive(Debug)]
struct SourceVersion {
    revision: String,
    revision_kind: Option<RevisionKind>,
    last_changed: Option<String>,
}

/// Every criterion number a record has issued, and the last text of each.
#[derive(Debug)]
struct CriterionLedger {
    ids: BTreeMap<String, u32>,
    history: BTreeMap<String, Criterion>,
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
    /// Absent in state written before sightings were recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    seen_in: Option<absence::SeenIn>,
    /// A person deleted the record of this gone requirement. The entry keeps
    /// its ids for the source identity.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    retired: bool,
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
    values: BTreeMap<String, String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum CapturedAttributeText {
    Definition,
    Value,
}

#[derive(Debug)]
struct RawAttributeValue {
    definition_id: Option<String>,
    value: String,
    /// The value was given, by the attribute or by the element.
    value_present: bool,
    capture: Option<CapturedAttributeText>,
}

impl RawAttributeValue {
    /// A value is given once: a second one would replace or extend the first.
    fn give_value(&mut self) -> Result<(), ImportFailure> {
        if std::mem::replace(&mut self.value_present, true) {
            return Err(ImportFailure::refused(
                "reqif.duplicate-attribute-value",
                "string value supplies THE-VALUE more than once",
            ));
        }
        Ok(())
    }

    /// Add text to the part that is open. White space between the elements is
    /// layout; other text there belongs to no part.
    fn push(&mut self, text: &str) -> Result<(), ImportFailure> {
        match self.capture {
            Some(CapturedAttributeText::Definition) => self
                .definition_id
                .get_or_insert_with(String::new)
                .push_str(text),
            Some(CapturedAttributeText::Value) => self.value.push_str(text),
            None if text.trim().is_empty() => {}
            None => {
                return Err(ImportFailure::refused(
                    "reqif.attribute-text",
                    "string value has text outside THE-VALUE and its definition reference",
                ));
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug)]
struct SourceItem {
    /// The `SPEC-OBJECT` identifier, which specifications list.
    transport_id: String,
    content: Projection,
    revision: Option<String>,
    revision_kind: Option<RevisionKind>,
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
    comparison: absence::Comparison,
    diagnostics: Vec<Diagnostic>,
}

/// The `--json` report.
#[derive(Serialize)]
struct JsonReport<'a> {
    created: usize,
    updated: usize,
    unchanged: usize,
    #[serde(flatten)]
    comparison: &'a absence::Comparison,
}

impl ImportResult {
    /// The shell prints `rendered`, so it carries the JSON report when asked.
    #[implements("FR-254-AC-13")]
    fn response(self, json: bool) -> Response {
        let rendered = if json {
            let report = serde_json::json!(JsonReport {
                created: self.imported,
                updated: self.updated,
                unchanged: self.unchanged,
                comparison: &self.comparison,
            });
            format!("{report:#}")
        } else {
            format!(
                "ReqIF import: {} created, {} updated, {} unchanged{}",
                self.imported,
                self.updated,
                self.unchanged,
                self.comparison.text()
            )
        };
        let outcome = if self.diagnostics.is_empty() {
            Outcome::Ok
        } else {
            Outcome::Partial
        };
        Response {
            payload: serde_json::json!({ "rendered": rendered }),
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

/// The scope's canonical root and its records directory.
fn open_scope(scope_path: &Path) -> Result<(PathBuf, PathBuf), ImportFailure> {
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
    Ok((scope, records_dir))
}

/// The projection a source item is compared with: the pending one if a write is
/// outstanding, else the current one.
fn effective_projection(entry: &StateEntry) -> Result<&StoredProjection, ImportFailure> {
    entry
        .pending
        .as_ref()
        .or(entry.current.as_ref())
        .ok_or_else(|| {
            ImportFailure::refused(
                "reqif.pending-state",
                format!("{} has unresolved import state", entry.local_id),
            )
        })
}

/// Refuse a dependency on an item neither the batch nor the state holds, a
/// retired one not counting, and an unreadable source timestamp.
#[implements("FR-254-AC-2", "FR-254-AC-17")]
fn check_references(items: &[SourceItem], state: &ImportState) -> Result<(), ImportFailure> {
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
                .filter(|entry| !entry.retired)
                .map(|entry| (entry.source_namespace.clone(), entry.item_id.clone())),
        )
        .collect();
    for item in items {
        for dependency in &item.content.dependencies {
            if !present.contains(&(item.content.source_namespace.clone(), dependency.clone())) {
                let retired = state.items.iter().find(|entry| {
                    entry.retired
                        && entry.source_namespace == item.content.source_namespace
                        && entry.item_id == *dependency
                });
                let detail = retired.map_or_else(
                    || {
                        format!(
                            "{} depends on missing source item {dependency}",
                            item.content.item_id
                        )
                    },
                    |entry| {
                        format!(
                            "{} depends on source item {dependency}, which is retired because its record {} was deleted; restore the record, for example from version control, or remove the dependency at its source",
                            item.content.item_id, entry.relative_path
                        )
                    },
                );
                return Err(ImportFailure::refused(
                    "reqif.dependency-unresolved",
                    detail,
                ));
            }
        }
        if let Some(timestamp) = item.last_changed.as_deref() {
            OffsetDateTime::parse(timestamp, &Rfc3339).map_err(|error| {
                ImportFailure::refused("reqif.timestamp-invalid", error.to_string())
            })?;
        }
    }
    Ok(())
}

/// Refuse a repeated source identity or a version the state cannot follow, and
/// count the items the state does not hold yet.
#[implements("FR-254-AC-4")]
fn check_batch(
    items: &[SourceItem],
    state: &ImportState,
    accept_unversioned_change: bool,
) -> Result<usize, ImportFailure> {
    let mut batch_identities = BTreeSet::new();
    let mut new_source_count = 0usize;
    for item in items {
        let identity = identity_key(&item.content.source_namespace, &item.content.item_id);
        if !batch_identities.insert(identity) {
            return Err(ImportFailure::refused(
                "reqif.duplicate-source-identity",
                format!(
                    "batch repeats source identity ({}, {})",
                    item.content.source_namespace, item.content.item_id
                ),
            ));
        }
        let Some(entry) = state.items.iter().find(|entry| {
            entry.source_namespace == item.content.source_namespace
                && entry.item_id == item.content.item_id
        }) else {
            new_source_count += 1;
            u32::try_from(item.content.criteria.len()).map_err(|_| {
                ImportFailure::refused("reqif.criteria-limit", "too many criteria in a record")
            })?;
            continue;
        };
        let effective = effective_projection(entry)?;
        let digest = content_digest(&item.content)?;
        let version = effective_source_metadata(
            Some(effective),
            item.revision.as_deref(),
            item.revision_kind,
            item.last_changed.as_deref(),
            &digest,
            &item.content.item_id,
        )?;
        compare_version(
            effective,
            &version,
            &digest,
            accept_unversioned_change,
            &item.content.item_id,
        )?;
        update_criterion_history(effective, &item.content.criteria)?;
    }
    Ok(new_source_count)
}

/// The first free FR number, once every new item is known to fit after it.
fn first_local_number(
    records_dir: &Path,
    state: &ImportState,
    new_source_count: usize,
) -> Result<u32, ImportFailure> {
    let next_local_number = highest_fr_number(records_dir, state)?
        .checked_add(1)
        .ok_or_else(|| {
            ImportFailure::refused("reqif.id-space-exhausted", "FR id space exhausted")
        })?;
    let new_source_count = u32::try_from(new_source_count).map_err(|_| {
        ImportFailure::refused("reqif.id-space-exhausted", "too many new source identities")
    })?;
    next_local_number
        .checked_add(new_source_count)
        .ok_or_else(|| {
            ImportFailure::refused("reqif.id-space-exhausted", "FR id space exhausted")
        })?;
    Ok(next_local_number)
}

/// The ledger of a record's first import: criteria numbered in order from one.
fn first_ledger(criteria: &[Criterion]) -> Result<CriterionLedger, ImportFailure> {
    let mut ids = BTreeMap::new();
    let mut history = BTreeMap::new();
    for (index, criterion) in criteria.iter().enumerate() {
        let number = u32::try_from(index + 1).map_err(|_| {
            ImportFailure::refused("reqif.criteria-limit", "too many criteria in a record")
        })?;
        ids.insert(criterion.key.clone(), number);
        history.insert(criterion.key.clone(), criterion.clone());
    }
    Ok(CriterionLedger { ids, history })
}

/// Stage one checked item in the state as a pending record, allocating its local
/// id if it is new.
#[implements("FR-254-AC-2", "FR-254-AC-4")]
fn stage_item(
    state: &mut ImportState,
    item: &SourceItem,
    next_local_number: &mut u32,
    result: &mut ImportResult,
) -> Result<(), ImportFailure> {
    let digest = content_digest(&item.content)?;
    let existing_index = state.items.iter().position(|entry| {
        entry.source_namespace == item.content.source_namespace
            && entry.item_id == item.content.item_id
    });
    let effective = existing_index
        .and_then(|index| state.items.get(index))
        .and_then(|entry| entry.pending.as_ref().or(entry.current.as_ref()));
    let requested = effective_source_metadata(
        effective,
        item.revision.as_deref(),
        item.revision_kind,
        item.last_changed.as_deref(),
        &digest,
        &item.content.item_id,
    )?;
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
    let (local_id, relative_path, ledger) = if let Some(index) = existing_index {
        let entry = state.items.get(index).ok_or_else(|| {
            ImportFailure::refused("reqif.state-invalid", "source state index is inconsistent")
        })?;
        let ledger =
            update_criterion_history(effective_projection(entry)?, &item.content.criteria)?;
        (entry.local_id.clone(), entry.relative_path.clone(), ledger)
    } else {
        let id_number = *next_local_number;
        *next_local_number = next_local_number.checked_add(1).ok_or_else(|| {
            ImportFailure::refused("reqif.id-space-exhausted", "FR id space exhausted")
        })?;
        let local_id = format!("FR-{id_number:03}");
        let relative_path = format!(
            "spec/functional/{local_id}-{}.md",
            slug(&item.content.title)
        );
        (
            local_id,
            relative_path,
            first_ledger(&item.content.criteria)?,
        )
    };
    let no_change = existing_index.is_some_and(|index| {
        state
            .items
            .get(index)
            .filter(|entry| !entry.retired)
            .and_then(|entry| entry.pending.as_ref().or(entry.current.as_ref()))
            .is_some_and(|current| {
                current.digest == digest
                    && current.revision == requested.revision
                    && current.revision_kind == requested.revision_kind
                    && current.last_changed == requested.last_changed
            })
    });
    if no_change {
        result.unchanged += 1;
        return Ok(());
    }
    let stored = StoredProjection {
        revision: requested.revision,
        revision_kind: requested.revision_kind,
        last_changed: requested.last_changed,
        pulled_at: now_rfc3339()?,
        digest,
        content: item.content.clone(),
        criterion_ids: ledger.ids,
        criterion_history: ledger.history,
    };
    if let Some(index) = existing_index {
        let entry = state.items.get_mut(index).ok_or_else(|| {
            ImportFailure::refused("reqif.state-invalid", "source state index is inconsistent")
        })?;
        stage_existing(entry, stored, result);
    } else {
        state.items.push(StateEntry {
            source_namespace: item.content.source_namespace.clone(),
            item_id: item.content.item_id.clone(),
            local_id,
            relative_path,
            current: None,
            pending: Some(stored),
            seen_in: None,
            retired: false,
        });
        result.imported += 1;
    }
    Ok(())
}

/// Stage the new projection of a record the state already holds.
#[implements("FR-254-AC-17")]
fn stage_existing(entry: &mut StateEntry, stored: StoredProjection, result: &mut ImportResult) {
    if std::mem::take(&mut entry.retired) {
        // Its record was deleted, so it is written as a first one.
        entry.current = None;
        result.imported += 1;
    } else {
        result.updated += 1;
    }
    entry.pending = Some(stored);
}

#[implements(
    "FR-254-AC-1",
    "FR-254-AC-2",
    "FR-254-AC-4",
    "FR-254-AC-5",
    "FR-254-AC-8",
    "FR-254-AC-10",
    "FR-254-AC-16"
)]
fn import_reqif(
    input_path: &Path,
    scope_path: &Path,
    module_path: &Path,
    mapping_path: &Path,
    accept_unversioned_change: bool,
    before_journal_write: impl FnOnce(&Path),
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
    let outline = absence::read_outline(&input)?;
    let file_name = input_path
        .file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned());

    let (scope, records_dir) = open_scope(scope_path)?;
    let state_path = scope.join(STATE_RELATIVE_PATH);
    let _scope_lock = lock_scope(&scope)
        .map_err(|error| ImportFailure::refused("reqif.scope-lock", error.to_string()))?;
    let mut state = read_state(&state_path)?;
    let settled =
        absence::settle_missing_records(&scope, &mut state, &items, &file_name, &outline)?;
    let records_changed = settled.changed;
    preflight_state_projections(&scope, &state)?;
    ensure_existing_imports_have_state(&records_dir, &state)?;
    check_references(&items, &state)?;
    let new_source_count = check_batch(&items, &state, accept_unversioned_change)?;
    let mut next_local_number = first_local_number(&records_dir, &state, new_source_count)?;
    reconcile_pending(&scope, &state_path, &mut state)?;

    let mut result = ImportResult::default();
    let mut seen = BTreeSet::new();
    let mut new_items = items;
    new_items.sort_by(|left, right| {
        (&left.content.source_namespace, &left.content.item_id)
            .cmp(&(&right.content.source_namespace, &right.content.item_id))
    });

    result.comparison = absence::compare(&state, &new_items, &file_name, &outline, settled);
    if let Some(diagnostic) = incomplete_file(&outline.missing_objects(&new_items)) {
        result.diagnostics.push(diagnostic);
    }

    for item in &new_items {
        let identity = identity_key(&item.content.source_namespace, &item.content.item_id);
        if !seen.insert(identity) {
            return Err(ImportFailure::refused(
                "reqif.duplicate-source-identity",
                format!(
                    "batch repeats source identity ({}, {})",
                    item.content.source_namespace, item.content.item_id
                ),
            ));
        }
        stage_item(&mut state, item, &mut next_local_number, &mut result)?;
    }

    let sighted = absence::record_sightings(&mut state, &new_items, &file_name, &outline);
    let journalled = state.items.iter().any(|entry| entry.pending.is_some());
    if records_changed || sighted || journalled {
        before_journal_write(&scope);
        write_state(&scope, &state_path, &state)?;
        reconcile_pending(&scope, &state_path, &mut state)?;
    }
    Ok(result)
}

/// The diagnostic for a file whose specifications list objects it does not
/// hold.
#[implements("FR-254-AC-16")]
fn incomplete_file(missing: &[&str]) -> Option<Diagnostic> {
    let first = missing.first()?;
    Some(Diagnostic {
        code: "reqif.file-incomplete".to_owned(),
        message: format!(
            "the specifications list {} object(s) that the file does not hold, the first is \"{first}\"; no requirement is claimed as gone",
            missing.len()
        ),
        context: BTreeMap::new(),
    })
}

/// A held scope lock. Releasing it unlocks explicitly: closing the file is not
/// enough, because a child process that another thread is starting holds a copy
/// of the descriptor until it execs, and `flock` stays held while any copy is
/// open.
#[derive(Debug)]
struct ScopeLock(File);

#[cfg(not(windows))]
impl Drop for ScopeLock {
    fn drop(&mut self) {
        // Nothing to do on failure: closing the file follows.
        let _ = self.0.unlock();
    }
}

#[cfg(not(windows))]
fn lock_scope(scope: &Path) -> io::Result<ScopeLock> {
    // File::lock uses flock on Unix, so older Quoin importers contend for
    // the same directory lock.
    let file = File::open(scope)?;
    file.lock()?;
    Ok(ScopeLock(file))
}

#[cfg(windows)]
fn lock_scope(scope: &Path) -> io::Result<ScopeLock> {
    use std::thread;
    use std::time::{Duration, Instant};

    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        match try_lock_scope(scope) {
            Err(error)
                if error.kind() == io::ErrorKind::WouldBlock && Instant::now() < deadline =>
            {
                thread::sleep(Duration::from_millis(10));
            }
            result => return result,
        }
    }
}

#[cfg(all(test, not(windows)))]
fn try_lock_scope(scope: &Path) -> io::Result<ScopeLock> {
    let file = File::open(scope)?;
    file.try_lock()?;
    Ok(ScopeLock(file))
}

#[cfg(windows)]
fn try_lock_scope(scope: &Path) -> io::Result<ScopeLock> {
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};

    const FILE_ADD_FILE: u32 = 0x0000_0002;
    const FILE_READ_ATTRIBUTES: u32 = 0x0000_0080;
    const SYNCHRONIZE: u32 = 0x0010_0000;
    const FILE_SHARE_READ: u32 = 0x0000_0001;
    const FILE_SHARE_DELETE: u32 = 0x0000_0004;
    const ERROR_SHARING_VIOLATION: i32 = 32;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0000_0400;
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;

    // A process using this directory as its current directory holds a read
    // share for traversal. Request write-class access and omit write sharing
    // so importers contend while the current-directory handle remains usable.
    let file = OpenOptions::new()
        .access_mode(FILE_ADD_FILE | FILE_READ_ATTRIBUTES | SYNCHRONIZE)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(scope)
        .map_err(|error| {
            if error.raw_os_error() == Some(ERROR_SHARING_VIOLATION) {
                io::Error::new(io::ErrorKind::WouldBlock, error)
            } else {
                error
            }
        })?;
    let metadata = file.metadata()?;
    if !metadata.is_dir() || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "ReqIF scope lock requires a directory",
        ));
    }
    Ok(ScopeLock(file))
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
    let mut bytes = Vec::with_capacity(usize::try_from(metadata.len()).unwrap_or(limit));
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
    let raw: Value = serde_json::from_slice(&bytes)
        .map_err(|error| ImportFailure::refused("reqif.mapping-invalid", error.to_string()))?;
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
    let revision_kind_present = raw
        .as_object()
        .is_some_and(|object| object.contains_key("revisionKind"));
    match (
        mapping
            .attribute_definitions
            .contains_key("IX_SOURCE_REVISION"),
        revision_kind_present,
        mapping.revision_kind,
    ) {
        (true, true, Some(_)) | (false, false, None) => {}
        _ => {
            return Err(ImportFailure::refused(
                "reqif.mapping-revision-kind",
                "revisionKind must be declared exactly when IX_SOURCE_REVISION is mapped",
            ));
        }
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

#[implements(
    "FR-254-AC-1",
    "FR-254-AC-2",
    "FR-254-AC-5",
    "FR-254-AC-6",
    "FR-254-AC-7",
    "FR-254-AC-11"
)]
fn parse_source_items(
    bytes: &[u8],
    mapping: &MappingFile,
) -> Result<Vec<SourceItem>, ImportFailure> {
    let text = std::str::from_utf8(bytes)
        .map_err(|_| ImportFailure::refused("reqif.xml-utf8", "ReqIF XML must be UTF-8"))?;
    reject_foreign_deleted_markers(text)?;
    let mut reader = Reader::from_str(text);
    reader.config_mut().check_end_names = true;
    reader.config_mut().trim_text(false);
    let mut stack = Vec::<String>::new();
    let mut definitions = BTreeSet::new();
    let mut object_definitions = BTreeSet::new();
    let mut transport_ids = BTreeSet::new();
    let mut objects = Vec::<RawObject>::new();
    let mut current: Option<RawObject> = None;
    let mut current_attribute: Option<RawAttributeValue> = None;
    let mut root_seen = false;
    loop {
        match reader
            .read_event()
            .map_err(|error| ImportFailure::refused("reqif.xml-invalid", error.to_string()))?
        {
            Event::Start(start) => {
                validate_element_namespace(&start)?;
                if stack.len() + 1 > MAX_XML_DEPTH {
                    return Err(ImportFailure::refused(
                        "reqif.xml-depth",
                        "XML nesting exceeds 64 elements",
                    ));
                }
                let name = start.local_name().as_ref().to_owned();
                refuse_element_in_text(current_attribute.as_ref(), &name)?;
                match name.as_str() {
                    "REQ-IF" => {
                        if !stack.is_empty() || root_seen {
                            return Err(ImportFailure::refused(
                                "reqif.xml-root",
                                "XML must have one REQ-IF root",
                            ));
                        }
                        let attrs = xml_attrs(&start)?;
                        if attrs.get("xmlns").map(String::as_str) != Some(REQIF_NAMESPACE) {
                            return Err(ImportFailure::refused(
                                "reqif.xml-namespace",
                                "REQ-IF must use the ReqIF 1.2 namespace",
                            ));
                        }
                        root_seen = true;
                    }
                    "ATTRIBUTE-DEFINITION-STRING" => {
                        if !is_standard_spec_attributes_path(&stack) {
                            return Err(ImportFailure::refused(
                                "reqif.definition-location",
                                "string definitions must be inside a standard REQ-IF-CONTENT/SPEC-TYPES/*-TYPE/SPEC-ATTRIBUTES path",
                            ));
                        }
                        let attrs = xml_attrs(&start)?;
                        let id = attrs
                            .get("IDENTIFIER")
                            .filter(|id| valid_reqif_identifier(id))
                            .ok_or_else(|| {
                                ImportFailure::refused(
                                    "reqif.definition-id",
                                    "string definition lacks a nonempty identifier",
                                )
                            })?;
                        if !definitions.insert(id.clone()) {
                            return Err(ImportFailure::refused(
                                "reqif.duplicate-definition",
                                format!("duplicate attribute definition {id}"),
                            ));
                        }
                        if is_standard_object_attributes_path(&stack) {
                            object_definitions.insert(id.clone());
                        }
                    }
                    "SPEC-OBJECT" => {
                        if !path_matches(
                            &stack,
                            &["REQ-IF", "CORE-CONTENT", "REQ-IF-CONTENT", "SPEC-OBJECTS"],
                        ) || current.is_some()
                        {
                            return Err(ImportFailure::refused(
                                "reqif.object-location",
                                "SPEC-OBJECT must be a direct child of REQ-IF-CONTENT/SPEC-OBJECTS",
                            ));
                        }
                        let attrs = xml_attrs(&start)?;
                        reject_tombstone_marker(&attrs)?;
                        if objects.len() >= MAX_OBJECTS {
                            return Err(ImportFailure::refused(
                                "reqif.object-limit",
                                "ReqIF has more than 10000 SPEC-OBJECT records",
                            ));
                        }
                        let transport_id = attrs
                            .get("IDENTIFIER")
                            .filter(|id| valid_reqif_identifier(id))
                            .ok_or_else(|| {
                                ImportFailure::refused(
                                    "reqif.transport-id",
                                    "SPEC-OBJECT lacks a nonempty identifier",
                                )
                            })?
                            .clone();
                        if !transport_ids.insert(transport_id.clone()) {
                            return Err(ImportFailure::refused(
                                "reqif.duplicate-transport-id",
                                format!("duplicate ReqIF object identifier {transport_id}"),
                            ));
                        }
                        current = Some(RawObject {
                            reqif_id: transport_id,
                            values: BTreeMap::new(),
                        });
                    }
                    "ATTRIBUTE-VALUE-STRING" => {
                        let object_value_path = path_matches(
                            &stack,
                            &[
                                "REQ-IF",
                                "CORE-CONTENT",
                                "REQ-IF-CONTENT",
                                "SPEC-OBJECTS",
                                "SPEC-OBJECT",
                                "VALUES",
                            ],
                        );
                        if object_value_path {
                            if current.is_none() || current_attribute.is_some() {
                                return Err(ImportFailure::refused(
                                    "reqif.attribute-location",
                                    "string value must be inside SPEC-OBJECT/VALUES",
                                ));
                            }
                            let attributes = xml_attrs(&start)?;
                            current_attribute = Some(RawAttributeValue {
                                definition_id: None,
                                value: attributes.get("THE-VALUE").cloned().unwrap_or_default(),
                                value_present: attributes.contains_key("THE-VALUE"),
                                capture: None,
                            });
                        } else if !is_standard_string_default_path(&stack)
                            && !is_standard_non_object_record_path(&stack)
                        {
                            return Err(ImportFailure::refused(
                                "reqif.attribute-location",
                                "string value must be an object value or a typed definition default",
                            ));
                        }
                    }
                    "DEFINITION" => {
                        if current_attribute.is_some()
                            && !path_matches(
                                &stack,
                                &[
                                    "REQ-IF",
                                    "CORE-CONTENT",
                                    "REQ-IF-CONTENT",
                                    "SPEC-OBJECTS",
                                    "SPEC-OBJECT",
                                    "VALUES",
                                    "ATTRIBUTE-VALUE-STRING",
                                ],
                            )
                        {
                            return Err(ImportFailure::refused(
                                "reqif.attribute-definition-path",
                                "DEFINITION must be nested in ATTRIBUTE-VALUE-STRING",
                            ));
                        }
                    }
                    "ATTRIBUTE-DEFINITION-STRING-REF" => {
                        if current_attribute.is_some()
                            && !path_matches(
                                &stack,
                                &[
                                    "REQ-IF",
                                    "CORE-CONTENT",
                                    "REQ-IF-CONTENT",
                                    "SPEC-OBJECTS",
                                    "SPEC-OBJECT",
                                    "VALUES",
                                    "ATTRIBUTE-VALUE-STRING",
                                    "DEFINITION",
                                ],
                            )
                        {
                            return Err(ImportFailure::refused(
                                "reqif.attribute-definition-path",
                                "attribute definition reference must be inside the value DEFINITION",
                            ));
                        }
                        if let Some(attribute) = current_attribute.as_mut() {
                            attribute.capture = Some(CapturedAttributeText::Definition);
                        }
                    }
                    "THE-VALUE" => {
                        if current_attribute.is_some()
                            && !path_matches(
                                &stack,
                                &[
                                    "REQ-IF",
                                    "CORE-CONTENT",
                                    "REQ-IF-CONTENT",
                                    "SPEC-OBJECTS",
                                    "SPEC-OBJECT",
                                    "VALUES",
                                    "ATTRIBUTE-VALUE-STRING",
                                ],
                            )
                        {
                            return Err(ImportFailure::refused(
                                "reqif.attribute-value-path",
                                "THE-VALUE must be a child of ATTRIBUTE-VALUE-STRING",
                            ));
                        }
                        if let Some(attribute) = current_attribute.as_mut() {
                            attribute.give_value()?;
                            attribute.capture = Some(CapturedAttributeText::Value);
                        }
                    }
                    _ => {}
                }
                stack.push(name);
            }
            Event::Empty(start) => {
                validate_element_namespace(&start)?;
                if stack.len() + 1 > MAX_XML_DEPTH {
                    return Err(ImportFailure::refused(
                        "reqif.xml-depth",
                        "XML nesting exceeds 64 elements",
                    ));
                }
                let name = start.local_name().as_ref().to_owned();
                refuse_element_in_text(current_attribute.as_ref(), &name)?;
                if name == "THE-VALUE"
                    && let Some(attribute) = current_attribute.as_mut()
                {
                    attribute.give_value()?;
                }
                if name == "ATTRIBUTE-VALUE-STRING" && path_matches(&stack, OBJECT_VALUES_PATH) {
                    return Err(ImportFailure::refused(
                        "reqif.attribute-definition-missing",
                        "string attribute value lacks a DEFINITION reference",
                    ));
                } else if name == "ATTRIBUTE-VALUE-STRING"
                    && !is_standard_string_default_path(&stack)
                    && !is_standard_non_object_record_path(&stack)
                {
                    return Err(ImportFailure::refused(
                        "reqif.attribute-location",
                        "string value must be an object value or a typed definition default",
                    ));
                } else if name == "ATTRIBUTE-DEFINITION-STRING" {
                    if !is_standard_spec_attributes_path(&stack) {
                        return Err(ImportFailure::refused(
                            "reqif.definition-location",
                            "string definitions must be inside a standard REQ-IF-CONTENT/SPEC-TYPES/*-TYPE/SPEC-ATTRIBUTES path",
                        ));
                    }
                    let attrs = xml_attrs(&start)?;
                    let id = attrs
                        .get("IDENTIFIER")
                        .filter(|id| valid_reqif_identifier(id))
                        .ok_or_else(|| {
                            ImportFailure::refused(
                                "reqif.definition-id",
                                "string definition lacks a nonempty identifier",
                            )
                        })?;
                    if !definitions.insert(id.clone()) {
                        return Err(ImportFailure::refused(
                            "reqif.duplicate-definition",
                            format!("duplicate attribute definition {id}"),
                        ));
                    }
                    if is_standard_object_attributes_path(&stack) {
                        object_definitions.insert(id.clone());
                    }
                } else if name == "SPEC-OBJECT" {
                    if !path_matches(
                        &stack,
                        &["REQ-IF", "CORE-CONTENT", "REQ-IF-CONTENT", "SPEC-OBJECTS"],
                    ) {
                        return Err(ImportFailure::refused(
                            "reqif.object-location",
                            "SPEC-OBJECT must be a direct child of REQ-IF-CONTENT/SPEC-OBJECTS",
                        ));
                    }
                    if objects.len() >= MAX_OBJECTS {
                        return Err(ImportFailure::refused(
                            "reqif.object-limit",
                            "ReqIF has more than 10000 SPEC-OBJECT records",
                        ));
                    }
                    let attrs = xml_attrs(&start)?;
                    reject_tombstone_marker(&attrs)?;
                    let transport_id = attrs
                        .get("IDENTIFIER")
                        .filter(|id| valid_reqif_identifier(id))
                        .ok_or_else(|| {
                            ImportFailure::refused(
                                "reqif.transport-id",
                                "SPEC-OBJECT lacks a nonempty identifier",
                            )
                        })?
                        .clone();
                    if !transport_ids.insert(transport_id.clone()) {
                        return Err(ImportFailure::refused(
                            "reqif.duplicate-transport-id",
                            format!("duplicate ReqIF object identifier {transport_id}"),
                        ));
                    }
                    objects.push(RawObject {
                        reqif_id: transport_id,
                        values: BTreeMap::new(),
                    });
                }
            }
            Event::Text(text) => {
                if let Some(attribute) = current_attribute.as_mut() {
                    attribute.push(&plain_text(&text)?)?;
                }
            }
            Event::CData(text) => {
                if let Some(attribute) = current_attribute.as_mut() {
                    attribute.push(&text.xml_content(quick_xml::XmlVersion::Implicit1_0))?;
                }
            }
            Event::GeneralRef(reference) => {
                let text = referenced_text(&reference)?;
                if let Some(attribute) = current_attribute.as_mut() {
                    attribute.push(&text)?;
                }
            }
            Event::End(end) => {
                match end.local_name().as_ref() {
                    "ATTRIBUTE-DEFINITION-STRING-REF" | "THE-VALUE" => {
                        if let Some(attribute) = current_attribute.as_mut() {
                            attribute.capture = None;
                        }
                    }
                    "ATTRIBUTE-VALUE-STRING" => {
                        if is_standard_string_default_value_path(&stack)
                            || is_standard_non_object_record_path(&stack)
                        {
                            stack.pop();
                            continue;
                        }
                        let attribute = current_attribute.take().ok_or_else(|| {
                            ImportFailure::refused(
                                "reqif.attribute-definition-missing",
                                "string attribute value lacks a DEFINITION reference",
                            )
                        })?;
                        let definition = attribute
                            .definition_id
                            .map(|value| value.trim().to_owned())
                            .filter(|value| !value.is_empty())
                            .ok_or_else(|| {
                                ImportFailure::refused(
                                    "reqif.attribute-definition-missing",
                                    "string attribute value lacks a nonempty definition reference",
                                )
                            })?;
                        if mapping
                            .attribute_definitions
                            .values()
                            .any(|id| id == &definition)
                        {
                            if attribute.value.len() > MAX_ATTRIBUTE_BYTES {
                                return Err(ImportFailure::refused(
                                    "reqif.attribute-limit",
                                    "selected attribute value exceeds 64 KiB",
                                ));
                            }
                            let object = current.as_mut().ok_or_else(|| {
                                ImportFailure::refused(
                                    "reqif.object-location",
                                    "attribute value has no current SPEC-OBJECT",
                                )
                            })?;
                            if object.values.insert(definition, attribute.value).is_some() {
                                return Err(ImportFailure::refused(
                                    "reqif.duplicate-attribute",
                                    "SPEC-OBJECT repeats a mapped attribute",
                                ));
                            }
                        }
                    }
                    "SPEC-OBJECT" => {
                        if let Some(object) = current.take() {
                            objects.push(object);
                        }
                    }
                    _ => {}
                }
                stack.pop();
            }
            Event::DocType(_) => {
                return Err(ImportFailure::refused(
                    "reqif.xml-dtd",
                    "DTD declarations and external entities are not accepted",
                ));
            }
            Event::Eof => break,
            // None of these is part of a text in XML.
            Event::Comment(_) | Event::Decl(_) | Event::PI(_) => {}
        }
    }
    if !root_seen || !stack.is_empty() || current.is_some() || current_attribute.is_some() {
        return Err(ImportFailure::refused(
            "reqif.xml-root",
            "XML must be a complete ReqIF document",
        ));
    }
    let expected: BTreeSet<&String> = mapping.attribute_definitions.values().collect();
    if expected.iter().any(|id| !object_definitions.contains(*id)) {
        return Err(ImportFailure::refused(
            "reqif.mapping-definition-missing",
            "a mapped string definition is absent from SPEC-OBJECT-TYPE",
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
            || criteria
                .iter()
                .zip(criteria.iter().skip(1))
                .any(|(left, right)| left.key == right.key)
        {
            return Err(ImportFailure::refused(
                "reqif.criteria-invalid",
                "criterion keys must be nonempty and unique",
            ));
        }
        let mut dependencies = dependencies;
        if dependencies
            .iter()
            .any(|dependency| dependency.trim().is_empty())
        {
            return Err(ImportFailure::refused(
                "reqif.dependencies-invalid",
                "dependency ids must be nonempty",
            ));
        }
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
            || !valid_source_namespace(&content.source_namespace)
        {
            return Err(ImportFailure::refused(
                "reqif.identity-invalid",
                "source namespace must identify an instance and project; item id and title must be nonempty",
            ));
        }
        if content.description.trim().is_empty() || content.why.trim().is_empty() {
            return Err(ImportFailure::refused(
                "reqif.required-text-empty",
                "description and rationale must be nonempty",
            ));
        }
        if content.requirement_kind != "FR" {
            return Err(ImportFailure::refused(
                "reqif.kind-invalid",
                "v1 ReqIF import accepts only FR requirements",
            ));
        }
        if content.criteria.is_empty() {
            return Err(ImportFailure::refused(
                "reqif.criteria-empty",
                "at least one acceptance criterion is required",
            ));
        }
        if content.criteria.iter().any(|criterion| {
            criterion.text.trim().is_empty()
                || criterion.verification.trim().is_empty()
                || !VERIFICATION_METHODS.contains(&criterion.verification.as_str())
                || criterion
                    .text
                    .chars()
                    .any(|character| character == '\n' || character == '\r')
                || criterion
                    .verification
                    .chars()
                    .any(|character| character == '\n' || character == '\r')
        }) {
            return Err(ImportFailure::refused(
                "reqif.criteria-invalid",
                "criterion text must be nonempty and single-line; verification must be one of Analysis, Demonstration, Inspection, or Test",
            ));
        }
        let revision = mapping
            .attribute_definitions
            .get("IX_SOURCE_REVISION")
            .and_then(|def| object.values.get(def))
            .cloned();
        if mapping
            .attribute_definitions
            .contains_key("IX_SOURCE_REVISION")
            && revision.is_none()
        {
            return Err(ImportFailure::refused(
                "reqif.revision-missing",
                "mapped native source revision is missing",
            ));
        }
        if revision
            .as_ref()
            .is_some_and(|value| value.trim().is_empty())
        {
            return Err(ImportFailure::refused(
                "reqif.revision-empty",
                "native source revision must be nonempty",
            ));
        }
        if revision.is_some()
            && mapping.revision_kind == Some(RevisionKind::Integer)
            && revision
                .as_deref()
                .and_then(|value| value.parse::<u64>().ok())
                .is_none()
        {
            return Err(ImportFailure::refused(
                "reqif.revision-invalid",
                "integer revisionKind requires an unsigned integer revision",
            ));
        }
        let last_changed = mapping
            .attribute_definitions
            .get("IX_SOURCE_LAST_CHANGED")
            .and_then(|def| object.values.get(def))
            .cloned();
        let revision_kind = revision.as_ref().and(mapping.revision_kind);
        for value in [
            &content.source_namespace,
            &content.item_id,
            &content.title,
            &content.description,
            &content.why,
        ]
        .into_iter()
        .chain(content.dependencies.iter())
        .chain(
            content
                .criteria
                .iter()
                .flat_map(|criterion| [&criterion.key, &criterion.text, &criterion.verification]),
        )
        .chain(revision.iter())
        .chain(last_changed.iter())
        {
            if !round_trippable_text(value) {
                return Err(ImportFailure::refused(
                    "reqif.markdown-unroundtrippable",
                    "source text contains a control value that cannot round-trip through Markdown",
                ));
            }
        }
        result.push(SourceItem {
            transport_id: object.reqif_id,
            content,
            revision,
            revision_kind,
            last_changed,
        });
    }
    Ok(result)
}

fn xml_attrs(start: &BytesStart<'_>) -> Result<BTreeMap<String, String>, ImportFailure> {
    let mut result = BTreeMap::new();
    for item in start.attributes() {
        let item =
            item.map_err(|error| ImportFailure::refused("reqif.xml-attribute", error.to_string()))?;
        let key = item.key.as_ref().to_owned();
        let value = item
            .normalized_value(quick_xml::XmlVersion::Implicit1_0)
            .map_err(|error| ImportFailure::refused("reqif.xml-attribute", error.to_string()))?
            .into_owned();
        result.insert(key, value);
    }
    Ok(result)
}

#[implements("FR-254-AC-5")]
fn reject_tombstone_marker(attrs: &BTreeMap<String, String>) -> Result<(), ImportFailure> {
    let deleted = attrs.iter().any(|(name, value)| {
        matches!(
            name.as_str(),
            "IS-DELETED" | "IS_DELETED" | "DELETED" | "ReqIF.ForeignDeleted"
        ) && is_xml_schema_true(value)
    });
    if deleted {
        return Err(ImportFailure::refused(
            "reqif.tombstone-refused",
            "explicit ReqIF deletion/tombstone markers are not accepted",
        ));
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum BooleanCapture {
    Definition,
    Value,
}

struct RawBooleanAttribute {
    definition_id: String,
    value: String,
    capture: Option<BooleanCapture>,
}

impl RawBooleanAttribute {
    fn push(&mut self, text: &str) {
        match self.capture {
            Some(BooleanCapture::Definition) => self.definition_id.push_str(text),
            Some(BooleanCapture::Value) => self.value.push_str(text),
            None => {}
        }
    }
}

/// The elements around one `SPEC-OBJECT`'s attribute values.
const OBJECT_VALUES_PATH: &[&str] = &[
    "REQ-IF",
    "CORE-CONTENT",
    "REQ-IF-CONTENT",
    "SPEC-OBJECTS",
    "SPEC-OBJECT",
    "VALUES",
];

/// The id a boolean attribute definition declares, if it is the standard
/// `ReqIF.ForeignDeleted` one.
fn foreign_deleted_id(
    start: &BytesStart<'_>,
    stack: &[String],
) -> Result<Option<String>, ImportFailure> {
    if start.local_name().as_ref() != "ATTRIBUTE-DEFINITION-BOOLEAN"
        || !is_standard_spec_attributes_path(stack)
    {
        return Ok(None);
    }
    let attrs = xml_attrs(start)?;
    Ok(attrs
        .get("LONG-NAME")
        .filter(|name| name.eq_ignore_ascii_case("ReqIF.ForeignDeleted"))
        .and_then(|_| attrs.get("IDENTIFIER"))
        .cloned())
}

/// The ids of every `ReqIF.ForeignDeleted` attribute definition.
fn foreign_deleted_definitions(xml: &str) -> Result<BTreeSet<String>, ImportFailure> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().check_end_names = true;
    let mut stack = Vec::<String>::new();
    let mut definitions = BTreeSet::new();
    loop {
        match reader
            .read_event()
            .map_err(|error| ImportFailure::refused("reqif.xml-invalid", error.to_string()))?
        {
            Event::Start(start) => {
                definitions.extend(foreign_deleted_id(&start, &stack)?);
                stack.push(start.local_name().as_ref().to_owned());
            }
            Event::Empty(start) => definitions.extend(foreign_deleted_id(&start, &stack)?),
            Event::End(_) => {
                stack.pop();
            }
            Event::Eof => return Ok(definitions),
            // Only the attributes of the definitions are read here.
            Event::Text(_)
            | Event::CData(_)
            | Event::GeneralRef(_)
            | Event::Comment(_)
            | Event::Decl(_)
            | Event::PI(_)
            | Event::DocType(_) => {}
        }
    }
}

/// Which part of a `SPEC-OBJECT`'s boolean value the element `name` opens.
fn boolean_capture(name: &str, stack: &[String]) -> Option<BooleanCapture> {
    let (outside, inside) = stack.split_at_checked(OBJECT_VALUES_PATH.len())?;
    if !path_matches(outside, OBJECT_VALUES_PATH) {
        return None;
    }
    match name {
        "ATTRIBUTE-DEFINITION-BOOLEAN-REF"
            if path_matches(inside, &["ATTRIBUTE-VALUE-BOOLEAN", "DEFINITION"]) =>
        {
            Some(BooleanCapture::Definition)
        }
        "THE-VALUE" if path_matches(inside, &["ATTRIBUTE-VALUE-BOOLEAN"]) => {
            Some(BooleanCapture::Value)
        }
        _ => None,
    }
}

#[implements("FR-254-AC-5")]
fn reject_foreign_deleted_markers(xml: &str) -> Result<(), ImportFailure> {
    let deleted_definitions = foreign_deleted_definitions(xml)?;
    if deleted_definitions.is_empty() {
        return Ok(());
    }

    let mut reader = Reader::from_str(xml);
    reader.config_mut().check_end_names = true;
    let mut stack = Vec::<String>::new();
    let mut current: Option<RawBooleanAttribute> = None;
    loop {
        match reader
            .read_event()
            .map_err(|error| ImportFailure::refused("reqif.xml-invalid", error.to_string()))?
        {
            Event::Start(start) => {
                let name = start.local_name().as_ref().to_owned();
                if name == "ATTRIBUTE-VALUE-BOOLEAN" && path_matches(&stack, OBJECT_VALUES_PATH) {
                    let attrs = xml_attrs(&start)?;
                    current = Some(RawBooleanAttribute {
                        definition_id: String::new(),
                        value: attrs.get("THE-VALUE").cloned().unwrap_or_default(),
                        capture: None,
                    });
                } else if let Some(value) = current.as_mut()
                    && let Some(capture) = boolean_capture(&name, &stack)
                {
                    value.capture = Some(capture);
                }
                stack.push(name);
            }
            Event::Text(text) => {
                if let Some(value) = current.as_mut() {
                    value.push(&plain_text(&text)?);
                }
            }
            Event::CData(text) => {
                if let Some(value) = current.as_mut() {
                    value.push(&text.xml_content(quick_xml::XmlVersion::Implicit1_0));
                }
            }
            Event::GeneralRef(reference) => {
                let text = referenced_text(&reference)?;
                if let Some(value) = current.as_mut() {
                    value.push(&text);
                }
            }
            Event::End(end) => {
                match end.local_name().as_ref() {
                    "ATTRIBUTE-DEFINITION-BOOLEAN-REF" | "THE-VALUE" => {
                        if let Some(value) = current.as_mut() {
                            value.capture = None;
                        }
                    }
                    "ATTRIBUTE-VALUE-BOOLEAN" => {
                        if let Some(value) = current.take()
                            && deleted_definitions.contains(value.definition_id.trim())
                            && is_xml_schema_true(&value.value)
                        {
                            return Err(ImportFailure::refused(
                                "reqif.tombstone-refused",
                                "ReqIF.ForeignDeleted is set to true",
                            ));
                        }
                    }
                    _ => {}
                }
                stack.pop();
            }
            Event::Eof => break,
            // An empty element has no text, and the main pass refuses a DTD.
            Event::Empty(_)
            | Event::Comment(_)
            | Event::Decl(_)
            | Event::PI(_)
            | Event::DocType(_) => {}
        }
    }
    Ok(())
}

/// The text of a text event. The reader gives every reference as an event of
/// its own, see [`referenced_text`].
fn plain_text(text: &BytesText<'_>) -> Result<String, ImportFailure> {
    let content = text.xml_content(quick_xml::XmlVersion::Implicit1_0);
    quick_xml::escape::unescape(&content)
        .map(Cow::into_owned)
        .map_err(|error| ImportFailure::refused("reqif.xml-text", error.to_string()))
}

/// The text that a character reference or one of the five entities that XML
/// predefines stands for.
#[implements("FR-254-AC-11")]
fn referenced_text(reference: &BytesRef<'_>) -> Result<String, ImportFailure> {
    let content = reference.xml_content(quick_xml::XmlVersion::Implicit1_0);
    quick_xml::escape::unescape(&format!("&{content};"))
        .map(Cow::into_owned)
        .map_err(|error| ImportFailure::refused("reqif.xml-entity", error.to_string()))
}

/// Refuse an element where the format has only text: its markup would be lost.
#[implements("FR-254-AC-11")]
fn refuse_element_in_text(
    attribute: Option<&RawAttributeValue>,
    name: &str,
) -> Result<(), ImportFailure> {
    if attribute.is_some_and(|attribute| attribute.capture.is_some()) {
        return Err(ImportFailure::refused(
            "reqif.attribute-element",
            format!("string value or its definition reference holds the element {name}"),
        ));
    }
    Ok(())
}

fn validate_element_namespace(start: &BytesStart<'_>) -> Result<(), ImportFailure> {
    if start.name().as_ref().contains(':') {
        return Err(ImportFailure::refused(
            "reqif.xml-namespace",
            "prefixed ReqIF elements are not supported",
        ));
    }
    for attribute in start.attributes() {
        let attribute = attribute
            .map_err(|error| ImportFailure::refused("reqif.xml-attribute", error.to_string()))?;
        if attribute.key.as_ref() == "xmlns"
            && attribute
                .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                .map_err(|error| ImportFailure::refused("reqif.xml-attribute", error.to_string()))?
                .as_ref()
                != REQIF_NAMESPACE
        {
            return Err(ImportFailure::refused(
                "reqif.xml-namespace",
                "all ReqIF elements must remain in the ReqIF 1.2 namespace",
            ));
        }
    }
    Ok(())
}

fn path_matches(stack: &[String], expected: &[&str]) -> bool {
    stack.len() == expected.len()
        && stack
            .iter()
            .zip(expected)
            .all(|(actual, expected)| actual == expected)
}

/// The kind of type whose `SPEC-ATTRIBUTES` element is open, if one is.
fn open_spec_attributes(stack: &[String]) -> Option<&str> {
    let [root, core, content, types, kind, attributes] = stack else {
        return None;
    };
    (root == "REQ-IF"
        && core == "CORE-CONTENT"
        && content == "REQ-IF-CONTENT"
        && types == "SPEC-TYPES"
        && matches!(
            kind.as_str(),
            "SPEC-OBJECT-TYPE"
                | "SPEC-RELATION-TYPE"
                | "SPECIFICATION-TYPE"
                | "RELATION-GROUP-TYPE"
        )
        && attributes == "SPEC-ATTRIBUTES")
        .then_some(kind.as_str())
}

fn is_standard_spec_attributes_path(stack: &[String]) -> bool {
    open_spec_attributes(stack).is_some()
}

fn is_standard_object_attributes_path(stack: &[String]) -> bool {
    open_spec_attributes(stack) == Some("SPEC-OBJECT-TYPE")
}

fn is_standard_non_object_record_path(stack: &[String]) -> bool {
    let [root, core, content, section, inside @ ..] = stack else {
        return false;
    };
    let record = match section.as_str() {
        "SPECIFICATIONS" => "SPECIFICATION",
        "SPEC-RELATIONS" => "SPEC-RELATION",
        "SPEC-RELATION-GROUPS" => "RELATION-GROUP",
        _ => return false,
    };
    root == "REQ-IF"
        && core == "CORE-CONTENT"
        && content == "REQ-IF-CONTENT"
        && inside.iter().any(|name| name == record)
}

fn is_standard_string_default_path(stack: &[String]) -> bool {
    let [outside @ .., definition, default] = stack else {
        return false;
    };
    is_standard_spec_attributes_path(outside)
        && definition == "ATTRIBUTE-DEFINITION-STRING"
        && default == "DEFAULT-VALUE"
}

fn is_standard_string_default_value_path(stack: &[String]) -> bool {
    let [outside @ .., value] = stack else {
        return false;
    };
    is_standard_string_default_path(outside) && value == "ATTRIBUTE-VALUE-STRING"
}

fn is_xml_schema_true(value: &str) -> bool {
    matches!(value.trim().to_ascii_lowercase().as_str(), "true" | "1")
}

fn valid_reqif_identifier(value: &str) -> bool {
    let mut chars = value.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == '_')
        && chars.all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '_' | '-' | '.')
        })
}

fn valid_source_namespace(value: &str) -> bool {
    let mut parts = value.split('/');
    let has_instance = parts.next().is_some_and(|part| !part.trim().is_empty());
    let has_project = parts.any(|part| !part.trim().is_empty());
    has_instance && has_project && !value.chars().any(char::is_whitespace)
}

#[implements("FR-254-AC-8", "FR-254-AC-12")]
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
        ImportFailure::refused(
            "reqif.module-mapping-unreadable",
            format!("{}: {error}", mappings_path.display()),
        )
    })?;
    let mapping: Value = quoin_yaml::from_str_without_aliases(&mapping_text).map_err(|error| {
        ImportFailure::refused(
            "reqif.module-mapping-invalid",
            format!("{}: {error}", mappings_path.display()),
        )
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
    if schema
        .pointer("/properties/acceptanceCriteria/items/$ref")
        .and_then(Value::as_str)
        .is_none()
        || mapping
            .pointer("/models/FR/properties/acceptanceCriteria/kind")
            .and_then(Value::as_str)
            != Some("typed-table")
        || mapping
            .pointer("/models/FR/properties/acceptanceCriteria/source/section")
            .and_then(Value::as_str)
            != Some("Acceptance Criteria")
        || mapping
            .pointer("/models/FR/properties/acceptanceCriteria/source/columns/0")
            .and_then(Value::as_str)
            != Some("ID")
        || mapping
            .pointer("/models/FR/properties/acceptanceCriteria/source/columns/1")
            .and_then(Value::as_str)
            != Some("Criteria")
        || mapping
            .pointer("/models/FR/properties/acceptanceCriteria/source/columns/2")
            .and_then(Value::as_str)
            != Some("Verification")
    {
        return Err(ImportFailure::refused(
            "reqif.module-incompatible",
            "module FR schema or mapping lacks the required acceptance-criteria table",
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
    let bytes = read_bounded_regular(path, MAX_STATE_BYTES, "import state")?;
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
#[implements("FR-254-AC-5")]
fn reconcile_pending(
    scope: &Path,
    state_path: &Path,
    state: &mut ImportState,
) -> Result<(), ImportFailure> {
    let mut recovered = false;
    for entry in &mut state.items {
        if let Some(pending) = entry.pending.clone() {
            let path = scope.join(&entry.relative_path);
            let body = render_body(
                &entry.local_id,
                &pending.content,
                &pending.criterion_ids,
                &pending.criterion_history,
            );
            let disk = match fs::read_to_string(&path) {
                Ok(text) => Some(text),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
                Err(error) => {
                    return Err(ImportFailure::refused(
                        "reqif.record-unreadable",
                        error.to_string(),
                    ));
                }
            };
            if let Some(text) = disk.as_deref() {
                let pending_matches = record_matches(text, entry, &pending);
                let current_matches = entry
                    .current
                    .as_ref()
                    .is_some_and(|current| record_matches(text, entry, current));
                if !pending_matches && !current_matches {
                    return Err(ImportFailure::refused(
                        "reqif.recovery-diverged",
                        format!(
                            "{} differs from both journal projections; refusing recovery",
                            entry.local_id
                        ),
                    ));
                }
                if !pending_matches {
                    let suffix = managed_suffix(text).unwrap_or_default();
                    let record = render_record(entry, &pending, &body, &suffix);
                    atomic_write(&path, record.as_bytes())?;
                }
            } else if entry.current.is_some() {
                return Err(ImportFailure::refused(
                    "reqif.recovery-deleted",
                    format!(
                        "{} disappeared after its import was journaled; restore the record, for example from version control, and import again",
                        entry.local_id
                    ),
                ));
            } else {
                let record = render_record(entry, &pending, &body, "");
                atomic_write(&path, record.as_bytes())?;
            }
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

#[implements("FR-254-AC-5")]
fn preflight_state_projections(scope: &Path, state: &ImportState) -> Result<(), ImportFailure> {
    for entry in state.items.iter().filter(|entry| !entry.retired) {
        let path = scope.join(&entry.relative_path);
        match fs::read_to_string(&path) {
            Ok(text)
                if entry
                    .current
                    .as_ref()
                    .is_some_and(|projection| record_matches(&text, entry, projection))
                    || entry
                        .pending
                        .as_ref()
                        .is_some_and(|projection| record_matches(&text, entry, projection)) => {}
            // A missing record was settled or refused before this check.
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Ok(_) => {
                return Err(ImportFailure::refused(
                    "reqif.local-edit",
                    format!(
                        "{} differs from its current and pending source projections",
                        entry.local_id
                    ),
                ));
            }
            Err(error) => {
                return Err(ImportFailure::refused(
                    "reqif.record-unreadable",
                    error.to_string(),
                ));
            }
        }
    }
    Ok(())
}

fn record_matches(text: &str, entry: &StateEntry, projection: &StoredProjection) -> bool {
    let Some(suffix) = managed_suffix(text) else {
        return false;
    };
    let body = render_body(
        &entry.local_id,
        &projection.content,
        &projection.criterion_ids,
        &projection.criterion_history,
    );
    render_record(entry, projection, &body, &suffix) == text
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
    Ok(())
}
fn highest_fr_number(records_dir: &Path, state: &ImportState) -> Result<u32, ImportFailure> {
    let mut highest = 0;
    for item in fs::read_dir(records_dir)
        .map_err(|error| ImportFailure::refused("reqif.records-unreadable", error.to_string()))?
    {
        let item = item.map_err(|error| {
            ImportFailure::refused("reqif.records-unreadable", error.to_string())
        })?;
        if let Some(stem) = item.path().file_stem().and_then(|value| value.to_str())
            && let Some(number) = fr_number(stem)
        {
            highest = highest.max(number);
        }
    }
    for entry in &state.items {
        if let Some(number) = fr_number(&entry.local_id) {
            highest = highest.max(number);
        }
    }
    Ok(highest)
}
fn fr_number(value: &str) -> Option<u32> {
    value
        .strip_prefix("FR-")
        .and_then(|value| value.split('-').next())
        .and_then(|value| value.parse::<u32>().ok())
}
fn identity_key(namespace: &str, item_id: &str) -> String {
    format!("{namespace}\0{item_id}")
}
fn content_digest(content: &Projection) -> Result<String, ImportFailure> {
    let bytes = serde_json_canonicalizer::to_vec(content)
        .map_err(|error| ImportFailure::refused("reqif.digest-failed", error.to_string()))?;
    let mut hash = Sha256::new();
    hash.update(bytes);
    Ok(format!("sha256:{:x}", hash.finalize()))
}
#[implements("FR-254-AC-4")]
fn effective_source_metadata(
    current: Option<&StoredProjection>,
    native_revision: Option<&str>,
    revision_kind: Option<RevisionKind>,
    last_changed: Option<&str>,
    digest: &str,
    item_id: &str,
) -> Result<SourceVersion, ImportFailure> {
    if native_revision.is_none()
        && current.is_some_and(|projection| projection.revision_kind.is_some())
    {
        return Err(ImportFailure::refused(
            "reqif.revision-missing",
            format!("{item_id} omitted its previously comparable native revision"),
        ));
    }
    let revision = match (native_revision, revision_kind) {
        (Some(value), Some(RevisionKind::Integer)) => value
            .parse::<u64>()
            .map_err(|error| ImportFailure::refused("reqif.revision-invalid", error.to_string()))?
            .to_string(),
        (Some(value), _) => value.to_owned(),
        (None, _) => digest.to_owned(),
    };
    let retained_timestamp = last_changed
        .map(str::to_owned)
        .or_else(|| current.and_then(|projection| projection.last_changed.clone()));
    Ok(SourceVersion {
        revision,
        revision_kind: native_revision.and(revision_kind),
        last_changed: retained_timestamp,
    })
}
#[implements("FR-254-AC-4")]
fn compare_version(
    current: &StoredProjection,
    incoming: &SourceVersion,
    digest: &str,
    accept: bool,
    item_id: &str,
) -> Result<(), ImportFailure> {
    if current.revision_kind.is_some()
        && incoming.revision_kind.is_some()
        && current.revision_kind != incoming.revision_kind
    {
        return Err(ImportFailure::refused(
            "reqif.revision-kind-changed",
            format!("{item_id} changed native revision kind"),
        ));
    }
    if let (Some(old), Some(new)) = (
        current.last_changed.as_deref(),
        incoming.last_changed.as_deref(),
    ) {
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
    }
    if current.revision_kind == Some(RevisionKind::Integer)
        && incoming.revision_kind == Some(RevisionKind::Integer)
    {
        let old = current.revision.parse::<u64>().map_err(|error| {
            ImportFailure::refused("reqif.state-revision-invalid", error.to_string())
        })?;
        let new = incoming
            .revision
            .parse::<u64>()
            .map_err(|error| ImportFailure::refused("reqif.revision-invalid", error.to_string()))?;
        if new < old {
            return Err(ImportFailure::refused(
                "reqif.stale-revision",
                format!("{item_id} source revision moved backwards"),
            ));
        }
        if new == old && current.digest != digest {
            return Err(ImportFailure::refused(
                "reqif.equal-revision-conflict",
                format!("{item_id} has changed content at the same numeric source revision"),
            ));
        }
    }
    if current.revision == incoming.revision && current.digest != digest {
        return Err(ImportFailure::refused(
            "reqif.equal-revision-conflict",
            format!("{item_id} has changed content at the same source revision"),
        ));
    }
    if current.digest == digest {
        return Ok(());
    }
    if current.revision_kind == Some(RevisionKind::Integer)
        && incoming.revision_kind == Some(RevisionKind::Integer)
    {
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
fn update_criterion_history(
    current: &StoredProjection,
    criteria: &[Criterion],
) -> Result<CriterionLedger, ImportFailure> {
    let mut ids = current.criterion_ids.clone();
    let mut history = current.criterion_history.clone();
    let mut next = ids
        .values()
        .copied()
        .max()
        .unwrap_or(0)
        .checked_add(1)
        .ok_or_else(|| {
            ImportFailure::refused(
                "reqif.criteria-id-space-exhausted",
                "acceptance criterion id space exhausted",
            )
        })?;
    for criterion in criteria {
        if !ids.contains_key(&criterion.key) {
            ids.insert(criterion.key.clone(), next);
            next = next.checked_add(1).ok_or_else(|| {
                ImportFailure::refused(
                    "reqif.criteria-id-space-exhausted",
                    "acceptance criterion id space exhausted",
                )
            })?;
        }
        history.insert(criterion.key.clone(), criterion.clone());
    }
    Ok(CriterionLedger { ids, history })
}
#[implements("FR-254-AC-3", "FR-254-AC-7")]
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
            let _ = writeln!(out, "- {}", markdown_text(dep));
        }
    }
    out.push_str("\n## Acceptance Criteria\n| ID | Criteria | Verification |\n|---|---|---|\n");
    for (key, id) in ids {
        if let Some(item) = history.get(key) {
            let active = content
                .criteria
                .iter()
                .any(|criterion| criterion.key == *key);
            let _ = writeln!(
                out,
                "| {local_id}-AC-{id} | {} | {} |",
                markdown_cell(if active { &item.text } else { "Withdrawn" }),
                markdown_cell(if active {
                    &item.verification
                } else {
                    "Withdrawn"
                })
            );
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
    if bytes.len() > MAX_STATE_BYTES {
        return Err(ImportFailure::refused(
            "reqif.state-too-large",
            format!("serialized import state exceeds {MAX_STATE_BYTES} bytes"),
        ));
    }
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
        .and_then(|()| file.sync_all())
        .map_err(|error| ImportFailure::refused("reqif.write-failed", error.to_string()))?;
    fs::rename(&tmp, path)
        .map_err(|error| ImportFailure::refused("reqif.write-failed", error.to_string()))
}
fn markdown_cell(text: &str) -> String {
    text.replace('|', "\\|")
}
fn markdown_text(text: &str) -> String {
    text.to_owned()
}
fn round_trippable_text(text: &str) -> bool {
    text.trim() == text
        && !text.chars().any(|character| {
            character.is_control()
                || matches!(
                    character,
                    '\u{2028}' | '\u{2029}' | '`' | '*' | '_' | '[' | ']' | '\\' | '~'
                )
        })
        && !opens_markup(text)
        && !contains_html_entity(text)
        && !text.starts_with('#')
        && !text.starts_with('>')
        && !text.starts_with("- ")
        && !text.starts_with("+ ")
        && !text.starts_with("---")
        && !starts_ordered_list(text)
}
/// Whether a `<` in the text can open an HTML tag, a comment or a link. Before
/// anything else, such as the space or the digit after "less than", Markdown
/// shows the character itself.
#[implements("FR-254-AC-7")]
fn opens_markup(text: &str) -> bool {
    text.match_indices('<').any(|(index, _)| {
        text[index + 1..]
            .starts_with(|next: char| next.is_ascii_alphabetic() || matches!(next, '/' | '!' | '?'))
    })
}
fn contains_html_entity(text: &str) -> bool {
    text.match_indices('&').any(|(index, _)| {
        let Some(semicolon) = text[index + 1..].find(';') else {
            return false;
        };
        let entity = &text[index + 1..index + 1 + semicolon];
        semicolon <= 32
            && !entity.is_empty()
            && entity
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || character == '#')
    })
}
fn starts_ordered_list(text: &str) -> bool {
    let bytes = text.as_bytes();
    let digits = bytes
        .iter()
        .take_while(|byte| byte.is_ascii_digit())
        .count();
    digits > 0
        && bytes
            .get(digits)
            .is_some_and(|marker| matches!(*marker, b'.' | b')'))
        && bytes.get(digits + 1) == Some(&b' ')
}
fn managed_suffix(text: &str) -> Option<String> {
    let end = text.find(END_MARKER)? + END_MARKER.len();
    let suffix_start = if text[end..].starts_with("\r\n") {
        end + 2
    } else if text[end..].starts_with('\n') {
        end + 1
    } else {
        end
    };
    Some(text[suffix_start..].to_owned())
}
fn render_record(
    entry: &StateEntry,
    stored: &StoredProjection,
    body: &str,
    suffix: &str,
) -> String {
    let content = &stored.content;
    let last_changed = stored
        .last_changed
        .as_ref()
        .map_or_else(String::new, |value| {
            format!(
                "  lastChanged: {}\n",
                serde_json::to_string(value).unwrap_or_default()
            )
        });
    format!(
        "---\nid: {}\ntitle: {}\ntype: {}\nrelationships: []\nexternal_source:\n  sourceNamespace: {}\n  itemId: {}\n  revision: {}\n{}  pulledAt: {}\n  digest: {}\n---\n\n# {}: {}\n\n{}{}",
        entry.local_id,
        serde_json::to_string(&content.title).unwrap_or_else(|_| "\"invalid\"".to_owned()),
        content.requirement_kind,
        serde_json::to_string(&content.source_namespace).unwrap_or_default(),
        serde_json::to_string(&content.item_id).unwrap_or_default(),
        serde_json::to_string(&stored.revision).unwrap_or_default(),
        last_changed,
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
#[allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]
mod tests {
    use super::*;
    use ix_trace_rs::trace;

    #[cfg(windows)]
    #[test]
    #[trace("FR-254-AC-10")]
    fn windows_locks_scope_from_its_current_directory() {
        const CHILD: &str = "QUOIN_REQIF_SCOPE_CWD_TEST_CHILD";
        if std::env::var_os(CHILD).is_some() {
            let scope = fs::canonicalize(".").expect("canonicalize current directory");
            let held = try_lock_scope(&scope).expect("lock the current directory");
            let error = try_lock_scope(&scope).expect_err("exclude a second writer");
            assert_eq!(error.kind(), io::ErrorKind::WouldBlock);
            drop(held);
            return;
        }

        let scope = tempfile::tempdir().expect("temporary scope");
        let output = std::process::Command::new(std::env::current_exe().expect("test executable"))
            .args([
                "--exact",
                "reqif_import::tests::windows_locks_scope_from_its_current_directory",
            ])
            .current_dir(scope.path())
            .env(CHILD, "1")
            .output()
            .expect("test child starts in the scope directory");
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success() && stdout.contains("1 passed"),
            "{stdout}\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    fn mapping() -> MappingFile {
        let attribute_definitions = REQUIRED_ATTRIBUTES
            .iter()
            .map(|key| ((*key).to_owned(), format!("def-{key}")))
            .collect();
        MappingFile {
            schema_version: MAPPING_SCHEMA.to_owned(),
            attribute_definitions,
            revision_kind: None,
        }
    }

    fn xml() -> String {
        xml_with(&[], None)
    }

    fn xml_with(overrides: &[(&str, &str)], omitted: Option<&str>) -> String {
        let mapping = mapping();
        let defs = mapping
            .attribute_definitions
            .values()
            .fold(String::new(), |mut defs, id| {
                let _ = write!(defs, "<ATTRIBUTE-DEFINITION-STRING IDENTIFIER=\"{id}\"/>");
                defs
            });
        let values = [("IX_SOURCE_NAMESPACE", "vendor/project"), ("IX_REQUIREMENT_KIND", "FR"), ("IX_REQUIREMENT_TITLE", "A requirement"), ("IX_REQUIREMENT_DESCRIPTION", "Description"), ("IX_REQUIREMENT_WHY", "Rationale"), ("IX_REQUIREMENT_DEPENDENCIES", "None"), ("IX_CRITERIA_JSON", "[{\"key\":\"accept\",\"text\":\"it works\",\"verification\":\"Test\"}]")]
            .iter()
            .fold(String::new(), |mut values, (key, value)| {
                if omitted == Some(key) {
                    return values;
                }
                let value = overrides
                    .iter()
                    .find(|(override_key, _)| override_key == key)
                    .map_or(*value, |(_, replacement)| *replacement);
                let encoded = value
                    .replace('&', "&amp;")
                    .replace('"', "&quot;")
                    .replace('<', "&lt;")
                    .replace('>', "&gt;");
                let _ = write!(
                    values,
                    "<ATTRIBUTE-VALUE-STRING THE-VALUE=\"{encoded}\"><DEFINITION><ATTRIBUTE-DEFINITION-STRING-REF>{}</ATTRIBUTE-DEFINITION-STRING-REF></DEFINITION></ATTRIBUTE-VALUE-STRING>",
                    mapping.attribute_definitions[*key]
                );
                values
            });
        format!(
            "<REQ-IF xmlns=\"{REQIF_NAMESPACE}\"><CORE-CONTENT><REQ-IF-CONTENT><SPEC-TYPES><SPEC-OBJECT-TYPE IDENTIFIER=\"type-1\"><SPEC-ATTRIBUTES>{defs}</SPEC-ATTRIBUTES></SPEC-OBJECT-TYPE></SPEC-TYPES><SPEC-OBJECTS><SPEC-OBJECT IDENTIFIER=\"item-1\"><VALUES>{values}</VALUES></SPEC-OBJECT></SPEC-OBJECTS></REQ-IF-CONTENT></CORE-CONTENT></REQ-IF>"
        )
    }

    #[test]
    #[trace("FR-254-AC-1")]
    fn parses_mapped_reqif_and_uses_identifier_fallback() {
        let result = parse_source_items(xml().as_bytes(), &mapping()).expect("valid ReqIF parses");
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].content.item_id, "item-1");
        assert_eq!(result[0].content.title, "A requirement");
    }

    #[test]
    #[trace("FR-254-AC-1")]
    fn accepts_nested_the_value_element_encoding_too() {
        let definition = &mapping().attribute_definitions["IX_REQUIREMENT_TITLE"];
        let attribute = format!(
            "<ATTRIBUTE-VALUE-STRING THE-VALUE=\"A requirement\"><DEFINITION><ATTRIBUTE-DEFINITION-STRING-REF>{definition}</ATTRIBUTE-DEFINITION-STRING-REF></DEFINITION></ATTRIBUTE-VALUE-STRING>"
        );
        let element = format!(
            "<ATTRIBUTE-VALUE-STRING><DEFINITION><ATTRIBUTE-DEFINITION-STRING-REF>{definition}</ATTRIBUTE-DEFINITION-STRING-REF></DEFINITION><THE-VALUE>A requirement</THE-VALUE></ATTRIBUTE-VALUE-STRING>"
        );
        let source = xml().replace(&attribute, &element);
        assert_eq!(
            parse_source_items(source.as_bytes(), &mapping())
                .expect("element value encoding parses")[0]
                .content
                .title,
            "A requirement"
        );
    }

    /// The fixture with the title encoded as `attribute` and as `element`.
    fn title_forms(attribute: &str, element: &str) -> [String; 2] {
        let id = &mapping().attribute_definitions["IX_REQUIREMENT_TITLE"];
        let definition = format!(
            "<DEFINITION><ATTRIBUTE-DEFINITION-STRING-REF>{id}</ATTRIBUTE-DEFINITION-STRING-REF></DEFINITION>"
        );
        let original = format!(
            "<ATTRIBUTE-VALUE-STRING THE-VALUE=\"A requirement\">{definition}</ATTRIBUTE-VALUE-STRING>"
        );
        assert!(xml().contains(&original));
        [
            format!("<ATTRIBUTE-VALUE-STRING THE-VALUE=\"{attribute}\">{definition}</ATTRIBUTE-VALUE-STRING>"),
            format!("<ATTRIBUTE-VALUE-STRING>{definition}{element}</ATTRIBUTE-VALUE-STRING>"),
        ]
        .map(|value| xml().replace(&original, &value))
    }

    fn title(source: &str) -> Result<String, String> {
        parse_source_items(source.as_bytes(), &mapping())
            .map(|items| items[0].content.title.clone())
            .map_err(|error| error.code.to_owned())
    }

    #[test]
    #[trace("FR-254-AC-11")]
    fn both_encodings_of_a_text_give_the_same_result() {
        let unsafe_text = || Err("reqif.markdown-unroundtrippable".to_owned());
        let below = || Ok("stays < 10 bar".to_owned());
        for (written, expected) in [
            ("stays &lt; 10 bar", below()),
            ("stays &gt; 5 bar", Ok("stays > 5 bar".to_owned())),
            ("stays &#60; 10 bar", below()),
            ("stays &#x3C; 10 bar", below()),
            ("p&lt;=10 and p&gt;=5", Ok("p<=10 and p>=5".to_owned())),
            ("a &lt;b&gt; c", unsafe_text()),
            ("&gt; quoted", unsafe_text()),
            ("heat &amp; pressure", Ok("heat & pressure".to_owned())),
            (
                "&#65;&#x42; &quot;C&quot; &apos;D&apos;",
                Ok("AB \"C\" 'D'".to_owned()),
            ),
        ] {
            let [attribute, element] =
                title_forms(written, &format!("<THE-VALUE>{written}</THE-VALUE>"));
            assert_eq!(title(&attribute), expected, "attribute: {written}");
            assert_eq!(title(&element), expected, "element: {written}");
        }
        for (element, expected) in [
            (
                "<THE-VALUE><![CDATA[heat & pressure]]></THE-VALUE>",
                Ok("heat & pressure".to_owned()),
            ),
            ("<THE-VALUE><![CDATA[stays < 10 bar]]></THE-VALUE>", below()),
            (
                "<THE-VALUE><![CDATA[stays <b>low</b>]]></THE-VALUE>",
                unsafe_text(),
            ),
            (
                "<THE-VALUE>heat<!-- a comment --> up</THE-VALUE>",
                Ok("heat up".to_owned()),
            ),
        ] {
            assert_eq!(title(&title_forms("", element)[1]), expected, "{element}");
        }
    }

    /// An indented document has white space around the id, which is no part of
    /// it.
    #[test]
    #[trace("FR-254-AC-11")]
    fn white_space_around_a_definition_reference_is_no_part_of_the_id() {
        let id = &mapping().attribute_definitions["IX_REQUIREMENT_TITLE"];
        let written = format!("<ATTRIBUTE-DEFINITION-STRING-REF>{id}<");
        let indented = format!("<ATTRIBUTE-DEFINITION-STRING-REF>\n      {id}\n    <");
        let [attribute, element] = title_forms("heat", "<THE-VALUE>heat</THE-VALUE>");
        for source in [attribute, element] {
            assert!(source.contains(&written));
            let source = source.replace(&written, &indented);
            assert_eq!(title(&source), Ok("heat".to_owned()), "{source}");
        }
    }

    #[test]
    #[trace("FR-254-AC-11")]
    fn a_value_that_cannot_be_read_exactly_is_refused() {
        for (element, code) in [
            ("<THE-VALUE>5 &euro;</THE-VALUE>", "reqif.xml-entity"),
            (
                "<THE-VALUE>a<b>c</b></THE-VALUE>",
                "reqif.attribute-element",
            ),
            ("<THE-VALUE>a<br/>c</THE-VALUE>", "reqif.attribute-element"),
            (
                "<THE-VALUE>a</THE-VALUE><THE-VALUE>b</THE-VALUE>",
                "reqif.duplicate-attribute-value",
            ),
            (
                "<THE-VALUE>a</THE-VALUE><THE-VALUE/>",
                "reqif.duplicate-attribute-value",
            ),
            ("<THE-VALUE>a</THE-VALUE>b", "reqif.attribute-text"),
            ("<THE-VALUE>a</THE-VALUE>&lt;", "reqif.attribute-text"),
        ] {
            assert_eq!(
                title(&title_forms("", element)[1]),
                Err(code.to_owned()),
                "{element}"
            );
        }
        let without_definition = xml().replace(
            "<VALUES>",
            "<VALUES><ATTRIBUTE-VALUE-STRING THE-VALUE=\"a\"/>",
        );
        assert_eq!(
            title(&without_definition),
            Err("reqif.attribute-definition-missing".to_owned())
        );
    }

    #[test]
    #[trace("FR-254-AC-5", "FR-254-AC-11")]
    fn a_deletion_marker_is_read_in_every_spelling() {
        for (value, refused) in [
            ("true", true),
            ("&#116;rue", true),
            ("<![CDATA[true]]>", true),
            ("false", false),
        ] {
            let source = xml()
                .replace(
                    "</SPEC-ATTRIBUTES>",
                    "<ATTRIBUTE-DEFINITION-BOOLEAN IDENTIFIER=\"def-deleted\" LONG-NAME=\"ReqIF.ForeignDeleted\"/></SPEC-ATTRIBUTES>",
                )
                .replace(
                    "<VALUES>",
                    &format!("<VALUES><ATTRIBUTE-VALUE-BOOLEAN><DEFINITION><ATTRIBUTE-DEFINITION-BOOLEAN-REF>def-deleted</ATTRIBUTE-DEFINITION-BOOLEAN-REF></DEFINITION><THE-VALUE>{value}</THE-VALUE></ATTRIBUTE-VALUE-BOOLEAN>"),
                );
            let expected = if refused {
                Err("reqif.tombstone-refused".to_owned())
            } else {
                Ok("A requirement".to_owned())
            };
            assert_eq!(title(&source), expected, "{value}");
        }
    }

    #[test]
    #[trace("FR-254-AC-1", "FR-254-AC-6")]
    fn accepts_standard_reqif_object_type_definition_path_and_rejects_old_path() {
        assert!(parse_source_items(xml().as_bytes(), &mapping()).is_ok());
        let old_path = xml()
            .replace("<SPEC-TYPES>", "")
            .replace("</SPEC-TYPES>", "");
        assert_eq!(
            parse_source_items(old_path.as_bytes(), &mapping())
                .expect_err("the nonstandard definition path is refused")
                .code,
            "reqif.definition-location"
        );
        let mapping = mapping();
        let definition = &mapping.attribute_definitions["IX_REQUIREMENT_TITLE"];
        let marker = format!("<ATTRIBUTE-DEFINITION-STRING IDENTIFIER=\"{definition}\"/>");
        for type_name in [
            "SPEC-RELATION-TYPE",
            "SPECIFICATION-TYPE",
            "RELATION-GROUP-TYPE",
        ] {
            let source = xml().replace(&marker, "").replace(
                "</SPEC-TYPES>",
                &format!(
                    "<{type_name} IDENTIFIER=\"unrelated-type\"><SPEC-ATTRIBUTES>{marker}</SPEC-ATTRIBUTES></{type_name}></SPEC-TYPES>"
                ),
            );
            assert_eq!(
                parse_source_items(source.as_bytes(), &mapping)
                    .expect_err("non-object definitions cannot satisfy mapped object fields")
                    .code,
                "reqif.mapping-definition-missing"
            );
        }
    }

    #[test]
    #[trace("FR-254-AC-1", "FR-254-AC-6")]
    fn ignores_standard_unrelated_and_default_reqif_definitions() {
        let source = xml()
            .replace(
                "</SPEC-TYPES>",
                "<SPEC-RELATION-TYPE IDENTIFIER=\"relation-type-1\"><SPEC-ATTRIBUTES><ATTRIBUTE-DEFINITION-STRING IDENTIFIER=\"relation-note-1\" LONG-NAME=\"Relation note\"><DEFAULT-VALUE><ATTRIBUTE-VALUE-STRING THE-VALUE=\"unrelated default\"/></DEFAULT-VALUE></ATTRIBUTE-DEFINITION-STRING></SPEC-ATTRIBUTES></SPEC-RELATION-TYPE></SPEC-TYPES>",
            )
            .replacen(
                "</SPEC-ATTRIBUTES>",
                "<ATTRIBUTE-DEFINITION-BOOLEAN IDENTIFIER=\"flag-1\" LONG-NAME=\"Default flag\"><DEFAULT-VALUE><ATTRIBUTE-VALUE-BOOLEAN THE-VALUE=\"false\"/></DEFAULT-VALUE></ATTRIBUTE-DEFINITION-BOOLEAN><ATTRIBUTE-DEFINITION-STRING IDENTIFIER=\"extra-1\" LONG-NAME=\"Unused string\"><DEFAULT-VALUE><ATTRIBUTE-VALUE-STRING><THE-VALUE>fallback value</THE-VALUE></ATTRIBUTE-VALUE-STRING></DEFAULT-VALUE></ATTRIBUTE-DEFINITION-STRING></SPEC-ATTRIBUTES>",
                1,
            );
        let parsed = parse_source_items(source.as_bytes(), &mapping())
            .expect("unrelated standard ReqIF definitions do not prevent mapped import");
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].content.title, "A requirement");
    }

    #[test]
    #[trace("FR-254-AC-1", "FR-254-AC-6")]
    fn ignores_unrelated_standard_specification_relation_and_group_data() {
        let source = xml()
            .replace(
                "</SPEC-TYPES>",
                "<RELATION-GROUP-TYPE IDENTIFIER=\"group-type-1\"><SPEC-ATTRIBUTES><ATTRIBUTE-DEFINITION-STRING IDENTIFIER=\"group-default-1\" LONG-NAME=\"Group note\"><DEFAULT-VALUE><ATTRIBUTE-VALUE-STRING><THE-VALUE>group default</THE-VALUE></ATTRIBUTE-VALUE-STRING></DEFAULT-VALUE></ATTRIBUTE-DEFINITION-STRING></SPEC-ATTRIBUTES></RELATION-GROUP-TYPE></SPEC-TYPES>",
            )
            .replace(
                "</SPEC-OBJECTS>",
                "</SPEC-OBJECTS><SPECIFICATIONS><SPECIFICATION IDENTIFIER=\"spec-1\"><VALUES><ATTRIBUTE-VALUE-STRING THE-VALUE=\"spec note\"/></VALUES></SPECIFICATION></SPECIFICATIONS><SPEC-RELATIONS><SPEC-RELATION IDENTIFIER=\"relation-1\"><VALUES><ATTRIBUTE-VALUE-STRING THE-VALUE=\"relation note\"/></VALUES></SPEC-RELATION></SPEC-RELATIONS><SPEC-RELATION-GROUPS><RELATION-GROUP IDENTIFIER=\"group-1\"><VALUES><ATTRIBUTE-VALUE-STRING THE-VALUE=\"group note\"/></VALUES></RELATION-GROUP></SPEC-RELATION-GROUPS>",
            );
        let parsed = parse_source_items(source.as_bytes(), &mapping())
            .expect("unrelated standard ReqIF records and definitions are ignored");
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].content.title, "A requirement");
    }

    #[test]
    #[trace("FR-254-AC-4")]
    fn reqif_transport_last_change_does_not_become_source_freshness() {
        let source = xml().replace(
            "<SPEC-OBJECT IDENTIFIER=\"item-1\"",
            "<SPEC-OBJECT IDENTIFIER=\"item-1\" LAST-CHANGE=\"2026-12-21T12:00:00Z\"",
        );
        let parsed = parse_source_items(source.as_bytes(), &mapping())
            .expect("transport LAST-CHANGE is not required as native source freshness");
        assert_eq!(parsed[0].last_changed, None);
    }

    #[test]
    #[trace("FR-254-AC-5")]
    fn refuses_explicit_reqif_deletion_marker() {
        let source = xml().replace(
            "<SPEC-OBJECT IDENTIFIER=\"item-1\"",
            "<SPEC-OBJECT IDENTIFIER=\"item-1\" IS-DELETED=\"true\"",
        );
        assert_eq!(
            parse_source_items(source.as_bytes(), &mapping())
                .expect_err("explicit deletion marker is refused")
                .code,
            "reqif.tombstone-refused"
        );
    }

    #[test]
    #[trace("FR-254-AC-5")]
    fn refuses_standard_reqif_foreign_deleted_attribute() {
        let source = xml()
            .replace(
                "</SPEC-ATTRIBUTES>",
                "<ATTRIBUTE-DEFINITION-BOOLEAN IDENTIFIER=\"foreign-deleted-1\" LONG-NAME=\"ReqIF.ForeignDeleted\"><DEFAULT-VALUE><ATTRIBUTE-VALUE-BOOLEAN THE-VALUE=\"false\"/></DEFAULT-VALUE></ATTRIBUTE-DEFINITION-BOOLEAN></SPEC-ATTRIBUTES>",
            )
            .replace(
                "<VALUES>",
                "<VALUES><ATTRIBUTE-VALUE-BOOLEAN THE-VALUE=\"1\"><DEFINITION><ATTRIBUTE-DEFINITION-BOOLEAN-REF>foreign-deleted-1</ATTRIBUTE-DEFINITION-BOOLEAN-REF></DEFINITION></ATTRIBUTE-VALUE-BOOLEAN>",
            );
        assert_eq!(
            parse_source_items(source.as_bytes(), &mapping())
                .expect_err("ReqIF.ForeignDeleted tombstones are refused")
                .code,
            "reqif.tombstone-refused"
        );
    }

    #[test]
    #[trace("FR-254-AC-6")]
    fn rejects_dtd_before_projecting_records() {
        let source = xml().replacen(
            "<REQ-IF xmlns=\"",
            "<!DOCTYPE REQ-IF [<!ENTITY ext SYSTEM 'file:///etc/passwd'>]><REQ-IF xmlns=\"",
            1,
        );
        assert!(parse_source_items(source.as_bytes(), &mapping()).is_err());
    }

    /// A stored record at integer source revision 12, with no timestamp.
    fn stored_at_twelve() -> StoredProjection {
        StoredProjection {
            revision: "12".to_owned(),
            revision_kind: Some(RevisionKind::Integer),
            last_changed: None,
            pulled_at: "2026-01-01T00:00:00Z".to_owned(),
            digest: "sha256:same".to_owned(),
            content: Projection {
                source_namespace: "vendor/project".to_owned(),
                item_id: "item-1".to_owned(),
                requirement_kind: "FR".to_owned(),
                title: "A requirement".to_owned(),
                description: "Description".to_owned(),
                why: "Rationale".to_owned(),
                dependencies: Vec::new(),
                criteria: vec![Criterion {
                    key: "accept".to_owned(),
                    text: "it works".to_owned(),
                    verification: "Test".to_owned(),
                }],
            },
            criterion_ids: BTreeMap::new(),
            criterion_history: BTreeMap::new(),
        }
    }

    fn version(
        revision: &str,
        revision_kind: Option<RevisionKind>,
        last_changed: Option<&str>,
    ) -> SourceVersion {
        SourceVersion {
            revision: revision.to_owned(),
            revision_kind,
            last_changed: last_changed.map(str::to_owned),
        }
    }

    #[test]
    #[trace("FR-254-AC-4")]
    fn rejects_stale_integer_revision_even_when_content_is_unchanged() {
        let current = stored_at_twelve();
        let failure = compare_version(
            &current,
            &version("11", Some(RevisionKind::Integer), None),
            "sha256:same",
            false,
            "item-1",
        )
        .expect_err("older revision is stale even when digest matches");
        assert_eq!(failure.code, "reqif.stale-revision");
        let same_number = compare_version(
            &current,
            &version("012", Some(RevisionKind::Integer), None),
            "sha256:changed",
            true,
            "item-1",
        )
        .expect_err("numeric aliases cannot change content at an equal revision");
        assert_eq!(same_number.code, "reqif.equal-revision-conflict");

        assert_eq!(
            effective_source_metadata(Some(&current), None, None, None, "sha256:same", "item-1")
                .expect_err("digest fallback cannot erase a prior integer revision")
                .code,
            "reqif.revision-missing"
        );
    }

    #[test]
    #[trace("FR-254-AC-4")]
    fn orders_source_timestamps_and_asks_before_an_unordered_change() {
        let mut timestamped = stored_at_twelve();
        timestamped.last_changed = Some("2026-01-01T00:00:00Z".to_owned());
        let retained = effective_source_metadata(
            Some(&timestamped),
            Some("13"),
            Some(RevisionKind::Integer),
            None,
            "sha256:same",
            "item-1",
        )
        .expect("missing timestamp retains the last known value");
        assert_eq!(
            retained.last_changed.as_deref(),
            Some("2026-01-01T00:00:00Z")
        );
        assert_eq!(
            compare_version(
                &timestamped,
                &version(
                    "13",
                    Some(RevisionKind::Integer),
                    Some("2025-12-31T23:59:59Z")
                ),
                "sha256:same",
                false,
                "item-1"
            )
            .expect_err("older source timestamp is stale even with newer revision")
            .code,
            "reqif.stale-revision"
        );
        assert!(
            compare_version(
                &timestamped,
                &version(
                    "13",
                    Some(RevisionKind::Integer),
                    Some("2026-01-02T00:00:00Z")
                ),
                "sha256:same",
                false,
                "item-1"
            )
            .is_ok(),
            "newer integer revision with identical content advances metadata"
        );

        let fallback = StoredProjection {
            revision: "sha256:old".to_owned(),
            revision_kind: None,
            last_changed: None,
            digest: "sha256:old".to_owned(),
            ..timestamped
        };
        assert_eq!(
            compare_version(
                &fallback,
                &version("sha256:new", None, None),
                "sha256:new",
                false,
                "item-1"
            )
            .expect_err("changed fallback content requires explicit acceptance")
            .code,
            "reqif.unordered-revision"
        );
        assert!(
            compare_version(
                &fallback,
                &version("sha256:new", None, None),
                "sha256:new",
                true,
                "item-1"
            )
            .is_ok()
        );
    }

    #[test]
    #[trace("FR-254-AC-7")]
    fn escapes_table_delimiters_and_refuses_markup_structure() {
        assert_eq!(markdown_cell("a | b"), "a \\| b");
        assert_eq!(markdown_text("a | b"), "a | b");
        assert!(round_trippable_text("a | b & c"));
        assert!(round_trippable_text("a & b"));
        assert!(!round_trippable_text("a &amp; b"));
        assert!(!round_trippable_text("line\nbreak"));
        assert!(!round_trippable_text(" trailing"));
        assert!(!round_trippable_text("trailing "));
        assert!(!round_trippable_text("first\u{2028}second"));
        for text in ["a < b", "a<5", "a <= b", "a -> b", "a <- b", "ends <"] {
            assert!(round_trippable_text(text), "{text}");
        }
        for text in [
            "<source>",
            "a </b>",
            "a <!-- b -->",
            "a <?b",
            "> quoted",
            "<https://example.invalid>",
        ] {
            assert!(!round_trippable_text(text), "{text}");
        }
        assert!(!round_trippable_text("*emphasis*"));
        assert!(!round_trippable_text("`code`"));
        assert!(!round_trippable_text("1. ordered list"));
    }

    #[cfg(not(windows))]
    #[test]
    #[trace("FR-254-AC-10")]
    fn a_released_scope_lock_is_free_while_a_child_still_holds_the_descriptor() {
        let scope = tempfile::tempdir().expect("scope");
        let held = lock_scope(scope.path()).expect("first lock");
        // What a fork on another thread leaves open until it execs.
        let inherited = held.0.try_clone().expect("descriptor copy");
        drop(held);
        drop(try_lock_scope(scope.path()).expect("the released scope can be locked again"));
        drop(inherited);
    }

    #[test]
    #[trace("FR-254-AC-2")]
    fn refuses_empty_criteria_and_unknown_verification_methods() {
        let empty = xml_with(&[("IX_CRITERIA_JSON", "[]")], None);
        assert_eq!(
            parse_source_items(empty.as_bytes(), &mapping())
                .expect_err("empty criteria are invalid")
                .code,
            "reqif.criteria-empty"
        );
        let unknown = xml_with(
            &[(
                "IX_CRITERIA_JSON",
                "[{\"key\":\"accept\",\"text\":\"it works\",\"verification\":\"Magic\"}]",
            )],
            None,
        );
        assert_eq!(
            parse_source_items(unknown.as_bytes(), &mapping())
                .expect_err("unknown verification is invalid")
                .code,
            "reqif.criteria-invalid"
        );
        for invalid_criteria in [
            "[{\"key\":\"accept\",\"text\":\" \",\"verification\":\"Test\"}]",
            "[{\"key\":\"accept\",\"text\":\"A\",\"verification\":\"Test\"},{\"key\":\"accept\",\"text\":\"B\",\"verification\":\"Test\"}]",
            "[{\"key\":\"accept\",\"text\":\"A\",\"verification\":\" \"}]",
        ] {
            let invalid = xml_with(&[("IX_CRITERIA_JSON", invalid_criteria)], None);
            assert_eq!(
                parse_source_items(invalid.as_bytes(), &mapping())
                    .expect_err("criterion fields and keys are validated")
                    .code,
                "reqif.criteria-invalid"
            );
        }
        let duplicate_transport = xml().replace(
            "</SPEC-OBJECTS>",
            "<SPEC-OBJECT IDENTIFIER=\"item-1\"/></SPEC-OBJECTS>",
        );
        assert_eq!(
            parse_source_items(duplicate_transport.as_bytes(), &mapping())
                .expect_err("transport ids must be unique")
                .code,
            "reqif.duplicate-transport-id"
        );
        let malformed_json = xml_with(&[("IX_CRITERIA_JSON", "not-json")], None);
        assert_eq!(
            parse_source_items(malformed_json.as_bytes(), &mapping())
                .expect_err("malformed criteria JSON is refused")
                .code,
            "reqif.criteria-invalid"
        );
        let unsupported_kind = xml_with(&[("IX_REQUIREMENT_KIND", "NFR")], None);
        assert_eq!(
            parse_source_items(unsupported_kind.as_bytes(), &mapping())
                .expect_err("unsupported requirement kinds are refused")
                .code,
            "reqif.kind-invalid"
        );
        let missing_title = xml_with(&[], Some("IX_REQUIREMENT_TITLE"));
        assert_eq!(
            parse_source_items(missing_title.as_bytes(), &mapping())
                .expect_err("required fields cannot be omitted")
                .code,
            "reqif.attribute-missing"
        );
        let definition_id = mapping().attribute_definitions["IX_REQUIREMENT_TITLE"].clone();
        let duplicate_definition = xml().replace(
            "</SPEC-ATTRIBUTES>",
            &format!(
                "<ATTRIBUTE-DEFINITION-STRING IDENTIFIER=\"{definition_id}\"/></SPEC-ATTRIBUTES>"
            ),
        );
        assert_eq!(
            parse_source_items(duplicate_definition.as_bytes(), &mapping())
                .expect_err("definition identifiers are unique")
                .code,
            "reqif.duplicate-definition"
        );
    }

    #[test]
    #[trace("FR-254-AC-6")]
    fn refuses_namespace_reset_inside_reqif_document() {
        let source = xml().replace("<SPEC-OBJECTS>", "<SPEC-OBJECTS xmlns=\"\">");
        assert_eq!(
            parse_source_items(source.as_bytes(), &mapping())
                .expect_err("namespace reset is outside ReqIF")
                .code,
            "reqif.xml-namespace"
        );
    }

    #[test]
    #[trace("FR-254-AC-3")]
    fn criterion_ids_survive_reordering_and_withdrawal() {
        let stored = StoredProjection {
            revision: "1".to_owned(),
            revision_kind: Some(RevisionKind::Integer),
            last_changed: None,
            pulled_at: "2026-01-01T00:00:00Z".to_owned(),
            digest: "sha256:old".to_owned(),
            content: Projection {
                source_namespace: "vendor/project".to_owned(),
                item_id: "item-1".to_owned(),
                requirement_kind: "FR".to_owned(),
                title: "A requirement".to_owned(),
                description: "Description".to_owned(),
                why: "Rationale".to_owned(),
                dependencies: Vec::new(),
                criteria: vec![],
            },
            criterion_ids: BTreeMap::from([("alpha".to_owned(), 4), ("beta".to_owned(), 9)]),
            criterion_history: BTreeMap::from([
                (
                    "alpha".to_owned(),
                    Criterion {
                        key: "alpha".to_owned(),
                        text: "A".to_owned(),
                        verification: "Test".to_owned(),
                    },
                ),
                (
                    "beta".to_owned(),
                    Criterion {
                        key: "beta".to_owned(),
                        text: "B".to_owned(),
                        verification: "Inspection".to_owned(),
                    },
                ),
            ]),
        };
        let incoming = vec![
            Criterion {
                key: "beta".to_owned(),
                text: "B2".to_owned(),
                verification: "Inspection".to_owned(),
            },
            Criterion {
                key: "gamma".to_owned(),
                text: "C".to_owned(),
                verification: "Analysis".to_owned(),
            },
        ];
        let CriterionLedger { ids, history } =
            update_criterion_history(&stored, &incoming).expect("ids allocate");
        assert_eq!(ids["beta"], 9);
        assert_eq!(ids["gamma"], 10);
        let body = render_body(
            "FR-001",
            &Projection {
                criteria: incoming,
                ..stored.content.clone()
            },
            &ids,
            &history,
        );
        assert!(body.contains("FR-001-AC-4 | Withdrawn | Withdrawn"));
        assert!(body.contains("FR-001-AC-9 | B2 | Inspection"));
        assert!(body.contains("FR-001-AC-10 | C | Analysis"));
    }

    #[test]
    #[trace("FR-254-AC-5")]
    fn managed_projection_match_detects_owned_edits_and_keeps_local_suffix() {
        let entry = StateEntry {
            source_namespace: "vendor/project".to_owned(),
            item_id: "item-1".to_owned(),
            local_id: "FR-001".to_owned(),
            relative_path: "spec/functional/FR-001-a-requirement.md".to_owned(),
            current: None,
            pending: None,
            seen_in: None,
            retired: false,
        };
        let content = Projection {
            source_namespace: entry.source_namespace.clone(),
            item_id: entry.item_id.clone(),
            requirement_kind: "FR".to_owned(),
            title: "A requirement".to_owned(),
            description: "Description".to_owned(),
            why: "Rationale".to_owned(),
            dependencies: Vec::new(),
            criteria: vec![Criterion {
                key: "accept".to_owned(),
                text: "it works".to_owned(),
                verification: "Test".to_owned(),
            }],
        };
        let mut ids = BTreeMap::new();
        ids.insert("accept".to_owned(), 1);
        let history = BTreeMap::from([("accept".to_owned(), content.criteria[0].clone())]);
        let projection = StoredProjection {
            revision: "1".to_owned(),
            revision_kind: None,
            last_changed: None,
            pulled_at: "2026-01-01T00:00:00Z".to_owned(),
            digest: "sha256:abc".to_owned(),
            content,
            criterion_ids: ids,
            criterion_history: history,
        };
        let body = render_body(
            "FR-001",
            &projection.content,
            &projection.criterion_ids,
            &projection.criterion_history,
        );
        let suffix = "\n\n## Local notes\nKeep me.\n";
        let record = render_record(&entry, &projection, &body, suffix);
        assert!(record_matches(&record, &entry, &projection));
        assert!(managed_suffix(&record).is_some_and(|value| value == suffix));
        assert!(!record_matches(
            &record.replace("Description", "Edited"),
            &entry,
            &projection
        ));
    }

    #[test]
    #[trace("FR-254-AC-6")]
    fn empty_reqif_objects_count_toward_the_object_limit() {
        let objects = (0..=MAX_OBJECTS).fold(String::new(), |mut objects, index| {
            let _ = write!(objects, "<SPEC-OBJECT IDENTIFIER=\"item-{index}\"/>");
            objects
        });
        let source = format!(
            "<REQ-IF xmlns=\"{REQIF_NAMESPACE}\"><CORE-CONTENT><REQ-IF-CONTENT><SPEC-TYPES><SPEC-OBJECT-TYPE IDENTIFIER=\"type-1\"><SPEC-ATTRIBUTES></SPEC-ATTRIBUTES></SPEC-OBJECT-TYPE></SPEC-TYPES><SPEC-OBJECTS>{objects}</SPEC-OBJECTS></REQ-IF-CONTENT></CORE-CONTENT></REQ-IF>"
        );
        assert_eq!(
            parse_source_items(source.as_bytes(), &mapping())
                .expect_err("empty objects still count against limit")
                .code,
            "reqif.object-limit"
        );
    }

    /// Provenance: PLAT-2808
    #[test]
    #[trace("FR-254-AC-12")]
    fn an_unreadable_module_mapping_is_named_with_its_file() {
        let temp = tempfile::tempdir().expect("temporary directory");
        let module = temp.path().join("module");
        fs::create_dir_all(module.join("schemas")).expect("schema directory");
        fs::write(
            module.join("schemas/FR.json"),
            r#"{"properties":{"externalSource":{"$ref":"externalSource.json"}}}"#,
        )
        .expect("schema");
        let path = module.join("mappings.yaml");
        let refused = |code: &str| {
            let failure = validate_module(&module).expect_err("the mapping is refused");
            assert_eq!(failure.code, code);
            assert!(
                failure.detail.contains(&path.display().to_string()),
                "{}",
                failure.detail
            );
        };

        refused("reqif.module-mapping-unreadable");
        fs::write(&path, "models: [\n").expect("broken mapping");
        refused("reqif.module-mapping-invalid");

        // A reader that takes the last value of a repeated key finds an
        // incompatible mapping here; one that refuses the key names the file.
        fs::write(&path, "models: {}\nmodels: {}\n").expect("mapping with a repeated key");
        let failure = validate_module(&module).expect_err("the mapping is refused");
        assert!(
            failure.code == "reqif.module-incompatible"
                || failure.detail.contains(&path.display().to_string()),
            "{}: {}",
            failure.code,
            failure.detail
        );
    }

    #[test]
    #[trace("FR-254-AC-8")]
    fn incompatible_module_refusal_leaves_records_and_state_unwritten() {
        let temp = tempfile::tempdir().expect("temporary directory");
        let scope = temp.path().join("scope");
        let module = temp.path().join("module");
        fs::create_dir_all(scope.join("spec/functional")).expect("records directory");
        fs::create_dir_all(module.join("schemas")).expect("schema directory");
        fs::write(module.join("schemas/FR.json"), r#"{"properties":{}}"#)
            .expect("incompatible schema");
        let mapping_path = temp.path().join("mapping.json");
        fs::write(
            &mapping_path,
            serde_json::to_vec(&mapping()).expect("mapping JSON"),
        )
        .expect("mapping file");
        let input_path = temp.path().join("input.reqif");
        fs::write(&input_path, xml()).expect("ReqIF file");
        let Err(failure) = import_reqif(&input_path, &scope, &module, &mapping_path, false, |_| {})
        else {
            panic!("incompatible module is refused before import writes");
        };
        assert_eq!(failure.code, "reqif.module-incompatible");
        assert_eq!(
            fs::read_dir(scope.join("spec/functional"))
                .expect("records directory remains readable")
                .count(),
            0
        );
        assert!(!scope.join(STATE_RELATIVE_PATH).exists());
    }

    #[test]
    #[trace(
        "FR-254-AC-1",
        "FR-254-AC-2",
        "FR-254-AC-4",
        "FR-254-AC-8",
        "FR-254-AC-10"
    )]
    fn imports_to_source_owned_record_and_replays_without_changes() {
        let temp = tempfile::tempdir().expect("temporary directory");
        let scope = temp.path().join("scope");
        let module = temp.path().join("module");
        fs::create_dir_all(scope.join("spec/functional")).expect("records directory");
        fs::create_dir_all(module.join("schemas")).expect("schema directory");
        fs::write(
            module.join("schemas/FR.json"),
            r#"{"properties":{"externalSource":{"$ref":"externalSource.json"},"acceptanceCriteria":{"type":"array","items":{"$ref":"criteria.json"}}}}"#,
        )
        .expect("compatible schema");
        fs::write(
            module.join("mappings.yaml"),
            "models:\n  FR:\n    properties:\n      externalSource:\n        kind: frontmatter\n        source:\n          key: external_source\n        lossless: false\n      acceptanceCriteria:\n        kind: typed-table\n        source:\n          section: Acceptance Criteria\n          columns: [ID, Criteria, Verification]\n",
        )
        .expect("compatible mapping");
        let mapping_path = temp.path().join("mapping.json");
        fs::write(
            &mapping_path,
            serde_json::to_vec(&mapping()).expect("mapping JSON"),
        )
        .expect("mapping file");
        let input_path = temp.path().join("input.reqif");
        let invoke = || {
            let arguments = command()
                .try_get_matches_from([
                    "import",
                    "reqif",
                    "--input",
                    input_path.to_str().expect("input path UTF-8"),
                    "--scope",
                    scope.to_str().expect("scope path UTF-8"),
                    "--module",
                    module.to_str().expect("module path UTF-8"),
                    "--mapping",
                    mapping_path.to_str().expect("mapping path UTF-8"),
                ])
                .expect("command arguments parse");
            run(&arguments).expect("command dispatch succeeds")
        };
        fs::write(
            &input_path,
            xml_with(&[("IX_REQUIREMENT_DEPENDENCIES", r#"["missing"]"#)], None),
        )
        .expect("ReqIF with unresolved dependency");
        let refused = invoke();
        assert_eq!(refused.diagnostics[0].code, "reqif.dependency-unresolved");
        assert_eq!(fs::read_dir(&scope).expect("scope root").count(), 1);
        assert_eq!(
            fs::read_dir(scope.join("spec/functional"))
                .expect("records directory")
                .count(),
            0
        );

        fs::write(&input_path, xml()).expect("valid ReqIF file");
        let unrelated = tempfile::tempdir().expect("independent scope");
        let mut journal_lock_checked = false;
        let first = import_reqif(
            &input_path,
            &scope,
            &module,
            &mapping_path,
            false,
            |scope| {
                let error = try_lock_scope(scope).expect_err("journal write excludes a contender");
                assert_eq!(error.kind(), io::ErrorKind::WouldBlock);
                drop(try_lock_scope(unrelated.path()).expect("a separate scope is available"));
                journal_lock_checked = true;
            },
        )
        .expect("first import succeeds")
        .response(false);
        assert!(journal_lock_checked, "import reached its journal write");
        assert_eq!(first.outcome, Outcome::Partial);
        assert_eq!(first.diagnostics[0].code, "reqif.unversioned-source");
        let record_path = scope.join("spec/functional/FR-001-a-requirement.md");
        let record = fs::read_to_string(&record_path).expect("generated record");
        assert!(record.contains("sourceNamespace: \"vendor/project\""));
        assert!(record.contains("FR-001-AC-1 | it works | Test"));
        drop(try_lock_scope(&scope).expect("completed import released its scope lock"));
        let replay = invoke();
        assert_eq!(replay.outcome, Outcome::Partial);
        assert!(replay.payload.to_string().contains("1 unchanged"));
    }

    #[test]
    #[trace("FR-254-AC-6")]
    fn refuses_excessive_depth_and_selected_attribute_size() {
        let open = "<X>".repeat(MAX_XML_DEPTH);
        let close = "</X>".repeat(MAX_XML_DEPTH);
        let source = format!("<REQ-IF xmlns=\"{REQIF_NAMESPACE}\">{open}{close}</REQ-IF>");
        assert_eq!(
            parse_source_items(source.as_bytes(), &mapping())
                .expect_err("excessive nesting is rejected")
                .code,
            "reqif.xml-depth"
        );
        let oversized = "x".repeat(MAX_ATTRIBUTE_BYTES + 1);
        let source = xml().replace("it works", &oversized);
        assert_eq!(
            parse_source_items(source.as_bytes(), &mapping())
                .expect_err("selected text is bounded")
                .code,
            "reqif.attribute-limit"
        );
    }

    #[test]
    #[trace("FR-254-AC-5")]
    fn recovery_refuses_files_matching_neither_projection() {
        let temp = tempfile::tempdir().expect("temporary directory");
        let scope = temp.path();
        let relative_path = "spec/functional/FR-001-requirement.md".to_owned();
        let record_path = scope.join(&relative_path);
        fs::create_dir_all(record_path.parent().expect("parent")).expect("directory");
        let entry = StateEntry {
            source_namespace: "vendor/project".to_owned(),
            item_id: "item-1".to_owned(),
            local_id: "FR-001".to_owned(),
            relative_path,
            current: None,
            pending: None,
            seen_in: None,
            retired: false,
        };
        let pending = StoredProjection {
            revision: "2".to_owned(),
            revision_kind: Some(RevisionKind::Integer),
            last_changed: None,
            pulled_at: "2026-01-01T00:00:00Z".to_owned(),
            digest: "sha256:new".to_owned(),
            content: Projection {
                source_namespace: entry.source_namespace.clone(),
                item_id: entry.item_id.clone(),
                requirement_kind: "FR".to_owned(),
                title: "Requirement".to_owned(),
                description: "New description".to_owned(),
                why: "Rationale".to_owned(),
                dependencies: Vec::new(),
                criteria: vec![Criterion {
                    key: "accept".to_owned(),
                    text: "works".to_owned(),
                    verification: "Test".to_owned(),
                }],
            },
            criterion_ids: BTreeMap::from([("accept".to_owned(), 1)]),
            criterion_history: BTreeMap::new(),
        };
        fs::write(&record_path, "local divergent content").expect("existing edit");
        let mut state = ImportState {
            schema_version: STATE_SCHEMA.to_owned(),
            items: vec![StateEntry {
                pending: Some(pending),
                ..entry
            }],
        };
        let error = reconcile_pending(scope, &scope.join(STATE_RELATIVE_PATH), &mut state)
            .expect_err("recovery refuses divergent record");
        assert_eq!(error.code, "reqif.recovery-diverged");
        assert_eq!(
            fs::read_to_string(record_path).expect("record unchanged"),
            "local divergent content"
        );
    }

    #[test]
    #[trace("FR-254-AC-5")]
    fn recovery_promotes_old_pending_projection_before_new_journal_entry() {
        let temp = tempfile::tempdir().expect("temporary directory");
        let scope = temp.path();
        let relative_path = "spec/functional/FR-001-requirement.md".to_owned();
        let record_path = scope.join(&relative_path);
        fs::create_dir_all(record_path.parent().expect("parent")).expect("record directory");
        let entry = StateEntry {
            source_namespace: "vendor/project".to_owned(),
            item_id: "item-1".to_owned(),
            local_id: "FR-001".to_owned(),
            relative_path,
            current: None,
            pending: None,
            seen_in: None,
            retired: false,
        };
        let make_projection = |revision: &str, description: &str| StoredProjection {
            revision: revision.to_owned(),
            revision_kind: Some(RevisionKind::Integer),
            last_changed: None,
            pulled_at: "2026-01-01T00:00:00Z".to_owned(),
            digest: format!("sha256:{revision}"),
            content: Projection {
                source_namespace: entry.source_namespace.clone(),
                item_id: entry.item_id.clone(),
                requirement_kind: "FR".to_owned(),
                title: "Requirement".to_owned(),
                description: description.to_owned(),
                why: "Rationale".to_owned(),
                dependencies: Vec::new(),
                criteria: vec![Criterion {
                    key: "accept".to_owned(),
                    text: "works".to_owned(),
                    verification: "Test".to_owned(),
                }],
            },
            criterion_ids: BTreeMap::from([("accept".to_owned(), 1)]),
            criterion_history: BTreeMap::from([(
                "accept".to_owned(),
                Criterion {
                    key: "accept".to_owned(),
                    text: "works".to_owned(),
                    verification: "Test".to_owned(),
                },
            )]),
        };
        let current = make_projection("1", "Old");
        let expected_pending = make_projection("2", "Expected pending text");
        let next_pending = make_projection("3", "Next text");
        let mut state = ImportState {
            schema_version: STATE_SCHEMA.to_owned(),
            items: vec![StateEntry {
                current: Some(current),
                pending: Some(expected_pending.clone()),
                ..entry
            }],
        };
        let suffix = "\n\n## Local note\nPreserved.\n";
        let pending_body = render_body(
            "FR-001",
            &expected_pending.content,
            &expected_pending.criterion_ids,
            &expected_pending.criterion_history,
        );
        let pending_record = render_record(
            state.items.first().expect("entry"),
            &expected_pending,
            &pending_body,
            suffix,
        );
        fs::write(&record_path, &pending_record).expect("pending projection reached disk");
        let state_path = scope.join(STATE_RELATIVE_PATH);
        preflight_state_projections(scope, &state).expect("disk matches pending projection");
        reconcile_pending(scope, &state_path, &mut state).expect("pending is promoted first");
        let entry = state.items.first_mut().expect("entry");
        assert_eq!(
            entry.current.as_ref().expect("promoted current").revision,
            "2"
        );
        assert!(entry.pending.is_none());
        entry.pending = Some(next_pending);
        write_state(scope, &state_path, &state).expect("new pending journal is safe");
        reconcile_pending(scope, &state_path, &mut state).expect("new projection applies");
        let final_entry = state.items.first().expect("entry");
        assert_eq!(
            final_entry
                .current
                .as_ref()
                .expect("final current")
                .revision,
            "3"
        );
        assert!(record_matches(
            &fs::read_to_string(record_path).expect("final record"),
            final_entry,
            final_entry.current.as_ref().expect("final projection")
        ));
    }
}
