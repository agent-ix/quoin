// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Which earlier requirements of a source a later file no longer holds
//! (FR-254).
//!
//! A requirement is claimed as gone only when the file covers the place where
//! it was last seen. Everything else that is absent is named as not compared.

use super::{
    ImportFailure, ImportState, SourceItem, StateEntry, identity_key, path_matches, xml_attrs,
};
use ix_trace_rs::implements;
use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::Path;

/// Where the last import that held a requirement saw it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SeenIn {
    /// Name of the input file, without its directory.
    file: String,
    /// The specifications whose hierarchy listed the object.
    specifications: BTreeSet<String>,
}

/// What a file's specifications say the file is about.
#[derive(Debug, Default)]
pub(super) struct Outline {
    /// Every specification the file holds.
    specifications: BTreeSet<String>,
    /// Every listed object identifier, with the specifications that list it.
    listed: BTreeMap<String, BTreeSet<String>>,
}

impl Outline {
    /// The listed objects that the file does not hold.
    #[implements("FR-254-AC-16")]
    pub(super) fn missing_objects(&self, items: &[SourceItem]) -> Vec<&str> {
        let held: BTreeSet<&str> = items
            .iter()
            .map(|item| item.transport_id.as_str())
            .collect();
        self.listed
            .keys()
            .map(String::as_str)
            .filter(|object| !held.contains(object))
            .collect()
    }
}

/// The path of the element that holds every specification.
const SPECIFICATIONS_PATH: &[&str] =
    &["REQ-IF", "CORE-CONTENT", "REQ-IF-CONTENT", "SPECIFICATIONS"];

fn is_specification(name: &str, stack: &[String]) -> bool {
    name == "SPECIFICATION" && path_matches(stack, SPECIFICATIONS_PATH)
}

/// Whether `name` is the object reference of a specification's hierarchy.
fn is_listed_reference(name: &str, stack: &[String]) -> bool {
    let Some((outside, inside)) = stack.split_at_checked(SPECIFICATIONS_PATH.len()) else {
        return false;
    };
    name == "SPEC-OBJECT-REF"
        && path_matches(outside, SPECIFICATIONS_PATH)
        && inside.first().is_some_and(|first| first == "SPECIFICATION")
        && matches!(inside, [.., hierarchy, object] if hierarchy == "SPEC-HIERARCHY" && object == "OBJECT")
}

/// The identifier of a specification, recorded as one the file holds.
fn specification_id(
    start: &BytesStart<'_>,
    outline: &mut Outline,
) -> Result<Option<String>, ImportFailure> {
    let id = xml_attrs(start)?.remove("IDENTIFIER");
    outline.specifications.extend(id.clone());
    Ok(id)
}

/// Read the specifications of a file that the importer has already accepted.
#[implements("FR-254-AC-14", "FR-254-AC-16")]
pub(super) fn read_outline(bytes: &[u8]) -> Result<Outline, ImportFailure> {
    let text = std::str::from_utf8(bytes)
        .map_err(|_| ImportFailure::refused("reqif.xml-utf8", "ReqIF XML must be UTF-8"))?;
    let invalid = |error: &dyn std::fmt::Display| {
        ImportFailure::refused("reqif.xml-invalid", error.to_string())
    };
    let mut reader = Reader::from_str(text);
    reader.config_mut().check_end_names = true;
    let mut outline = Outline::default();
    let mut stack = Vec::<String>::new();
    let mut specification: Option<String> = None;
    let mut reference: Option<String> = None;
    loop {
        match reader.read_event().map_err(|error| invalid(&error))? {
            Event::Start(start) => {
                let name = start.local_name().as_ref().to_owned();
                if is_specification(&name, &stack) {
                    specification = specification_id(&start, &mut outline)?;
                } else if is_listed_reference(&name, &stack) {
                    reference = Some(String::new());
                }
                stack.push(name);
            }
            Event::Empty(start) => {
                let name = start.local_name();
                if is_specification(name.as_ref(), &stack) {
                    specification_id(&start, &mut outline)?;
                } else if is_listed_reference(name.as_ref(), &stack) {
                    // It names no object, so the file does not hold it.
                    outline.listed.entry(String::new()).or_default();
                }
            }
            Event::Text(content) => {
                if let Some(reference) = reference.as_mut() {
                    reference.push_str(&content.xml_content(quick_xml::XmlVersion::Implicit1_0));
                }
            }
            Event::CData(content) => {
                if let Some(reference) = reference.as_mut() {
                    reference.push_str(&content.xml_content(quick_xml::XmlVersion::Implicit1_0));
                }
            }
            Event::GeneralRef(entity) => {
                if let Some(reference) = reference.as_mut() {
                    let content = entity.xml_content(quick_xml::XmlVersion::Implicit1_0);
                    let resolved = quick_xml::escape::unescape(&format!("&{content};"))
                        .map_err(|error| invalid(&error))?
                        .into_owned();
                    reference.push_str(&resolved);
                }
            }
            Event::End(_) => {
                stack.pop();
                if let Some(object) = reference.take() {
                    outline
                        .listed
                        .entry(object.trim().to_owned())
                        .or_default()
                        .extend(specification.clone());
                }
                if path_matches(&stack, SPECIFICATIONS_PATH) {
                    specification = None;
                }
            }
            Event::Eof => return Ok(outline),
            _ => {}
        }
    }
}

/// Why an absent requirement cannot be claimed as gone.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
enum NotComparedReason {
    FileIncomplete,
    SpecificationNotInFile,
    DifferentFile,
    OriginNotRecorded,
    SourceNotInFile,
}

impl NotComparedReason {
    const ALL: [Self; 5] = [
        Self::FileIncomplete,
        Self::SpecificationNotInFile,
        Self::DifferentFile,
        Self::OriginNotRecorded,
        Self::SourceNotInFile,
    ];

    fn sentence(self) -> &'static str {
        match self {
            Self::FileIncomplete => {
                "Not compared, the file is incomplete, so it cannot show what is gone:"
            }
            Self::SpecificationNotInFile => {
                "Not compared, the file does not hold a specification that listed them:"
            }
            Self::DifferentFile => "Not compared, they were imported from another file:",
            Self::OriginNotRecorded => {
                "Not compared, no earlier import recorded where they were seen:"
            }
            Self::SourceNotInFile => "Not compared, the file holds no requirement of their source:",
        }
    }
}

/// An earlier requirement of the source that the file does not hold.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Absent {
    local_id: String,
    path: String,
    source_namespace: String,
    item_id: String,
}

#[derive(Debug, Serialize)]
struct NotCompared {
    #[serde(flatten)]
    requirement: Absent,
    reason: NotComparedReason,
}

/// The earlier requirements of a file's sources, set against the file.
#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Comparison {
    /// Earlier requirements that the file holds or that are gone from it.
    compared: usize,
    gone_count: usize,
    gone: Vec<Absent>,
    not_compared: Vec<NotCompared>,
    /// Requirements retired by this import, their records deleted.
    retired: Vec<Absent>,
}

impl Absent {
    fn of(entry: &StateEntry) -> Self {
        Self {
            local_id: entry.local_id.clone(),
            path: entry.relative_path.clone(),
            source_namespace: entry.source_namespace.clone(),
            item_id: entry.item_id.clone(),
        }
    }
}

/// The namespaces and the source identities of a batch.
fn sources(items: &[SourceItem]) -> (BTreeSet<&str>, BTreeSet<String>) {
    items
        .iter()
        .map(|item| {
            (
                item.content.source_namespace.as_str(),
                identity_key(&item.content.source_namespace, &item.content.item_id),
            )
        })
        .unzip()
}

/// What the deleted records of the state came to.
#[derive(Debug, Default)]
pub(super) struct Settled {
    retired: Vec<Absent>,
    /// Whether the state has to be written for it.
    pub(super) changed: bool,
}

fn record_missing(entry: &StateEntry, why: &str) -> ImportFailure {
    ImportFailure::refused(
        "reqif.record-missing",
        format!(
            "{}: the record {} is missing and {why}; restore the record, for example from version control, or remove the requirement at its source and import a complete file",
            entry.local_id, entry.relative_path
        ),
    )
}

/// Retire each requirement whose record a person deleted and the file shows to
/// be gone, and take back a retired one whose record is there again.
#[implements("FR-254-AC-17", "FR-254-AC-18")]
pub(super) fn settle_missing_records(
    scope: &Path,
    state: &mut ImportState,
    items: &[SourceItem],
    file: &str,
    outline: &Outline,
) -> Result<Settled, ImportFailure> {
    let (namespaces, held) = sources(items);
    let incomplete = !outline.missing_objects(items).is_empty();
    let mut settled = Settled::default();
    for entry in &mut state.items {
        // Without a current projection the record is still to be written.
        if entry.current.is_none() {
            continue;
        }
        let present = scope
            .join(&entry.relative_path)
            .try_exists()
            .map_err(|error| {
                ImportFailure::refused("reqif.record-unreadable", error.to_string())
            })?;
        if present {
            settled.changed |= std::mem::take(&mut entry.retired);
            continue;
        }
        if entry.retired {
            continue;
        }
        if held.contains(&identity_key(&entry.source_namespace, &entry.item_id)) {
            return Err(record_missing(
                entry,
                "its requirement is still in the file",
            ));
        }
        if incomplete {
            return Err(record_missing(
                entry,
                "the file is incomplete, so it cannot show that its requirement is gone",
            ));
        }
        // Another source's file decides nothing about this record.
        if namespaces.contains(entry.source_namespace.as_str())
            && matches!(
                not_comparable(entry, file, outline, incomplete),
                None | Some(NotComparedReason::OriginNotRecorded)
            )
        {
            entry.current = entry.pending.take().or_else(|| entry.current.take());
            entry.retired = true;
            settled.changed = true;
            settled.retired.push(Absent::of(entry));
        }
    }
    Ok(settled)
}

/// Why `entry` cannot be claimed as gone from this file, if it cannot.
fn not_comparable(
    entry: &StateEntry,
    file: &str,
    outline: &Outline,
    incomplete: bool,
) -> Option<NotComparedReason> {
    let Some(seen) = entry.seen_in.as_ref() else {
        return Some(NotComparedReason::OriginNotRecorded);
    };
    if seen.specifications.is_empty() {
        if seen.file != file {
            return Some(NotComparedReason::DifferentFile);
        }
    } else if !seen.specifications.is_subset(&outline.specifications) {
        return Some(NotComparedReason::SpecificationNotInFile);
    }
    incomplete.then_some(NotComparedReason::FileIncomplete)
}

/// Why a requirement of a source the file holds nothing of is named, if it is:
/// only when the file covers where it was last seen.
#[implements("FR-254-AC-15")]
fn of_absent_source(
    entry: &StateEntry,
    file: &str,
    outline: &Outline,
    incomplete: bool,
) -> Option<NotComparedReason> {
    let seen = entry.seen_in.as_ref()?;
    (seen.file == file && seen.specifications.is_subset(&outline.specifications)).then_some(
        if incomplete {
            NotComparedReason::FileIncomplete
        } else {
            NotComparedReason::SourceNotInFile
        },
    )
}

/// Set the records in `state`, before this batch is staged, against the batch.
#[implements("FR-254-AC-13", "FR-254-AC-14", "FR-254-AC-15", "FR-254-AC-16")]
pub(super) fn compare(
    state: &ImportState,
    items: &[SourceItem],
    file: &str,
    outline: &Outline,
    settled: Settled,
) -> Comparison {
    let (namespaces, held) = sources(items);
    let incomplete = !outline.missing_objects(items).is_empty();
    let mut comparison = Comparison {
        retired: settled.retired,
        ..Comparison::default()
    };
    for entry in &state.items {
        if entry.retired {
            continue;
        }
        if !namespaces.contains(entry.source_namespace.as_str()) {
            if let Some(reason) = of_absent_source(entry, file, outline, incomplete) {
                comparison.not_compared.push(NotCompared {
                    requirement: Absent::of(entry),
                    reason,
                });
            }
            continue;
        }
        if held.contains(&identity_key(&entry.source_namespace, &entry.item_id)) {
            comparison.compared += 1;
            continue;
        }
        let requirement = Absent::of(entry);
        if let Some(reason) = not_comparable(entry, file, outline, incomplete) {
            comparison.not_compared.push(NotCompared {
                requirement,
                reason,
            });
        } else {
            comparison.compared += 1;
            comparison.gone.push(requirement);
        }
    }
    comparison.gone_count = comparison.gone.len();
    comparison
}

fn push_line(out: &mut String, requirement: &Absent) {
    let _ = write!(
        out,
        "\n  {} {} ({}, item {})",
        requirement.local_id, requirement.path, requirement.source_namespace, requirement.item_id
    );
}

impl Comparison {
    /// The sentences of the text report, each on its own line.
    #[implements("FR-254-AC-13", "FR-254-AC-14", "FR-254-AC-15", "FR-254-AC-16")]
    pub(super) fn text(&self) -> String {
        let mut out = String::new();
        let all_held = self.not_compared.is_empty() && self.retired.is_empty();
        match (self.gone_count, self.compared, all_held) {
            (0, 0, true) => {
                out.push_str("\nNo earlier requirement of this source: nothing to compare.");
            }
            (0, 1, true) => out.push_str(
                "\nNo requirement is gone: the 1 earlier requirement of this source is in the file.",
            ),
            (0, compared, true) => {
                let _ = write!(
                    out,
                    "\nNo requirement is gone: all {compared} earlier requirements of this source are in the file."
                );
            }
            (0, 0, false) => {}
            (0, compared, false) => {
                let _ = write!(out, "\nNo requirement is gone among the {compared} compared.");
            }
            (1, ..) => out.push_str(
                "\n1 requirement is gone from the file. Its record is unchanged and stays until a person decides.",
            ),
            (gone, ..) => {
                let _ = write!(
                    out,
                    "\n{gone} requirements are gone from the file. Their records are unchanged and stay until a person decides."
                );
            }
        }
        for requirement in &self.gone {
            push_line(&mut out, requirement);
        }
        for reason in NotComparedReason::ALL {
            let mut group = self
                .not_compared
                .iter()
                .filter(|absent| absent.reason == reason)
                .peekable();
            if group.peek().is_some() {
                out.push('\n');
                out.push_str(reason.sentence());
                for absent in group {
                    push_line(&mut out, &absent.requirement);
                }
            }
        }
        match self.retired.len() {
            0 => {}
            1 => out.push_str(
                "\n1 requirement whose record was deleted is no longer in the file. It is retired from the import state:",
            ),
            retired => {
                let _ = write!(
                    out,
                    "\n{retired} requirements whose records were deleted are no longer in the file. They are retired from the import state:"
                );
            }
        }
        for requirement in &self.retired {
            push_line(&mut out, requirement);
        }
        out
    }
}

/// Remember where each requirement of the batch was seen. Returns whether any
/// record's memory changed.
#[implements("FR-254-AC-14", "FR-254-AC-15")]
pub(super) fn record_sightings(
    state: &mut ImportState,
    items: &[SourceItem],
    file: &str,
    outline: &Outline,
) -> bool {
    let mut sightings: BTreeMap<String, SeenIn> = items
        .iter()
        .map(|item| {
            let seen = SeenIn {
                file: file.to_owned(),
                specifications: outline
                    .listed
                    .get(&item.transport_id)
                    .cloned()
                    .unwrap_or_default(),
            };
            (
                identity_key(&item.content.source_namespace, &item.content.item_id),
                seen,
            )
        })
        .collect();
    let mut changed = false;
    for entry in &mut state.items {
        let identity = identity_key(&entry.source_namespace, &entry.item_id);
        if let Some(seen) = sightings.remove(&identity)
            && entry.seen_in.as_ref() != Some(&seen)
        {
            entry.seen_in = Some(seen);
            changed = true;
        }
    }
    changed
}
