// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! What a person declares that each suite covers (FR-296).

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;
use serde::Deserialize;

use crate::error::EvidenceError;
use crate::ids::SuiteId;
use crate::paths::suites_path;
use crate::source::EvidenceSource;
use crate::types::is_source_path;

/// The footprint file, relative to the store.
pub const FOOTPRINTS_FILE: &str = "footprints.yaml";

const PROTOCOL: &str = "quoin.evidence-footprint/v1";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Footprints {
    protocol: String,
    suites: BTreeMap<String, Vec<String>>,
}

/// The files and folders that the footprint file declares for `suite`. A
/// repository without that file declares none.
///
/// # Errors
///
/// [`EvidenceError::InvalidRecord`] when the file is not a footprint file or an
/// entry of the suite is not one plain path, and [`EvidenceError::StoreIo`] or
/// [`EvidenceError::StoreRead`] when it cannot be read.
#[implements("FR-296-AC-10")]
pub fn declared_paths<S: EvidenceSource + ?Sized>(
    source: &S,
    suite: &SuiteId,
) -> Result<BTreeSet<String>, EvidenceError> {
    let Some(text) = source.read(FOOTPRINTS_FILE)? else {
        return Ok(BTreeSet::new());
    };
    let refused = |detail: String| EvidenceError::InvalidRecord {
        label: "spec/evidence/footprints.yaml",
        detail,
    };
    let value =
        quoin_yaml::from_str_without_aliases(&text).map_err(|error| refused(error.to_string()))?;
    let footprints: Footprints =
        serde_json::from_value(value).map_err(|error| refused(error.to_string()))?;
    if footprints.protocol != PROTOCOL {
        let found = footprints.protocol;
        return Err(refused(format!("protocol: {found:?} is not {PROTOCOL}")));
    }
    let Some(entries) = footprints.suites.get(suite.as_str()) else {
        return Ok(BTreeSet::new());
    };
    if entries.is_empty() {
        return Err(refused(format!("suites.{suite}: names no file")));
    }
    let paths = entries.iter().map(|entry| {
        let path = entry.trim_end_matches('/');
        let is_pattern = path.starts_with('!') || path.contains(['*', '?', '[', ']', '{', '}']);
        let is_foreign = path.contains('\\') || path.chars().nth(1) == Some(':');
        if is_pattern || is_foreign || !is_source_path(path) {
            return Err(refused(format!(
                "suites.{suite}: {entry:?} is not a file or folder in the repository"
            )));
        }
        Ok(path.to_owned())
    });
    paths.collect()
}

/// Whether the suite registry of the store lets `suite` record a run: a table row
/// of `suites.md` has the id as its first cell, or the store has no registry.
///
/// # Errors
///
/// [`EvidenceError::StoreIo`] or [`EvidenceError::StoreRead`] when the registry
/// cannot be read.
#[implements("FR-030-AC-80")]
pub fn is_declared_suite<S: EvidenceSource + ?Sized>(
    source: &S,
    suite: &SuiteId,
) -> Result<bool, EvidenceError> {
    let Some(text) = source.read(&suites_path())? else {
        return Ok(true);
    };
    Ok(text.lines().any(|line| {
        let cell = line
            .trim_start()
            .strip_prefix('|')
            .and_then(|row| row.split('|').next());
        cell.is_some_and(|cell| cell.trim() == suite.as_str())
    }))
}
