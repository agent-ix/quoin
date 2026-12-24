// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The one difference, recorded explanation and verdict of a migration stage
//! (FR-301), shared by data reconciliation, behaviour replay (FR-302) and
//! trace carry-over (FR-303). Nothing here reads a file or starts a program.

pub mod data;
pub mod mask;
pub mod matrix;
pub mod replay;
mod report;
pub mod value;

pub use report::{Input, Ran, Report, Summary};

use ix_trace_rs::implements;
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use crate::error::{CoreError, CoreErrorCode};

/// The characters of a value that a report shows. The id of a difference is a
/// digest of the whole value.
const PREVIEW: usize = 200;

/// What kind of difference was found.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// On the old side only.
    Lost,
    /// On the new side only.
    Added,
    /// On both sides with another value.
    Changed,
    /// Outside the mapping.
    Unmapped,
    /// One key for more than one record.
    Duplicate,
}

impl Kind {
    /// The wire spelling.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Lost => "lost",
            Self::Added => "added",
            Self::Changed => "changed",
            Self::Unmapped => "unmapped",
            Self::Duplicate => "duplicate",
        }
    }
}

/// Why a difference is accepted, and who recorded that.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Recorded {
    /// The reason.
    pub reason: String,
    /// The person or role that recorded it.
    pub recorded_by: String,
}

/// One named difference.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Difference {
    /// A digest of the stage, the kind, the subject and both whole values.
    pub id: String,
    /// The kind.
    pub kind: Kind,
    /// The source system of the record, or the requirement's side.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// The record key, case id or requirement id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    /// The field, output or trace that differs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    /// The old value, shortened.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub old: Option<String>,
    /// The new value, shortened.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub new: Option<String>,
    /// The recorded explanation that covers it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub explanation: Option<Recorded>,
}

/// What a comparison found, before it has an id.
#[derive(Clone, Copy)]
pub(crate) struct Found<'a> {
    pub(crate) kind: Kind,
    pub(crate) source: Option<&'a str>,
    pub(crate) key: Option<&'a str>,
    pub(crate) field: Option<&'a str>,
    pub(crate) old: Option<&'a str>,
    pub(crate) new: Option<&'a str>,
}

impl Found<'_> {
    pub(crate) fn of(kind: Kind) -> Self {
        Self {
            kind,
            source: None,
            key: None,
            field: None,
            old: None,
            new: None,
        }
    }

    pub(crate) fn difference(self, stage: &str) -> Difference {
        let identity = serde_json::json!([
            stage,
            self.kind.as_str(),
            self.source,
            self.key,
            self.field,
            self.old,
            self.new
        ]);
        let mut id = digest(identity.to_string().as_bytes());
        id.truncate("sha256:".len() + 32);
        Difference {
            id,
            kind: self.kind,
            source: self.source.map(str::to_owned),
            key: self.key.map(str::to_owned),
            field: self.field.map(str::to_owned),
            old: self.old.map(preview),
            new: self.new.map(preview),
            explanation: None,
        }
    }
}

/// The SHA-256 of `bytes` as `sha256:<hex>`.
#[must_use]
pub fn digest(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut out = String::from("sha256:");
    for byte in Sha256::digest(bytes) {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

fn preview(value: &str) -> String {
    match value.char_indices().nth(PREVIEW) {
        Some((end, _)) => format!("{}…", value.get(..end).unwrap_or(value)),
        None => value.to_owned(),
    }
}

/// One line of an explanation file.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Explanation {
    difference: Option<String>,
    kind: Option<Kind>,
    source: Option<String>,
    key: Option<String>,
    field: Option<String>,
    count: Option<usize>,
    covers: Option<String>,
    reason: String,
    recorded_by: String,
}

impl Explanation {
    /// Read the explanations of one JSON Lines file.
    ///
    /// # Errors
    ///
    /// Refuses a line that cannot be read in full, one without a reason or a
    /// recorder, and one that is neither a difference id nor a counted kind.
    pub fn read(name: &str, bytes: &[u8]) -> Result<Vec<Self>, CoreError> {
        value::lines::<Self>(name, bytes)?
            .into_iter()
            .map(|(line, explanation)| {
                let by_id = explanation.difference.is_some()
                    && explanation.kind.is_none()
                    && explanation.count.is_none()
                    && explanation.covers.is_none()
                    && explanation.source.is_none()
                    && explanation.key.is_none()
                    && explanation.field.is_none();
                let by_kind = explanation.difference.is_none()
                    && explanation.kind.is_some()
                    && explanation.count.is_some();
                if explanation.reason.trim().is_empty()
                    || explanation.recorded_by.trim().is_empty()
                    || !(by_id || by_kind)
                {
                    return Err(refused(format!(
                        "{name}:{line}: an explanation has `reason`, `recorded_by` and either \
                         `difference` alone or `kind` and `count`"
                    )));
                }
                Ok(explanation)
            })
            .collect()
    }

    fn matches(&self, difference: &Difference) -> bool {
        let same =
            |wanted: &Option<String>, found: &Option<String>| wanted.is_none() || wanted == found;
        match &self.difference {
            Some(id) => *id == difference.id,
            None => {
                self.kind == Some(difference.kind)
                    && same(&self.source, &difference.source)
                    && same(&self.key, &difference.key)
                    && same(&self.field, &difference.field)
            }
        }
    }

    fn selector(&self) -> String {
        match &self.difference {
            Some(id) => id.clone(),
            None => [
                self.kind.map(Kind::as_str),
                self.source.as_deref(),
                self.key.as_deref(),
                self.field.as_deref(),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" "),
        }
    }
}

/// An explanation that covered nothing.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Unused {
    /// What it selects.
    pub selector: String,
    /// The count it states.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected: Option<usize>,
    /// The differences its selector matches.
    pub found: usize,
    /// The digest of their ids, to state as `covers`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub covers: Option<String>,
    /// Its reason.
    pub reason: String,
}

/// Attach each explanation to the differences it covers.
#[implements("FR-301-AC-2")]
fn explain(differences: &mut [Difference], explanations: &[Explanation]) -> Vec<Unused> {
    let mut unused = Vec::new();
    for explanation in explanations {
        let mut ids: Vec<&str> = differences
            .iter()
            .filter(|difference| explanation.matches(difference))
            .map(|difference| difference.id.as_str())
            .collect();
        ids.sort_unstable();
        let found = ids.len();
        let covered = digest(ids.join("\n").as_bytes());
        // A kind covers the differences it was written for and no other.
        let holds = explanation.difference.is_some()
            || (explanation.count == Some(found) && explanation.covers.as_ref() == Some(&covered));
        if found == 0 || !holds {
            unused.push(Unused {
                selector: explanation.selector(),
                expected: explanation.count,
                found,
                covers: explanation.difference.is_none().then_some(covered),
                reason: explanation.reason.clone(),
            });
            continue;
        }
        for difference in differences.iter_mut() {
            if difference.explanation.is_none() && explanation.matches(difference) {
                difference.explanation = Some(Recorded {
                    reason: explanation.reason.clone(),
                    recorded_by: explanation.recorded_by.clone(),
                });
            }
        }
    }
    unused
}

/// A request the command cannot take.
pub fn invalid(message: impl std::fmt::Display) -> CoreError {
    CoreError::new(CoreErrorCode::BadRequest, message.to_string())
}

/// An input the command cannot read in full.
pub fn refused(message: impl std::fmt::Display) -> CoreError {
    CoreError::new(CoreErrorCode::Refused, message.to_string())
}
