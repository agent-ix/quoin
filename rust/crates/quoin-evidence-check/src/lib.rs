// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
#![forbid(unsafe_code)]
#![warn(missing_docs)]
//! The missing, unconfirmed and stale evidence of a submission report, and
//! the tracker issues to open or close for it (FR-265).
//!
//! A workflow engine runs this on a schedule or on a record change event
//! (FR-247, FR-248). It reads the `quoin dossier check --submission --json`
//! report and, optionally, a `quoin impact --json` report (FR-260), turns
//! every gap into an item with a stable key, and compares the items with the
//! tracker issues the engine says are open: an item with no issue gets an
//! `open` action, an open issue whose item is gone gets a `close` action.
//! The engine performs the actions in the tracker (Linear first); this crate
//! makes no network call.
//!
//! Nothing here confirms a client-supplied item or marks evidence complete:
//! an item goes away only when the report stops listing it, which happens
//! when a person supplies or confirms what was missing.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use ix_trace_rs::implements;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

/// The result schema and its major version.
pub const SCHEMA: &str = "quoin.evidence-check/v1";

/// The line an issue body carries so the engine can find the issue again.
pub const KEY_PREFIX: &str = "quoin-evidence-key: ";

/// What kind of gap an item is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Evidence, a document or a decision is missing.
    Missing,
    /// A client-supplied item is not confirmed.
    Unconfirmed,
    /// Evidence predates a change or its review date.
    Stale,
}

/// One open item.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Item {
    /// SHA-256 of the source, document, gap kind, subject and detail; stable
    /// across runs while the gap is the same.
    pub key: String,
    /// The item's kind.
    pub kind: Kind,
    /// The document id, or `impact` for an item from the impact report.
    pub document: String,
    /// The gap kind as the report names it, or the impact evidence state.
    pub gap_kind: String,
    /// The section, clause or record the gap is about.
    pub subject: String,
    /// The report's detail.
    pub detail: String,
    /// A one-line title for the tracker issue.
    pub title: String,
}

/// An issue the tracker holds open for an item.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct OpenIssue {
    /// The item key from the issue's body.
    pub key: String,
    /// The tracker's issue id, such as a Linear identifier.
    pub id: String,
}

/// One thing the engine should do in the tracker.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Action {
    /// `open` or `close`.
    pub action: String,
    /// The item key.
    pub key: String,
    /// The tracker issue id, for `close`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The title, for `open`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The issue body, for `open`, ending with the key line.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
}

/// The check's result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Check {
    /// Always [`SCHEMA`].
    pub schema: &'static str,
    /// The submission name, as the caller states it.
    pub submission: String,
    /// Every open item, in key order.
    pub items: Vec<Item>,
    /// What to do in the tracker, opens in key order then closes in id order.
    pub actions: Vec<Action>,
}

/// Why the check gave no result.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum CheckError {
    /// An input is not the expected JSON.
    #[error("{0}")]
    BadInput(String),
}

impl CheckError {
    /// The stable diagnostic code.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::BadInput(_) => "evidence_check.bad_input",
        }
    }
}

fn key_of(parts: &[&str]) -> String {
    let mut hasher = Sha256::new();
    for part in parts {
        hasher.update(part.as_bytes());
        hasher.update(b"\n");
    }
    hasher
        .finalize()
        .iter()
        .fold(String::with_capacity(64), |mut out, byte| {
            let _ = write!(out, "{byte:02x}");
            out
        })
}

fn kind_of(gap_kind: &str) -> Kind {
    if gap_kind == "client_item_unconfirmed" {
        Kind::Unconfirmed
    } else if gap_kind.contains("stale") {
        Kind::Stale
    } else {
        Kind::Missing
    }
}

fn title_of(kind: Kind, document: &str, subject: &str) -> String {
    let what = match kind {
        Kind::Missing => "Evidence missing",
        Kind::Unconfirmed => "Client item not confirmed",
        Kind::Stale => "Evidence out of date",
    };
    format!("{what}: {document} {subject}")
}

/// The items of a `quoin dossier check --json` report: one per gap of every
/// document.
///
/// # Errors
///
/// [`CheckError::BadInput`] when the report has no `documents` list.
#[implements("FR-265")]
pub fn items_from_report(report: &str) -> Result<Vec<Item>, CheckError> {
    let value: Value = serde_json::from_str(report)
        .map_err(|error| CheckError::BadInput(format!("report: {error}")))?;
    let documents = value
        .get("documents")
        .and_then(Value::as_array)
        .ok_or_else(|| CheckError::BadInput("report: no documents list".to_owned()))?;
    let mut items = Vec::new();
    for document in documents {
        let id = document
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_default();
        for gap in document
            .get("gaps")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let field = |key: &str| gap.get(key).and_then(Value::as_str).unwrap_or_default();
            let (gap_kind, subject, detail) =
                (field("gap_kind"), field("subject"), field("detail"));
            let kind = kind_of(gap_kind);
            items.push(Item {
                key: key_of(&["report", id, gap_kind, subject, detail]),
                kind,
                document: id.to_owned(),
                gap_kind: gap_kind.to_owned(),
                subject: subject.to_owned(),
                detail: detail.to_owned(),
                title: title_of(kind, id, subject),
            });
        }
    }
    Ok(items)
}

/// The items of a `quoin impact --json` report (FR-260): one per reached
/// clause whose evidence is `stale` or `missing`.
///
/// # Errors
///
/// [`CheckError::BadInput`] when the report has no `clauses` list.
#[implements("FR-265")]
pub fn items_from_impact(impact: &str) -> Result<Vec<Item>, CheckError> {
    let value: Value = serde_json::from_str(impact)
        .map_err(|error| CheckError::BadInput(format!("impact: {error}")))?;
    let clauses = value
        .get("clauses")
        .and_then(Value::as_array)
        .ok_or_else(|| CheckError::BadInput("impact: no clauses list".to_owned()))?;
    let head = value
        .get("head")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let mut items = Vec::new();
    for clause in clauses {
        let field = |key: &str| clause.get(key).and_then(Value::as_str).unwrap_or_default();
        let state = field("evidence");
        let kind = match state {
            "stale" => Kind::Stale,
            "missing" => Kind::Missing,
            _ => continue,
        };
        let subject = format!("{} {}", field("set"), field("clause"));
        let mapped_by = clause
            .get("mapped_by")
            .and_then(Value::as_array)
            .map_or_else(String::new, |ids| {
                ids.iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(", ")
            });
        let detail = format!("{state} after the change at {head}; mapped by {mapped_by}");
        items.push(Item {
            key: key_of(&["impact", state, &subject]),
            kind,
            document: "impact".to_owned(),
            gap_kind: state.to_owned(),
            subject: subject.clone(),
            detail,
            title: title_of(kind, "clause", &subject),
        });
    }
    Ok(items)
}

/// The issue body for an item, ending with the key line the engine matches.
#[must_use]
pub fn body_for(submission: &str, item: &Item) -> String {
    format!(
        "Submission: {submission}\nDocument: {}\nGap: {}\nSubject: {}\nDetail: {}\n\nThis closes when the next check no longer lists it. Supplying or confirming the item is a person's step; nothing marks it done automatically.\n\n{KEY_PREFIX}{}\n",
        item.document, item.gap_kind, item.subject, item.detail, item.key
    )
}

/// Combine the items, drop duplicates, and plan the tracker actions against
/// the issues the engine says are open.
#[must_use]
#[implements("FR-265")]
pub fn check(submission: &str, mut items: Vec<Item>, open: &[OpenIssue]) -> Check {
    items.sort();
    items.dedup_by(|a, b| a.key == b.key);
    let keys = items
        .iter()
        .map(|item| item.key.as_str())
        .collect::<BTreeSet<_>>();
    let open_by_key = open
        .iter()
        .map(|issue| (issue.key.as_str(), issue))
        .collect::<BTreeMap<_, _>>();
    let mut actions = items
        .iter()
        .filter(|item| !open_by_key.contains_key(item.key.as_str()))
        .map(|item| Action {
            action: "open".to_owned(),
            key: item.key.clone(),
            id: None,
            title: Some(item.title.clone()),
            body: Some(body_for(submission, item)),
        })
        .collect::<Vec<_>>();
    let mut closes = open
        .iter()
        .filter(|issue| !keys.contains(issue.key.as_str()))
        .map(|issue| Action {
            action: "close".to_owned(),
            key: issue.key.clone(),
            id: Some(issue.id.clone()),
            title: None,
            body: None,
        })
        .collect::<Vec<_>>();
    closes.sort_by(|a, b| a.id.cmp(&b.id));
    actions.extend(closes);
    Check {
        schema: SCHEMA,
        submission: submission.to_owned(),
        items,
        actions,
    }
}

/// The open issues in `text`: a JSON list of `{key, id}` that the engine
/// built from the key line of each open issue it found.
///
/// # Errors
///
/// [`CheckError::BadInput`] for anything but such a list.
pub fn open_issues(text: &str) -> Result<Vec<OpenIssue>, CheckError> {
    serde_json::from_str(text)
        .map_err(|error| CheckError::BadInput(format!("open issues: {error}")))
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

    use super::{Kind, OpenIssue, check, items_from_impact, items_from_report};

    const REPORT: &str = r#"{"documents":[
      {"id":"DOS-PKG","kind":"submission-package","gaps":[
        {"gap_kind":"client_item_unconfirmed","subject":"3","detail":"CI-1 is provided by the client and is not checked here"},
        {"gap_kind":"section_document_incomplete","subject":"5","detail":"DOS-VR carries 2 gap(s)"}]},
      {"id":"DOS-VR","kind":"verification-report","gaps":[
        {"gap_kind":"evidence_stale","subject":"FR-001-AC-1","detail":"the run predates the change"},
        {"gap_kind":"no_evidence","subject":"FR-002-AC-1","detail":"no run"}]}
    ]}"#;

    const IMPACT: &str = r#"{"head":"abc","clauses":[
      {"set":"example.invalid/std@1","clause":"C-1","evidence":"stale","mapped_by":["CTL-1"]},
      {"set":"example.invalid/std@1","clause":"C-2","evidence":"attested_after_change","mapped_by":["CTL-2"]},
      {"set":"example.invalid/std@1","clause":"C-3","evidence":"missing","mapped_by":["CTL-3"]}]}"#;

    #[test]
    #[trace("FR-265-AC-1")]
    fn report_gaps_and_impact_clauses_become_items_by_kind() {
        let items = items_from_report(REPORT).unwrap();
        let kinds = items
            .iter()
            .map(|item| (item.gap_kind.as_str(), item.kind))
            .collect::<Vec<_>>();
        assert!(kinds.contains(&("client_item_unconfirmed", Kind::Unconfirmed)));
        assert!(kinds.contains(&("evidence_stale", Kind::Stale)));
        assert!(kinds.contains(&("no_evidence", Kind::Missing)));
        let impact = items_from_impact(IMPACT).unwrap();
        assert_eq!(impact.len(), 2);
        assert!(
            impact
                .iter()
                .any(|item| item.kind == Kind::Stale && item.subject.ends_with("C-1"))
        );
        assert!(!impact.iter().any(|item| item.subject.ends_with("C-2")));
        assert_eq!(items_from_report(REPORT).unwrap(), items);
    }

    #[test]
    #[trace("FR-265-AC-2")]
    fn actions_open_new_items_and_close_issues_whose_item_is_gone() {
        let items = items_from_report(REPORT).unwrap();
        let first = check("example", items.clone(), &[]);
        assert_eq!(first.actions.len(), 4);
        assert!(first.actions.iter().all(|action| action.action == "open"));
        let body = first.actions[0].body.as_deref().unwrap();
        assert!(body.ends_with(&format!("quoin-evidence-key: {}\n", first.actions[0].key)));
        let open = vec![
            OpenIssue {
                key: items[0].key.clone(),
                id: "PLAT-1".into(),
            },
            OpenIssue {
                key: "gone".into(),
                id: "PLAT-2".into(),
            },
        ];
        let next = check("example", items, &open);
        let opens = next.actions.iter().filter(|a| a.action == "open").count();
        assert_eq!(opens, 3);
        let closes = next
            .actions
            .iter()
            .filter(|a| a.action == "close")
            .map(|a| a.id.clone().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(closes, ["PLAT-2"]);
    }
}
