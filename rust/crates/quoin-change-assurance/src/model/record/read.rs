// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! Reading a document into a [`ChangeAssuranceRecord`].
//!
//! One pass: every value is parsed AS it is validated, so no partially checked
//! record ever exists. `exact` refuses an undeclared member as firmly as an
//! absent one at every depth.

use ix_trace_rs::implements;
use quoin_store::JsonValue;

use crate::error::{ChangeAssuranceError, FieldFailure};
use crate::external::ExternalConfiguration;
use crate::ids::{
    ImpactIdentity, NonEmptyText, ObligationId, ProofId, RecordId, Revision, RunId, SourceId,
    StatementId,
};
use crate::model::approval::SignatureKind;
use crate::model::json::{Fields, number, require_sorted, require_unique_values};
use crate::model::record::{
    ChangeAssuranceRecord, ChangeRequest, CommandBinding, Completeness, DECISION_EVENT_KIND,
    Definition, Disposition, ImpactSnapshot, JIRA_TRACKER, LINEAR_TRACKER, ProofObligation,
    RECORD_TYPE, RecordSubject, ReviewWorkflow, SCHEMA_VERSION, SUBJECT, SignedApprovalPolicy,
    SourceConnection, SourceKind, Statement, Unknown, is_change_request_issue, is_jira_site,
    is_linear_workspace, is_normalized_relative_posix_path,
};

/// Read the record shape.
#[implements("FR-273-AC-2", "FR-273-AC-5")]
pub(super) fn read_record(
    value: &JsonValue,
) -> Result<ChangeAssuranceRecord, ChangeAssuranceError> {
    let root = Fields::read(value, SUBJECT, "record")?;
    let mut members = vec![
        "schema_version",
        "record_type",
        "record_id",
        "revision",
        "subject",
        "source_connections",
        "impact_snapshot",
        "definition",
        "review_workflow",
    ];
    let carries_change_requests = root.optional("change_requests").is_some();
    if carries_change_requests {
        members.push("change_requests");
    }
    if root.optional("external_configuration").is_some() {
        members.push("external_configuration");
    }
    root.exact(&members)?;
    root.equals("schema_version", &number(SCHEMA_VERSION)?)?;
    root.equals("record_type", &JsonValue::string(RECORD_TYPE))?;
    let record_id = RecordId::parse(root.text("record_id")?, SUBJECT, "record_id")?;
    let revision = Revision::new(root.whole_number("revision")?, SUBJECT, "revision")?;

    let subject = read_subject(root)?;
    let source_connections = read_source_connections(root)?;
    let impact_snapshot = read_impact_snapshot(root)?;
    let definition = read_definition(root)?;
    let review_workflow = read_review_workflow(root)?;
    let external_configuration = root
        .optional("external_configuration")
        .map(|value| {
            ExternalConfiguration::read(value, &definition, &review_workflow.signed_approval)
        })
        .transpose()?;
    let change_requests = if carries_change_requests {
        read_change_requests(root)?
    } else {
        Vec::new()
    };

    Ok(ChangeAssuranceRecord {
        record_id,
        revision,
        subject,
        source_connections,
        impact_snapshot,
        definition,
        review_workflow,
        change_requests,
        external_configuration,
    })
}

#[implements("FR-063-AC-19", "FR-063-AC-20", "FR-063-AC-22")]
fn read_change_requests(root: Fields<'_>) -> Result<Vec<ChangeRequest>, ChangeAssuranceError> {
    let entries = root.array("change_requests", true)?;
    let mut requests = Vec::with_capacity(entries.len());
    for entry in entries {
        let fields = Fields::read(entry, SUBJECT, "change_requests")?;
        let issue = fields.text("issue")?;
        if !is_change_request_issue(issue) {
            return Err(ChangeAssuranceError::shape(
                SUBJECT,
                FieldFailure::malformed("change request issue must be a KEY-N identifier"),
            ));
        }
        let request = match fields.text("tracker")? {
            LINEAR_TRACKER => {
                fields.exact(&["tracker", "workspace", "issue"])?;
                let workspace = fields.text("workspace")?;
                if !is_linear_workspace(workspace) {
                    return Err(ChangeAssuranceError::shape(
                        SUBJECT,
                        FieldFailure::malformed(
                            "change request workspace must be a Linear workspace key",
                        ),
                    ));
                }
                ChangeRequest::Linear {
                    workspace: workspace.to_owned(),
                    issue: issue.to_owned(),
                }
            }
            JIRA_TRACKER => {
                fields.exact(&["tracker", "site", "issue"])?;
                let site = fields.text("site")?;
                if !is_jira_site(site) {
                    return Err(ChangeAssuranceError::shape(
                        SUBJECT,
                        FieldFailure::malformed(
                            "change request site must be a Jira Cloud site label",
                        ),
                    ));
                }
                ChangeRequest::Jira {
                    site: site.to_owned(),
                    issue: issue.to_owned(),
                }
            }
            _ => {
                return Err(ChangeAssuranceError::shape(
                    SUBJECT,
                    FieldFailure::malformed("unknown change request tracker"),
                ));
            }
        };
        requests.push(request);
    }
    let keys: Vec<String> = requests
        .iter()
        .map(|request| {
            let (issue, tracker, location) = request.order_key();
            format!("{issue}\u{0}{tracker}\u{0}{location}")
        })
        .collect();
    require_unique_values(keys.iter().map(String::as_str), SUBJECT, "change request")?;
    if requests
        .windows(2)
        .any(|pair| matches!(pair, [left, right] if left.order_key() > right.order_key()))
    {
        return Err(ChangeAssuranceError::shape(
            SUBJECT,
            FieldFailure::malformed(
                "change_requests must be sorted by issue, tracker, then workspace or site",
            ),
        ));
    }
    Ok(requests)
}

fn read_subject(root: Fields<'_>) -> Result<RecordSubject, ChangeAssuranceError> {
    let subject = root.nested("subject")?;
    subject.exact(&["repository", "base_revision", "scope"])?;
    let repository = subject.non_empty("repository")?;
    let base_revision = subject.non_empty("base_revision")?;
    let scope = subject.string_array("scope", true, true)?;
    require_sorted(scope.iter().map(String::as_str), SUBJECT, "subject.scope")?;
    Ok(RecordSubject {
        repository,
        base_revision,
        scope,
    })
}

fn read_source_connections(
    root: Fields<'_>,
) -> Result<Vec<SourceConnection>, ChangeAssuranceError> {
    let entries = root.array("source_connections", true)?;
    let mut connections = Vec::with_capacity(entries.len());
    for entry in entries {
        let fields = Fields::read(entry, SUBJECT, "source_connections")?;
        fields.exact(&["source_id", "kind", "revision", "path"])?;
        let source_id = SourceId::parse(fields.text("source_id")?, SUBJECT, "source_id")?;
        let kind = SourceKind::parse(fields.text("kind")?).ok_or_else(|| {
            ChangeAssuranceError::shape(SUBJECT, FieldFailure::malformed("source kind"))
        })?;
        let revision = NonEmptyText::parse(fields.text("revision")?, SUBJECT, "source revision")?;
        let path = NonEmptyText::parse(fields.text("path")?, SUBJECT, "source path")?;
        if path.as_str() == "." || !is_normalized_relative_posix_path(path.as_str()) {
            return Err(ChangeAssuranceError::shape(
                SUBJECT,
                FieldFailure::malformed(
                    "source path must be normalized repository-relative POSIX path",
                ),
            ));
        }
        connections.push(SourceConnection {
            source_id,
            kind,
            revision,
            path,
        });
    }
    require_unique_values(
        connections.iter().map(|entry| entry.source_id.as_str()),
        SUBJECT,
        "source identity",
    )?;
    require_unique_values(
        connections.iter().map(|entry| entry.path.as_str()),
        SUBJECT,
        "source path",
    )?;
    require_sorted(
        connections.iter().map(|entry| entry.source_id.as_str()),
        SUBJECT,
        "source_connections",
    )?;
    Ok(connections)
}

fn read_impact_snapshot(root: Fields<'_>) -> Result<ImpactSnapshot, ChangeAssuranceError> {
    let impact = root.nested("impact_snapshot")?;
    impact.exact(&["identity", "revision", "completeness", "truncated", "gaps"])?;
    let identity = ImpactIdentity::parse(impact.text("identity")?, SUBJECT, "impact identity")?;
    let revision = NonEmptyText::parse(impact.text("revision")?, SUBJECT, "impact revision")?;
    let completeness = Completeness::parse(impact.text("completeness")?).ok_or_else(|| {
        ChangeAssuranceError::shape(SUBJECT, FieldFailure::malformed("impact completeness"))
    })?;
    let truncated = impact.boolean("truncated").map_err(|_| {
        ChangeAssuranceError::shape(SUBJECT, FieldFailure::malformed("impact truncated"))
    })?;
    let gaps = impact.string_array("gaps", false, false).map_err(|_| {
        ChangeAssuranceError::shape(SUBJECT, FieldFailure::malformed("impact gaps"))
    })?;
    require_sorted(gaps.iter().map(String::as_str), SUBJECT, "impact gaps")?;
    Ok(ImpactSnapshot {
        identity,
        revision,
        completeness,
        truncated,
        gaps,
    })
}

fn read_definition(root: Fields<'_>) -> Result<Definition, ChangeAssuranceError> {
    let definition = root.nested("definition")?;
    definition.exact(&[
        "requirements",
        "preservation_constraints",
        "proof_obligations",
        "unknowns",
    ])?;
    let requirements = read_statements(definition, "requirements", true)?;
    let preservation_constraints = read_statements(definition, "preservation_constraints", false)?;
    let proof_obligations = read_proof_obligations(definition)?;
    let unknowns = read_unknowns(definition)?;
    Ok(Definition {
        requirements,
        preservation_constraints,
        proof_obligations,
        unknowns,
    })
}

fn read_statements(
    definition: Fields<'_>,
    name: &str,
    require_non_empty: bool,
) -> Result<Vec<Statement>, ChangeAssuranceError> {
    let entries = definition.array(name, require_non_empty)?;
    let mut statements = Vec::with_capacity(entries.len());
    for entry in entries {
        let fields = Fields::read(entry, SUBJECT, name)?;
        fields.exact(&["id", "statement", "source_ids"])?;
        let id = StatementId::parse(fields.text("id")?, SUBJECT, &format!("{name} id"))?;
        let statement = NonEmptyText::parse(
            fields.text("statement")?,
            SUBJECT,
            &format!("{name} statement"),
        )?;
        let source_ids = fields.string_array("source_ids", true, true)?;
        require_sorted(
            source_ids.iter().map(String::as_str),
            SUBJECT,
            &format!("{name} source_ids"),
        )?;
        statements.push(Statement {
            id,
            statement,
            source_ids,
        });
    }
    require_unique_values(
        statements.iter().map(|entry| entry.id.as_str()),
        SUBJECT,
        &format!("{name} identity"),
    )?;
    require_sorted(
        statements.iter().map(|entry| entry.id.as_str()),
        SUBJECT,
        name,
    )?;
    Ok(statements)
}

fn read_proof_obligations(
    definition: Fields<'_>,
) -> Result<Vec<ProofObligation>, ChangeAssuranceError> {
    let entries = definition.array("proof_obligations", true)?;
    let mut proofs = Vec::with_capacity(entries.len());
    for entry in entries {
        let fields = Fields::read(entry, SUBJECT, "proof_obligations")?;
        fields.exact(&[
            "proof_id",
            "statement",
            "obligation_ids",
            "evidence_kind",
            "command",
            "tool_identity",
            "configuration_ref",
        ])?;
        let proof_id = ProofId::parse(fields.text("proof_id")?, SUBJECT, "proof_id")?;
        let statement = NonEmptyText::parse(fields.text("statement")?, SUBJECT, "proof statement")?;
        let obligation_text = fields.string_array("obligation_ids", true, true)?;
        require_sorted(
            obligation_text.iter().map(String::as_str),
            SUBJECT,
            "obligation_ids",
        )?;
        let obligation_ids = obligation_text
            .iter()
            .map(|id| ObligationId::parse(id, SUBJECT, "obligation_ids"))
            .collect::<Result<Vec<_>, _>>()?;
        let evidence_kind =
            NonEmptyText::parse(fields.text("evidence_kind")?, SUBJECT, "evidence_kind")?;
        let command = CommandBinding::from_json(fields.value("command")?, SUBJECT)?;
        let tool_identity =
            NonEmptyText::parse(fields.text("tool_identity")?, SUBJECT, "tool_identity")?;
        let configuration_ref = NonEmptyText::parse(
            fields.text("configuration_ref")?,
            SUBJECT,
            "configuration_ref",
        )?;
        proofs.push(ProofObligation {
            proof_id,
            statement,
            obligation_ids,
            evidence_kind,
            command,
            tool_identity,
            configuration_ref,
        });
    }
    require_unique_values(
        proofs.iter().map(|proof| proof.proof_id.as_str()),
        SUBJECT,
        "proof identity",
    )?;
    require_sorted(
        proofs.iter().map(|proof| proof.proof_id.as_str()),
        SUBJECT,
        "proof_obligations",
    )?;
    Ok(proofs)
}

fn read_unknowns(definition: Fields<'_>) -> Result<Vec<Unknown>, ChangeAssuranceError> {
    let entries = definition.array("unknowns", false)?;
    let mut unknowns = Vec::with_capacity(entries.len());
    for entry in entries {
        let fields = Fields::read(entry, SUBJECT, "unknowns")?;
        let carries_resolution = fields.optional("resolution").is_some();
        if carries_resolution {
            fields.exact(&["id", "statement", "disposition", "owner", "resolution"])?;
        } else {
            fields.exact(&["id", "statement", "disposition", "owner"])?;
        }
        let id = StatementId::parse(fields.text("id")?, SUBJECT, "unknown id")?;
        let statement =
            NonEmptyText::parse(fields.text("statement")?, SUBJECT, "unknown statement")?;
        let owner = NonEmptyText::parse(fields.text("owner")?, SUBJECT, "unknown owner")?;
        let disposition = Disposition::parse(fields.text("disposition")?).ok_or_else(|| {
            ChangeAssuranceError::shape(SUBJECT, FieldFailure::malformed("unknown disposition"))
        })?;
        let resolution = match (disposition, carries_resolution) {
            (Disposition::Resolved, _) => Some(NonEmptyText::parse(
                fields.text("resolution")?,
                SUBJECT,
                "unknown resolution",
            )?),
            (_, true) => {
                return Err(ChangeAssuranceError::shape(
                    SUBJECT,
                    FieldFailure::malformed("non-resolved unknown resolution"),
                ));
            }
            (_, false) => None,
        };
        unknowns.push(Unknown {
            id,
            statement,
            disposition,
            owner,
            resolution,
        });
    }
    require_unique_values(
        unknowns.iter().map(|unknown| unknown.id.as_str()),
        SUBJECT,
        "unknown identity",
    )?;
    require_sorted(
        unknowns.iter().map(|unknown| unknown.id.as_str()),
        SUBJECT,
        "unknowns",
    )?;
    Ok(unknowns)
}

fn read_review_workflow(root: Fields<'_>) -> Result<ReviewWorkflow, ChangeAssuranceError> {
    let workflow = root.nested("review_workflow")?;
    workflow.exact(&["run_id", "decision_event_kind", "signed_approval"])?;
    let run_id = RunId::parse(workflow.text("run_id")?, SUBJECT, "run_id")?;
    workflow.equals(
        "decision_event_kind",
        &JsonValue::string(DECISION_EVENT_KIND),
    )?;
    let signed_approval = read_signed_approval(workflow)?;
    Ok(ReviewWorkflow {
        run_id,
        signed_approval,
    })
}

fn read_signed_approval(
    workflow: Fields<'_>,
) -> Result<SignedApprovalPolicy, ChangeAssuranceError> {
    let policy = workflow.nested("signed_approval")?;
    policy.exact(&["required", "signature_kinds", "approvers"])?;
    let required = policy.boolean("required")?;
    let kind_names = policy.string_array("signature_kinds", false, true)?;
    require_sorted(
        kind_names.iter().map(String::as_str),
        SUBJECT,
        "signature_kinds",
    )?;
    let mut signature_kinds = Vec::new();
    for kind in kind_names {
        signature_kinds.push(SignatureKind::parse(&kind).ok_or_else(|| {
            ChangeAssuranceError::shape(SUBJECT, FieldFailure::malformed("signature_kinds"))
        })?);
    }
    let approvers = policy.string_array("approvers", false, true)?;
    require_sorted(approvers.iter().map(String::as_str), SUBJECT, "approvers")?;
    let well_formed = if required {
        !signature_kinds.is_empty()
    } else {
        signature_kinds.is_empty() && approvers.is_empty()
    };
    if !well_formed {
        return Err(ChangeAssuranceError::shape(
            SUBJECT,
            FieldFailure::malformed("signed_approval"),
        ));
    }
    Ok(SignedApprovalPolicy {
        required,
        signature_kinds,
        approvers,
    })
}
