// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The conditions that a person justifies leaving uncovered.

use ix_trace_rs::implements;
use serde::Deserialize;

use crate::error::EvidenceError;
use crate::parse_timestamp;

/// The exception file, relative to the store.
pub const EXCEPTIONS_FILE: &str = "mcdc-exceptions.yaml";

const PROTOCOL: &str = "quoin.mcdc-exceptions/v1";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    protocol: String,
    exceptions: Vec<Exception>,
}

/// One justified exception.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Exception {
    /// The file of the decision.
    pub path: String,
    /// The function that holds it.
    pub function: String,
    /// Its first line.
    pub line: u64,
    /// Its first column.
    pub column: u64,
    /// The condition, counted from 1.
    pub condition: usize,
    /// The Git object id of the file when it was justified.
    pub object: String,
    /// Who justifies it.
    pub name: String,
    /// Why.
    pub reason: String,
    /// When, `YYYY-MM-DD`.
    pub date: String,
}

/// Read an exception file.
///
/// # Errors
///
/// [`EvidenceError::InvalidRecord`] when it is not one, or an entry lacks a
/// name, a reason or a valid date.
#[implements("FR-298-AC-4")]
pub fn parse_exceptions(text: &str) -> Result<Vec<Exception>, EvidenceError> {
    let refused = |detail: String| EvidenceError::InvalidRecord {
        label: "spec/evidence/mcdc-exceptions.yaml",
        detail,
    };
    let value =
        quoin_yaml::from_str_without_aliases(text).map_err(|error| refused(error.to_string()))?;
    let document: Document =
        serde_json::from_value(value).map_err(|error| refused(error.to_string()))?;
    if document.protocol != PROTOCOL {
        let found = document.protocol;
        return Err(refused(format!("protocol: {found:?} is not {PROTOCOL}")));
    }
    for (index, entry) in document.exceptions.iter().enumerate() {
        for (field, text) in [("name", &entry.name), ("reason", &entry.reason)] {
            if text.trim().is_empty() || text.chars().any(char::is_control) {
                return Err(refused(format!(
                    "exceptions[{index}].{field}: must be one line of text"
                )));
            }
        }
        let midnight = format!("{}T00:00:00Z", entry.date);
        if entry.date.len() != 10 || parse_timestamp(&midnight).is_none() {
            return Err(refused(format!(
                "exceptions[{index}].date: {:?} is not a date YYYY-MM-DD",
                entry.date
            )));
        }
    }
    Ok(document.exceptions)
}
