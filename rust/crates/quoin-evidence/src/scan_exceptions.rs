// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The findings of a static analysis that a person accepts (FR-310).

use std::collections::BTreeMap;

use ix_trace_rs::implements;
use serde::Deserialize;

use crate::error::EvidenceError;
use crate::ids::SuiteId;
use crate::parse_timestamp;
use crate::source::EvidenceSource;
use crate::types::{Acceptance, Finding, SourceObject, is_source_path};

/// The exception file, relative to the store.
pub const SCAN_EXCEPTIONS_FILE: &str = "scan-exceptions.yaml";

/// What [`Finding::closed`] holds for a finding that a person accepted.
pub const EXCEPTED: &str = "excepted";

const PROTOCOL: &str = "quoin.scan-exceptions/v1";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    protocol: String,
    exceptions: Vec<ScanException>,
}

/// One accepted finding: who accepts it, why, and in which version of which file.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScanException {
    /// The suite of the scan.
    pub suite: String,
    /// The rule of the finding.
    pub rule: String,
    /// The file of the finding, relative to the repository.
    pub path: String,
    /// Its line.
    pub line: u64,
    /// The Git object id of the file when the finding was accepted.
    pub object: String,
    /// Who accepts it.
    pub name: String,
    /// Why.
    pub reason: String,
    /// When, `YYYY-MM-DD`.
    pub date: String,
}

/// The exceptions that the store holds for `suite`. A store without the file has none.
///
/// # Errors
///
/// [`EvidenceError::InvalidRecord`] when the file is no exception file, or any entry
/// lacks a name, a reason or a valid date, and a store error when it cannot be read.
#[implements("FR-310-AC-4")]
pub fn scan_exceptions<S: EvidenceSource + ?Sized>(
    source: &S,
    suite: &SuiteId,
) -> Result<Vec<ScanException>, EvidenceError> {
    let Some(text) = source.read(SCAN_EXCEPTIONS_FILE)? else {
        return Ok(Vec::new());
    };
    let refused = |detail: String| EvidenceError::InvalidRecord {
        label: "spec/evidence/scan-exceptions.yaml",
        detail,
    };
    let value =
        quoin_yaml::from_str_without_aliases(&text).map_err(|error| refused(error.to_string()))?;
    let document: Document =
        serde_json::from_value(value).map_err(|error| refused(error.to_string()))?;
    if document.protocol != PROTOCOL {
        let found = document.protocol;
        return Err(refused(format!("protocol: {found:?} is not {PROTOCOL}")));
    }
    for (index, entry) in document.exceptions.iter().enumerate() {
        for (field, text) in [
            ("suite", &entry.suite),
            ("rule", &entry.rule),
            ("name", &entry.name),
            ("reason", &entry.reason),
        ] {
            if text.trim().is_empty() || text.chars().any(char::is_control) {
                return Err(refused(format!(
                    "exceptions[{index}].{field}: must be one line of text"
                )));
            }
        }
        if !is_source_path(&entry.path) {
            return Err(refused(format!(
                "exceptions[{index}].path: {:?} is not a file in the repository",
                entry.path
            )));
        }
        let midnight = format!("{}T00:00:00Z", entry.date);
        if entry.date.len() != 10 || parse_timestamp(&midnight).is_none() {
            return Err(refused(format!(
                "exceptions[{index}].date: {:?} is not a date YYYY-MM-DD",
                entry.date
            )));
        }
    }
    let mut exceptions = document.exceptions;
    exceptions.retain(|entry| entry.suite == suite.as_str());
    Ok(exceptions)
}

/// Close each finding that an exception accepts, in the version of the file that it
/// names, and say why any other exception closes none. `objects` are the files as the
/// scan read them.
#[implements("FR-310-AC-3", "FR-310-AC-5")]
pub fn accept(
    findings: &mut [Finding],
    exceptions: &[ScanException],
    objects: &BTreeMap<String, SourceObject>,
) -> Vec<String> {
    let mut notes = Vec::new();
    for entry in exceptions {
        let mut accepted = false;
        let object = objects.get(&entry.path);
        let is_same_file = object.is_some_and(|object| object.id == entry.object);
        for finding in findings.iter_mut().filter(|finding| {
            is_same_file
                && finding.closed.is_none()
                && finding.rule_id == entry.rule
                && finding.path.as_deref() == Some(&entry.path)
                && finding.line == Some(entry.line)
        }) {
            finding.closed = Some(EXCEPTED.to_owned());
            finding.accepted = Some(Acceptance {
                name: entry.name.clone(),
                reason: entry.reason.clone(),
                date: entry.date.clone(),
            });
            accepted = true;
        }
        if !accepted {
            let why = match object {
                None => "the version of the file that the scan read is not known",
                Some(_) if !is_same_file => "the file is not the version that it names",
                Some(_) => "the scan has no such open finding",
            };
            notes.push(format!(
                "exception of {} for {} at {}:{} not applied: {why}",
                entry.name, entry.rule, entry.path, entry.line
            ));
        }
    }
    notes
}
