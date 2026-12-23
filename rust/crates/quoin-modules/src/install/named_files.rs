// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The files that the manifest of a module names.

use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};

use ix_trace_rs::implements;
use serde_yaml_ng::Value;

use crate::error::ModulesError;
use crate::module_name::read_manifest;

/// The manifest lists whose entries can name schema files.
const TYPE_SECTIONS: [&str; 3] = ["archetypes", "artifact_types", "object_types"];

/// The files that `manifest` names and that its copied module lacks, by path.
///
/// A file under a key that a reader opens has to be there. Any other text of
/// the manifest counts only when it names one of `links`, which are the places
/// of the symbolic links that the copy left out: whether such a text is meant as
/// a file is not known otherwise.
#[implements("FR-019-AC-10")]
pub(super) fn missing(manifest: &Path, links: &[PathBuf]) -> Result<Vec<PathBuf>, ModulesError> {
    let document = read_manifest(manifest)?;
    let module = manifest.parent().unwrap_or(Path::new(""));
    let mut texts = Vec::new();
    collect_texts(&document, &mut texts);

    let mut missing: BTreeSet<PathBuf> = read_files(&document)
        .into_iter()
        .map(|file| normalized(&module.join(file)))
        .filter(|file| !file.is_file())
        .collect();
    missing.extend(
        texts
            .into_iter()
            .map(|text| normalized(&module.join(text)))
            .filter(|file| links.iter().any(|link| file.starts_with(link))),
    );
    Ok(missing.into_iter().collect())
}

/// The files under the keys that a reader of the module opens.
fn read_files(document: &Value) -> Vec<&str> {
    let list = |key: &str| {
        document
            .get(key)
            .and_then(Value::as_sequence)
            .into_iter()
            .flatten()
    };
    let clause_sets = list("clause_sets").filter_map(Value::as_str);
    let schemas = TYPE_SECTIONS.into_iter().flat_map(list).flat_map(|entry| {
        let schema_of = |key: &str| entry.get(key)?.get("schema")?.as_str();
        [
            entry.get("frontmatter_schema_ref").and_then(Value::as_str),
            schema_of("data_schema"),
            schema_of("record_validation"),
        ]
        .into_iter()
        .flatten()
    });
    clause_sets.chain(schemas).collect()
}

fn collect_texts<'a>(value: &'a Value, texts: &mut Vec<&'a str>) {
    match value {
        Value::String(text) => texts.push(text),
        Value::Sequence(items) => {
            for item in items {
                collect_texts(item, texts);
            }
        }
        Value::Mapping(entries) => {
            for (_, entry) in entries {
                collect_texts(entry, texts);
            }
        }
        Value::Tagged(tagged) => collect_texts(&tagged.value, texts),
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}

/// `path` without `.` and `..`, decided on the text alone.
fn normalized(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            other => normalized.push(other),
        }
    }
    normalized
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        reason = "in a test, a panic IS the failure report; the production lints stand"
    )]
    use std::fs;

    use ix_trace_rs::trace;

    use super::*;

    #[trace("FR-019-AC-10")]
    #[test]
    fn tc_2546_016_every_file_that_the_manifest_names_has_to_be_in_the_copy() {
        let scratch = tempfile::tempdir().expect("scratch directory");
        let root = scratch.path();
        let manifest = root.join("manifest.yaml");
        fs::write(
            &manifest,
            "name: mod\n\
             description: a text that names no file\n\
             clause_sets: [rules.yaml, present.yaml]\n\
             artifact_types:\n\
             \x20 - name: a\n\
             \x20   frontmatter_schema_ref: ./schemas/a.json\n\
             \x20   record_validation: {schema: schemas/record.json}\n\
             \x20   examples: [examples/linked.md, examples/absent.md]\n\
             object_types:\n\
             \x20 - {name: o, data_schema: {schema: schemas/o.json}}\n\
             \x20 - {name: inline, data_schema: {type: object}}\n\
             archetypes:\n\
             \x20 - {name: t, frontmatter_schema_ref: linked/deep/t.json}\n",
        )
        .expect("manifest");
        fs::write(root.join("present.yaml"), "").expect("clause set");

        let links = ["examples/linked.md", "linked", "unnamed.md"].map(|link| root.join(link));
        let expected = [
            "examples/linked.md",
            "linked/deep/t.json",
            "rules.yaml",
            "schemas/a.json",
            "schemas/o.json",
            "schemas/record.json",
        ];
        assert_eq!(
            missing(&manifest, &links).unwrap(),
            expected.map(|file| root.join(file))
        );
    }
}
