// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The security controls generator (FR-249): controls, roles, permissions,
//! audit events, data classifications and data flows, rendered from authored
//! records only. It never judges whether a control is sufficient.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use quoin_quire::records::{Corpus, Document};
use serde_json::Value;

use crate::SecurityControlsSource;
use crate::error::SourceFailure;
use crate::gap::{Gap, GapKind};
use crate::markdown::{cell, unusable_input};
use crate::registry::{DocumentSpec, Generated, Generator, Inputs};
use ix_trace_rs::implements;
#[cfg(test)]
use ix_trace_rs::trace;

const DOCUMENT_ID: &str = "DOS-SEC";
const NOT_STATED: &str = "not stated";
const NONE_IN_SCOPE: &str = "None in the selected scope.\n\n";

/// Reads the selected security records through quire's typed record reader.
pub(crate) struct SecurityControlsGenerator(
    pub(crate) fn(&Inputs) -> Result<SecurityControlsSource, SourceFailure>,
);

impl Generator for SecurityControlsGenerator {
    fn reads_modules(&self) -> bool {
        true
    }

    #[implements("FR-249-AC-7")]
    fn spec(&self) -> DocumentSpec {
        DocumentSpec {
            kind: "security-controls",
            id: DOCUMENT_ID,
            title: "Security controls, access and data flows",
            needs_as_of: false,
        }
    }

    #[implements("FR-249-AC-1")]
    #[implements("FR-249-AC-2")]
    #[implements("FR-249-AC-3")]
    #[implements("FR-249-AC-4")]
    #[implements("FR-249-AC-5")]
    #[implements("FR-249-AC-6")]
    #[implements("FR-249-AC-8")]
    #[implements("FR-249-AC-9")]
    #[implements("FR-249-AC-10")]
    #[implements("FR-249-AC-11")]
    #[implements("FR-249-AC-12")]
    #[implements("FR-249-AC-14")]
    #[implements("FR-249-AC-15")]
    #[implements("FR-249-AC-16")]
    #[implements("FR-249-AC-17")]
    fn generate(&self, inputs: &Inputs) -> Result<Generated, SourceFailure> {
        let source = (self.0)(inputs)?;
        render_security_controls_with_clauses(
            &source.records,
            &inputs.security_control_clauses,
            &inputs.security_control_asset_fields,
            source.member_identity.as_deref(),
        )
    }
}

/// Render DOS-SEC from the selected records.
///
/// # Errors
///
/// Returns the corpus source failure when the selected records include
/// unreadable or malformed inputs.
#[cfg(test)]
pub(crate) fn render_security_controls(corpus: &Corpus) -> Result<Generated, SourceFailure> {
    render_security_controls_with_clauses(corpus, &[], &[], None)
}

#[implements("FR-249-AC-1")]
#[implements("FR-249-AC-2")]
#[implements("FR-249-AC-3")]
#[implements("FR-249-AC-4")]
#[implements("FR-249-AC-5")]
#[implements("FR-249-AC-6")]
#[implements("FR-249-AC-8")]
#[implements("FR-249-AC-9")]
#[implements("FR-249-AC-10")]
#[implements("FR-249-AC-13")]
#[implements("FR-249-AC-14")]
#[implements("FR-249-AC-15")]
#[implements("FR-249-AC-16")]
#[implements("FR-249-AC-17")]
fn render_security_controls_with_clauses(
    corpus: &Corpus,
    required_clauses: &[String],
    required_asset_fields: &[String],
    member_identity: Option<&str>,
) -> Result<Generated, SourceFailure> {
    if let Some(failure) = unusable_input("security-controls records", corpus) {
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
    let controls = by_kind("control");
    let roles = by_kind("role");
    let permissions = by_kind("permission");
    let audit_events = by_kind("audit_event");
    let classifications = by_kind("data_classification");
    let assets = by_kind("governed_asset");
    let security_assets = by_kind("asset");
    let owner_units = by_kind("organizational_unit");
    let mut flows = by_kind("connection");
    flows.extend(by_kind("data_sink"));
    flows.sort_by(|left, right| crate::order::dossier_cmp(&left.id, &right.id));

    let mut body = String::from("# Security controls, access and data flows\n\n");
    let mut gaps = Vec::new();
    render_controls(&controls, &mut body, &mut gaps);
    render_roles(&roles, &permissions, member_identity, &mut body, &mut gaps);
    render_permissions(&permissions, &roles, member_identity, &mut body, &mut gaps);
    render_audit_events(&audit_events, &mut body, &mut gaps);
    render_classifications(&classifications, &mut body);
    render_assets(
        &AssetInventory {
            assets: &assets,
            security_assets: &security_assets,
            owner_units: &owner_units,
            controls: &controls,
            required_fields: required_asset_fields,
            member_identity,
        },
        &mut body,
        &mut gaps,
    );
    render_flows(
        &flows,
        &controls,
        &classifications,
        member_identity,
        &mut body,
        &mut gaps,
    );
    render_unmapped_clauses(&controls, required_clauses, &mut gaps);
    Ok(Generated {
        body,
        document_version: None,
        gaps,
    })
}

#[implements("FR-249-AC-1")]
#[implements("FR-249-AC-3")]
#[implements("FR-249-AC-10")]
fn render_controls(controls: &[&Document], body: &mut String, gaps: &mut Vec<Gap>) {
    body.push_str("## Controls\n\n");
    if controls.is_empty() {
        body.push_str(NONE_IN_SCOPE);
        gaps.push(Gap::new(
            GapKind::NoSecurityControl,
            DOCUMENT_ID,
            "no control record exists in the selected scope",
        ));
        return;
    }
    body.push_str(
        "| Control | Title | Clause mappings | Effectiveness | Safeguards | Implements | Mitigates | Protects |\n\
         | --- | --- | --- | --- | --- | --- | --- | --- |\n",
    );
    for control in controls {
        let mappings = mappings(control);
        let effectiveness = effectiveness(control);
        let implements = edge_targets(control, "implements");
        let _ = writeln!(
            body,
            "| {} | {} | {} | {} | {} | {} | {} | {} |",
            cell(&control.id),
            cell(&title(control)),
            cell(&join_or_not_stated(&mappings)),
            cell(effectiveness.as_deref().unwrap_or(NOT_STATED)),
            cell(&field_text(control, "safeguards")),
            cell(&join_or_not_stated(&implements)),
            cell(&join_or_not_stated(&edge_targets(control, "mitigates"))),
            cell(&join_or_not_stated(&edge_targets(control, "protects"))),
        );
        if mappings.is_empty() {
            gaps.push(
                Gap::new(
                    GapKind::ControlUnmapped,
                    &control.id,
                    "the control maps to no clause",
                )
                .for_element(&control.id),
            );
        }
        if effectiveness
            .as_deref()
            .is_none_or(|value| value == "not_assessed")
        {
            gaps.push(
                Gap::new(
                    GapKind::ControlEffectivenessUnassessed,
                    &control.id,
                    "the control's effectiveness is not assessed",
                )
                .for_element(&control.id),
            );
        }
        if implements.is_empty() {
            gaps.push(
                Gap::new(
                    GapKind::ControlWithoutRequirement,
                    &control.id,
                    "the control implements no requirement or policy",
                )
                .for_element(&control.id),
            );
        }
    }
    body.push('\n');
}

#[implements("FR-249-AC-4")]
#[implements("FR-249-AC-9")]
fn render_roles(
    roles: &[&Document],
    permissions: &[&Document],
    member_identity: Option<&str>,
    body: &mut String,
    gaps: &mut Vec<Gap>,
) {
    body.push_str("## Roles\n\n");
    if roles.is_empty() {
        body.push_str(NONE_IN_SCOPE);
        gaps.push(Gap::new(
            GapKind::NoRole,
            DOCUMENT_ID,
            "no role record exists in the selected scope",
        ));
        return;
    }
    body.push_str("| Role | Title | Grants |\n| --- | --- | --- |\n");
    let permission_ids = permissions
        .iter()
        .map(|permission| permission.id.as_str())
        .collect::<BTreeSet<_>>();
    for role in roles {
        let authored_grants = edge_targets(role, "grants");
        let (grants, unresolved) =
            resolve_targets(&authored_grants, &permission_ids, member_identity);
        let _ = writeln!(
            body,
            "| {} | {} | {} |",
            cell(&role.id),
            cell(&title(role)),
            cell(&join_or_not_stated(&grants)),
        );
        if grants.is_empty() {
            gaps.push(
                Gap::new(
                    GapKind::RoleWithoutPermission,
                    &role.id,
                    "the role grants no permission",
                )
                .for_element(&role.id),
            );
        }
        for target in unresolved {
            gaps.push(
                Gap::new(
                    GapKind::RolePermissionUnresolved,
                    format!("{} -> {target}", role.id),
                    "the role grants a permission outside the selected scope",
                )
                .for_element(&role.id),
            );
        }
    }
    body.push('\n');
}

#[implements("FR-249-AC-4")]
#[implements("FR-249-AC-9")]
fn render_permissions(
    permissions: &[&Document],
    roles: &[&Document],
    member_identity: Option<&str>,
    body: &mut String,
    gaps: &mut Vec<Gap>,
) {
    body.push_str("## Permissions\n\n");
    if permissions.is_empty() {
        body.push_str(NONE_IN_SCOPE);
        gaps.push(Gap::new(
            GapKind::NoPermission,
            DOCUMENT_ID,
            "no permission record exists in the selected scope",
        ));
        return;
    }
    let permission_ids = permissions
        .iter()
        .map(|permission| permission.id.as_str())
        .collect::<BTreeSet<_>>();
    let mut granted_by: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for role in roles {
        let (grants, _) = resolve_targets(
            &edge_targets(role, "grants"),
            &permission_ids,
            member_identity,
        );
        for target in grants {
            granted_by.entry(target).or_default().push(role.id.clone());
        }
    }
    body.push_str(
        "| Permission | Title | Resource | Verb | Granted by |\n| --- | --- | --- | --- | --- |\n",
    );
    for permission in permissions {
        let roles = granted_by.get(&permission.id).cloned().unwrap_or_default();
        let _ = writeln!(
            body,
            "| {} | {} | {} | {} | {} |",
            cell(&permission.id),
            cell(&title(permission)),
            cell(&field_text(permission, "resource")),
            cell(&field_text(permission, "verb")),
            cell(&join_or_not_stated(&roles)),
        );
        if roles.is_empty() {
            gaps.push(
                Gap::new(
                    GapKind::PermissionUngranted,
                    &permission.id,
                    "no role grants the permission",
                )
                .for_element(&permission.id),
            );
        }
    }
    body.push('\n');
}

#[implements("FR-249-AC-2")]
fn render_audit_events(events: &[&Document], body: &mut String, gaps: &mut Vec<Gap>) {
    body.push_str("## Audit events\n\n");
    if events.is_empty() {
        body.push_str(NONE_IN_SCOPE);
        gaps.push(Gap::new(
            GapKind::NoAuditEvent,
            DOCUMENT_ID,
            "no audit event record exists in the selected scope",
        ));
        return;
    }
    body.push_str("| Audit event | Title | Source |\n| --- | --- | --- |\n");
    for event in events {
        let _ = writeln!(
            body,
            "| {} | {} | {} |",
            cell(&event.id),
            cell(&title(event)),
            cell(&field_text(event, "source")),
        );
    }
    body.push('\n');
}

#[implements("FR-249-AC-5")]
fn render_classifications(classifications: &[&Document], body: &mut String) {
    body.push_str("## Data classifications\n\n");
    if classifications.is_empty() {
        body.push_str(NONE_IN_SCOPE);
        return;
    }
    body.push_str(
        "| Classification | Title | Level | Regulated categories |\n| --- | --- | --- | --- |\n",
    );
    for classification in classifications {
        let _ = writeln!(
            body,
            "| {} | {} | {} | {} |",
            cell(&classification.id),
            cell(&title(classification)),
            cell(&field_text(classification, "level")),
            cell(&field_text(classification, "regulated_categories")),
        );
    }
    body.push('\n');
}

/// The asset inventory joins only explicit Security `inventory_record`
/// `SemanticIds` to governed assets and keeps governance ownership authoritative.
#[derive(Clone, Copy)]
struct AssetInventory<'a> {
    assets: &'a [&'a Document],
    security_assets: &'a [&'a Document],
    owner_units: &'a [&'a Document],
    controls: &'a [&'a Document],
    required_fields: &'a [String],
    member_identity: Option<&'a str>,
}

#[implements("FR-249-AC-13")]
#[implements("FR-249-AC-14")]
#[implements("FR-249-AC-15")]
#[implements("FR-249-AC-16")]
#[implements("FR-249-AC-17")]
#[allow(
    clippy::too_many_lines,
    reason = "the report section keeps inventory joining and rendering in one ordered pass"
)]
fn render_assets(inventory: &AssetInventory<'_>, body: &mut String, gaps: &mut Vec<Gap>) {
    let AssetInventory {
        assets,
        security_assets,
        owner_units,
        controls,
        required_fields,
        member_identity,
    } = *inventory;
    body.push_str("## Assets\n\n");

    let mut groups = BTreeMap::<String, Vec<&Document>>::new();
    for asset in assets {
        groups.entry(asset.id.clone()).or_default().push(asset);
    }
    let mut asset_ids = groups.keys().cloned().collect::<Vec<_>>();
    asset_ids.sort_by(|left, right| crate::order::dossier_cmp(left, right));
    let available_security_assets = security_assets
        .iter()
        .map(|asset| asset.id.as_str())
        .collect::<BTreeSet<_>>();
    let available_units = owner_units
        .iter()
        .map(|unit| unit.id.as_str())
        .collect::<BTreeSet<_>>();

    let mut linked_security = BTreeMap::<String, Vec<&Document>>::new();
    let mut unresolved_references = Vec::<(String, String)>::new();
    for security_asset in security_assets {
        if let Some(owner) = security_asset
            .frontmatter
            .get("owner")
            .and_then(Value::as_str)
            && exact_qualified_target_id(owner, &available_units, member_identity).is_none()
        {
            gaps.push(Gap::new(
                GapKind::AssetReferenceUnresolved,
                &security_asset.id,
                format!("Security asset owner target {owner} does not resolve to an in-scope organizational_unit"),
            ));
            unresolved_references.push((security_asset.id.clone(), owner.to_owned()));
        }
    }
    for security_asset in security_assets {
        let Some(target) = security_asset
            .frontmatter
            .get("inventory_record")
            .and_then(Value::as_str)
        else {
            continue;
        };
        let matches = assets
            .iter()
            .filter(|asset| exact_asset_target_matches(target, asset, member_identity))
            .map(|asset| asset.id.as_str())
            .collect::<Vec<_>>();
        let Some(asset_id) = matches.first().filter(|_| matches.len() == 1) else {
            gaps.push(Gap::new(
                GapKind::AssetReferenceUnresolved,
                &security_asset.id,
                format!(
                    "inventory_record target {target} does not resolve to exactly one governed_asset under the selected member identity"
                ),
            ));
            unresolved_references.push((security_asset.id.clone(), target.to_owned()));
            continue;
        };
        linked_security
            .entry((*asset_id).to_owned())
            .or_default()
            .push(security_asset);
    }

    if asset_ids.is_empty() {
        body.push_str(NONE_IN_SCOPE);
    } else {
        body.push_str(
            "| Asset | Title | Kind | Location | Criticality | Life cycle | Owner | Security asset | Classification | Protected by |\n\
             | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |\n",
        );
    }
    for asset_id in asset_ids {
        let Some(group) = groups.get(asset_id.as_str()) else {
            continue;
        };
        let Some(asset) = group.first() else {
            continue;
        };
        if group.len() > 1 {
            let mut source_paths = group
                .iter()
                .map(|document| source_path(document))
                .collect::<Vec<_>>();
            source_paths.sort_by(|left, right| crate::order::dossier_cmp(left, right));
            gaps.push(Gap::new(
                GapKind::AssetIdentityConflict,
                &asset.id,
                format!(
                    "{} governed_asset documents declare the same qualified identity {}; source paths [{}]",
                    group.len(),
                    qualified_identity(member_identity, &asset.id),
                    source_paths.join(", ")
                ),
            ));
        }

        let relationship_owners = edge_targets(asset, "owned_by_unit");
        let table_owners = table_targets(asset, "owned_by_unit");
        let authoritative_owners = if table_owners.is_empty() {
            &relationship_owners
        } else {
            &table_owners
        };
        let relationship_keys = normalized_targets(
            relationship_owners.iter().map(String::as_str),
            &available_units,
            member_identity,
        );
        let table_keys = normalized_targets(
            table_owners.iter().map(String::as_str),
            &available_units,
            member_identity,
        );
        if !relationship_owners.is_empty()
            && !table_owners.is_empty()
            && relationship_keys != table_keys
        {
            gaps.push(Gap::new(
                GapKind::AssetOwnerConflict,
                &asset.id,
                format!(
                    "governed-asset relationship owners [{}] disagree with its Relationships table [{}]",
                    relationship_owners.join(", "),
                    table_owners.join(", ")
                ),
            ));
        }
        let all_owner_targets = relationship_owners
            .iter()
            .chain(&table_owners)
            .cloned()
            .collect::<BTreeSet<_>>();
        for target in &all_owner_targets {
            if exact_qualified_target_id(target, &available_units, member_identity).is_none() {
                gaps.push(Gap::new(
                    GapKind::AssetReferenceUnresolved,
                    &asset.id,
                    format!("owned_by_unit target {target} does not resolve to an in-scope organizational_unit"),
                ));
                unresolved_references.push((asset.id.clone(), target.clone()));
            }
        }

        let linked = linked_security
            .get(asset.id.as_str())
            .cloned()
            .unwrap_or_default();
        let security_ids = linked
            .iter()
            .map(|security_asset| security_asset.id.as_str())
            .collect::<BTreeSet<_>>();
        let mut security_labels = Vec::new();
        let mut classifications = Vec::new();
        let mut protection = Vec::new();
        for security_asset in &linked {
            security_labels.push(format!("{} — {}", security_asset.id, title(security_asset)));
            let classification = field_text(security_asset, "classification");
            if classification != NOT_STATED {
                classifications.push(classification);
            }
            if let Some(owner) = security_asset
                .frontmatter
                .get("owner")
                .and_then(Value::as_str)
                && normalized_targets(std::iter::once(owner), &available_units, member_identity)
                    != normalized_targets(
                        authoritative_owners.iter().map(String::as_str),
                        &available_units,
                        member_identity,
                    )
            {
                gaps.push(Gap::new(
                    GapKind::AssetOwnerConflict,
                    &asset.id,
                    format!(
                        "governed owner [{}] disagrees with linked Security asset {} owner {owner}",
                        authoritative_owners.join(", "),
                        security_asset.id
                    ),
                ));
            }
        }
        security_labels.sort_by(|left, right| crate::order::dossier_cmp(left, right));
        classifications.sort_by(|left, right| crate::order::dossier_cmp(left, right));
        for control in controls {
            let protected = edge_targets(control, "protects");
            if protected.iter().any(|target| {
                local_target_id(target, &available_security_assets, member_identity)
                    .is_some_and(|id| security_ids.contains(id.as_str()))
            }) {
                protection.push(control.id.clone());
            }
        }
        protection.sort_by(|left, right| crate::order::dossier_cmp(left, right));

        for field in required_fields {
            if field_text(asset, field) == NOT_STATED {
                gaps.push(Gap::new(
                    GapKind::AssetFieldNotStated,
                    &asset.id,
                    format!("{field} is required by an applicable or undecided submission section"),
                ));
            }
        }
        let _ = writeln!(
            body,
            "| {} | {} | {} | {} | {} | {} | {} | {} | {} | {} |",
            cell(&asset.id),
            cell(&title(asset)),
            cell(&field_text(asset, "asset_kind")),
            cell(&field_text(asset, "location")),
            cell(&field_text(asset, "criticality")),
            cell(&field_text(asset, "lifecycle")),
            cell(&join_or_not_stated(authoritative_owners)),
            cell(&join_or_not_stated(&security_labels)),
            cell(&join_or_not_stated(&classifications)),
            cell(&join_or_not_stated(&protection)),
        );
    }
    body.push('\n');
    if !unresolved_references.is_empty() {
        unresolved_references.sort_by(|left, right| {
            crate::order::dossier_cmp(&left.0, &right.0)
                .then_with(|| crate::order::dossier_cmp(&left.1, &right.1))
        });
        body.push_str("## Unresolved asset references\n\n");
        body.push_str("| Source | Target |\n| --- | --- |\n");
        for (source, target) in unresolved_references {
            let _ = writeln!(body, "| {} | {} |", cell(&source), cell(&target));
        }
        body.push('\n');
    }
}

fn qualified_identity(member_identity: Option<&str>, id: &str) -> String {
    member_identity.map_or_else(
        || format!("unqualified id {id}"),
        |identity| format!("ix://{identity}/{id}"),
    )
}

fn source_path(document: &Document) -> String {
    let components = document.path.components().collect::<Vec<_>>();
    let Some(spec_index) = components
        .iter()
        .rposition(|component| component.as_os_str() == "spec")
    else {
        return document.path.display().to_string();
    };
    components
        .iter()
        .skip(spec_index)
        .map(|component| component.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

#[implements("FR-249-AC-14", "FR-249-AC-16")]
fn exact_qualified_target_id(
    target: &str,
    available: &BTreeSet<&str>,
    member_identity: Option<&str>,
) -> Option<String> {
    if !target.starts_with("ix://") || member_identity.is_none() {
        return None;
    }
    local_target_id(target, available, member_identity)
}

fn exact_asset_target_matches(
    target: &str,
    asset: &Document,
    member_identity: Option<&str>,
) -> bool {
    let Some(uri) = target.strip_prefix("ix://") else {
        return false;
    };
    let Some(identity) = member_identity else {
        return false;
    };
    let Some((org, repo)) = identity.split_once('/') else {
        return false;
    };
    let mut components = uri.split('/');
    let (Some(org_target), Some(repo_target)) = (components.next(), components.next()) else {
        return false;
    };
    if !org_target.eq_ignore_ascii_case(org) || !repo_target.eq_ignore_ascii_case(repo) {
        return false;
    }
    let target_path = components.collect::<Vec<_>>().join("/");
    semantic_document_path(asset).is_some_and(|path| path == target_path)
}

fn semantic_document_path(document: &Document) -> Option<String> {
    let components = document.path.components().collect::<Vec<_>>();
    let spec_index = components
        .iter()
        .rposition(|component| component.as_os_str() == "spec")?;
    let mut path = components
        .iter()
        .skip(spec_index)
        .map(|component| component.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    let file_name = path.last_mut()?;
    *file_name = std::path::Path::new(file_name)
        .file_stem()?
        .to_string_lossy()
        .into_owned();
    Some(path.join("/"))
}

fn normalized_targets<'a>(
    targets: impl IntoIterator<Item = &'a str>,
    available: &BTreeSet<&str>,
    member_identity: Option<&str>,
) -> BTreeSet<String> {
    targets
        .into_iter()
        .map(|target| {
            exact_qualified_target_id(target, available, member_identity).map_or_else(
                || format!("unresolved:{target}"),
                |id| format!("resolved:{id}"),
            )
        })
        .collect()
}

/// The targets of one verb in a document's `## Relationships` table.
fn table_targets(document: &Document, verb: &str) -> Vec<String> {
    let Some(table) = document.tables.get("Relationships") else {
        return Vec::new();
    };
    let column = |name: &str| {
        table
            .headers
            .iter()
            .position(|header| header.trim().eq_ignore_ascii_case(name))
    };
    let (Some(verb_at), Some(target_at)) = (column("Verb"), column("Target")) else {
        return Vec::new();
    };
    table
        .rows
        .iter()
        .filter(|row| row.get(verb_at).is_some_and(|value| value.trim() == verb))
        .filter_map(|row| row.get(target_at))
        .map(|target| target.trim().to_owned())
        .filter(|target| !target.is_empty())
        .collect()
}

#[implements("FR-249-AC-5")]
#[implements("FR-249-AC-8")]
#[implements("FR-249-AC-9")]
fn render_flows(
    flows: &[&Document],
    controls: &[&Document],
    classifications: &[&Document],
    member_identity: Option<&str>,
    body: &mut String,
    gaps: &mut Vec<Gap>,
) {
    body.push_str("## Data flows\n\n");
    if flows.is_empty() {
        body.push_str(NONE_IN_SCOPE);
        gaps.push(Gap::new(
            GapKind::NoDataFlow,
            DOCUMENT_ID,
            "no connection or data-sink record exists in the selected scope",
        ));
        return;
    }
    let classification_ids = classifications
        .iter()
        .map(|classification| classification.id.as_str())
        .collect::<BTreeSet<_>>();
    let flow_ids = flows
        .iter()
        .map(|flow| flow.id.as_str())
        .collect::<BTreeSet<_>>();
    let mut protected_by: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for control in controls {
        let (targets, _) = resolve_targets(
            &edge_targets(control, "protects"),
            &flow_ids,
            member_identity,
        );
        for target in targets {
            protected_by
                .entry(target)
                .or_default()
                .insert(control.id.clone());
        }
    }
    body.push_str(
        "| Element | Kind | Title | Carries | Protected by |\n| --- | --- | --- | --- | --- |\n",
    );
    for flow in flows {
        let authored_carries = edge_targets(flow, "carries");
        let (carries, unresolved) =
            resolve_targets(&authored_carries, &classification_ids, member_identity);
        let protecting = protected_by
            .get(&flow.id)
            .map_or_default(|ids| ids.iter().cloned().collect::<Vec<_>>());
        let _ = writeln!(
            body,
            "| {} | {} | {} | {} | {} |",
            cell(&flow.id),
            cell(&flow.kind),
            cell(&title(flow)),
            cell(&join_or_not_stated(&carries)),
            cell(&join_or_not_stated(&protecting)),
        );
        if flow.kind == "connection" && carries.is_empty() {
            gaps.push(
                Gap::new(
                    GapKind::ConnectionUnclassified,
                    &flow.id,
                    "the connection carries no data classification",
                )
                .for_element(&flow.id),
            );
        }
        if flow.kind == "data_sink" && carries.is_empty() {
            gaps.push(
                Gap::new(
                    GapKind::DataSinkUnclassified,
                    &flow.id,
                    "the data sink carries no in-scope data classification",
                )
                .for_element(&flow.id),
            );
        }
        for target in unresolved {
            gaps.push(
                Gap::new(
                    GapKind::FlowClassificationUnresolved,
                    format!("{} -> {target}", flow.id),
                    "the flow carries a data-classification target outside the selected scope",
                )
                .for_element(&flow.id),
            );
        }
        if !carries.is_empty() && protecting.is_empty() {
            gaps.push(
                Gap::new(
                    GapKind::SecurityMeasuresUnstated,
                    &flow.id,
                    "classified data moves here and no control protects it",
                )
                .for_element(&flow.id),
            );
        }
    }
    body.push('\n');
}

#[implements("FR-249-AC-10")]
fn render_unmapped_clauses(
    controls: &[&Document],
    required_clauses: &[String],
    gaps: &mut Vec<Gap>,
) {
    let mapped = controls
        .iter()
        .flat_map(|control| mappings(control))
        .collect::<BTreeSet<_>>();
    for clause in required_clauses {
        if !mapped.contains(clause) {
            let clause_id = clause
                .rsplit_once(' ')
                .map_or(clause.as_str(), |(_, id)| id);
            gaps.push(
                Gap::new(
                    GapKind::ClauseWithoutControl,
                    clause,
                    "the clause is binding in a security-controls section and no control maps to it",
                )
                .for_clause(clause_id),
            );
        }
    }
}

/// `<set> <clause>` for each mapping, from the `Mappings` table, else the
/// frontmatter `mappings` list, in authored order without repeats.
fn mappings(control: &Document) -> Vec<String> {
    let mut pairs: Vec<(String, String)> = Vec::new();
    if let Some(table) = control.tables.get("Mappings") {
        let set_column = table.headers.iter().position(|header| header == "Set");
        let clause_column = table.headers.iter().position(|header| header == "Clause");
        if let (Some(set_column), Some(clause_column)) = (set_column, clause_column) {
            for row in &table.rows {
                if let (Some(set), Some(clause)) = (row.get(set_column), row.get(clause_column)) {
                    pairs.push((set.clone(), clause.clone()));
                }
            }
        }
    }
    if pairs.is_empty()
        && let Some(Value::Array(items)) = control.frontmatter.get("mappings")
    {
        for item in items {
            if let (Some(set), Some(clause)) = (
                item.get("set").and_then(Value::as_str),
                item.get("clause").and_then(Value::as_str),
            ) {
                pairs.push((set.to_owned(), clause.to_owned()));
            }
        }
    }
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for (set, clause) in pairs {
        let set = set.trim().trim_matches('`');
        let clause = clause.trim().trim_matches('`');
        if set.is_empty() || clause.is_empty() {
            continue;
        }
        let text = format!("{set} {clause}");
        if seen.insert(text.clone()) {
            out.push(text);
        }
    }
    out
}

/// The `Effectiveness` section's value, else the frontmatter member.
fn effectiveness(control: &Document) -> Option<String> {
    control
        .sections
        .get("Effectiveness")
        .and_then(|text| {
            text.lines()
                .map(|line| line.trim().trim_matches('`').trim())
                .find(|line| !line.is_empty())
                .map(str::to_owned)
        })
        .or_else(|| {
            control
                .frontmatter
                .get("effectiveness")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
}

fn edge_targets(document: &Document, relation: &str) -> Vec<String> {
    let mut targets = document
        .frontmatter
        .get("relationships")
        .and_then(Value::as_array)
        .map_or_else(
            || {
                document
                    .edges
                    .iter()
                    .filter(|(_, edge)| edge == relation)
                    .map(|(target, _)| target.clone())
                    .collect()
            },
            |relationships| {
                relationships
                    .iter()
                    .filter_map(|edge| {
                        let edge_relation = edge
                            .get("type")
                            .and_then(Value::as_str)
                            .unwrap_or("references");
                        (edge_relation == relation)
                            .then(|| edge.get("target").and_then(Value::as_str))
                            .flatten()
                            .map(str::to_owned)
                    })
                    .collect::<Vec<_>>()
            },
        );
    targets.sort_by(|left, right| crate::order::dossier_cmp(left, right));
    targets.dedup();
    targets
}

#[implements("FR-249-AC-12")]
fn resolve_targets(
    targets: &[String],
    available: &BTreeSet<&str>,
    member_identity: Option<&str>,
) -> (Vec<String>, Vec<String>) {
    let mut resolved = Vec::new();
    let mut unresolved = Vec::new();
    for target in targets {
        if let Some(id) = local_target_id(target, available, member_identity) {
            resolved.push(id);
        } else {
            unresolved.push(target.clone());
        }
    }
    resolved.sort_by(|left, right| crate::order::dossier_cmp(left, right));
    resolved.dedup();
    unresolved.sort_by(|left, right| crate::order::dossier_cmp(left, right));
    unresolved.dedup();
    (resolved, unresolved)
}

#[implements("FR-249-AC-12")]
fn local_target_id(
    target: &str,
    available: &BTreeSet<&str>,
    member_identity: Option<&str>,
) -> Option<String> {
    let id = if let Some(uri) = target.strip_prefix("ix://") {
        let parts = uri.split('/').collect::<Vec<_>>();
        if parts.len() < 2 || parts.iter().any(|part| !valid_target_component(part)) {
            return None;
        }
        if let Some(identity) = member_identity {
            let (org, repo) = identity.split_once('/')?;
            let mut parts = parts.iter();
            let (Some(org_target), Some(repo_target)) = (parts.next(), parts.next()) else {
                return None;
            };
            if !valid_target_component(org)
                || !valid_target_component(repo)
                || repo.contains('/')
                || parts.next().is_none()
                || !org_target.eq_ignore_ascii_case(org)
                || !repo_target.eq_ignore_ascii_case(repo)
            {
                return None;
            }
        }
        (*parts.last()?).to_owned()
    } else {
        if !valid_target_component(target) {
            return None;
        }
        target.to_owned()
    };
    available.contains(id.as_str()).then_some(id)
}

#[cfg(test)]
#[trace("FR-249-AC-12")]
#[test]
fn qualified_target_without_member_identity_uses_lexical_trailing_id() {
    let available = BTreeSet::from(["PERM-1"]);
    assert_eq!(
        local_target_id("ix://foreign/PERM-1", &available, None),
        Some("PERM-1".to_owned())
    );
}

fn valid_target_component(target: &str) -> bool {
    !target.is_empty()
        && !target
            .chars()
            .any(|character| matches!(character, '/' | '?' | '#') || character.is_whitespace())
}

fn title(document: &Document) -> String {
    document
        .frontmatter
        .get("title")
        .and_then(Value::as_str)
        .map_or_else(|| NOT_STATED.to_owned(), str::to_owned)
}

fn field_text(document: &Document, name: &str) -> String {
    match document.frontmatter.get(name) {
        Some(Value::String(value)) if !value.trim().is_empty() => value.clone(),
        Some(Value::Array(values)) => {
            let values = values.iter().filter_map(Value::as_str).collect::<Vec<_>>();
            if values.is_empty() {
                NOT_STATED.to_owned()
            } else {
                values.join(", ")
            }
        }
        _ => NOT_STATED.to_owned(),
    }
}

fn join_or_not_stated(values: &[String]) -> String {
    if values.is_empty() {
        NOT_STATED.to_owned()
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
    use quoin_quire::records::Table;
    use serde_json::{Map, json};

    fn document(id: &str, kind: &str, fields: Value, edges: &[(&str, &str)]) -> Document {
        Document {
            path: format!("spec/{id}.md").into(),
            id: id.to_owned(),
            kind: kind.to_owned(),
            frontmatter: match fields {
                Value::Object(fields) => fields,
                _ => Map::new(),
            },
            edges: edges
                .iter()
                .map(|(target, relation)| ((*target).to_owned(), (*relation).to_owned()))
                .collect(),
            tables: BTreeMap::new(),
            sections: BTreeMap::new(),
            raw: String::new(),
            contract: quoin_quire::records::Contract::NotChecked,
        }
    }

    fn control(
        id: &str,
        mappings: &[(&str, &str)],
        effectiveness: &str,
        edges: &[(&str, &str)],
    ) -> Document {
        let mut control = document(
            id,
            "control",
            json!({"title": format!("{id} title")}),
            edges,
        );
        if !mappings.is_empty() {
            control.tables.insert(
                "Mappings".to_owned(),
                Table {
                    headers: vec!["Set".to_owned(), "Clause".to_owned()],
                    rows: mappings
                        .iter()
                        .map(|(set, clause)| vec![(*set).to_owned(), (*clause).to_owned()])
                        .collect(),
                },
            );
        }
        control
            .sections
            .insert("Effectiveness".to_owned(), format!("`{effectiveness}`"));
        control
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

    fn audit_event() -> Document {
        document(
            "AUD-1",
            "audit_event",
            json!({"title": "Access decision", "source": "PART-1"}),
            &[],
        )
    }

    fn supporting_records() -> Vec<Document> {
        vec![
            document(
                "ROLE-1",
                "role",
                json!({"title": "Clinician"}),
                &[("PERM-1", "grants")],
            ),
            document(
                "PERM-1",
                "permission",
                json!({"title": "Read chart", "resource": "chart", "verb": "read"}),
                &[],
            ),
            audit_event(),
            document(
                "CLASS-PHI",
                "data_classification",
                json!({"title": "Health data", "level": "restricted", "regulated_categories": ["health"]}),
                &[],
            ),
            document(
                "CONN-1",
                "connection",
                json!({"title": "Guarded"}),
                &[("CLASS-PHI", "carries")],
            ),
        ]
    }

    #[trace("FR-249-AC-1")]
    #[test]
    fn a_mapped_assessed_control_with_a_requirement_renders_without_gaps() {
        let control = control(
            "CTRL-1",
            &[
                ("nist/sp800-53@5.2.0", "AC-3"),
                ("owasp/asvs@5.0.0", "V8.1.1"),
            ],
            "effective",
            &[("FR-1", "implements"), ("CONN-1", "protects")],
        );
        let generated = render_security_controls(&corpus(
            vec![control]
                .into_iter()
                .chain(supporting_records())
                .collect(),
        ))
        .unwrap();
        assert!(generated.body.contains(
            "| CTRL-1 | CTRL-1 title | nist/sp800-53@5.2.0 AC-3, owasp/asvs@5.0.0 V8.1.1 | effective | not stated | FR-1 | not stated | CONN-1 |"
        ));
        assert!(generated.gaps.is_empty(), "{:?}", generated.gaps);
    }

    #[trace("FR-249-AC-13")]
    #[test]
    fn governed_assets_render_as_the_inventory_as_written() {
        let mut laptop = document(
            "LAPTOP",
            "governed_asset",
            json!({
                "title": "Engineering laptop",
                "asset_kind": "endpoint",
                "location": "device-inventory",
                "criticality": "high",
                "lifecycle": "in-use"
            }),
            &[],
        );
        laptop.tables.insert(
            "Relationships".to_owned(),
            Table {
                headers: ["Name", "Verb", "Target", "Multiplicity"]
                    .map(str::to_owned)
                    .to_vec(),
                rows: vec![
                    [
                        "owner",
                        "owned_by_unit",
                        "ix://example-org/example-kb/UNIT",
                        "1",
                    ]
                    .map(str::to_owned)
                    .to_vec(),
                ],
            },
        );
        let bare = document(
            "REPO",
            "governed_asset",
            json!({"asset_kind": "repository"}),
            &[],
        );
        let mut records = supporting_records();
        records.push(control(
            "CTRL-1",
            &[("nist/sp800-53@5.2.0", "CM-8")],
            "effective",
            &[("FR-1", "implements"), ("CONN-1", "protects")],
        ));
        records.extend([laptop, bare]);
        let generated = render_security_controls(&corpus(records)).unwrap();
        assert!(generated.body.contains(
            "| LAPTOP | Engineering laptop | endpoint | device-inventory | high | in-use | ix://example-org/example-kb/UNIT |"
        ), "{}", generated.body);
        assert!(generated.body.contains(
            "| REPO | not stated | repository | not stated | not stated | not stated | not stated |"
        ));
        assert_eq!(generated.gaps.len(), 0, "{:?}", generated.gaps);
    }

    #[trace("FR-249-AC-2")]
    #[trace("FR-249-AC-9")]
    #[test]
    fn an_empty_scope_reports_absent_required_record_classes() {
        let generated = render_security_controls(&corpus(Vec::new())).unwrap();
        assert_eq!(
            kinds_and_subjects(&generated),
            [
                ("no_security_control", DOCUMENT_ID.to_owned()),
                ("no_role", DOCUMENT_ID.to_owned()),
                ("no_permission", DOCUMENT_ID.to_owned()),
                ("no_audit_event", DOCUMENT_ID.to_owned()),
                ("no_data_flow", DOCUMENT_ID.to_owned()),
            ]
        );
        assert!(
            generated
                .body
                .contains("## Controls\n\nNone in the selected scope.")
        );
        assert!(
            generated
                .gaps
                .windows(2)
                .all(|pair| pair[0].gap_kind.position() < pair[1].gap_kind.position())
        );
    }

    #[trace("FR-249-AC-3")]
    #[test]
    fn an_unmapped_unassessed_control_without_a_requirement_has_three_gaps() {
        let control = control("CTRL-2", &[], "not_assessed", &[("CONN-1", "protects")]);
        let generated = render_security_controls(&corpus(
            vec![control]
                .into_iter()
                .chain(supporting_records())
                .collect(),
        ))
        .unwrap();
        assert_eq!(
            kinds_and_subjects(&generated),
            [
                ("control_unmapped", "CTRL-2".to_owned()),
                ("control_effectiveness_unassessed", "CTRL-2".to_owned()),
                ("control_without_requirement", "CTRL-2".to_owned()),
            ]
        );
    }

    #[trace("FR-249-AC-1")]
    #[test]
    fn frontmatter_mappings_and_effectiveness_are_read_when_no_section_exists() {
        let control = document(
            "CTRL-3",
            "control",
            json!({
                "title": "Frontmatter control",
                "effectiveness": "partially_effective",
                "mappings": [{"set": "nist/sp800-53@5.2.0", "clause": "AU-2"}]
            }),
            &[("POL-1", "implements"), ("CONN-1", "protects")],
        );
        let generated = render_security_controls(&corpus(
            vec![control]
                .into_iter()
                .chain(supporting_records())
                .collect(),
        ))
        .unwrap();
        assert!(
            generated
                .body
                .contains("nist/sp800-53@5.2.0 AU-2 | partially_effective")
        );
        assert!(generated.gaps.is_empty(), "{:?}", generated.gaps);
    }

    #[trace("FR-249-AC-4")]
    #[test]
    fn roles_and_permissions_report_what_is_not_granted() {
        let generated = render_security_controls(&corpus(vec![
            control(
                "CTRL-1",
                &[("s/a@1", "X")],
                "effective",
                &[("FR-1", "implements"), ("CONN-1", "protects")],
            ),
            audit_event(),
            document(
                "ROLE-1",
                "role",
                json!({"title": "Clinician"}),
                &[("PERM-1", "grants")],
            ),
            document("ROLE-2", "role", json!({"title": "Visitor"}), &[]),
            document(
                "PERM-1",
                "permission",
                json!({"title": "Read chart", "resource": "chart", "verb": "read"}),
                &[],
            ),
            document(
                "PERM-2",
                "permission",
                json!({"title": "Delete chart"}),
                &[],
            ),
            document(
                "CLASS-1",
                "data_classification",
                json!({"title": "Internal"}),
                &[],
            ),
            document(
                "CONN-1",
                "connection",
                json!({"title": "Guarded"}),
                &[("CLASS-1", "carries")],
            ),
        ]))
        .unwrap();
        assert!(
            generated
                .body
                .contains("| PERM-1 | Read chart | chart | read | ROLE-1 |")
        );
        assert_eq!(
            kinds_and_subjects(&generated),
            [
                ("role_without_permission", "ROLE-2".to_owned()),
                ("permission_ungranted", "PERM-2".to_owned()),
            ]
        );
    }

    #[trace("FR-249-AC-5")]
    #[test]
    fn flows_report_missing_classification_and_missing_protection() {
        let generated = render_security_controls(&corpus(vec![
            control("CTRL-1", &[("s/a@1", "X")], "effective", &[("FR-1", "implements"), ("CONN-3", "protects")]),
            document("ROLE-1", "role", json!({"title": "Clinician"}), &[("PERM-1", "grants")]),
            document("PERM-1", "permission", json!({"title": "Read chart"}), &[]),
            audit_event(),
            document("CLASS-PHI", "data_classification", json!({"title": "Health data", "level": "restricted", "regulated_categories": ["health"]}), &[]),
            document("CONN-1", "connection", json!({"title": "Unlabelled"}), &[]),
            document("CONN-2", "connection", json!({"title": "Open"}), &[("CLASS-PHI", "carries")]),
            document("CONN-3", "connection", json!({"title": "Guarded"}), &[("CLASS-PHI", "carries")]),
        ]))
        .unwrap();
        assert!(
            generated
                .body
                .contains("| CONN-3 | connection | Guarded | CLASS-PHI | CTRL-1 |")
        );
        assert!(
            generated
                .body
                .contains("| CLASS-PHI | Health data | restricted | health |")
        );
        assert_eq!(
            kinds_and_subjects(&generated),
            [
                ("connection_unclassified", "CONN-1".to_owned()),
                ("security_measures_unstated", "CONN-2".to_owned()),
            ]
        );
    }

    #[trace("FR-249-AC-8")]
    #[trace("FR-249-AC-12")]
    #[test]
    fn unresolved_grant_and_flow_targets_are_not_rendered_as_resolved() {
        let generated = render_security_controls(&corpus(vec![
            control(
                "CTRL-1",
                &[("s/a@1", "X")],
                "effective",
                &[("FR-1", "implements"), ("CONN-1", "protects")],
            ),
            audit_event(),
            document(
                "ROLE-1",
                "role",
                json!({"title": "Clinician"}),
                &[("PERM-MISSING", "grants")],
            ),
            document("PERM-1", "permission", json!({"title": "Read chart"}), &[]),
            document(
                "CONN-1",
                "connection",
                json!({"title": "Guarded"}),
                &[("CLASS-MISSING", "carries")],
            ),
        ]))
        .unwrap();
        assert!(
            generated
                .body
                .contains("| ROLE-1 | Clinician | not stated |")
        );
        assert!(
            generated
                .body
                .contains("| CONN-1 | connection | Guarded | not stated | CTRL-1 |")
        );
        assert!(
            generated
                .gaps
                .iter()
                .any(|gap| gap.gap_kind.as_str() == "role_permission_unresolved")
        );
        assert!(
            generated
                .gaps
                .iter()
                .any(|gap| gap.gap_kind.as_str() == "flow_classification_unresolved")
        );
        assert!(
            generated
                .gaps
                .iter()
                .any(|gap| gap.gap_kind.as_str() == "connection_unclassified")
        );
    }

    #[trace("FR-249-AC-8")]
    #[test]
    fn repository_qualified_targets_do_not_collapse_to_same_id_records() {
        let grant = "ix://agent-ix/other-repo/PERM-1";
        let carried = "ix://agent-ix/other-repo/CLASS-1";
        let local_grant = "ix://CUSTOMER/APP/spec/PERM-1";
        let local_carried = "ix://customer/app/contracts/CLASS-1";
        let malformed_grant = "ix://customer//PERM-1";
        let malformed_carried = "ix://customer/app/CLASS-1?query";
        let generated = render_security_controls_with_clauses(
            &corpus(vec![
                control(
                    "CTRL-1",
                    &[("s/a@1", "X")],
                    "effective",
                    &[("FR-1", "implements"), ("CONN-2", "protects")],
                ),
                audit_event(),
                document(
                    "ROLE-1",
                    "role",
                    json!({
                        "title": "Clinician",
                        "relationships": [{"target": grant, "type": "grants"}]
                    }),
                    &[("PERM-1", "grants")],
                ),
                document(
                    "ROLE-2",
                    "role",
                    json!({
                        "title": "Local clinician",
                        "relationships": [
                            {"target": "PERM-1", "type": "grants"},
                            {"target": local_grant, "type": "grants"}
                        ]
                    }),
                    &[("PERM-1", "grants")],
                ),
                document(
                    "ROLE-3",
                    "role",
                    json!({
                        "title": "Malformed clinician",
                        "relationships": [{"target": malformed_grant, "type": "grants"}]
                    }),
                    &[("PERM-1", "grants")],
                ),
                document("PERM-1", "permission", json!({"title": "Read chart"}), &[]),
                document(
                    "CLASS-1",
                    "data_classification",
                    json!({"title": "Internal"}),
                    &[],
                ),
                document(
                    "CONN-1",
                    "connection",
                    json!({
                        "title": "Guarded",
                        "relationships": [{"target": carried, "type": "carries"}]
                    }),
                    &[("CLASS-1", "carries")],
                ),
                document(
                    "CONN-2",
                    "connection",
                    json!({
                        "title": "Locally qualified",
                        "relationships": [{"target": local_carried, "type": "carries"}]
                    }),
                    &[("CLASS-1", "carries")],
                ),
                document(
                    "CONN-3",
                    "connection",
                    json!({
                        "title": "Malformed qualification",
                        "relationships": [{"target": malformed_carried, "type": "carries"}]
                    }),
                    &[("CLASS-1", "carries")],
                ),
            ]),
            &[],
            Some("customer/app"),
        )
        .unwrap();

        assert!(
            generated
                .body
                .contains("| ROLE-1 | Clinician | not stated |")
        );
        assert!(
            generated
                .body
                .contains("| ROLE-2 | Local clinician | PERM-1 |")
        );
        assert!(
            generated
                .body
                .contains("| ROLE-3 | Malformed clinician | not stated |")
        );
        assert!(
            generated
                .body
                .contains("| PERM-1 | Read chart | not stated | not stated | ROLE-2 |")
        );
        assert!(
            generated
                .body
                .contains("| CONN-1 | connection | Guarded | not stated | not stated |")
        );
        assert!(
            generated
                .body
                .contains("| CONN-2 | connection | Locally qualified | CLASS-1 | CTRL-1 |")
        );
        assert!(generated.body.contains(
            "| CONN-3 | connection | Malformed qualification | not stated | not stated |"
        ));
        assert!(generated.gaps.iter().any(|gap| {
            gap.gap_kind == GapKind::RolePermissionUnresolved
                && gap.subject == format!("ROLE-1 -> {grant}")
        }));
        assert!(generated.gaps.iter().any(|gap| {
            gap.gap_kind == GapKind::RolePermissionUnresolved
                && gap.subject == format!("ROLE-3 -> {malformed_grant}")
        }));
        assert!(generated.gaps.iter().any(|gap| {
            gap.gap_kind == GapKind::FlowClassificationUnresolved
                && gap.subject == format!("CONN-1 -> {carried}")
        }));
        assert!(generated.gaps.iter().any(|gap| {
            gap.gap_kind == GapKind::FlowClassificationUnresolved
                && gap.subject == format!("CONN-3 -> {malformed_carried}")
        }));
    }

    #[trace("FR-249-AC-10")]
    #[test]
    fn binding_clause_without_control_mapping_is_a_gap() {
        let records = corpus(
            vec![control(
                "CTRL-1",
                &[("set/a@1", "A")],
                "effective",
                &[("FR-1", "implements"), ("CONN-1", "protects")],
            )]
            .into_iter()
            .chain(supporting_records())
            .collect(),
        );
        let generated = render_security_controls_with_clauses(
            &records,
            &["set/a@1 A".to_owned(), "set/a@1 B".to_owned()],
            None,
        )
        .unwrap();
        assert_eq!(
            generated
                .gaps
                .iter()
                .map(|gap| gap.gap_kind.as_str())
                .collect::<Vec<_>>(),
            ["clause_without_control"]
        );
        assert_eq!(generated.gaps[0].subject, "set/a@1 B");
    }

    #[trace("FR-249-AC-6")]
    #[test]
    fn output_is_deterministic_and_in_dossier_id_order() {
        let records = || {
            let controls = vec![
                control(
                    "CTRL-10",
                    &[("s/a@1", "X")],
                    "effective",
                    &[("FR-1", "implements"), ("CONN-1", "protects")],
                ),
                control(
                    "CTRL-2",
                    &[("s/a@1", "Y")],
                    "effective",
                    &[("FR-1", "implements"), ("CONN-1", "protects")],
                ),
            ];
            corpus(controls.into_iter().chain(supporting_records()).collect())
        };
        let first = render_security_controls(&records()).unwrap();
        let second = render_security_controls(&records()).unwrap();
        assert_eq!(first.body, second.body);
        let two = first.body.find("| CTRL-2 |").unwrap();
        let ten = first.body.find("| CTRL-10 |").unwrap();
        assert!(two < ten);
    }

    #[test]
    fn a_malformed_record_is_a_source_failure() {
        let mut records = corpus(Vec::new());
        records
            .malformed
            .push(std::path::PathBuf::from("spec/broken.md"));
        let failure = render_security_controls(&records).err().unwrap();
        assert_eq!(failure.source, "security-controls records");
    }
}
