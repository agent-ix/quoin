// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `data_schema` by emitted-schema path (FR-073, issue #293).
//!
//! Port of `src/semantic/data-schema.ts`. An object type under a module with a
//! `semantic` block references its emitted JSON Schema as
//! `{ schema: <module-relative .json> }`. Quoin resolves the reference at
//! `quoin module install`: the file must sit inside the module root (no `..`,
//! no symlink escape), be a JSON Schema 2020-12 document with an `$id`, and
//! every `$ref` it carries must resolve inside the shipped bundle or the
//! vendored semantic-core bundle. **No
//! network read, ever.**

use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};

use agent_ix_semantic_schema::semantic_core_by_uri;
use ix_trace_rs::implements;
use serde_json::Value;

use crate::contract::SEMANTIC_CORE_BASE;
use crate::diagnostic::{DiagnosticCode, SemanticDiagnostic};
use crate::ids::{ObjectTypeName, PackageIdentity};

const PACKAGE_BASE: &str = "https://schemas.agent-ix.org/";
const DIALECT_2020_12: &str = "https://json-schema.org/draft/2020-12/schema";

/// Which of the two `data_schema` forms a value is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataSchemaForm {
    /// A JSON Schema written into the manifest.
    Inline,
    /// A `{ schema }` pointer at a shipped file.
    Reference,
    /// Neither — the value is refused.
    Invalid,
}

impl DataSchemaForm {
    /// The wire spelling the TypeScript uses.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Inline => "inline",
            Self::Reference => "reference",
            Self::Invalid => "invalid",
        }
    }
}

/// The `$ref` URLs one schema file of a type's bundle carries.
///
/// `type_name` is the file's type name (the file name stem, FR-075), so the
/// type-level import graph can name the file as `<org>/<repo>#<type_name>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileRefs {
    /// The file's type name.
    pub type_name: String,
    /// Every `$ref` URL in the file, fragment removed, empty ones dropped.
    pub urls: Vec<String>,
}

/// The schema base `https://schemas.agent-ix.org/<org>/<repo>/` of a package.
#[must_use]
pub fn schema_base(package: &PackageIdentity) -> String {
    format!("{PACKAGE_BASE}{}/{}/", package.org(), package.repo())
}

/// The type name a `$ref` URL or schema path names (FR-075): the final path
/// segment with a trailing `.json` removed and then a trailing `.schema`
/// removed if present. A `#fragment` is ignored.
#[must_use]
pub fn ref_type_name(reference: &str) -> &str {
    let without_fragment = reference.split('#').next().unwrap_or("");
    let segment = without_fragment.rsplit('/').next().unwrap_or("");
    let stem = segment.strip_suffix(".json").unwrap_or(segment);
    stem.strip_suffix(".schema").unwrap_or(stem)
}

/// The result of resolving one object type's `data_schema`.
#[derive(Debug, Clone)]
pub struct ResolvedDataSchema {
    /// `<section>[<type>].data_schema`, the locus every diagnostic hangs off.
    pub locus: String,
    /// The `$ref`s of the type's own schemas, one entry per file.
    pub file_refs: Vec<FileRefs>,
    /// Which form was resolved. `Invalid` inputs report as `Inline`, matching
    /// the TypeScript, so a caller counting reference-form exports is not
    /// misled into thinking a malformed value was a reference.
    pub kind: DataSchemaForm,
    /// The parsed schema document (inline object, or referenced file).
    pub schema: Option<Value>,
    /// Everything the resolution found wrong.
    pub diagnostics: Vec<SemanticDiagnostic>,
}

/// What a `data_schema` is resolved against.
#[derive(Debug, Clone)]
pub struct ResolveContext {
    /// The module's root directory.
    pub module_root: PathBuf,
    /// `<org>/<repo>` from `semantic.package`.
    pub package_identity: PackageIdentity,
    /// The manifest section declaring the type: `object_types` or
    /// `artifact_types`.
    pub section: &'static str,
    /// The object type being resolved.
    pub object_type: ObjectTypeName,
    /// The packages `semantic.imports` declares; a `$ref` under one of their
    /// schema bases is judged against the provider, not shipped here.
    pub imports: Vec<PackageIdentity>,
    /// The directory holding the vendored semantic-core bundle.
    pub semantic_core_dir: PathBuf,
}

impl ResolveContext {
    /// `<section>[<name>].data_schema`, the locus every diagnostic hangs off.
    #[must_use]
    pub fn locus(&self) -> String {
        format!("{}[{}].data_schema", self.section, self.object_type)
    }

    /// The base URI a shipped schema's `$id` must sit under.
    #[must_use]
    pub fn package_base(&self) -> String {
        schema_base(&self.package_identity)
    }
}

/// Classify a `data_schema` value: inline object, reference, or ambiguous.
#[must_use]
pub fn classify_data_schema(
    value: &Value,
    locus: &str,
) -> (DataSchemaForm, Vec<SemanticDiagnostic>) {
    let Some(object) = value.as_object() else {
        return (
            DataSchemaForm::Invalid,
            vec![SemanticDiagnostic::error(
                DiagnosticCode::DataSchemaShape,
                locus,
                "data_schema must be an object",
            )],
        );
    };
    if !object.contains_key("schema") {
        return (DataSchemaForm::Inline, Vec::new());
    }
    let extra: Vec<&str> = object
        .keys()
        .filter(|k| k.as_str() != "schema")
        .map(String::as_str)
        .collect();
    if !extra.is_empty() {
        return (
            DataSchemaForm::Invalid,
            vec![SemanticDiagnostic::error(
                DiagnosticCode::DataSchemaAmbiguous,
                locus,
                format!(
                    "data_schema mixes the reference form with other keys ({})",
                    extra.join(", ")
                ),
            )],
        );
    }
    (DataSchemaForm::Reference, Vec::new())
}

/// True when `candidate` resolves — through symlinks — strictly inside `root`.
fn inside_root(root: &Path, candidate: &Path) -> bool {
    let Ok(real_root) = std::fs::canonicalize(root) else {
        return false;
    };
    let real = std::fs::canonicalize(candidate).unwrap_or_else(|_| absolutize(candidate));
    match real.strip_prefix(&real_root) {
        Ok(rest) => rest.components().next().is_some(),
        Err(_) => false,
    }
}

/// `path::resolve` without touching the filesystem.
fn absolutize(path: &Path) -> PathBuf {
    let mut out = if path.is_absolute() {
        PathBuf::new()
    } else {
        std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/"))
    };
    for component in path.components() {
        match component {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other),
        }
    }
    out
}

/// Every `$ref` string anywhere in a document, in document order.
fn collect_refs(node: &Value, out: &mut Vec<String>) {
    match node {
        Value::Array(items) => {
            for item in items {
                collect_refs(item, out);
            }
        }
        Value::Object(map) => {
            if let Some(Value::String(reference)) = map.get("$ref") {
                out.push(reference.clone());
            }
            for value in map.values() {
                collect_refs(value, out);
            }
        }
        _ => {}
    }
}

/// Reference URLs with the fragment removed; fragment-only references drop out.
fn ref_urls(refs: &[String]) -> Vec<String> {
    refs.iter()
        .map(|r| r.split('#').next().unwrap_or(""))
        .filter(|url| !url.is_empty())
        .map(str::to_owned)
        .collect()
}

/// True when `path` carries a `..` segment, under either separator.
fn has_parent_segment(path: &str) -> bool {
    path.split(['\\', '/']).any(|segment| segment == "..")
}

/// Resolve one object type's `data_schema` per FR-073.
///
/// `semantic_block_present` gates the FR-073 migration warning: an inline
/// schema is only advisory under a module that has opted into the semantic
/// contract.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn resolve_data_schema(
    value: &Value,
    ctx: &ResolveContext,
    semantic_block_present: bool,
) -> ResolvedDataSchema {
    let locus = ctx.locus();
    let (form, classified) = classify_data_schema(value, &locus);
    match form {
        DataSchemaForm::Invalid => {
            return ResolvedDataSchema {
                locus,
                file_refs: Vec::new(),
                kind: DataSchemaForm::Inline,
                schema: None,
                diagnostics: classified,
            };
        }
        DataSchemaForm::Inline => {
            let diagnostics = if semantic_block_present {
                vec![SemanticDiagnostic::warning(
                    DiagnosticCode::InlineDataSchema,
                    &locus,
                    format!(
                        "object type {} still carries an inline data_schema; migrate to \
                         {{ schema }} referencing the module's emitted schema \
                         (FR-073, FR-074)",
                        ctx.object_type
                    ),
                )]
            } else {
                Vec::new()
            };
            let mut refs = Vec::new();
            collect_refs(value, &mut refs);
            return ResolvedDataSchema {
                locus,
                file_refs: vec![FileRefs {
                    type_name: ctx.object_type.as_str().to_owned(),
                    urls: ref_urls(&refs),
                }],
                kind: DataSchemaForm::Inline,
                schema: Some(value.clone()),
                diagnostics,
            };
        }
        DataSchemaForm::Reference => {}
    }

    let mut diagnostics: Vec<SemanticDiagnostic> = Vec::new();
    let reference = value
        .as_object()
        .map_or(&serde_json::Map::new(), |m| m)
        .clone();

    let fail = |diagnostics: Vec<SemanticDiagnostic>| ResolvedDataSchema {
        locus: locus.clone(),
        file_refs: Vec::new(),
        kind: DataSchemaForm::Reference,
        schema: None,
        diagnostics,
    };

    let schema_path = reference
        .get("schema")
        .and_then(Value::as_str)
        .unwrap_or("");
    if schema_path.is_empty() {
        diagnostics.push(SemanticDiagnostic::error(
            DiagnosticCode::DataSchemaPath,
            format!("{locus}.schema"),
            "schema must be a module-relative path",
        ));
        return fail(diagnostics);
    }

    if Path::new(schema_path).is_absolute() || has_parent_segment(schema_path) {
        diagnostics.push(SemanticDiagnostic::error(
            DiagnosticCode::DataSchemaEscape,
            format!("{locus}.schema"),
            format!("schema path escapes the module root: {schema_path}"),
        ));
        return fail(diagnostics);
    }

    let file = ctx.module_root.join(schema_path);
    if !file.exists() {
        diagnostics.push(SemanticDiagnostic::error(
            DiagnosticCode::DataSchemaMissing,
            format!("{locus}.schema"),
            format!("schema file is missing: {schema_path}"),
        ));
        return fail(diagnostics);
    }
    if !inside_root(&ctx.module_root, &file) {
        diagnostics.push(SemanticDiagnostic::error(
            DiagnosticCode::DataSchemaEscape,
            format!("{locus}.schema"),
            format!("schema path escapes the module root by symlink: {schema_path}"),
        ));
        return fail(diagnostics);
    }

    let bytes = match std::fs::read(&file) {
        Ok(bytes) => bytes,
        Err(error) => {
            diagnostics.push(SemanticDiagnostic::error(
                DiagnosticCode::DataSchemaUnreadable,
                format!("{locus}.schema"),
                format!("schema file is unreadable: {schema_path} ({error})"),
            ));
            return fail(diagnostics);
        }
    };

    let Ok(parsed) = serde_json::from_slice::<Value>(&bytes) else {
        diagnostics.push(SemanticDiagnostic::error(
            DiagnosticCode::DataSchemaNotJson,
            format!("{locus}.schema"),
            format!("schema file is not JSON: {schema_path}"),
        ));
        return fail(diagnostics);
    };

    let declared_id = parsed.as_object().and_then(|m| m.get("$id"));
    let Some(Value::String(_)) = declared_id else {
        diagnostics.push(SemanticDiagnostic::error(
            DiagnosticCode::DataSchemaNotSchema,
            format!("{locus}.schema"),
            format!("schema file is not a JSON Schema document with an $id: {schema_path}"),
        ));
        return fail(diagnostics);
    };

    let base = ctx.package_base();
    let leaf = schema_path.rsplit('/').next().unwrap_or(schema_path);

    let dialect = parsed.as_object().and_then(|m| m.get("$schema"));
    if dialect.and_then(Value::as_str) != Some(DIALECT_2020_12) {
        diagnostics.push(SemanticDiagnostic::error(
            DiagnosticCode::DataSchemaNotSchema,
            format!("{locus}.schema"),
            format!("schema file does not declare JSON Schema 2020-12: {schema_path}"),
        ));
        return fail(diagnostics);
    }

    let mut walker = RefWalker {
        ctx,
        locus: &locus,
        base: &base,
        schema_dir: file.parent().unwrap_or(&ctx.module_root).to_path_buf(),
        visited: BTreeSet::new(),
        stack: Vec::new(),
        diagnostics: Vec::new(),
        file_refs: Vec::new(),
        imported_bases: ctx.imports.iter().map(schema_base).collect(),
    };
    walker.walk(&parsed, &format!("module/{leaf}"));
    diagnostics.extend(walker.diagnostics);
    let file_refs = walker.file_refs;

    ResolvedDataSchema {
        locus,
        file_refs,
        kind: DataSchemaForm::Reference,
        schema: Some(parsed),
        diagnostics,
    }
}

/// Walks `$ref` edges within the shipped bundle and the vendored semantic-core
/// bundle, refusing anything that leaves them.
struct RefWalker<'a> {
    ctx: &'a ResolveContext,
    locus: &'a str,
    base: &'a str,
    schema_dir: PathBuf,
    visited: BTreeSet<String>,
    stack: Vec<String>,
    diagnostics: Vec<SemanticDiagnostic>,
    file_refs: Vec<FileRefs>,
    imported_bases: Vec<String>,
}

impl RefWalker<'_> {
    fn push(&mut self, code: DiagnosticCode, message: String) {
        self.diagnostics.push(SemanticDiagnostic::error(
            code,
            format!("{}.schema", self.locus),
            message,
        ));
    }

    #[implements("FR-073-AC-7", "FR-073-AC-9")]
    fn walk(&mut self, document: &Value, file_key: &str) -> bool {
        let self_id = document
            .as_object()
            .and_then(|m| m.get("$id"))
            .and_then(Value::as_str)
            .map(str::to_owned);

        if self.stack.iter().any(|k| k == file_key) {
            let mut chain = self.stack.clone();
            chain.push(file_key.to_owned());
            self.push(
                DiagnosticCode::SchemaRefCycle,
                format!("$ref cycle: {}", chain.join(" -> ")),
            );
            return false;
        }
        if !self.visited.insert(file_key.to_owned()) {
            return true;
        }
        self.stack.push(file_key.to_owned());

        let mut refs = Vec::new();
        collect_refs(document, &mut refs);
        if file_key.starts_with("module/") {
            self.file_refs.push(FileRefs {
                type_name: ref_type_name(file_key).to_owned(),
                urls: ref_urls(&refs),
            });
        }

        for target in refs {
            let url = target.split('#').next().unwrap_or("");
            if url.is_empty() || Some(url) == self_id.as_deref() {
                continue; // a fragment within this document
            }
            if url.starts_with(SEMANTIC_CORE_BASE) {
                let Some(published_schema) = semantic_core_by_uri(url) else {
                    self.push(
                        DiagnosticCode::SchemaRefUnshipped,
                        format!("$ref {url} names no document in the pinned semantic-core bundles"),
                    );
                    continue;
                };
                let Some((version, name)) = url
                    .strip_prefix(SEMANTIC_CORE_BASE)
                    .and_then(|versioned_name| versioned_name.split_once('/'))
                else {
                    self.push(
                        DiagnosticCode::SchemaRefUnshipped,
                        format!("$ref {url} is not a versioned semantic-core document URI"),
                    );
                    continue;
                };
                let core_path = self.ctx.semantic_core_dir.join(version).join(name);
                let Ok(bytes) = std::fs::read(&core_path) else {
                    self.push(
                        DiagnosticCode::SchemaRefUnshipped,
                        format!("$ref {url} names no materialized semantic-core document"),
                    );
                    continue;
                };
                if bytes.as_slice() != published_schema.as_bytes() {
                    self.push(
                        DiagnosticCode::SchemaRefUnshipped,
                        format!("$ref {url} does not match the pinned published bytes"),
                    );
                    continue;
                }
                let Ok(document) = serde_json::from_slice::<Value>(&bytes) else {
                    self.push(
                        DiagnosticCode::DataSchemaNotJson,
                        format!("materialized semantic-core document is not JSON: {url}"),
                    );
                    continue;
                };
                if document.get("$id").and_then(Value::as_str) != Some(url) {
                    self.push(
                        DiagnosticCode::SchemaRefUnshipped,
                        format!("$ref {url} does not match the pinned materialized document"),
                    );
                    continue;
                }
                if !self.walk(&document, &format!("semantic-core/{url}")) {
                    return false;
                }
            } else if let Some(name) = url.strip_prefix(self.base) {
                let sibling = self.schema_dir.join(name);
                if !sibling.exists() || !inside_root(&self.ctx.module_root, &sibling) {
                    self.push(
                        DiagnosticCode::SchemaRefUnshipped,
                        format!("$ref {url} names no shipped file ({name})"),
                    );
                    continue;
                }
                let Some(document) = std::fs::read(&sibling)
                    .ok()
                    .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
                else {
                    self.push(
                        DiagnosticCode::DataSchemaNotJson,
                        format!("referenced file is not JSON: {name}"),
                    );
                    continue;
                };
                if !self.walk(&document, &format!("module/{name}")) {
                    return false;
                }
            } else if self.imported_bases.iter().any(|imported| {
                url.strip_prefix(imported.as_str())
                    .is_some_and(|rest| !has_parent_segment(rest))
            }) {
                // An imported package's type: the provider ships it, and
                // `resolve_imports` judges the name against its exports.
            } else {
                self.push(
                    DiagnosticCode::SchemaRefUnshipped,
                    format!("$ref {url} is outside the module bundle and the semantic-core bundle"),
                );
            }
        }

        self.stack.pop();
        true
    }
}

#[cfg(test)]
// Indexing and `unreachable!` are a test-only convenience: an out-of-range
// index in a test is a failing test, not a downed worker.
#[allow(clippy::indexing_slicing)]
mod tests {
    use super::*;
    use ix_trace_rs::trace;
    use serde_json::json;

    #[trace("FR-073")]
    #[test]
    fn tc_378_051_parent_segments_are_caught_under_either_separator() {
        assert!(has_parent_segment("../a.json"));
        assert!(has_parent_segment("a/../b.json"));
        assert!(has_parent_segment("a\\..\\b.json"));
        assert!(!has_parent_segment("a/..b.json"));
        assert!(!has_parent_segment("schemas/Entity.json"));
    }

    #[trace("FR-073")]
    #[test]
    fn tc_378_052_collect_refs_walks_arrays_and_nested_objects() {
        let mut refs = Vec::new();
        collect_refs(
            &json!({"a": {"$ref": "one"}, "b": [{"$ref": "two"}, {"c": {"$ref": "three"}}]}),
            &mut refs,
        );
        refs.sort();
        assert_eq!(refs, vec!["one", "three", "two"]);
    }

    #[trace("FR-073")]
    #[test]
    fn tc_378_053_a_ref_that_is_not_a_string_is_not_collected() {
        let mut refs = Vec::new();
        collect_refs(&json!({"$ref": 7}), &mut refs);
        assert_eq!(refs.len(), 0);
    }
}
