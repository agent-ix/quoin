// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The evidence-backed dossier trace matrix (FR-194).

use std::fmt::Write as _;
use std::sync::Arc;

use ix_trace_rs::implements;
use quoin_assurance::matrix::{EvidenceStatus, MatrixOutput, design_cell};
use quoin_quire::records::Document;

use crate::markdown::{cell, line, prose, unusable_input};
use crate::order::dossier_cmp;
use crate::srs::{criteria_of, criticality_of, safety_class_gap, software_safety_class_of};
use crate::{
    DocumentSpec, Gap, GapKind, Generated, Generator, Inputs, MatrixSource, SourceFailure,
};
use crate::{RelationshipDirection, TraceMatrixProfile, TraceRelationship, TraceRole, TraceSource};

#[derive(Debug, Clone, PartialEq, Eq)]
struct ResolvedRelation {
    resolved: bool,
    source: String,
    target: String,
    name: String,
    source_repo: Option<String>,
    target_repo: Option<String>,
    references: Vec<String>,
}

pub(crate) struct TraceMatrixGenerator {
    source: Arc<dyn MatrixSource>,
    profile: Option<Arc<TraceMatrixProfile>>,
}

impl TraceMatrixGenerator {
    pub(crate) fn new(source: Arc<dyn MatrixSource>) -> Self {
        Self {
            source,
            profile: None,
        }
    }
}

impl Generator for TraceMatrixGenerator {
    fn reads_modules(&self) -> bool {
        true
    }

    fn spec(&self) -> DocumentSpec {
        DocumentSpec {
            kind: "trace-matrix",
            id: "DOS-TRACE",
            title: "Trace matrix",
            needs_as_of: false,
        }
    }

    #[implements("FR-249-AC-2", "FR-249-AC-6", "FR-249-AC-7")]
    fn generate(&self, inputs: &Inputs) -> Result<Generated, SourceFailure> {
        let matrix = self.source.matrix(inputs)?;
        let modules = inputs
            .modules
            .iter()
            .map(quoin_quire::ModuleRoot::open)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| SourceFailure {
                source: "requirements".to_owned(),
                detail: error.to_string(),
            })?;
        let selection = quoin_quire::ModuleSelection::Closed(modules);
        let checked_types: &[&str] = if self.profile.is_some() {
            &["FR", "NFR", "StR", "Review"]
        } else {
            &["FR", "NFR", "StR"]
        };
        let corpus = quoin_quire::records::read_documents(&inputs.scope, &selection, checked_types)
            .map_err(|error| SourceFailure {
                source: "requirements".to_owned(),
                detail: error.to_string(),
            })?;
        if let Some(failure) = unusable_input("requirements", &corpus) {
            return Err(failure);
        }
        match &self.profile {
            Some(profile) => {
                let own_package = quoin_config::package_from_git_config(&inputs.scope);
                let relations = read_resolved_relations(&inputs.scope, own_package.as_deref())?;
                let transfer = inputs
                    .release_verify
                    .as_ref()
                    .map(|path| crate::release_record::read_verify(path))
                    .transpose()?;
                let snapshot = inputs
                    .snapshot
                    .as_ref()
                    .map(|path| crate::release_record::read_snapshot(path))
                    .transpose()?;
                Ok(render_profile(
                    &matrix,
                    &corpus.documents,
                    profile,
                    transfer.as_ref(),
                    snapshot.as_ref(),
                    &relations,
                    own_package,
                ))
            }
            None => Ok(render(&matrix, &corpus.documents)),
        }
    }

    #[implements("FR-249-AC-6")]
    fn set_trace_matrix_profile(&mut self, profile: Arc<TraceMatrixProfile>) -> bool {
        self.profile = Some(profile);
        true
    }
}

#[implements("FR-249-AC-3", "FR-249-AC-4", "FR-249-AC-5", "FR-249-AC-7")]
fn render_profile(
    matrix: &MatrixOutput,
    documents: &[Document],
    profile: &TraceMatrixProfile,
    transfer: Option<&serde_json::Value>,
    snapshot: Option<&crate::release_snapshot::ReleaseSnapshot>,
    relations: &[ResolvedRelation],
    own_package: Option<String>,
) -> Generated {
    let mut body = format!("# {}\n\n", line(&profile.name));
    let mut gaps = Vec::new();
    let user_needs = role_documents(profile, TraceRole::UserNeed, documents);
    let design_inputs = role_documents(profile, TraceRole::DesignInput, documents);
    let reviews = role_documents(profile, TraceRole::DesignReview, documents);
    body.push_str("## ");
    body.push_str(line(role_label(profile, TraceRole::UserNeed)).as_str());
    body.push_str("\n\n");
    if user_needs.is_empty() {
        body.push_str("No records found.\n\n");
    }
    for need in &user_needs {
        let _ = writeln!(body, "- {}", line(&need.id));
    }
    body.push('\n');

    body.push_str("## ");
    body.push_str(line(role_label(profile, TraceRole::DesignInput)).as_str());
    body.push_str("\n\n");
    for input in &design_inputs {
        let _ = writeln!(body, "### {}\n", line(&input.id));
        let linked_needs: Vec<_> = user_needs
            .iter()
            .filter(|need| {
                has_role_link(
                    profile,
                    TraceRole::DesignInput,
                    TraceRole::UserNeed,
                    input,
                    need,
                    relations,
                    own_package.as_deref(),
                )
            })
            .collect();
        if linked_needs.is_empty() {
            let _ = writeln!(
                body,
                "{}: no linked user need\n",
                line(role_label(profile, TraceRole::UserNeed))
            );
            gaps.push(trace_gap(
                &input.id,
                format!(
                    "{} has no linked {} or validation criterion",
                    input.id,
                    role_label(profile, TraceRole::UserNeed)
                ),
            ));
            let missing_need_ids = profile
                .relationships
                .iter()
                .filter(|selector| {
                    selector.from == TraceRole::DesignInput && selector.to == TraceRole::UserNeed
                })
                .flat_map(|selector| {
                    relations.iter().filter_map(move |relation| {
                        if relation.resolved || relation.name != selector.name {
                            return None;
                        }
                        let missing_id = match selector.direction {
                            RelationshipDirection::SourceToTarget
                                if relation.source == input.id =>
                            {
                                &relation.target
                            }
                            RelationshipDirection::TargetToSource
                                if relation.target == input.id =>
                            {
                                &relation.source
                            }
                            _ => return None,
                        };
                        Some(missing_id.clone())
                    })
                })
                .collect::<std::collections::BTreeSet<_>>();
            for need_id in missing_need_ids {
                gaps.push(trace_gap(
                    &need_id,
                    format!("linked user need {need_id} has no validation criterion"),
                ));
            }
        } else {
            for need in linked_needs {
                let _ = writeln!(
                    body,
                    "{}: {}",
                    line(role_label(profile, TraceRole::UserNeed)),
                    line(&need.id)
                );
                for evidence in relationship_evidence(
                    profile,
                    TraceRole::DesignInput,
                    TraceRole::UserNeed,
                    input,
                    need,
                    relations,
                    own_package.as_deref(),
                ) {
                    let _ = writeln!(body, "Trace: {}", line(&evidence));
                }
            }
            body.push('\n');
        }

        let requirement = matrix
            .requirements
            .iter()
            .find(|requirement| requirement.id == input.id);
        if let Some(requirement) = requirement {
            body.push_str("#### ");
            body.push_str(line(role_label(profile, TraceRole::DesignOutput)).as_str());
            body.push_str("\n\n");
            for criterion in &requirement.criteria {
                let elements = design_cell(requirement, criterion);
                if elements.is_empty() || elements == "n/a" {
                    let _ = writeln!(
                        body,
                        "- {}: no design output reference ({})",
                        line(&criterion.id),
                        line(if elements == "n/a" { "n/a" } else { "none" })
                    );
                    gaps.push(trace_gap(
                        &criterion.id,
                        format!(
                            "{} has no design evidence (matrix design is {})",
                            criterion.id,
                            if elements == "n/a" { "n/a" } else { "empty" }
                        ),
                    ));
                } else {
                    let _ = writeln!(body, "- {}: {}", line(&criterion.id), line(&elements));
                }
            }
            for block in requirement.design.iter().flatten() {
                let check = block
                    .get("check")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("unnamed");
                let state = block
                    .get("state")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("not stated");
                let elements = block
                    .get("elements")
                    .and_then(serde_json::Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|element| {
                        let id = element.get("id").and_then(serde_json::Value::as_str)?;
                        let repo = element.get("repo").and_then(serde_json::Value::as_str);
                        Some(repo.map_or_else(|| id.to_owned(), |repo| format!("{repo}/{id}")))
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                let _ = writeln!(
                    body,
                    "Design relation `{check}`: {state}; elements: {}.",
                    line(&elements)
                );
                if state == "uncovered" {
                    gaps.push(trace_gap(
                        &input.id,
                        format!("design relation `{check}` has no associated design output"),
                    ));
                }
            }
            if requirement.design.is_some() {
                body.push('\n');
            }
            body.push_str("#### ");
            body.push_str(line(role_label(profile, TraceRole::Verification)).as_str());
            body.push_str("\n\n| Criterion | Method | Static status | Evidence status | Test sources |\n| --- | --- | --- | --- | --- |\n");
            let selected_kinds = role_kinds(profile, TraceRole::Verification);
            let verification_criteria: Vec<_> = requirement
                .criteria
                .iter()
                .filter(|criterion| {
                    selected_kinds
                        .iter()
                        .any(|kind| criterion.id.starts_with(&format!("{kind}-")))
                })
                .collect();
            let mut has_verification_evidence = false;
            for criterion in verification_criteria {
                let sources = binder_text(&criterion.binders);
                has_verification_evidence |=
                    criterion.static_status == "tagged" && !criterion.binders.is_empty();
                let _ = writeln!(
                    body,
                    "| {} | {} | {} | {} | {} |",
                    cell(&criterion.id),
                    cell(criterion.method.as_deref().unwrap_or("—")),
                    cell(&criterion.static_status),
                    cell(criterion.evidence_status.as_str()),
                    cell(&sources),
                );
            }
            body.push('\n');
            if !has_verification_evidence {
                gaps.push(trace_gap(
                    &input.id,
                    format!("{} has no trace-tagged verification source", input.id),
                ));
            }
        } else {
            body.push_str("No matrix output is available for this design input.\n\n");
            gaps.push(trace_gap(
                &input.id,
                format!(
                    "{} has no matrix output; design output and verification are unavailable",
                    input.id
                ),
            ));
        }
        body.push_str("#### ");
        body.push_str(line(role_label(profile, TraceRole::DesignReview)).as_str());
        body.push_str("\n\n");
        let linked_reviews: Vec<_> = reviews
            .iter()
            .filter(|review| {
                has_role_link(
                    profile,
                    TraceRole::DesignReview,
                    TraceRole::DesignInput,
                    review,
                    input,
                    relations,
                    own_package.as_deref(),
                ) || has_role_link(
                    profile,
                    TraceRole::DesignInput,
                    TraceRole::DesignReview,
                    input,
                    review,
                    relations,
                    own_package.as_deref(),
                )
            })
            .collect();
        if linked_reviews.is_empty() {
            body.push_str("No linked review record.\n\n");
            gaps.push(trace_gap(
                &input.id,
                format!("{} has no linked design review", input.id),
            ));
        } else {
            for review in linked_reviews {
                let _ = writeln!(body, "- {}", line(&review.id));
                for evidence in relationship_evidence(
                    profile,
                    TraceRole::DesignReview,
                    TraceRole::DesignInput,
                    review,
                    input,
                    relations,
                    own_package.as_deref(),
                ) {
                    let _ = writeln!(body, "Trace: {}", line(&evidence));
                }
                for evidence in relationship_evidence(
                    profile,
                    TraceRole::DesignInput,
                    TraceRole::DesignReview,
                    input,
                    review,
                    relations,
                    own_package.as_deref(),
                ) {
                    let _ = writeln!(body, "Trace: {}", line(&evidence));
                }
            }
            body.push('\n');
        }
    }

    body.push_str("## ");
    body.push_str(line(role_label(profile, TraceRole::Validation)).as_str());
    body.push_str("\n\n");
    let validation_documents = role_documents(profile, TraceRole::Validation, documents);
    let mut validation_count = 0_usize;
    for need in &validation_documents {
        let Some(requirement) = matrix
            .requirements
            .iter()
            .find(|requirement| requirement.id == need.id)
        else {
            gaps.push(trace_gap(
                &need.id,
                format!("{} has no validation matrix output", need.id),
            ));
            continue;
        };
        if requirement.criteria.is_empty() {
            gaps.push(trace_gap(
                &need.id,
                format!("{} has no validation criterion", need.id),
            ));
        }
        let selected_kinds = role_kinds(profile, TraceRole::Validation);
        for criterion in &requirement.criteria {
            if !selected_kinds
                .iter()
                .any(|kind| criterion.id.starts_with(&format!("{kind}-")))
            {
                continue;
            }
            validation_count += 1;
            let _ = writeln!(
                body,
                "- {}: method {}, static status {}, evidence status {}; sources: {}",
                line(&criterion.id),
                line(criterion.method.as_deref().unwrap_or("—")),
                line(&criterion.static_status),
                line(criterion.evidence_status.as_str()),
                line(&binder_text(&criterion.binders)),
            );
            if criterion.static_status != "tagged" || criterion.binders.is_empty() {
                gaps.push(trace_gap(
                    &criterion.id,
                    format!("{} has no trace-tagged validation source", criterion.id),
                ));
            }
        }
    }
    for input in &design_inputs {
        for need in user_needs.iter().filter(|need| {
            has_role_link(
                profile,
                TraceRole::DesignInput,
                TraceRole::UserNeed,
                input,
                need,
                relations,
                own_package.as_deref(),
            )
        }) {
            let has_validation = matrix
                .requirements
                .iter()
                .find(|requirement| requirement.id == need.id)
                .is_some_and(|requirement| {
                    requirement.criteria.iter().any(|criterion| {
                        role_kinds(profile, TraceRole::Validation)
                            .iter()
                            .any(|kind| criterion.id.starts_with(&format!("{kind}-")))
                    })
                });
            if !has_validation {
                gaps.push(trace_gap(
                    &need.id,
                    format!("linked user need {} has no validation criterion", need.id),
                ));
            }
        }
    }
    if validation_count == 0 && validation_documents.is_empty() {
        body.push_str("No stakeholder validation criteria are present.\n\n");
    } else {
        body.push('\n');
    }

    body.push_str("## ");
    body.push_str(line(role_label(profile, TraceRole::DesignTransfer)).as_str());
    body.push_str("\n\n");
    if transfer.is_none() && snapshot.is_none() {
        body.push_str("No release evidence was supplied.\n");
    } else {
        if let Some(transfer) = transfer {
            let id = transfer
                .pointer("/release/id")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("not stated");
            let _ = writeln!(body, "Release id: {}.", line(id));
        }
        if let Some(snapshot) = snapshot {
            let _ = writeln!(
                body,
                "Snapshot baseline: {}.",
                line(&snapshot.baseline_commit)
            );
        }
    }
    body.push_str(
        "No design-output-to-release relationship is recorded; transfer is not established.\n\n",
    );
    gaps.push(trace_gap(
        "DOS-TRACE",
        "no design-output-to-release relationship is recorded".to_owned(),
    ));

    let matrix_render = render(matrix, documents);
    body.push_str("## FR-194 matrix criteria and gaps\n\n");
    if let Some(matrix_body) = matrix_render.body.strip_prefix("# Trace matrix\n\n") {
        body.push_str(matrix_body);
    } else {
        body.push_str(&matrix_render.body);
    }
    gaps.extend(matrix_render.gaps);

    Generated {
        body,
        document_version: None,
        gaps,
    }
}

fn role_label(profile: &TraceMatrixProfile, role: TraceRole) -> &str {
    profile
        .roles
        .get(&role)
        .map_or(role.as_str(), |entry| entry.label.as_str())
}

fn role_documents<'a>(
    profile: &TraceMatrixProfile,
    role: TraceRole,
    documents: &'a [Document],
) -> Vec<&'a Document> {
    let Some(role_profile) = profile.roles.get(&role) else {
        return Vec::new();
    };
    if !matches!(
        role_profile.source,
        TraceSource::Records | TraceSource::MatrixCriteria
    ) {
        return Vec::new();
    }
    documents
        .iter()
        .filter(|document| {
            role_profile
                .record_kinds
                .iter()
                .any(|kind| kind == &document.kind)
        })
        .collect()
}

fn has_role_link(
    profile: &TraceMatrixProfile,
    from_role: TraceRole,
    to_role: TraceRole,
    from: &Document,
    to: &Document,
    relations: &[ResolvedRelation],
    own_package: Option<&str>,
) -> bool {
    profile.relationships.iter().any(|selector| {
        selector.from == from_role
            && selector.to == to_role
            && matching_relation(selector, from, to, relations, own_package).is_some()
    })
}

fn matching_relation<'a>(
    selector: &TraceRelationship,
    from: &Document,
    to: &Document,
    relations: &'a [ResolvedRelation],
    own_package: Option<&str>,
) -> Option<&'a ResolvedRelation> {
    let (source, target) = match selector.direction {
        RelationshipDirection::SourceToTarget => (from, to),
        RelationshipDirection::TargetToSource => (to, from),
    };
    relations.iter().find(|relation| {
        relation.name == selector.name
            && relation.source == source.id
            && relation.target == target.id
            && relation.source_repo.as_deref().is_none_or(|repo| {
                own_package.is_some_and(|package| repo.eq_ignore_ascii_case(package))
            })
            && relation.target_repo.as_deref().is_none_or(|repo| {
                own_package.is_some_and(|package| repo.eq_ignore_ascii_case(package))
            })
            && relation.resolved
            && relation.references.iter().any(|reference| {
                matched_local_endpoint(reference, &relation.target, own_package).is_some()
            })
    })
}

fn relationship_evidence(
    profile: &TraceMatrixProfile,
    from_role: TraceRole,
    to_role: TraceRole,
    from: &Document,
    to: &Document,
    relations: &[ResolvedRelation],
    own_package: Option<&str>,
) -> Vec<String> {
    profile
        .relationships
        .iter()
        .filter(|selector| selector.from == from_role && selector.to == to_role)
        .filter_map(|selector| {
            let relation = matching_relation(selector, from, to, relations, own_package)?;
            let source_id = qualified_id(&relation.source, relation.source_repo.as_deref());
            let target_id = relation
                .references
                .iter()
                .find_map(|reference| {
                    matched_local_endpoint(reference, &relation.target, own_package)
                })
                .map(str::to_owned)
                .unwrap_or_else(|| qualified_id(&relation.target, relation.target_repo.as_deref()));
            Some(format!(
                "{source_id} --{} ({:?})--> {target_id}",
                selector.name, selector.direction
            ))
        })
        .collect()
}

fn qualified_id(id: &str, repository: Option<&str>) -> String {
    repository.map_or_else(
        || id.to_owned(),
        |repository| format!("ix://{repository}/{id}"),
    )
}

fn matched_local_endpoint<'a>(
    reference: &'a str,
    target_id: &str,
    own_package: Option<&str>,
) -> Option<&'a str> {
    if reference == target_id {
        return Some(reference);
    }
    let Some(rest) = reference.strip_prefix("ix://") else {
        return None;
    };
    let segments: Vec<_> = rest.split('/').collect();
    match segments.as_slice() {
        [_organization, id] if *id == target_id => Some(reference),
        [organization, repository, .., id]
            if *id == target_id
                && own_package.is_some_and(|package| {
                    format!("{organization}/{repository}").eq_ignore_ascii_case(package)
                }) =>
        {
            Some(reference)
        }
        _ => None,
    }
}

fn read_resolved_relations(
    scope: &std::path::Path,
    own_package: Option<&str>,
) -> Result<Vec<ResolvedRelation>, SourceFailure> {
    let document_root = scope.join("spec");
    let mut spec = quire_rs::Spec::from_path(&document_root);
    if let Some(package) = own_package {
        spec = spec
            .with_bundle_package(package)
            .map_err(|error| SourceFailure {
                source: "requirements relationships".to_owned(),
                detail: error.to_string(),
            })?;
    }
    Ok(spec
        .edges()
        .iter()
        .map(|edge| ResolvedRelation {
            resolved: edge.resolution == quire_rs::corpus::Resolution::Resolved,
            source: edge.source.clone(),
            target: edge.target.clone(),
            name: edge.edge_type.clone(),
            source_repo: edge.source_repo.clone(),
            target_repo: edge.target_repo.clone(),
            references: edge.references.clone(),
        })
        .collect())
}

fn role_kinds(profile: &TraceMatrixProfile, role: TraceRole) -> Vec<&str> {
    profile.roles.get(&role).map_or_else(Vec::new, |role| {
        role.record_kinds.iter().map(String::as_str).collect()
    })
}

fn binder_text(binders: &[quoin_quire_types::CoverageMatrixBinder]) -> String {
    binders
        .iter()
        .map(|binder| format!("{}:{} {}", binder.path, binder.line, binder.qualified_name))
        .collect::<Vec<_>>()
        .join(", ")
}

fn trace_gap(subject: &str, detail: String) -> Gap {
    Gap::new(GapKind::TraceLinkMissing, subject, detail)
}

#[allow(
    clippy::too_many_lines,
    reason = "the report rows are emitted in one fixed, traceable order"
)]
fn render(matrix: &MatrixOutput, documents: &[Document]) -> Generated {
    let mut body = String::from("# Trace matrix\n\n");
    let mut gaps = Vec::new();
    if matrix
        .requirements
        .iter()
        .all(|requirement| requirement.criteria.is_empty())
    {
        let reason = matrix
            .reason
            .as_deref()
            .unwrap_or("the matrix has no criteria");
        let _ = write!(body, "{}\n\n", prose(reason));
        gaps.push(Gap::new(GapKind::NoRequirements, "this document", reason));
    }
    let criteria: Vec<_> = documents.iter().flat_map(criteria_of).collect();
    let mut requirements: Vec<_> = matrix.requirements.iter().collect();
    requirements.sort_by(|a, b| dossier_cmp(&a.id, &b.id));
    for requirement in requirements {
        let document = documents.iter().find(|doc| doc.id == requirement.id);
        let criticality = document.and_then(criticality_of);
        let class = document.and_then(software_safety_class_of);
        let _ = write!(
            body,
            "## {}\n\nCriticality: {}\n\n",
            line(&requirement.id),
            line(criticality.as_deref().unwrap_or("unassigned"))
        );
        if criticality.is_none() {
            gaps.push(
                Gap::new(
                    GapKind::CriticalityUnassigned,
                    &requirement.id,
                    "has no criticality",
                )
                .for_requirement(&requirement.id),
            );
        }
        if class.is_none() {
            gaps.push(safety_class_gap(&requirement.id));
        }
        for block in requirement.design.iter().flatten() {
            if block.get("state").and_then(serde_json::Value::as_str) != Some("uncovered") {
                continue;
            }
            let check = block
                .get("check")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("unnamed");
            gaps.push(
                Gap::new(
                    GapKind::NoDesignElement,
                    &requirement.id,
                    format!("design relation check `{check}` found no element"),
                )
                .for_requirement(&requirement.id),
            );
        }
        if requirement.criteria.is_empty() {
            continue;
        }
        body.push_str("| Criterion | Statement | Design | Method | Static status | Evidence status | Software safety class |\n| --- | --- | --- | --- | --- | --- | --- |\n");
        let mut rows: Vec<_> = requirement.criteria.iter().collect();
        rows.sort_by(|a, b| dossier_cmp(&a.id, &b.id));
        for criterion in rows {
            let statement = criteria
                .iter()
                .find(|(id, _)| id == &criterion.id)
                .map_or("", |(_, statement)| statement.as_str());
            let _ = writeln!(
                body,
                "| {} | {} | {} | {} | {} | {} | {} |",
                cell(&criterion.id),
                cell(statement),
                cell(&design_cell(requirement, criterion)),
                cell(criterion.method.as_deref().unwrap_or("—")),
                cell(&criterion.static_status),
                cell(criterion.evidence_status.as_str()),
                cell(class.as_deref().unwrap_or("unassigned"))
            );
            if criterion.static_status != "tagged" {
                gaps.push(
                    Gap::new(
                        GapKind::UnbackedCriterion,
                        &criterion.id,
                        &criterion.static_status,
                    )
                    .for_requirement(&requirement.id)
                    .for_criterion(&criterion.id),
                );
            }
            if criterion.evidence_status != EvidenceStatus::Bound {
                gaps.push(
                    Gap::new(
                        GapKind::NoEvidence,
                        &criterion.id,
                        criterion.evidence_status.as_str(),
                    )
                    .for_requirement(&requirement.id)
                    .for_criterion(&criterion.id),
                );
            }
        }
        body.push('\n');
    }
    Generated {
        body,
        document_version: None,
        gaps,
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
    use quoin_assurance::matrix::{MatrixInput, build};
    use quoin_quire::records::{Contract, Table};
    use serde_json::json;

    use crate::trace_matrix_profile::TraceRoleProfile;

    fn matrix() -> MatrixOutput {
        let input: MatrixInput = serde_json::from_value(json!({
            "design_coverage": [
                {"document": "FR-10.md", "id": "FR-10", "criteria": [
                    {"id": "FR-10-AC-1", "status": "untagged", "binders": [], "method": "Test"}],
                 "design": [{"check": "allocated", "state": "uncovered", "elements": []}]},
                {"document": "FR-2.md", "id": "FR-2", "criteria": [
                    {"id": "FR-2-AC-1", "status": "tagged", "binders": [], "method": "Analysis", "design_elements": [{"id":"DE-1"}]}],
                 "design": [{"state":"covered", "elements":[{"id":"DE-1", "kind":"component"}]}]}
            ],
            "bindings": {"schemaVersion": 1, "bindings": [{"obligation":"FR-2-AC-1", "suite":"unit", "symbols":[]}]},
            "audit": {"findings":[], "healthy":["FR-2-AC-1"], "unevaluated":[]}
        })).unwrap();
        build(&input).unwrap()
    }

    fn profile() -> TraceMatrixProfile {
        use std::collections::BTreeMap;

        let roles = [
            (
                TraceRole::UserNeed,
                TraceRoleProfile {
                    label: "User need".to_owned(),
                    source: TraceSource::Records,
                    record_kinds: vec!["StR".to_owned()],
                },
            ),
            (
                TraceRole::DesignInput,
                TraceRoleProfile {
                    label: "Design input".to_owned(),
                    source: TraceSource::Records,
                    record_kinds: vec!["FR".to_owned(), "NFR".to_owned()],
                },
            ),
            (
                TraceRole::DesignOutput,
                TraceRoleProfile {
                    label: "Design output".to_owned(),
                    source: TraceSource::MatrixDesignElements,
                    record_kinds: vec![],
                },
            ),
            (
                TraceRole::Verification,
                TraceRoleProfile {
                    label: "Verification".to_owned(),
                    source: TraceSource::MatrixCriteria,
                    record_kinds: vec!["FR".to_owned(), "NFR".to_owned()],
                },
            ),
            (
                TraceRole::Validation,
                TraceRoleProfile {
                    label: "Validation".to_owned(),
                    source: TraceSource::MatrixCriteria,
                    record_kinds: vec!["StR".to_owned()],
                },
            ),
            (
                TraceRole::DesignReview,
                TraceRoleProfile {
                    label: "Design review".to_owned(),
                    source: TraceSource::Records,
                    record_kinds: vec!["Review".to_owned()],
                },
            ),
            (
                TraceRole::DesignTransfer,
                TraceRoleProfile {
                    label: "Design transfer".to_owned(),
                    source: TraceSource::ReleaseSnapshot,
                    record_kinds: vec![],
                },
            ),
        ]
        .into_iter()
        .collect::<BTreeMap<_, _>>();
        TraceMatrixProfile {
            schema_version: "trace-matrix-profile-v1".to_owned(),
            name: "fda-design-controls".to_owned(),
            roles,
            relationships: vec![
                TraceRelationship {
                    from: TraceRole::DesignInput,
                    to: TraceRole::UserNeed,
                    name: "satisfies".to_owned(),
                    direction: RelationshipDirection::SourceToTarget,
                },
                TraceRelationship {
                    from: TraceRole::DesignInput,
                    to: TraceRole::UserNeed,
                    name: "satisfied_by".to_owned(),
                    direction: RelationshipDirection::TargetToSource,
                },
                TraceRelationship {
                    from: TraceRole::DesignReview,
                    to: TraceRole::DesignInput,
                    name: "reviews".to_owned(),
                    direction: RelationshipDirection::SourceToTarget,
                },
                TraceRelationship {
                    from: TraceRole::DesignReview,
                    to: TraceRole::DesignInput,
                    name: "reviewed_by".to_owned(),
                    direction: RelationshipDirection::TargetToSource,
                },
            ],
        }
    }

    fn profile_matrix(include_validation: bool) -> MatrixOutput {
        let validation = if include_validation {
            r#", {"document":"StR-1.md","id":"StR-1","criteria":[
                {"id":"StR-1-VC-1","status":"tagged","binders":[
                    {"path":"tests/validation.c","line":8,"column":1,"qualified_name":"validates_need","kind":"test"}],"method":"Test"}],"design":[]}"#
        } else {
            ""
        };
        let text = format!(
            r#"{{"design_coverage":[
              {{"document":"FR-1.md","id":"FR-1","criteria":[
                {{"id":"FR-1-AC-1","status":"tagged","binders":[
                  {{"path":"tests/verify.c","line":4,"column":1,"qualified_name":"verifies_input","kind":"test"}}],"method":"Test","design_elements":[{{"id":"DE-1","repo":"example"}}]}}],
                "design":[{{"check":"allocated","state":"covered","elements":[{{"id":"DE-1","repo":"example","kind":"component"}}]}}]}}{validation}],
              "bindings":{{"schemaVersion":1,"bindings":[]}},"audit":{{"findings":[],"healthy":[],"unevaluated":[]}}}}"#
        );
        let input: MatrixInput = serde_json::from_str(&text).unwrap();
        build(&input).unwrap()
    }

    fn empty_profile_matrix() -> MatrixOutput {
        let input: MatrixInput = serde_json::from_value(json!({
            "design_coverage": [],
            "bindings": {"schemaVersion": 1, "bindings": []},
            "audit": {"findings": [], "healthy": [], "unevaluated": []}
        }))
        .unwrap();
        build(&input).unwrap()
    }

    fn profile_document(id: &str, kind: &str, edges: Vec<(String, String)>) -> Document {
        let frontmatter = serde_json::Map::from_iter([(
            "relationships".to_owned(),
            json!(
                edges
                    .iter()
                    .map(|(target, name)| json!({"target": target, "type": name}))
                    .collect::<Vec<_>>()
            ),
        )]);
        Document {
            path: format!("{id}.md").into(),
            id: id.to_owned(),
            kind: kind.to_owned(),
            frontmatter,
            edges,
            tables: std::collections::BTreeMap::default(),
            sections: std::collections::BTreeMap::default(),
            raw: String::new(),
            contract: Contract::Satisfied,
        }
    }

    fn resolved_relations(documents: &[Document]) -> Vec<ResolvedRelation> {
        documents
            .iter()
            .flat_map(|document| {
                document.edges.iter().map(|(endpoint, name)| {
                    let (target, target_repo) = endpoint
                        .strip_prefix("ix://")
                        .and_then(|rest| rest.rsplit_once('/'))
                        .map_or((endpoint.clone(), None), |(repo, id)| {
                            (id.to_owned(), Some(repo.to_owned()))
                        });
                    ResolvedRelation {
                        resolved: true,
                        source: document.id.clone(),
                        target,
                        name: name.clone(),
                        source_repo: target_repo.clone(),
                        target_repo,
                        references: vec![endpoint.clone()],
                    }
                })
            })
            .collect()
    }

    fn requirement(id: &str, criticality: Option<&str>) -> Document {
        classed(id, criticality, Some("class-1"))
    }

    fn classed(id: &str, criticality: Option<&str>, class: Option<&str>) -> Document {
        Document {
            path: format!("{id}.md").into(),
            id: id.to_owned(),
            kind: "FR".to_owned(),
            frontmatter: criticality
                .map(|value| ("criticality".to_owned(), json!(value)))
                .into_iter()
                .chain(class.map(|value| ("software_safety_class".to_owned(), json!(value))))
                .collect(),
            tables: [(
                "Acceptance Criteria".to_owned(),
                Table {
                    headers: vec!["ID".to_owned(), "Criteria".to_owned()],
                    rows: vec![vec![
                        format!("{id}-AC-1"),
                        "statement | line\n`tick`".to_owned(),
                    ]],
                },
            )]
            .into_iter()
            .collect(),
            sections: std::collections::BTreeMap::default(),
            edges: vec![],
            raw: String::new(),
            contract: Contract::Satisfied,
        }
    }

    #[trace(
        "FR-194-AC-1",
        "FR-194-AC-2",
        "FR-194-AC-4",
        "FR-194-AC-5",
        "FR-194-AC-6"
    )]
    #[test]
    fn rows_preserve_the_real_matrix_builder_values_and_join_authored_statements() {
        let source = matrix();
        let generated = render(
            &source,
            &[
                requirement("FR-10", None),
                requirement("FR-2", Some("high")),
            ],
        );
        let rows: Vec<_> = generated
            .body
            .lines()
            .filter(|line| line.starts_with("| FR-"))
            .collect();
        assert_eq!(rows.len(), 2);
        assert_eq!(
            rows[0],
            "| FR-2-AC-1 | statement \\| line \\`tick\\` | DE-1 (component) | Analysis | tagged | bound | class-1 |"
        );
        assert_eq!(
            rows[1],
            "| FR-10-AC-1 | statement \\| line \\`tick\\` | no design element (allocated) | Test | untagged | undischarged | class-1 |"
        );
        for requirement in &source.requirements {
            for criterion in &requirement.criteria {
                let row = rows.iter().find(|row| row.contains(&criterion.id)).unwrap();
                assert!(row.ends_with(&format!(
                    "| {} | {} | class-1 |",
                    criterion.static_status,
                    criterion.evidence_status.as_str()
                )));
            }
        }
        assert!(generated.body.contains("Criticality: high"));
        assert!(generated.body.contains("Criticality: unassigned"));
        for kind in [
            GapKind::CriticalityUnassigned,
            GapKind::NoDesignElement,
            GapKind::UnbackedCriterion,
            GapKind::NoEvidence,
        ] {
            assert_eq!(
                generated
                    .gaps
                    .iter()
                    .filter(|gap| gap.gap_kind == kind)
                    .count(),
                1,
                "{kind:?}"
            );
        }
        let gap = generated
            .gaps
            .iter()
            .find(|gap| gap.gap_kind == GapKind::NoEvidence)
            .unwrap();
        assert_eq!(
            (&*gap.subject, &*gap.detail),
            ("FR-10-AC-1", "undischarged")
        );
    }

    #[trace("FR-194-AC-9")]
    #[test]
    fn one_no_design_element_gap_per_uncovered_block_naming_its_check() {
        let block =
            |check: &str, state: &str| json!({"check": check, "state": state, "elements": []});
        let input: MatrixInput = serde_json::from_value(json!({
            "design_coverage": [
                {"document": "FR-1.md", "id": "FR-1", "criteria": [
                    {"id": "FR-1-AC-1", "status": "untagged", "binders": [], "method": "Test"}],
                 "design": [block("realized", "covered"), block("soup", "uncovered")]},
                {"document": "FR-2.md", "id": "FR-2", "criteria": [
                    {"id": "FR-2-AC-1", "status": "untagged", "binders": [], "method": "Test"}],
                 "design": [block("soup", "uncovered"), block("segregation", "uncovered")]}
            ],
            "bindings": {"schemaVersion": 1, "bindings": []},
            "audit": {"findings":[], "healthy":[], "unevaluated":[]}
        }))
        .unwrap();
        let generated = render(
            &build(&input).unwrap(),
            &[
                requirement("FR-1", Some("high")),
                requirement("FR-2", Some("high")),
            ],
        );
        let gaps: Vec<_> = generated
            .gaps
            .iter()
            .filter(|gap| gap.gap_kind == GapKind::NoDesignElement)
            .map(|gap| (gap.subject.as_str(), gap.detail.as_str()))
            .collect();
        assert_eq!(
            gaps,
            [
                ("FR-1", "design relation check `soup` found no element"),
                ("FR-2", "design relation check `soup` found no element"),
                (
                    "FR-2",
                    "design relation check `segregation` found no element"
                ),
            ]
        );
    }

    #[trace("FR-194-AC-3")]
    #[test]
    fn an_empty_matrix_preserves_its_reason_as_a_gap() {
        let generated = render(
            &MatrixOutput {
                requirements: vec![],
                parented_target_groups: vec![],
                reason: Some("no selected criteria".to_owned()),
                unclassified: None,
            },
            &[],
        );
        assert!(generated.body.contains("no selected criteria"));
        assert_eq!(
            generated.gaps,
            [Gap::new(
                GapKind::NoRequirements,
                "this document",
                "no selected criteria"
            )]
        );
    }

    #[trace("FR-194-AC-1")]
    #[test]
    fn criterion_rows_use_dossier_order_within_their_requirement() {
        let mut source = matrix();
        let source_requirement = source
            .requirements
            .iter_mut()
            .find(|row| row.id == "FR-2")
            .unwrap();
        let mut tenth = source_requirement.criteria[0].clone();
        tenth.id = "FR-2-AC-10".to_owned();
        let mut second = tenth.clone();
        second.id = "FR-2-AC-2".to_owned();
        source_requirement.criteria = vec![tenth, second];
        let generated = render(&source, &[requirement("FR-2", Some("low"))]);
        assert!(
            generated.body.find("| FR-2-AC-2 |").unwrap()
                < generated.body.find("| FR-2-AC-10 |").unwrap()
        );
    }

    #[trace("FR-194-AC-5")]
    #[test]
    fn criterion_statements_join_by_criterion_id_across_source_documents() {
        let mut document = requirement("FR-99", Some("low"));
        document.tables.get_mut("Acceptance Criteria").unwrap().rows[0][0] = "FR-2-AC-1".to_owned();
        let mut owner = requirement("FR-2", Some("high"));
        owner.tables.clear();
        let generated = render(&matrix(), &[document, owner]);
        assert!(
            generated
                .body
                .contains("| FR-2-AC-1 | statement \\| line \\`tick\\` | DE-1 (component) |")
        );
        assert!(generated.body.contains("Criticality: high"));
    }

    #[trace("FR-194-AC-7", "FR-194-AC-8")]
    #[test]
    fn each_row_shows_its_requirements_class_and_an_unrecorded_one_is_one_gap() {
        let generated = render(
            &matrix(),
            &[
                classed("FR-10", None, None),
                classed("FR-2", Some("high"), Some("class-3")),
            ],
        );
        let rows: Vec<_> = generated
            .body
            .lines()
            .filter(|line| line.starts_with("| FR-"))
            .collect();
        assert!(rows[0].ends_with("| bound | class-3 |"));
        assert!(rows[1].ends_with("| undischarged | unassigned |"));
        assert!(!rows[1].contains("class-"));
        let class_gaps: Vec<_> = generated
            .gaps
            .iter()
            .filter(|gap| gap.gap_kind == GapKind::SafetyClassUnassigned)
            .map(|gap| gap.subject.as_str())
            .collect();
        assert_eq!(class_gaps, ["FR-10"]);
    }

    #[trace("FR-194-AC-8")]
    #[test]
    fn a_recorded_criticality_never_lends_a_class_to_the_rows() {
        // FR-10 records criticality high and no class: its row is unassigned.
        let generated = render(
            &matrix(),
            &[
                classed("FR-10", Some("high"), None),
                classed("FR-2", Some("low"), Some("class-1")),
            ],
        );
        let rows: Vec<_> = generated
            .body
            .lines()
            .filter(|line| line.starts_with("| FR-"))
            .collect();
        assert!(
            rows[1].ends_with("| undischarged | unassigned |"),
            "{}",
            rows[1]
        );
        assert!(
            generated
                .gaps
                .iter()
                .any(|gap| gap.gap_kind == GapKind::SafetyClassUnassigned && gap.subject == "FR-10")
        );
    }

    #[trace("FR-249-AC-3", "FR-249-AC-4", "FR-249-AC-5", "FR-249-AC-7")]
    #[test]
    fn profile_keeps_validation_separate_and_uses_only_directed_review_and_need_links() {
        let documents = vec![
            profile_document("StR-1", "StR", vec![]),
            profile_document(
                "FR-1",
                "FR",
                vec![(
                    "ix://example/project/StR-1".to_owned(),
                    "satisfies".to_owned(),
                )],
            ),
            profile_document("FR-2", "FR", vec![]),
            profile_document(
                "Review-1",
                "Review",
                vec![("FR-1".to_owned(), "reviews".to_owned())],
            ),
            profile_document(
                "Review-2",
                "Review",
                vec![("FR-other".to_owned(), "reviews".to_owned())],
            ),
        ];
        let relations = resolved_relations(&documents);
        let generated = render_profile(
            &profile_matrix(true),
            &documents,
            &profile(),
            None,
            None,
            &relations,
            Some("example/project".to_owned()),
        );
        assert!(generated.body.contains("User need: StR-1"));
        assert!(generated.body.contains("## Design input"));
        assert!(generated.body.contains("### FR-1"));
        assert!(generated.body.contains("DE-1"));
        assert!(generated.body.contains("elements: example/DE-1"));
        assert!(generated.body.contains("FR-1-AC-1"));
        assert!(generated.body.contains("| Criterion | Statement | Design | Method | Static status | Evidence status | Software safety class |"));
        assert!(generated.body.contains("Criticality: unassigned"));
        assert!(generated.body.contains("| FR-1-AC-1 |"));
        assert!(generated.body.contains("tests/verify.c:4 verifies_input"));
        assert!(generated.body.contains("StR-1-VC-1"));
        assert!(
            generated
                .body
                .contains("tests/validation.c:8 validates_need")
        );
        assert!(generated.body.contains("Review-1"));
        assert!(
            generated
                .body
                .contains("FR-1 --satisfies (SourceToTarget)--> ix://example/project/StR-1")
        );
        assert!(
            generated
                .body
                .contains("Review-1 --reviews (SourceToTarget)--> FR-1")
        );
        assert!(!generated.body.contains("Review-2"));
        assert!(
            generated
                .gaps
                .iter()
                .any(|gap| { gap.subject == "FR-2" && gap.detail.contains("no linked User need") })
        );
        assert!(
            generated
                .body
                .contains("No design-output-to-release relationship")
        );
        assert!(generated.gaps.iter().any(|gap| {
            gap.gap_kind == GapKind::TraceLinkMissing
                && gap.detail.contains("design-output-to-release")
        }));
        assert!(generated.gaps.iter().any(|gap| {
            gap.gap_kind == GapKind::CriticalityUnassigned && gap.subject == "FR-1"
        }));
        assert!(
            generated.gaps.iter().any(|gap| {
                gap.subject == "FR-1" && gap.detail.contains("software safety class")
            })
        );
    }

    #[trace("FR-249-AC-7")]
    #[test]
    fn profile_mode_retains_fr194_empty_matrix_reason_and_gap() {
        let mut matrix = empty_profile_matrix();
        matrix.reason = Some("the selected scope has no criteria".to_owned());
        let generated = render_profile(&matrix, &[], &profile(), None, None, &[], None);
        assert!(
            generated
                .body
                .contains("the selected scope has no criteria")
        );
        assert!(generated.gaps.iter().any(|gap| {
            gap.gap_kind == GapKind::NoRequirements
                && gap.detail.contains("the selected scope has no criteria")
        }));
    }

    #[trace("FR-249-AC-4")]
    #[test]
    fn verification_alone_leaves_the_validation_role_unresolved() {
        let documents = vec![
            profile_document("StR-1", "StR", vec![]),
            profile_document(
                "FR-1",
                "FR",
                vec![("StR-1".to_owned(), "satisfies".to_owned())],
            ),
        ];
        let relations = resolved_relations(&documents);
        let generated = render_profile(
            &profile_matrix(false),
            &documents,
            &profile(),
            None,
            None,
            &relations,
            None,
        );
        assert!(generated.body.contains("tests/verify.c:4 verifies_input"));
        assert!(generated.body.contains("Validation"));
        assert!(generated.gaps.iter().any(|gap| {
            gap.gap_kind == GapKind::TraceLinkMissing && gap.detail.contains("StR-1")
        }));
    }

    #[trace("FR-249-AC-3", "FR-249-AC-4")]
    #[test]
    fn review_is_processed_even_when_the_design_input_has_no_matrix_output() {
        let documents = vec![
            profile_document("FR-99", "FR", vec![]),
            profile_document(
                "Review-99",
                "Review",
                vec![("FR-99".to_owned(), "reviews".to_owned())],
            ),
        ];
        let relations = resolved_relations(&documents);
        let generated = render_profile(
            &empty_profile_matrix(),
            &documents,
            &profile(),
            None,
            None,
            &relations,
            None,
        );
        assert!(generated.body.contains("No matrix output is available"));
        assert!(generated.body.contains("Review-99"));
        assert!(generated.gaps.iter().any(|gap| {
            gap.gap_kind == GapKind::TraceLinkMissing && gap.detail.contains("no matrix output")
        }));
    }

    #[trace("FR-249-AC-3", "FR-249-AC-7")]
    #[test]
    fn resolved_relationships_reject_foreign_qualified_id_collisions() {
        let work = tempfile::tempdir().unwrap();
        let spec = work.path().join("spec");
        std::fs::create_dir_all(&spec).unwrap();
        std::fs::write(
            spec.join("StR-1.md"),
            "---\nid: StR-1\ntype: StR\n---\n# Need\n",
        )
        .unwrap();
        std::fs::write(
            spec.join("FR-1.md"),
            "---\nid: FR-1\ntype: FR\nrelationships:\n  - target: ix://example/project/StR-1\n    type: satisfies\n  - target: ix://outside/repo/StR-1\n    type: satisfies\n---\n# Input\n",
        )
        .unwrap();
        std::fs::write(
            spec.join("FR-2.md"),
            "---\nid: FR-2\ntype: FR\nrelationships:\n  - target: ix://outside/repo/StR-1\n    type: satisfies\n---\n# Input\n",
        )
        .unwrap();
        let relations = read_resolved_relations(work.path(), Some("example/project")).unwrap();
        let resolved: Vec<_> = relations
            .iter()
            .filter(|relation| relation.resolved)
            .collect();
        assert_eq!(resolved.len(), 1);
        assert_eq!(resolved[0].source, "FR-1");
        assert!(
            resolved[0]
                .references
                .contains(&"ix://example/project/StR-1".to_owned())
        );
        assert!(
            !resolved[0]
                .references
                .contains(&"ix://outside/repo/StR-1".to_owned())
        );
        assert!(
            relations
                .iter()
                .any(|relation| { relation.source == "FR-2" && !relation.resolved })
        );
        let documents = vec![
            profile_document("StR-1", "StR", vec![]),
            profile_document(
                "FR-1",
                "FR",
                vec![
                    ("ix://outside/repo/StR-1".to_owned(), "satisfies".to_owned()),
                    (
                        "ix://example/project/StR-1".to_owned(),
                        "satisfies".to_owned(),
                    ),
                ],
            ),
        ];
        let mut merged_relation = resolved[0].clone();
        merged_relation.references = vec![
            "ix://outside/repo/StR-1".to_owned(),
            "ix://example/project/StR-1".to_owned(),
        ];
        let generated = render_profile(
            &empty_profile_matrix(),
            &documents,
            &profile(),
            None,
            None,
            &[merged_relation],
            Some("example/project".to_owned()),
        );
        assert!(generated.body.contains("ix://example/project/StR-1"));
        assert!(!generated.body.contains("ix://outside/repo/StR-1"));
    }

    #[trace("FR-249-AC-3")]
    #[test]
    fn resolved_two_segment_local_link_survives_without_git_origin() {
        let work = tempfile::tempdir().unwrap();
        let spec = work.path().join("spec");
        std::fs::create_dir_all(&spec).unwrap();
        std::fs::write(
            spec.join("StR-1.md"),
            "---\nid: StR-1\ntype: StR\n---\n# Need\n",
        )
        .unwrap();
        std::fs::write(spec.join("FR-1.md"), "---\nid: FR-1\ntype: FR\nrelationships:\n  - target: ix://local/StR-1\n    type: satisfies\n---\n# Input\n").unwrap();
        std::fs::write(spec.join("FR-2.md"), "---\nid: FR-2\ntype: FR\nrelationships:\n  - target: ix://outside/repo/StR-1\n    type: satisfies\n---\n# Input\n").unwrap();
        let relations = read_resolved_relations(work.path(), None).unwrap();
        assert!(
            relations
                .iter()
                .any(|relation| relation.source == "FR-1" && relation.resolved)
        );
        assert!(
            relations
                .iter()
                .any(|relation| relation.source == "FR-2" && relation.resolved)
        );
        let documents = vec![
            profile_document("StR-1", "StR", vec![]),
            profile_document(
                "FR-1",
                "FR",
                vec![("ix://local/StR-1".to_owned(), "satisfies".to_owned())],
            ),
            profile_document(
                "FR-2",
                "FR",
                vec![("ix://outside/repo/StR-1".to_owned(), "satisfies".to_owned())],
            ),
        ];
        let generated = render_profile(
            &empty_profile_matrix(),
            &documents,
            &profile(),
            None,
            None,
            &relations,
            None,
        );
        assert!(
            !generated
                .gaps
                .iter()
                .any(|gap| gap.subject == "FR-1" && gap.detail.contains("no linked User need"))
        );
        assert!(
            generated
                .gaps
                .iter()
                .any(|gap| gap.subject == "FR-2" && gap.detail.contains("no linked User need"))
        );
    }

    #[trace("FR-249-AC-3")]
    #[test]
    fn inverse_relationships_match_and_wrong_direction_links_do_not() {
        let documents = vec![
            profile_document(
                "StR-2",
                "StR",
                vec![("FR-3".to_owned(), "satisfied_by".to_owned())],
            ),
            profile_document("FR-3", "FR", vec![]),
            profile_document("StR-3", "StR", vec![]),
            profile_document(
                "FR-4",
                "FR",
                vec![("StR-3".to_owned(), "satisfied_by".to_owned())],
            ),
            profile_document(
                "FR-5",
                "FR",
                vec![("Review-5".to_owned(), "reviewed_by".to_owned())],
            ),
            profile_document("Review-5", "Review", vec![]),
            profile_document("FR-6", "FR", vec![]),
            profile_document(
                "Review-6",
                "Review",
                vec![("FR-6".to_owned(), "reviewed_by".to_owned())],
            ),
        ];
        let relations = resolved_relations(&documents);
        let generated = render_profile(
            &empty_profile_matrix(),
            &documents,
            &profile(),
            None,
            None,
            &relations,
            None,
        );
        assert!(
            generated
                .body
                .contains("StR-2 --satisfied_by (TargetToSource)--> FR-3")
        );
        assert!(
            generated
                .body
                .contains("FR-5 --reviewed_by (TargetToSource)--> Review-5")
        );
        assert!(
            generated
                .gaps
                .iter()
                .any(|gap| gap.subject == "FR-4" && gap.detail.contains("no linked User need"))
        );
        assert!(
            generated
                .gaps
                .iter()
                .any(|gap| gap.subject == "FR-6" && gap.detail.contains("no linked design review"))
        );
    }

    #[trace("FR-249-AC-4")]
    #[test]
    fn missing_validation_records_create_a_gap_for_the_referenced_need() {
        let input = profile_document(
            "FR-8",
            "FR",
            vec![("StR-8".to_owned(), "satisfies".to_owned())],
        );
        let relation = ResolvedRelation {
            resolved: false,
            source: "FR-8".to_owned(),
            target: "StR-8".to_owned(),
            name: "satisfies".to_owned(),
            source_repo: None,
            target_repo: None,
            references: vec!["StR-8".to_owned()],
        };
        let generated = render_profile(
            &profile_matrix(false),
            &[input],
            &profile(),
            None,
            None,
            &[relation],
            None,
        );
        assert!(generated.gaps.iter().any(|gap| gap.subject == "StR-8" && gap.detail.contains("no validation criterion")));
    }

    #[trace("FR-249-AC-4")]
    #[test]
    fn n_a_design_cells_create_design_evidence_gaps() {
        let mut matrix = profile_matrix(false);
        let requirement = matrix
            .requirements
            .iter_mut()
            .find(|requirement| requirement.id == "FR-1")
            .unwrap();
        requirement.design = None;
        requirement.criteria[0].design_elements = None;
        let generated = render_profile(
            &matrix,
            &[profile_document("FR-1", "FR", vec![])],
            &profile(),
            None,
            None,
            &[],
            None,
        );
        assert!(
            generated
                .gaps
                .iter()
                .any(|gap| gap.subject == "FR-1-AC-1" && gap.detail.contains("design is n/a"))
        );
    }

    #[trace("FR-249-AC-5")]
    #[test]
    fn supplied_release_verify_evidence_is_rendered_in_the_profile() {
        let work = tempfile::tempdir().unwrap();
        let path = work.path().join("release-verify.json");
        std::fs::write(&path, serde_json::json!({
            "protocol": "engineering-assurance.release-verify-result/v1", "status": "released",
            "tag": "v1.2.3", "reasons": [], "approval": {"status":"approved","tag":"v1.2.3"},
            "release": {"id":"REL-12","name":"Release 12","snapshot_path":"release/snapshot.json"},
            "baseline_commit": "baseline-commit-12", "approver": "Ada Example",
            "meaning": ["release authorization"], "signed_at": "2026-11-02T03:04:05Z",
            "signed_at_source": "tagger_date", "accepted_anomalies": []
        }).to_string()).unwrap();
        let transfer = crate::release_record::read_verify(&path).unwrap();
        let generated = render_profile(
            &empty_profile_matrix(),
            &[],
            &profile(),
            Some(&transfer),
            None,
            &[],
            None,
        );
        assert!(generated.body.contains("Release id: REL-12"));
        let snapshot_path = work.path().join("snapshot.json");
        std::fs::write(
            &snapshot_path,
            br#"{
              "protocol":"quoin.release-snapshot/v1",
              "tool_identity":{"name":"quoin","version":"0.0.0"},
              "clean_tree_precondition":"not_verified",
              "as_of":"2026-11-01T00:00:00Z",
              "baseline_commit":"snapshot-commit",
              "previous_release":null,"coverage":[],
              "evidence_freshness":{"bound":0,"stale":0,"suspect":0,"undischarged":0,"no run evidence":0},
              "open_findings":[],"soup":{"rows":[],"not_assessed":[]},
              "vulnerabilities":[],"anomalies":[],"change_records":[]
            }"#,
        )
        .unwrap();
        let snapshot = crate::release_record::read_snapshot(&snapshot_path).unwrap();
        let generated = render_profile(
            &empty_profile_matrix(),
            &[],
            &profile(),
            Some(&transfer),
            Some(&snapshot),
            &[],
            None,
        );
        assert!(generated.body.contains("Release id: REL-12"));
        assert!(
            generated
                .body
                .contains("Snapshot baseline: snapshot-commit")
        );
        assert!(generated.body.contains("transfer is not established"));
        assert!(generated.gaps.iter().any(|gap| {
            gap.detail
                .contains("no design-output-to-release relationship")
        }));
    }

    #[trace("FR-249-AC-2")]
    #[test]
    fn default_generator_output_matches_the_legacy_renderer() {
        struct TestMatrix(MatrixOutput);
        impl MatrixSource for TestMatrix {
            fn matrix(&self, _inputs: &Inputs) -> Result<MatrixOutput, SourceFailure> {
                Ok(self.0.clone())
            }
        }

        let work = tempfile::tempdir().unwrap();
        let scope = work.path().join("scope");
        std::fs::create_dir_all(scope.join("spec")).unwrap();
        std::fs::write(
            scope.join("spec/Review-draft.md"),
            "---\nid: Review-draft\ntype: Review\nstatus: draft\n---\n# Draft review\n",
        )
        .unwrap();
        let module = work.path().join("module");
        std::fs::create_dir_all(&module).unwrap();
        std::fs::write(module.join("manifest.yaml"), "name: default-parity\n").unwrap();
        let matrix = matrix();
        let mut inputs = crate::testing::inputs();
        inputs.scope = scope;
        inputs.modules = vec![module];
        let generator = TraceMatrixGenerator::new(Arc::new(TestMatrix(matrix.clone())));
        let actual = generator.generate(&inputs).unwrap();
        let expected = render(&matrix, &[]);
        assert_eq!(actual, expected);
    }
}
