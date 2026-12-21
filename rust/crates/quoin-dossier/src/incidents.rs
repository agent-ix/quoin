// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The incidents generator (FR-251): each incident with its notices, its
//! recovery steps and the corrective actions that address it, rendered from
//! authored records only. It never decides whether a notice was late, which
//! notices a regulation requires, or whether recovery is complete.

use std::fmt::Write as _;
use std::path::Path;

use ix_trace_rs::implements;
use quoin_quire::records::{Corpus, Document, Table};
use quoin_store::trusted_git;

use crate::error::SourceFailure;
use crate::gap::{Gap, GapKind};
use crate::markdown::{cell, line, prose, unusable_input};
use crate::registry::{DocumentSpec, Generated, Generator, Inputs};

const DOCUMENT_ID: &str = "DOS-INC";
const NOT_STATED: &str = "not stated";
const NONE_IN_SCOPE: &str = "None in the selected scope.\n\n";
const NONE_RECORDED: &str = "None recorded.\n\n";
const NOTICE_COLUMNS: [&str; 5] = ["Recipient", "Kind", "Due", "Sent", "Reference"];
const RECOVERY_COLUMNS: [&str; 4] = ["Step", "Done At", "Check", "Result"];

/// Reads the selected incident and corrective-action records.
pub(crate) struct IncidentsGenerator(pub(crate) fn(&Inputs) -> Result<Corpus, SourceFailure>);

impl Generator for IncidentsGenerator {
    fn reads_modules(&self) -> bool {
        true
    }

    #[implements("FR-251-AC-7")]
    fn spec(&self) -> DocumentSpec {
        DocumentSpec {
            kind: "incidents",
            id: DOCUMENT_ID,
            title: "Incidents, notices and recovery",
            needs_as_of: false,
        }
    }

    fn generate(&self, inputs: &Inputs) -> Result<Generated, SourceFailure> {
        let corpus = (self.0)(inputs)?;
        let origin = git_origin(&inputs.scope);
        render_incidents(&corpus, origin.as_deref())
    }
}

/// Render DOS-INC from the selected records.
///
/// # Errors
///
/// Returns the corpus source failure when the selected records include
/// unreadable or malformed inputs.
#[implements("FR-251-AC-1")]
#[implements("FR-251-AC-2")]
#[implements("FR-251-AC-3")]
#[implements("FR-251-AC-4")]
#[implements("FR-251-AC-5")]
#[implements("FR-251-AC-6")]
pub(crate) fn render_incidents(
    corpus: &Corpus,
    origin: Option<&str>,
) -> Result<Generated, SourceFailure> {
    if let Some(failure) = unusable_input("incident records", corpus) {
        return Err(failure);
    }
    let by_kind = |kind: &str| -> Vec<&Document> {
        let mut documents = corpus
            .documents
            .iter()
            .filter(|document| document.kind == kind)
            .collect::<Vec<_>>();
        documents.sort_by(|left, right| crate::order::dossier_cmp(&left.id, &right.id));
        documents
    };
    let incidents = by_kind("incident");
    let actions = by_kind("corrective_action");

    let mut body = String::from("# Incidents, notices and recovery\n\n");
    let mut gaps = Vec::new();
    render_summary(&incidents, &actions, origin, &mut body);
    render_notices(&incidents, &mut body, &mut gaps);
    render_recovery(&incidents, &mut body, &mut gaps);
    render_timelines(&incidents, &mut body);
    Ok(Generated {
        body,
        document_version: None,
        gaps,
    })
}

fn render_summary(
    incidents: &[&Document],
    actions: &[&Document],
    origin: Option<&str>,
    body: &mut String,
) {
    body.push_str("## Incidents\n\n");
    if incidents.is_empty() {
        body.push_str(NONE_IN_SCOPE);
        return;
    }
    body.push_str(
        "| Incident | Title | Notices | Recovery steps | Corrective actions |\n\
         | --- | --- | --- | --- | --- |\n",
    );
    for incident in incidents {
        let addressing: Vec<String> = actions
            .iter()
            .filter(|action| addresses(action, &incident.id, origin))
            .map(|action| match text(action, "stage") {
                Some(stage) => format!("{} ({stage})", action.id),
                None => action.id.clone(),
            })
            .collect();
        let _ = writeln!(
            body,
            "| {} | {} | {} | {} | {} |",
            cell(&incident.id),
            cell(&title(incident)),
            row_count(incident.tables.get("Notices")),
            row_count(incident.tables.get("Recovery")),
            cell(&join_or_none(&addressing)),
        );
    }
    body.push('\n');
}

fn render_notices(incidents: &[&Document], body: &mut String, gaps: &mut Vec<Gap>) {
    body.push_str("## Notices\n\n");
    let rows = table_rows(incidents, "Notices", &NOTICE_COLUMNS);
    if rows.is_empty() {
        body.push_str(NONE_RECORDED);
        return;
    }
    body.push_str(
        "| Incident | Recipient | Kind | Due | Sent | Reference |\n\
         | --- | --- | --- | --- | --- | --- |\n",
    );
    for (incident, values) in rows {
        let [recipient, kind, due, sent, reference] = [0, 1, 2, 3, 4].map(|i| shown(&values, i));
        let _ = writeln!(
            body,
            "| {} | {} | {} | {} | {} | {} |",
            cell(incident),
            cell(&recipient),
            cell(&kind),
            cell(&due),
            cell(&sent),
            cell(&reference),
        );
        if blank(&values, 3) {
            gaps.push(Gap::new(
                GapKind::IncidentNoticeNotSent,
                format!("{incident}: {recipient}"),
                "the notice records no time it was sent",
            ));
        }
    }
    body.push('\n');
}

fn render_recovery(incidents: &[&Document], body: &mut String, gaps: &mut Vec<Gap>) {
    body.push_str("## Recovery\n\n");
    let rows = table_rows(incidents, "Recovery", &RECOVERY_COLUMNS);
    if rows.is_empty() {
        body.push_str(NONE_RECORDED);
        return;
    }
    body.push_str(
        "| Incident | Step | Done at | Check | Result |\n\
         | --- | --- | --- | --- | --- |\n",
    );
    for (incident, values) in rows {
        let [step, done_at, check, result] = [0, 1, 2, 3].map(|i| shown(&values, i));
        let _ = writeln!(
            body,
            "| {} | {} | {} | {} | {} |",
            cell(incident),
            cell(&step),
            cell(&done_at),
            cell(&check),
            cell(&result),
        );
        let subject = format!("{incident}: {step}");
        if blank(&values, 2) || blank(&values, 3) {
            gaps.push(Gap::new(
                GapKind::IncidentRecoveryUnchecked,
                subject,
                "the recovery step records no check or no result",
            ));
        } else if result != "passed" {
            gaps.push(Gap::new(
                GapKind::IncidentRecoveryNotPassed,
                subject,
                format!("the recovery step's check result is {result}"),
            ));
        }
    }
    body.push('\n');
}

fn render_timelines(incidents: &[&Document], body: &mut String) {
    body.push_str("## Timelines\n\n");
    if incidents.is_empty() {
        body.push_str(NONE_IN_SCOPE);
        return;
    }
    for incident in incidents {
        let _ = writeln!(
            body,
            "### {} {}\n",
            line(&incident.id),
            line(&title(incident))
        );
        match incident.sections.get("Timeline").map(|text| text.trim()) {
            Some(text) if !text.is_empty() => {
                body.push_str(&prose(text));
                body.push_str("\n\n");
            }
            _ => {
                body.push_str(NOT_STATED);
                body.push_str("\n\n");
            }
        }
    }
}

/// Each row of one section's table across the incidents, in incident order
/// then row order, with its cells read by column name so a reordered header
/// still lands each value in its own column.
fn table_rows<'a>(
    incidents: &[&'a Document],
    section: &str,
    columns: &[&str],
) -> Vec<(&'a str, Vec<String>)> {
    let mut rows = Vec::new();
    for incident in incidents {
        let Some(table) = incident.tables.get(section) else {
            continue;
        };
        for row in &table.rows {
            let values = columns
                .iter()
                .map(|column| column_value(table, row, column))
                .collect();
            rows.push((incident.id.as_str(), values));
        }
    }
    rows
}

fn column_value(table: &Table, row: &[String], column: &str) -> String {
    let value = table
        .headers
        .iter()
        .position(|header| header.trim().eq_ignore_ascii_case(column))
        .and_then(|index| row.get(index));
    match value {
        Some(value) => value.trim().to_owned(),
        None => String::new(),
    }
}

fn blank(values: &[String], index: usize) -> bool {
    values
        .get(index)
        .is_none_or(|value| value.trim().is_empty())
}

fn shown(values: &[String], index: usize) -> String {
    match values.get(index).map(|value| value.trim()) {
        Some(value) if !value.is_empty() => value.to_owned(),
        _ => NOT_STATED.to_owned(),
    }
}

fn row_count(table: Option<&Table>) -> String {
    table.map_or(0, |table| table.rows.len()).to_string()
}

/// Whether a corrective action names this incident with `addresses`, in its
/// frontmatter relationships or its `## Relationships` table. A target
/// must be the exact bare incident id or a repository-qualified reference to
/// this repository's exact Git origin.
fn addresses(action: &Document, incident: &str, origin: Option<&str>) -> bool {
    let names = |target: &str| {
        target.trim() == incident || qualified_target_matches(target, incident, origin)
    };
    if action
        .frontmatter
        .get("relationships")
        .and_then(serde_json::Value::as_array)
        .is_some_and(|relationships| {
            relationships.iter().any(|relationship| {
                relationship.get("type").and_then(serde_json::Value::as_str) == Some("addresses")
                    && relationship
                        .get("target")
                        .and_then(serde_json::Value::as_str)
                        .is_some_and(names)
            })
        })
    {
        return true;
    }
    let Some(table) = action.tables.get("Relationships") else {
        return false;
    };
    table.rows.iter().any(|row| {
        column_value(table, row, "Verb") == "addresses"
            && names(&column_value(table, row, "Target"))
    })
}

fn git_origin(scope: &Path) -> Option<String> {
    let origin = trusted_git::read(scope, &["config", "--local", "--get", "remote.origin.url"])?;
    let origin = String::from_utf8(origin).ok()?;
    let origin = origin.trim();
    (!origin.is_empty() && !origin.contains('\r') && !origin.contains('\n'))
        .then(|| origin.to_owned())
}

fn qualified_target_matches(target: &str, incident: &str, origin: Option<&str>) -> bool {
    let Some(target) = target.trim().strip_prefix("ix://") else {
        return false;
    };
    let Some((target_repo, target_id)) = target.rsplit_once('/') else {
        return false;
    };
    target_id == incident
        && origin
            .and_then(git_origin_repo_path)
            .is_some_and(|origin_repo| target_repo == origin_repo)
}

fn git_origin_repo_path(origin: &str) -> Option<&str> {
    let path = if let Some((scheme, remainder)) = origin.split_once("://") {
        if !matches!(scheme, "https" | "http" | "ssh" | "git") {
            return None;
        }
        remainder.split_once('/')?.1
    } else {
        let (host, path) = origin.split_once(':')?;
        if !host.contains('@') || host.contains('/') {
            return None;
        }
        path
    };
    let path = path.trim_end_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    let mut components = path.split('/');
    let organization = components.next()?;
    let repository = components.next()?;
    (!organization.is_empty() && !repository.is_empty() && components.next().is_none())
        .then_some(path)
}

fn text(document: &Document, field: &str) -> Option<String> {
    document
        .frontmatter
        .get(field)
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

fn title(document: &Document) -> String {
    text(document, "title").unwrap_or_else(|| NOT_STATED.to_owned())
}

fn join_or_none(values: &[String]) -> String {
    if values.is_empty() {
        "none".to_owned()
    } else {
        values.join(", ")
    }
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
    use super::*;
    use ix_trace_rs::trace;
    use serde_json::{Map, Value, json};
    use std::collections::BTreeMap;

    fn document(id: &str, kind: &str, fields: Value) -> Document {
        Document {
            path: format!("spec/{id}.md").into(),
            id: id.to_owned(),
            kind: kind.to_owned(),
            frontmatter: match fields {
                Value::Object(fields) => fields,
                _ => Map::new(),
            },
            edges: Vec::new(),
            tables: BTreeMap::new(),
            sections: BTreeMap::new(),
            raw: String::new(),
            contract: quoin_quire::records::Contract::NotChecked,
        }
    }

    fn table(headers: &[&str], rows: &[&[&str]]) -> Table {
        Table {
            headers: headers.iter().map(|&header| header.to_owned()).collect(),
            rows: rows
                .iter()
                .map(|row| row.iter().map(|&value| value.to_owned()).collect())
                .collect(),
        }
    }

    fn incident(notices: &[&[&str]], recovery: &[&[&str]]) -> Document {
        let mut incident = document("INC-1", "incident", json!({"title": "Store outage"}));
        incident.sections.insert(
            "Timeline".to_owned(),
            "- 09:12 UTC alert fires.\n- 09:50 UTC service restored.".to_owned(),
        );
        if !notices.is_empty() {
            incident
                .tables
                .insert("Notices".to_owned(), table(&NOTICE_COLUMNS, notices));
        }
        if !recovery.is_empty() {
            incident
                .tables
                .insert("Recovery".to_owned(), table(&RECOVERY_COLUMNS, recovery));
        }
        incident
    }

    fn corrective_action(target: &str) -> Document {
        let mut action = document(
            "CA-2",
            "corrective_action",
            json!({"title": "Fix reload", "stage": "implementing"}),
        );
        action.tables.insert(
            "Relationships".to_owned(),
            table(
                &["Name", "Verb", "Target", "Multiplicity"],
                &[&["outage", "addresses", target, "0..*"]],
            ),
        );
        action
    }

    fn corpus(documents: Vec<Document>) -> Corpus {
        Corpus {
            documents,
            unreadable: Vec::new(),
            malformed: Vec::new(),
        }
    }

    fn kinds_and_subjects(generated: &Generated) -> Vec<(&'static str, String)> {
        generated
            .gaps
            .iter()
            .map(|gap| (gap.gap_kind.as_str(), gap.subject.clone()))
            .collect()
    }

    #[trace("FR-251-AC-1")]
    #[test]
    fn an_incident_with_sent_notices_and_passed_recovery_renders_without_gaps() {
        let generated = render_incidents(
            &corpus(vec![
                incident(
                    &[&[
                        "Affected customers",
                        "customer",
                        "2026-01-14T15:12Z",
                        "2026-01-14T10:05Z",
                        "Status page post",
                    ]],
                    &[&[
                        "Revert the change",
                        "2026-01-14T09:33Z",
                        "Success ratio above target",
                        "passed",
                    ]],
                ),
                corrective_action("ix://example-org/example-kb/INC-1"),
            ]),
            Some("https://github.com/example-org/example-kb.git"),
        )
        .unwrap();
        assert!(
            generated
                .body
                .contains("| INC-1 | Store outage | 1 | 1 | CA-2 (implementing) |"),
            "{}",
            generated.body
        );
        assert!(generated.body.contains(
            "| INC-1 | Affected customers | customer | 2026-01-14T15:12Z | 2026-01-14T10:05Z | Status page post |"
        ));
        assert!(generated.body.contains(
            "| INC-1 | Revert the change | 2026-01-14T09:33Z | Success ratio above target | passed |"
        ));
        assert!(
            generated
                .body
                .contains("### INC-1 Store outage\n\n- 09:12 UTC alert fires.")
        );
        assert!(generated.gaps.is_empty(), "{:?}", generated.gaps);
    }

    #[trace("FR-251-AC-2")]
    #[test]
    fn an_empty_scope_renders_none_and_raises_no_gap() {
        let generated = render_incidents(&corpus(Vec::new()), None).unwrap();
        assert!(
            generated
                .body
                .contains("## Incidents\n\nNone in the selected scope.")
        );
        assert!(generated.body.contains("## Notices\n\nNone recorded."));
        assert!(generated.body.contains("## Recovery\n\nNone recorded."));
        assert!(
            generated
                .body
                .contains("## Timelines\n\nNone in the selected scope.")
        );
        assert_eq!(generated.gaps.len(), 0, "{:?}", generated.gaps);
    }

    #[trace("FR-251-AC-3")]
    #[test]
    fn an_unsent_notice_and_unchecked_or_unpassed_steps_raise_their_gaps() {
        let mut generated = render_incidents(
            &corpus(vec![incident(
                &[&["Regulator", "regulator", "2026-01-15T09:00Z", "", "Filing"]],
                &[
                    &["Restart workers", "2026-01-14T09:40Z", "", "passed"],
                    &[
                        "Replay uploads",
                        "2026-01-14T11:00Z",
                        "Error count zero",
                        "pending",
                    ],
                    &["Rebuild index", "2026-01-14T12:00Z", "", "pending"],
                ],
            )]),
            None,
        )
        .unwrap();
        crate::gap::sort_gaps(&mut generated.gaps);
        assert_eq!(
            kinds_and_subjects(&generated),
            [
                ("incident_notice_not_sent", "INC-1: Regulator".to_owned()),
                (
                    "incident_recovery_unchecked",
                    "INC-1: Restart workers".to_owned()
                ),
                (
                    "incident_recovery_unchecked",
                    "INC-1: Rebuild index".to_owned()
                ),
                (
                    "incident_recovery_not_passed",
                    "INC-1: Replay uploads".to_owned()
                ),
            ]
        );
        assert!(generated.body.contains(
            "| INC-1 | Regulator | regulator | 2026-01-15T09:00Z | not stated | Filing |"
        ));
    }

    #[trace("FR-251-AC-4")]
    #[test]
    fn a_corrective_action_for_another_incident_is_not_listed() {
        let mut external_action = corrective_action("INC-1");
        external_action.tables.insert(
            "Relationships".to_owned(),
            table(
                &["Name", "Verb", "Target", "Multiplicity"],
                &[&[
                    "external incident",
                    "addresses",
                    "ix://external/records/INC-1",
                    "0..*",
                ]],
            ),
        );
        let mut external_frontmatter = corrective_action("INC-1");
        external_frontmatter.frontmatter.insert(
            "relationships".to_owned(),
            json!([{"target": "ix://external/records/INC-1", "type": "addresses"}]),
        );
        external_frontmatter.tables.remove("Relationships");
        let generated = render_incidents(
            &corpus(vec![
                incident(&[], &[]),
                external_action,
                external_frontmatter,
            ]),
            Some("https://github.com/example-org/example-kb.git"),
        )
        .unwrap();
        assert!(
            generated
                .body
                .contains("| INC-1 | Store outage | 0 | 0 | none |")
        );
        let same_qualified_target_different_origin =
            corrective_action("ix://example-org/example-kb/INC-1");
        let generated = render_incidents(
            &corpus(vec![
                incident(&[], &[]),
                same_qualified_target_different_origin,
            ]),
            Some("https://github.com/other-org/other-kb.git"),
        )
        .unwrap();
        assert!(
            generated
                .body
                .contains("| INC-1 | Store outage | 0 | 0 | none |")
        );
    }

    #[trace("FR-251-AC-1")]
    #[test]
    fn a_frontmatter_relationship_addresses_by_bare_incident_id() {
        let mut action = document(
            "CA-2",
            "corrective_action",
            json!({"title": "Fix reload", "stage": "implementing"}),
        );
        action.frontmatter.insert(
            "relationships".to_owned(),
            json!([{"target": "INC-1", "type": "addresses"}]),
        );
        let generated = render_incidents(&corpus(vec![incident(&[], &[]), action]), None).unwrap();
        assert!(
            generated
                .body
                .contains("| INC-1 | Store outage | 0 | 0 | CA-2 (implementing) |")
        );
    }

    #[trace("FR-251-AC-5")]
    #[test]
    fn an_ordered_header_keeps_each_value_in_its_column() {
        let mut ordered = incident(&[], &[]);
        ordered.tables.insert(
            "Notices".to_owned(),
            table(
                &NOTICE_COLUMNS,
                &[&[
                    "Customers",
                    "customer",
                    "2026-01-14T15:12Z",
                    "2026-01-14T10:05Z",
                    "Post",
                ]],
            ),
        );
        let generated = render_incidents(&corpus(vec![ordered]), None).unwrap();
        assert!(generated.body.contains(
            "| INC-1 | Customers | customer | 2026-01-14T15:12Z | 2026-01-14T10:05Z | Post |"
        ));
    }

    #[trace("FR-251-AC-6")]
    #[test]
    fn rendering_is_deterministic_and_unusable_input_fails() {
        let records = || corpus(vec![incident(&[], &[])]);
        assert_eq!(
            render_incidents(&records(), None).unwrap().body,
            render_incidents(&records(), None).unwrap().body
        );
        let mut broken = records();
        broken.malformed.push("spec/INC-2.md".into());
        let failure = render_incidents(&broken, None).err().unwrap();
        assert_eq!(failure.source, "incident records");
    }
}
