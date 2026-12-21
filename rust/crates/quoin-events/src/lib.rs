// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
#![forbid(unsafe_code)]
#![warn(missing_docs)]
//! Record change events between two revisions (FR-247), in the envelope the
//! workflow engine contract publishes (FR-248).
//!
//! A workflow engine learns from these events that a record was created,
//! changed or removed, and routes on the record's type and changed fields.
//! The events are facts read from git: nothing here decides which change
//! needs a person, and nothing approves, signs or closes a record.
//!
//! A file is a record when its frontmatter holds a string `id` and a string
//! `type`. Content is read from the two commits, never from the work tree.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::Path;

use ix_trace_rs::implements;
use serde::Serialize;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

/// The envelope schema and its major version (FR-248).
pub const SCHEMA: &str = "quoin.record-events/v1";

/// What one `quoin events` run reads.
#[derive(Debug, Clone, Copy)]
pub struct Request<'a> {
    /// The checkout.
    pub repo: &'a Path,
    /// The base revision, any form git resolves.
    pub base: &'a str,
    /// The head revision, any form git resolves.
    pub head: &'a str,
    /// The directory inside the checkout that holds the records.
    pub scope: &'a str,
    /// The repository identity written into the envelope, as `owner/name`.
    pub repository: Option<&'a str>,
}

/// The record events between two revisions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Envelope {
    /// Always [`SCHEMA`].
    pub schema: &'static str,
    /// The repository as `owner/name`, when one was given.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
    /// Full commit id of the base revision.
    pub base: String,
    /// Full commit id of the head revision.
    pub head: String,
    /// One event per record created, changed or removed, in path order.
    pub events: Vec<RecordEvent>,
}

/// What happened to one record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// Present only at head.
    Created,
    /// Present at both revisions with different frontmatter.
    Changed,
    /// Present only at base.
    Removed,
}

impl Kind {
    /// The wire spelling.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Created => "created",
            Self::Changed => "changed",
            Self::Removed => "removed",
        }
    }
}

/// One record change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RecordEvent {
    /// SHA-256 of the head commit, the path and the kind.
    pub id: String,
    /// What happened.
    pub kind: Kind,
    /// The record, at head, or at base when it was removed.
    pub record: RecordRef,
    /// The changed top-level frontmatter fields; empty unless `changed`.
    pub changes: Vec<FieldChange>,
}

/// Which record an event is about.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RecordRef {
    /// The frontmatter `id`.
    pub id: String,
    /// The frontmatter `type`.
    #[serde(rename = "type")]
    pub record_type: String,
    /// The frontmatter `title`, or empty.
    pub title: String,
    /// The path from the repository root.
    pub path: String,
}

/// One top-level frontmatter field whose value differs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FieldChange {
    /// The frontmatter key.
    pub field: String,
    /// The value at base, rendered by [`render`].
    pub before: String,
    /// The value at head, rendered by [`render`].
    pub after: String,
    /// Whether the key exists at base.
    pub before_present: bool,
    /// Whether the key exists at head.
    pub after_present: bool,
}

/// Why a run produced no envelope.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum EventsError {
    /// A revision does not resolve to a commit.
    #[error("revision {0} does not resolve to a commit")]
    UnknownRevision(String),
    /// The scope is absolute or climbs out of the checkout.
    #[error("scope {0} must be a relative path inside the checkout")]
    BadScope(String),
    /// Git could not list the changed files.
    #[error("git could not list the files changed between {base} and {head}")]
    Diff {
        /// The resolved base commit.
        base: String,
        /// The resolved head commit.
        head: String,
    },
}

impl EventsError {
    /// The stable diagnostic code.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::UnknownRevision(_) => "events.unknown_revision",
            Self::BadScope(_) => "events.bad_scope",
            Self::Diff { .. } => "events.git_diff_failed",
        }
    }
}

/// Compare the records of two revisions.
///
/// # Errors
///
/// [`EventsError::UnknownRevision`] when either revision does not resolve,
/// [`EventsError::BadScope`] for an absolute or escaping scope, and
/// [`EventsError::Diff`] when git cannot list the changed files.
#[implements("FR-247")]
pub fn compute(request: &Request<'_>) -> Result<Envelope, EventsError> {
    let scope = checked_scope(request.scope)?;
    let base = resolve(request.repo, request.base)?;
    let head = resolve(request.repo, request.head)?;
    let mut events = Vec::new();
    for path in changed_markdown(request.repo, &base, &head, &scope)? {
        let before = record_at(request.repo, &base, &path);
        let after = record_at(request.repo, &head, &path);
        if let Some(event) = event_for(&head, &path, before.as_ref(), after.as_ref()) {
            events.push(event);
        }
    }
    Ok(Envelope {
        schema: SCHEMA,
        repository: request.repository.map(str::to_owned),
        base,
        head,
        events,
    })
}

fn checked_scope(scope: &str) -> Result<String, EventsError> {
    let path = Path::new(scope);
    let escapes = path.components().any(|component| {
        !matches!(
            component,
            std::path::Component::Normal(_) | std::path::Component::CurDir
        )
    });
    if scope.is_empty() || escapes {
        return Err(EventsError::BadScope(scope.to_owned()));
    }
    Ok(scope.to_owned())
}

fn resolve(repo: &Path, revision: &str) -> Result<String, EventsError> {
    let unknown = || EventsError::UnknownRevision(revision.to_owned());
    if revision.starts_with('-') {
        return Err(unknown());
    }
    let spec = format!("{revision}^{{commit}}");
    let output = quoin_store::trusted_git::read(repo, &["rev-parse", "--verify", "--quiet", &spec])
        .ok_or_else(unknown)?;
    let id = String::from_utf8(output).map_err(|_| unknown())?;
    let id = id.trim();
    if id.len() == 40 && id.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Ok(id.to_ascii_lowercase())
    } else {
        Err(unknown())
    }
}

fn changed_markdown(
    repo: &Path,
    base: &str,
    head: &str,
    scope: &str,
) -> Result<Vec<String>, EventsError> {
    let output = quoin_store::trusted_git::read(
        repo,
        &[
            "diff",
            "--no-renames",
            "--name-only",
            "-z",
            base,
            head,
            "--",
            scope,
        ],
    )
    .ok_or_else(|| EventsError::Diff {
        base: base.to_owned(),
        head: head.to_owned(),
    })?;
    let paths = output
        .split(|byte| *byte == 0)
        .filter(|entry| !entry.is_empty())
        .filter_map(|entry| std::str::from_utf8(entry).ok())
        .filter(|path| {
            Path::new(path)
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("md"))
        })
        .map(str::to_owned)
        .collect::<BTreeSet<_>>();
    Ok(paths.into_iter().collect())
}

/// The frontmatter of `path` at `commit`, when the file there is a record.
fn record_at(repo: &Path, commit: &str, path: &str) -> Option<Map<String, Value>> {
    let bytes = quoin_store::trusted_git::read(repo, &["show", &format!("{commit}:{path}")])?;
    let text = String::from_utf8(bytes).ok()?;
    record_frontmatter(&text)
}

/// The frontmatter object of `text` when it carries a string `id` and `type`.
#[must_use]
#[implements("FR-247")]
pub fn record_frontmatter(text: &str) -> Option<Map<String, Value>> {
    let yaml = frontmatter_block(text)?;
    let Value::Object(map) = quoin_yaml::from_str_without_aliases(&yaml).ok()? else {
        return None;
    };
    let is_text = |key: &str| map.get(key).is_some_and(Value::is_string);
    (is_text("id") && is_text("type")).then_some(map)
}

fn frontmatter_block(text: &str) -> Option<String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines = text.lines();
    if lines.next()?.trim_end() != "---" {
        return None;
    }
    let mut yaml = Vec::new();
    for line in lines {
        if line.trim_end() == "---" {
            return Some(yaml.join("\n"));
        }
        yaml.push(line);
    }
    None
}

/// The event for one path, or none when neither side is a record or the
/// frontmatter is unchanged.
#[must_use]
#[implements("FR-247")]
pub fn event_for(
    head: &str,
    path: &str,
    before: Option<&Map<String, Value>>,
    after: Option<&Map<String, Value>>,
) -> Option<RecordEvent> {
    let (kind, shown, changes) = match (before, after) {
        (None, None) => return None,
        (None, Some(after)) => (Kind::Created, after, Vec::new()),
        (Some(before), None) => (Kind::Removed, before, Vec::new()),
        (Some(before), Some(after)) => {
            let changes = field_changes(before, after);
            if changes.is_empty() {
                return None;
            }
            (Kind::Changed, after, changes)
        }
    };
    let text = |key: &str| {
        shown
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    Some(RecordEvent {
        id: event_id(head, path, kind),
        kind,
        record: RecordRef {
            id: text("id"),
            record_type: text("type"),
            title: text("title"),
            path: path.to_owned(),
        },
        changes,
    })
}

fn field_changes(before: &Map<String, Value>, after: &Map<String, Value>) -> Vec<FieldChange> {
    let keys = before.keys().chain(after.keys()).collect::<BTreeSet<_>>();
    keys.into_iter()
        .filter_map(|key| {
            let old = before.get(key);
            let new = after.get(key);
            (old != new).then(|| FieldChange {
                field: key.clone(),
                before: old.map_or_else(String::new, render),
                after: new.map_or_else(String::new, render),
                before_present: old.is_some(),
                after_present: new.is_some(),
            })
        })
        .collect()
}

/// A frontmatter value as event text: a string as itself, null as empty, any
/// other scalar in its JSON spelling, a list or map as canonical JSON.
#[must_use]
#[implements("FR-247")]
pub fn render(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null => String::new(),
        Value::Bool(_) | Value::Number(_) => value.to_string(),
        Value::Array(_) | Value::Object(_) => sorted_json(value),
    }
}

/// Compact JSON with object keys sorted at every depth, whatever map order
/// `serde_json` was built with.
fn sorted_json(value: &Value) -> String {
    match value {
        Value::Array(items) => {
            let inner = items.iter().map(sorted_json).collect::<Vec<_>>();
            format!("[{}]", inner.join(","))
        }
        Value::Object(map) => {
            let mut keys = map.keys().collect::<Vec<_>>();
            keys.sort();
            let inner = keys
                .into_iter()
                .filter_map(|key| {
                    let child = map.get(key)?;
                    Some(format!(
                        "{}:{}",
                        Value::String(key.clone()),
                        sorted_json(child)
                    ))
                })
                .collect::<Vec<_>>();
            format!("{{{}}}", inner.join(","))
        }
        other => other.to_string(),
    }
}

/// SHA-256 of the head commit, the path and the kind, in lowercase hex.
#[must_use]
#[implements("FR-247")]
pub fn event_id(head: &str, path: &str, kind: Kind) -> String {
    let mut hasher = Sha256::new();
    hasher.update(head.as_bytes());
    hasher.update(b"\n");
    hasher.update(path.as_bytes());
    hasher.update(b"\n");
    hasher.update(kind.as_str().as_bytes());
    hasher
        .finalize()
        .iter()
        .fold(String::with_capacity(64), |mut hex, byte| {
            let _ = write!(hex, "{byte:02x}");
            hex
        })
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]
mod tests {
    use ix_trace_rs::trace;
    use serde_json::json;

    use super::{record_frontmatter, render};

    #[test]
    #[trace("FR-247-AC-2")]
    fn values_render_as_text_with_lists_and_maps_as_sorted_json() {
        assert_eq!(render(&json!("open")), "open");
        assert_eq!(render(&json!(null)), "");
        assert_eq!(render(&json!(3)), "3");
        assert_eq!(render(&json!(true)), "true");
        assert_eq!(render(&json!(["b", "a"])), r#"["b","a"]"#);
        assert_eq!(
            render(&json!({"z": 1, "a": {"y": [2], "b": null}})),
            r#"{"a":{"b":null,"y":[2]},"z":1}"#
        );
    }

    #[test]
    #[trace("FR-247-AC-3")]
    fn only_frontmatter_with_a_string_id_and_type_is_a_record() {
        assert!(record_frontmatter("---\nid: A-1\ntype: Anomaly\n---\nbody\n").is_some());
        assert!(record_frontmatter("---\nid: A-1\n---\nbody\n").is_none());
        assert!(record_frontmatter("---\nid: 7\ntype: Anomaly\n---\n").is_none());
        assert!(record_frontmatter("# no frontmatter\n").is_none());
        assert!(record_frontmatter("---\nid: A-1\ntype: Anomaly\n").is_none());
    }
}
