// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! Writing a [`ChangeAssuranceRecord`] back out as a document.
//!
//! The inverse of [`super::read`], and deliberately not one traversal shared
//! with it: a writer that reused the reader's walk would agree with the reader
//! by construction.

use ix_trace_rs::implements;
use quoin_store::JsonValue;

use crate::error::ChangeAssuranceError;
use crate::external::ExternalConfiguration;
use crate::ids::{RecordId, Revision};
use crate::model::json::{number, object, string_values};
use crate::model::record::{
    ChangeRequest, DECISION_EVENT_KIND, Definition, ImpactSnapshot, JIRA_TRACKER, LINEAR_TRACKER,
    RECORD_TYPE, RecordSubject, ReviewWorkflow, SCHEMA_VERSION, SignedApprovalPolicy,
    SourceConnection, Statement,
};

/// Build the JSON form of a record.
#[implements("FR-063-AC-19", "FR-063-AC-21", "FR-063-AC-22", "FR-273-AC-2")]
#[allow(
    clippy::too_many_arguments,
    reason = "one argument per top-level member of the closed schema; grouping them \
              into a struct would only re-create the record this builds"
)]
pub(super) fn write_record(
    record_id: &RecordId,
    revision: Revision,
    subject: &RecordSubject,
    source_connections: &[SourceConnection],
    impact_snapshot: &ImpactSnapshot,
    definition: &Definition,
    review_workflow: &ReviewWorkflow,
    change_requests: &[ChangeRequest],
    external_configuration: Option<&ExternalConfiguration>,
) -> Result<JsonValue, ChangeAssuranceError> {
    let mut members = vec![
        ("schema_version", number(SCHEMA_VERSION)?),
        ("record_type", JsonValue::string(RECORD_TYPE)),
        ("record_id", JsonValue::string(record_id.as_str())),
        ("revision", number(revision.get())?),
    ];
    members.push((
        "subject",
        object(vec![
            ("repository", JsonValue::string(subject.repository.as_str())),
            (
                "base_revision",
                JsonValue::string(subject.base_revision.as_str()),
            ),
            ("scope", string_values(&subject.scope)),
        ]),
    ));
    members.push((
        "source_connections",
        JsonValue::Array(
            source_connections
                .iter()
                .map(|connection| {
                    object(vec![
                        (
                            "source_id",
                            JsonValue::string(connection.source_id.as_str()),
                        ),
                        ("kind", JsonValue::string(connection.kind.as_str())),
                        ("revision", JsonValue::string(connection.revision.as_str())),
                        ("path", JsonValue::string(connection.path.as_str())),
                    ])
                })
                .collect(),
        ),
    ));
    members.push((
        "impact_snapshot",
        object(vec![
            (
                "identity",
                JsonValue::string(impact_snapshot.identity.as_str()),
            ),
            (
                "revision",
                JsonValue::string(impact_snapshot.revision.as_str()),
            ),
            (
                "completeness",
                JsonValue::string(impact_snapshot.completeness.as_str()),
            ),
            ("truncated", JsonValue::Bool(impact_snapshot.truncated)),
            ("gaps", string_values(&impact_snapshot.gaps)),
        ]),
    ));
    members.push(("definition", write_definition(definition)));
    members.push((
        "review_workflow",
        object(vec![
            ("run_id", JsonValue::string(review_workflow.run_id.as_str())),
            (
                "decision_event_kind",
                JsonValue::string(DECISION_EVENT_KIND),
            ),
            (
                "signed_approval",
                write_policy(&review_workflow.signed_approval),
            ),
        ]),
    ));
    if !change_requests.is_empty() {
        members.push((
            "change_requests",
            JsonValue::Array(
                change_requests
                    .iter()
                    .map(|request| match request {
                        ChangeRequest::Linear { workspace, issue } => object(vec![
                            ("tracker", JsonValue::string(LINEAR_TRACKER)),
                            ("workspace", JsonValue::string(workspace)),
                            ("issue", JsonValue::string(issue)),
                        ]),
                        ChangeRequest::Jira { site, issue } => object(vec![
                            ("tracker", JsonValue::string(JIRA_TRACKER)),
                            ("site", JsonValue::string(site)),
                            ("issue", JsonValue::string(issue)),
                        ]),
                    })
                    .collect(),
            ),
        ));
    }
    if let Some(configuration) = external_configuration {
        members.push(("external_configuration", configuration.to_json()?));
    }
    Ok(object(members))
}

fn write_policy(policy: &SignedApprovalPolicy) -> JsonValue {
    let kinds: Vec<&str> = policy
        .signature_kinds
        .iter()
        .map(|kind| kind.as_str())
        .collect();
    object(vec![
        ("required", JsonValue::Bool(policy.required)),
        ("signature_kinds", string_values(&kinds)),
        ("approvers", string_values(&policy.approvers)),
    ])
}

fn write_definition(definition: &Definition) -> JsonValue {
    let statements = |entries: &[Statement]| {
        JsonValue::Array(
            entries
                .iter()
                .map(|entry| {
                    object(vec![
                        ("id", JsonValue::string(entry.id.as_str())),
                        ("statement", JsonValue::string(entry.statement.as_str())),
                        ("source_ids", string_values(&entry.source_ids)),
                    ])
                })
                .collect(),
        )
    };
    let proofs = JsonValue::Array(
        definition
            .proof_obligations
            .iter()
            .map(|proof| {
                let obligation_ids: Vec<String> = proof
                    .obligation_ids
                    .iter()
                    .map(|id| id.as_str().to_owned())
                    .collect();
                object(vec![
                    ("proof_id", JsonValue::string(proof.proof_id.as_str())),
                    ("statement", JsonValue::string(proof.statement.as_str())),
                    ("obligation_ids", string_values(&obligation_ids)),
                    (
                        "evidence_kind",
                        JsonValue::string(proof.evidence_kind.as_str()),
                    ),
                    ("command", proof.command.to_json()),
                    (
                        "tool_identity",
                        JsonValue::string(proof.tool_identity.as_str()),
                    ),
                    (
                        "configuration_ref",
                        JsonValue::string(proof.configuration_ref.as_str()),
                    ),
                ])
            })
            .collect(),
    );
    let unknowns = JsonValue::Array(
        definition
            .unknowns
            .iter()
            .map(|unknown| {
                let mut members = vec![
                    ("id", JsonValue::string(unknown.id.as_str())),
                    ("statement", JsonValue::string(unknown.statement.as_str())),
                    (
                        "disposition",
                        JsonValue::string(unknown.disposition.as_str()),
                    ),
                    ("owner", JsonValue::string(unknown.owner.as_str())),
                ];
                if let Some(resolution) = &unknown.resolution {
                    members.push(("resolution", JsonValue::string(resolution.as_str())));
                }
                object(members)
            })
            .collect(),
    );
    object(vec![
        ("requirements", statements(&definition.requirements)),
        (
            "preservation_constraints",
            statements(&definition.preservation_constraints),
        ),
        ("proof_obligations", proofs),
        ("unknowns", unknowns),
    ])
}
