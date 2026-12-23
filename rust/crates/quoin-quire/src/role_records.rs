// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The two records of the role independence report (FR-299): a `release_roles`
//! document and the `independence_policy` it references, each as
//! `quire extract --semantic` gives it.

mod accounting;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use ix_trace_rs::implements;
use quire_rs::semantic::{
    BundleIndex, ConstructReferences, RelationVocabulary, RequiredSections, SemanticContext,
    SemanticSeverity,
};
use quire_rs::{LoadedDocument, Registry, WalkOptions, load_repo_with};
use serde_json::Value;

use crate::ids::ScopeRoot;
use crate::modules::ModuleSelection;

const ROLES: &str = "release_roles";
const POLICY: &str = "independence_policy";
const REFERENCES: &str = "references";

/// The records and where they were read, relative to the scope.
#[derive(Debug, Clone, PartialEq)]
pub struct RoleRecords {
    /// The record of the `release_roles` document.
    pub roles: Value,
    /// The record of the `independence_policy` document.
    pub policy: Value,
    /// The `release_roles` document.
    pub roles_path: PathBuf,
    /// The `independence_policy` document.
    pub policy_path: PathBuf,
}

/// Why the records cannot be read in full.
#[derive(Debug, thiserror::Error)]
pub enum RoleRecordError {
    /// The scope or the modules did not load.
    #[error(transparent)]
    Load(#[from] crate::Error),
    /// A document or its policy reference is refused.
    #[error("{0}")]
    Refused(String),
}

fn refused(message: impl Into<String>) -> RoleRecordError {
    RoleRecordError::Refused(message.into())
}

/// Read the records of `document` and of the policy it references, from the
/// documents below `<scope>/spec`. `repository` is the `<org>/<repo>` of the
/// scope.
///
/// # Errors
/// When the modules do not load, a document fails validation or extraction, or
/// the reference does not name exactly one policy.
#[implements("FR-299-AC-6")]
pub fn read(
    scope: &Path,
    selection: &ModuleSelection,
    repository: &str,
    document: &Path,
) -> Result<RoleRecords, RoleRecordError> {
    let root = ScopeRoot::open(scope)?;
    let document_root = root.document_root()?;
    let registry = selection.resolve(&root, &mut Vec::new())?;
    let loaded = load_repo_with(&document_root, &WalkOptions::default());
    let wanted = document
        .canonicalize()
        .map_err(|error| refused(format!("{}: {error}", document.display())))?;
    let roles = loaded
        .documents
        .iter()
        .find(|found| found.path.canonicalize().is_ok_and(|path| path == wanted))
        .ok_or_else(|| {
            refused(format!(
                "{} is not a document below {}",
                document.display(),
                document_root.display()
            ))
        })?;
    let bundle = bundle(&registry, repository, &loaded.documents);
    let roles_record = record(&registry, repository, &bundle, &root, roles, ROLES)?;
    let policy = referenced(roles, repository, &loaded.documents)?;
    let release = release_of(&roles_record);
    for other in &loaded.documents {
        if other.concept_type() != Some(ROLES) || other.path == roles.path {
            continue;
        }
        let other_record = record(&registry, repository, &bundle, &root, other, ROLES)?;
        if release_of(&other_record) == release {
            return Err(refused(format!(
                "{} and {} are both {ROLES} documents for one release of one product",
                shown(&root, &roles.path).display(),
                shown(&root, &other.path).display()
            )));
        }
    }
    Ok(RoleRecords {
        roles: roles_record,
        policy: record(&registry, repository, &bundle, &root, policy, POLICY)?,
        roles_path: shown(&root, &roles.path),
        policy_path: shown(&root, &policy.path),
    })
}

/// The product and the release of a `release_roles` record, without regard to
/// case and spacing.
#[implements("FR-299-AC-11")]
fn release_of(record: &Value) -> [String; 2] {
    ["product", "release"].map(|member| {
        record
            .get("release")
            .and_then(|release| release.get(member))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
    })
}

fn shown(root: &ScopeRoot, path: &Path) -> PathBuf {
    path.canonicalize()
        .ok()
        .and_then(|path| {
            path.strip_prefix(root.as_path())
                .map(Path::to_path_buf)
                .ok()
        })
        .unwrap_or_else(|| path.to_path_buf())
}

fn bundle(registry: &Registry, repository: &str, documents: &[LoadedDocument]) -> BundleIndex {
    let mut bundle = BundleIndex::from_documents(
        repository,
        documents
            .iter()
            .filter_map(|document| Some((document.frontmatter()?, document.raw()))),
        registry.semantic_modules().map(|(_, module)| module),
    );
    // Artifact kinds can be declared by `type` alone.
    for artifact in &mut bundle.artifacts {
        if let Some(document) = documents.iter().find(|document| document.id == artifact.id) {
            artifact.object = artifact
                .object
                .take()
                .or_else(|| document.concept_type().map(str::to_string));
        }
    }
    bundle
}

/// The one `independence_policy` that the frontmatter of `roles` references.
fn referenced<'a>(
    roles: &LoadedDocument,
    repository: &str,
    documents: &'a [LoadedDocument],
) -> Result<&'a LoadedDocument, RoleRecordError> {
    let targets: Vec<&str> = roles
        .frontmatter()
        .and_then(|frontmatter| frontmatter.get("relationships"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|row| row.get("type").and_then(Value::as_str) == Some(REFERENCES))
        .filter_map(|row| row.get("target").and_then(Value::as_str))
        .collect();
    let [target] = targets.as_slice() else {
        return Err(refused(format!(
            "{} has {} `{REFERENCES}` relationships; it needs one, to its {POLICY}",
            roles.id,
            targets.len()
        )));
    };
    let id = match target.strip_prefix("ix://") {
        Some(address) => address
            .strip_prefix(repository)
            .and_then(|rest| rest.strip_prefix('/'))
            .map(|rest| rest.strip_prefix("spec/").unwrap_or(rest)),
        None => Some(*target),
    };
    let found: Vec<&LoadedDocument> = documents
        .iter()
        .filter(|document| {
            Some(document.id.as_str()) == id && document.concept_type() == Some(POLICY)
        })
        .collect();
    match found.as_slice() {
        [policy] => Ok(policy),
        _ => Err(refused(format!(
            "{} references `{target}`, and {} {POLICY} documents of {repository} have that id",
            roles.id,
            found.len()
        ))),
    }
}

/// Validate one document and extract its semantic record.
fn record(
    registry: &Registry,
    repository: &str,
    bundle: &BundleIndex,
    root: &ScopeRoot,
    document: &LoadedDocument,
    kind: &str,
) -> Result<Value, RoleRecordError> {
    let path = shown(root, &document.path).display().to_string();
    if document.concept_type() != Some(kind) {
        return Err(refused(format!("{path} is not a {kind} document")));
    }
    let archetype = registry
        .archetype(kind)
        .ok_or_else(|| refused(format!("no loaded module declares the type {kind}")))?;
    let module = registry
        .semantic_module(&archetype.module)
        .ok_or_else(|| refused(format!("the type {kind} has no semantic contract")))?;
    let text = document.raw();
    let checked = quire_rs::validate_document_in_indexed_bundle(
        registry, archetype, text, repository, None, bundle,
    );
    if !checked.errors.is_empty() {
        let messages: Vec<String> = checked
            .errors
            .iter()
            .map(|error| format!("{path}: {}", error.message))
            .collect();
        return Err(refused(messages.join("\n")));
    }
    let mut context = SemanticContext::new(module.clone(), path.clone(), bundle.clone())
        .with_source_identity(format!("ix://{repository}/spec"))
        .with_object_type(&archetype.name)
        .with_relation_vocabulary(RelationVocabulary::from_registry(registry, archetype));
    if let Some(references) = archetype
        .construct()
        .and_then(ConstructReferences::from_construct)
    {
        context = context.with_construct_references(references);
    }
    if let Some(schema) = archetype.data_schema.as_deref() {
        let empty = BTreeMap::new();
        context = context.with_data_schema(schema).with_record_schema(
            schema,
            archetype.data_schema_documents.as_deref().unwrap_or(&empty),
        );
    }
    let mut required = RequiredSections::default();
    if let Some(dsl) = archetype.body_extraction() {
        context = context.with_body_extraction(dsl);
        required = RequiredSections::from_extraction(dsl);
    }
    let extraction = quire_rs::extract_semantic(text, &context, &required);
    let errors: Vec<String> = extraction
        .diagnostics
        .iter()
        .filter(|diagnostic| matches!(diagnostic.severity, SemanticSeverity::Error))
        .map(|diagnostic| format!("{path}: {}: {}", diagnostic.code, diagnostic.message))
        .collect();
    if !errors.is_empty() {
        return Err(refused(errors.join("\n")));
    }
    if let Some(dsl) = archetype.body_extraction() {
        let sources = extraction.record_sources.as_deref().unwrap_or_default();
        accounting::refuse_unread_rows(text, dsl, sources)
            .map_err(|message| refused(format!("{path}:{message}")))?;
    }
    let record = extraction
        .record
        .ok_or_else(|| refused(format!("{path} gives no record")))?;
    serde_json::to_value(record).map_err(|error| refused(format!("{path}: {error}")))
}
