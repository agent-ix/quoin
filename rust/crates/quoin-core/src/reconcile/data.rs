// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Source and target records of one stage (FR-301).

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use ix_trace_rs::implements;
use serde::{Deserialize, Serialize};

use super::{Difference, Found, Kind, digest, invalid, refused, value};
use crate::error::CoreError;

/// The `data` member of a request.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DataRequest {
    /// The old systems.
    pub sources: Vec<SourceSpec>,
    /// The new system.
    pub target: TargetSpec,
}

/// One old system and how its records map to the target.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceSpec {
    /// The name the report gives it.
    pub name: String,
    /// Its JSON Lines files.
    pub files: Vec<PathBuf>,
    /// The fields that identify a record.
    pub key: Vec<String>,
    /// Source field to target field. Without it each field keeps its name.
    pub fields: Option<BTreeMap<String, String>>,
    /// Source fields the target does not have, each with the reason.
    #[serde(default)]
    pub drop: BTreeMap<String, String>,
    /// A JSON Lines file of `{"from": key, "to": key}`.
    pub crosswalk: Option<PathBuf>,
}

/// The new system.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TargetSpec {
    /// Its JSON Lines files.
    pub files: Vec<PathBuf>,
    /// The fields that identify a record.
    pub key: Vec<String>,
    /// Target fields no source has, each with the reason.
    #[serde(default)]
    pub drop: BTreeMap<String, String>,
}

/// A read file: its name for messages, and its content.
pub type File = (String, Vec<u8>);

/// The files of one source, in the order of the request.
pub struct SourceFiles {
    /// The record files.
    pub records: Vec<File>,
    /// The crosswalk, when the source states one.
    pub crosswalk: Option<File>,
}

/// Counts and coverage of one source.
#[derive(Debug, Serialize)]
pub struct SourceSummary {
    /// Its name.
    pub name: String,
    /// Records read.
    pub records: usize,
    /// Records with a target record.
    pub matched: usize,
    /// Records without one.
    pub lost: usize,
    /// Records without a crosswalk line.
    pub unmapped: usize,
    /// Fields that map to a target field, key fields included.
    pub mapped_fields: Vec<String>,
    /// Fields the request drops, each with its reason.
    pub dropped_fields: BTreeMap<String, String>,
    /// Fields outside the mapping.
    pub unmapped_fields: Vec<String>,
}

/// Counts, digests and coverage of a stage.
#[derive(Debug, Serialize)]
pub struct DataSummary {
    /// Each source.
    pub sources: Vec<SourceSummary>,
    /// Records read from the target.
    pub target_records: usize,
    /// Target fields the request leaves out, each with its reason.
    pub target_dropped: BTreeMap<String, String>,
    /// Target records that no source record maps to.
    pub added: usize,
    /// Matched pairs with a changed field.
    pub changed_records: usize,
    /// A digest of the source records as mapped.
    pub mapped_digest: String,
    /// A digest of the compared part of the target records.
    pub target_digest: String,
}

type Record = BTreeMap<String, String>;

/// A source record with the target key it maps to.
struct Mapped<'a> {
    source: &'a str,
    raw: String,
    projected: Record,
}

fn text(canonical: &str) -> String {
    serde_json::from_str::<String>(canonical).unwrap_or_else(|_| canonical.to_owned())
}

fn key_of(record: &Record, key: &[String]) -> Result<String, String> {
    let values = key
        .iter()
        .map(|field| match record.get(field).map(String::as_str) {
            Some(value) if value != "null" => Ok(value),
            _ => Err(format!(
                "the record has no value for the key field `{field}`"
            )),
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(match values.as_slice() {
        [one] => text(one),
        several => format!("[{}]", several.join(",")),
    })
}

/// Every record of `files` with its key.
fn read(files: &[File], key: &[String]) -> Result<Vec<(String, Record)>, CoreError> {
    let mut out = Vec::new();
    for (name, bytes) in files {
        for (line, content) in value::records(name, bytes)? {
            let record = value::object(content)
                .and_then(|record| Ok((key_of(&record, key)?, record)))
                .map_err(|error| refused(format!("{name}:{line}: {error}")))?;
            out.push(record);
        }
    }
    Ok(out)
}

fn crosswalk((name, bytes): &File) -> Result<BTreeMap<String, String>, CoreError> {
    let mut out = BTreeMap::new();
    for (line, content) in value::records(name, bytes)? {
        let at = |error: &str| refused(format!("{name}:{line}: {error}"));
        let entry = value::object(content).map_err(|error| at(&error))?;
        let (Some(from), Some(to), 2) = (entry.get("from"), entry.get("to"), entry.len()) else {
            return Err(at("a crosswalk line is `{\"from\": key, \"to\": key}`"));
        };
        // The spelling of [`key_of`]: the array of a composite key, else the value.
        let from = text(from);
        if out.insert(from.clone(), text(to)).is_some() {
            return Err(at(&format!("the key `{from}` is given twice")));
        }
    }
    Ok(out)
}

fn check(request: &DataRequest) -> Result<(), CoreError> {
    if request.sources.is_empty() || request.target.files.is_empty() {
        return Err(invalid(
            "`data` needs at least one source and a target file",
        ));
    }
    if request.target.key.is_empty() {
        return Err(invalid("the target states no key field"));
    }
    if request
        .target
        .drop
        .values()
        .any(|reason| reason.trim().is_empty())
    {
        return Err(invalid("the target drops a field without a reason"));
    }
    let mut names = BTreeSet::new();
    for source in &request.sources {
        let name = &source.name;
        if !names.insert(name) {
            return Err(invalid(format!("two sources are named `{name}`")));
        }
        if source.key.is_empty() || source.files.is_empty() {
            return Err(invalid(format!("source `{name}` needs a key and a file")));
        }
        if source.drop.values().any(|reason| reason.trim().is_empty()) {
            return Err(invalid(format!(
                "source `{name}` drops a field without a reason"
            )));
        }
        if source.crosswalk.is_none() {
            check_key_order(source, &request.target.key)?;
        }
        let mut targets = BTreeSet::new();
        for (from, to) in source.fields.iter().flatten() {
            if request.target.drop.contains_key(to) {
                return Err(invalid(dropped_but_mapped(to, name)));
            }
            if source.drop.contains_key(from) || !targets.insert(to) {
                return Err(invalid(format!(
                    "source `{name}` maps `{from}` and also drops it, or maps two fields to `{to}`"
                )));
            }
        }
    }
    Ok(())
}

/// Without a crosswalk the keys are matched by position, so a key field that
/// is mapped, or named, at another position of the target key would be compared
/// with another column.
#[implements("FR-301-AC-12")]
fn check_key_order(source: &SourceSpec, target_key: &[String]) -> Result<(), CoreError> {
    for (at, field) in source.key.iter().enumerate() {
        let to = source
            .fields
            .as_ref()
            .and_then(|fields| fields.get(field))
            .unwrap_or(field);
        if target_key
            .iter()
            .position(|key| key == to)
            .is_some_and(|other| other != at)
        {
            return Err(invalid(format!(
                "source `{}`: key field `{field}` goes to `{to}`, at another position of the target key; list both keys in the same order",
                source.name
            )));
        }
    }
    Ok(())
}

fn dropped_but_mapped(field: &str, source: &str) -> String {
    format!("the target drops `{field}`, which source `{source}` maps to it; drop it in the source")
}

/// The order-independent digest of keyed records.
fn dataset_digest(mut lines: Vec<String>) -> String {
    lines.sort_unstable();
    digest(lines.join("\n").as_bytes())
}

/// The mapped source records by target key.
type MappedRecords<'a> = BTreeMap<String, Vec<Mapped<'a>>>;

/// What the sources give together.
#[derive(Default)]
struct Merged<'a> {
    records: MappedRecords<'a>,
    produced: BTreeSet<String>,
    /// The target key fields each source maps a value to, by source name.
    compared: BTreeMap<&'a str, BTreeSet<String>>,
    differences: Vec<Difference>,
}

/// Whether the record key, matched without a crosswalk, carries the source field
/// `field` that goes to `to`. The key is made of the key values, so it carries a
/// key field mapped to the target key field at its position, and one that is not
/// mapped elsewhere.
fn key_carries(
    spec: &SourceSpec,
    target_key: &[String],
    field: &String,
    to: Option<&String>,
) -> bool {
    let position = spec.key.iter().position(|key| key == field);
    position.is_some_and(|at| {
        to.is_none_or(|to| {
            target_key.get(at) == Some(to) || (spec.fields.is_none() && !target_key.contains(to))
        })
    })
}

/// Map the records of one source into the shape of the target, and name what
/// the mapping does not cover.
#[implements("FR-301-AC-3", "FR-301-AC-4")]
fn map_source<'a>(
    stage: &str,
    spec: &'a SourceSpec,
    target: &TargetSpec,
    files: &SourceFiles,
    merged: &mut Merged<'a>,
) -> Result<SourceSummary, CoreError> {
    let Merged {
        records: mapped,
        produced,
        compared,
        differences,
    } = merged;
    let records = read(&files.records, &spec.key)?;
    let crosswalk = files.crosswalk.as_ref().map(crosswalk).transpose()?;
    produced.extend(spec.fields.iter().flatten().map(|(_, to)| to.clone()));
    if records.is_empty() {
        return Err(refused(format!("source `{}` has no record", spec.name)));
    }
    let crosswalked = crosswalk.is_some();
    let carried = |field: &String, to: Option<&String>| {
        !crosswalked && key_carries(spec, &target.key, field, to)
    };
    let compared = compared.entry(&spec.name).or_default();
    compared.extend(
        spec.fields
            .iter()
            .flatten()
            .filter(|(from, to)| target.key.contains(to) && !carried(from, Some(to)))
            .map(|(_, to)| to.clone()),
    );
    let mut mapped_fields = BTreeSet::new();
    let mut unmapped_fields: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut unmapped_records: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut summary = SourceSummary {
        name: spec.name.clone(),
        records: records.len(),
        matched: 0,
        lost: 0,
        unmapped: 0,
        mapped_fields: Vec::new(),
        dropped_fields: spec.drop.clone(),
        unmapped_fields: Vec::new(),
    };
    for (key, record) in records {
        let mut projected = Record::new();
        for (field, value) in &record {
            if spec.drop.contains_key(field) {
                continue;
            }
            let to = match &spec.fields {
                Some(fields) => fields.get(field),
                None => Some(field),
            };
            if carried(field, to) {
                mapped_fields.insert(field.clone());
            } else if let Some(to) = to {
                if target.drop.contains_key(to) {
                    return Err(invalid(dropped_but_mapped(to, &spec.name)));
                }
                mapped_fields.insert(field.clone());
                produced.insert(to.clone());
                if target.key.contains(to) {
                    compared.insert(to.clone());
                }
                // A null and an absent field are the same: a merged table has
                // the columns of every source.
                if value != "null" {
                    projected.insert(to.clone(), value.clone());
                }
            } else {
                unmapped_fields
                    .entry(field.clone())
                    .or_default()
                    .push(format!("{}={value}", value::quoted(&key)));
            }
        }
        let raw = value::encode(&record);
        let target_key = match &crosswalk {
            Some(crosswalk) => crosswalk.get(&key),
            None => Some(&key),
        };
        if let Some(target_key) = target_key {
            mapped.entry(target_key.clone()).or_default().push(Mapped {
                source: &spec.name,
                raw,
                projected,
            });
        } else {
            summary.unmapped += 1;
            unmapped_records.entry(key).or_default().push(raw);
        }
    }
    name_unmapped(
        stage,
        &spec.name,
        unmapped_records,
        &unmapped_fields,
        differences,
    );
    summary.mapped_fields = mapped_fields.into_iter().collect();
    summary.unmapped_fields = unmapped_fields.into_keys().collect();
    Ok(summary)
}

/// The count and content of `values`, so that another value or one more record
/// is another difference.
fn counted(values: &[String]) -> String {
    let mut sorted: Vec<&str> = values.iter().map(String::as_str).collect();
    sorted.sort_unstable();
    format!("{} records {}", values.len(), sorted.join(" "))
}

/// Name the records of a source without a crosswalk line, the keys that repeat
/// among them, and its fields outside the mapping.
#[implements("FR-301-AC-4")]
fn name_unmapped(
    stage: &str,
    source: &str,
    records: BTreeMap<String, Vec<String>>,
    fields: &BTreeMap<String, Vec<String>>,
    differences: &mut Vec<Difference>,
) {
    for (key, content) in records {
        let old = counted(&content);
        let found = |kind| {
            Found {
                source: Some(source),
                key: Some(&key),
                old: Some(&old),
                ..Found::of(kind)
            }
            .difference(stage)
        };
        differences.push(found(Kind::Unmapped));
        if content.len() > 1 {
            differences.push(found(Kind::Duplicate));
        }
    }
    for (field, values) in fields {
        differences.push(
            Found {
                source: Some(source),
                field: Some(field),
                old: Some(&counted(values)),
                ..Found::of(Kind::Unmapped)
            }
            .difference(stage),
        );
    }
}

/// The compared part of the target records by key.
struct Target {
    records: usize,
    by_key: BTreeMap<String, Vec<Record>>,
}

/// Read the target and name its fields that no source maps to.
#[implements("FR-301-AC-4")]
fn read_target(
    stage: &str,
    spec: &TargetSpec,
    files: &[File],
    produced: &BTreeSet<String>,
    differences: &mut Vec<Difference>,
) -> Result<Target, CoreError> {
    let mut by_key: BTreeMap<String, Vec<Record>> = BTreeMap::new();
    let mut unmapped: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let records = read(files, &spec.key)?;
    if records.is_empty() {
        return Err(refused("the target has no record"));
    }
    let count = records.len();
    for (key, mut record) in records {
        // A key field stays only when a source maps a value to it that the
        // record key does not carry.
        record.retain(|field, _| {
            !spec.drop.contains_key(field)
                && (!spec.key.contains(field) || produced.contains(field))
        });
        for (field, value) in &record {
            if !produced.contains(field) {
                unmapped
                    .entry(field.clone())
                    .or_default()
                    .push(format!("{}={value}", value::quoted(&key)));
            }
        }
        by_key.entry(key).or_default().push(record);
    }
    for (field, values) in &unmapped {
        differences.push(
            Found {
                field: Some(field),
                new: Some(&counted(values)),
                ..Found::of(Kind::Unmapped)
            }
            .difference(stage),
        );
    }
    for records in by_key.values_mut() {
        for record in records {
            record.retain(|field, value| !unmapped.contains_key(field) && value != "null");
        }
    }
    Ok(Target {
        records: count,
        by_key,
    })
}

/// One record in a digest: its key and its compared fields.
fn line(key: &str, record: &Record) -> String {
    format!("{}{}", value::quoted(key), value::encode(record))
}

/// Name a target key that more than one source record maps to.
fn duplicate_sources(stage: &str, key: &str, records: &[Mapped<'_>]) -> Option<Difference> {
    if records.len() < 2 {
        return None;
    }
    let mut from: Vec<&str> = records.iter().map(|record| record.source).collect();
    from.sort_unstable();
    let mut content: Vec<&str> = records.iter().map(|record| record.raw.as_str()).collect();
    content.sort_unstable();
    let old = format!("{} {}", from.join(", "), content.join(" "));
    Some(
        Found {
            key: Some(key),
            old: Some(&old),
            ..Found::of(Kind::Duplicate)
        }
        .difference(stage),
    )
}

/// Name each field of one matched pair whose value differs.
fn changed_fields(
    stage: &str,
    key: &str,
    record: &Mapped<'_>,
    other: &Record,
    target_key: &[String],
    compared: Option<&BTreeSet<String>>,
) -> Vec<Difference> {
    let fields: BTreeSet<&String> = record.projected.keys().chain(other.keys()).collect();
    fields
        .into_iter()
        .filter(|field| {
            !target_key.contains(*field) || compared.is_some_and(|keys| keys.contains(*field))
        })
        .filter_map(|field| {
            let (old, new) = (record.projected.get(field), other.get(field));
            (old != new).then(|| {
                Found {
                    source: Some(record.source),
                    key: Some(key),
                    field: Some(field),
                    old: old.map(String::as_str),
                    new: new.map(String::as_str),
                    ..Found::of(Kind::Changed)
                }
                .difference(stage)
            })
        })
        .collect()
}

/// Name each target record without a source record and each repeated target
/// key, and return the number of added records.
fn target_only(
    stage: &str,
    target: &Target,
    mapped: &MappedRecords<'_>,
    differences: &mut Vec<Difference>,
) -> usize {
    let mut added = 0;
    for (key, records) in &target.by_key {
        let mut content: Vec<String> = records.iter().map(value::encode).collect();
        content.sort_unstable();
        let content = content.join(" ");
        if records.len() > 1 {
            let new = format!("{} target records {content}", records.len());
            differences.push(
                Found {
                    key: Some(key),
                    new: Some(&new),
                    ..Found::of(Kind::Duplicate)
                }
                .difference(stage),
            );
        }
        if !mapped.contains_key(key) {
            added += records.len();
            differences.push(
                Found {
                    key: Some(key),
                    new: Some(&content),
                    ..Found::of(Kind::Added)
                }
                .difference(stage),
            );
        }
    }
    added
}

/// Compare the records of each source with those of the target.
///
/// # Errors
///
/// Refuses a request without a source or key, a record file or crosswalk that
/// cannot be read in full, and a crosswalk that gives a key twice.
#[implements("FR-301-AC-1", "FR-301-AC-3", "FR-301-AC-5")]
pub fn compare(
    stage: &str,
    request: &DataRequest,
    sources: &[SourceFiles],
    target: &[File],
) -> Result<(Vec<Difference>, DataSummary), CoreError> {
    check(request)?;
    let mut merged = Merged::default();
    let mut summaries = Vec::new();
    for (spec, files) in request.sources.iter().zip(sources) {
        summaries.push(map_source(
            stage,
            spec,
            &request.target,
            files,
            &mut merged,
        )?);
    }
    let Merged {
        records: mapped,
        produced,
        compared,
        mut differences,
    } = merged;
    let target = read_target(stage, &request.target, target, &produced, &mut differences)?;

    let mut mapped_lines = Vec::new();
    let mut changed_records = 0;
    for (key, records) in &mapped {
        differences.extend(duplicate_sources(stage, key, records));
        for record in records {
            mapped_lines.push(line(key, &record.projected));
            let found = target.by_key.get(key);
            if let Some(summary) = summaries
                .iter_mut()
                .find(|summary| summary.name == record.source)
            {
                if found.is_some() {
                    summary.matched += 1;
                } else {
                    summary.lost += 1;
                }
            }
            let Some(found) = found else {
                differences.push(
                    Found {
                        source: Some(record.source),
                        key: Some(key),
                        old: Some(&record.raw),
                        ..Found::of(Kind::Lost)
                    }
                    .difference(stage),
                );
                continue;
            };
            let changed: Vec<Difference> = found
                .iter()
                .flat_map(|other| {
                    let keys = compared.get(record.source);
                    changed_fields(stage, key, record, other, &request.target.key, keys)
                })
                .collect();
            changed_records += usize::from(!changed.is_empty());
            differences.extend(changed);
        }
    }

    let added = target_only(stage, &target, &mapped, &mut differences);
    let mut target_lines = Vec::new();
    for (key, records) in &target.by_key {
        // A target key field is in the digest if a source of the key compares it.
        let keys: BTreeSet<&String> = mapped
            .get(key)
            .into_iter()
            .flatten()
            .filter_map(|record| compared.get(record.source))
            .flatten()
            .collect();
        for record in records {
            let mut record = record.clone();
            record.retain(|field, _| !request.target.key.contains(field) || keys.contains(field));
            target_lines.push(line(key, &record));
        }
    }
    let summary = DataSummary {
        sources: summaries,
        target_records: target.records,
        target_dropped: request.target.drop.clone(),
        added,
        changed_records,
        mapped_digest: dataset_digest(mapped_lines),
        target_digest: dataset_digest(target_lines),
    };
    Ok((differences, summary))
}
