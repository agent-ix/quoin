// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The ids that the documents of a revision declare, and what their table rows
//! refer to, as Quire's coverage computation reads them (FR-272-AC-16).
//!
//! `quoin matrix` takes the ids of criteria, constraints, measures and test cases
//! from that computation, so a second reading of the tables here would drift from it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path};

use ix_trace_rs::implements;
use quire_rs::symbols::trace::SymbolGraph;
use quire_rs::traceability::TraceabilityModel;
use quire_rs::{
    CoverageReport, Registry, Spec, extract_frontmatter, parse_document, parse_tables, section,
};
use serde_json::Value;

use crate::coverage::coverage_error;
use crate::error::{Error, Result};
use crate::ids::{DOCUMENT_ROOT_DIR, ScopeRoot};
use crate::modules::{ModuleSelection, require_design_matrix_compatible_model};

/// The selected modules with the traceability model that they declare.
#[derive(Debug)]
pub struct TraceModel {
    registry: Registry,
    traceability: TraceabilityModel,
}

/// The ids that the documents of one revision declare.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct DeclaredIds {
    /// Each id with the paths of the documents that declare it.
    pub documents: BTreeMap<String, BTreeSet<String>>,
    /// The test-case IDs that the model minted, with their matrix paths.
    pub test_cases: BTreeMap<String, BTreeSet<String>>,
    /// The declared references from test-case rows to what they verify.
    pub case_rows: Vec<DeclaredRow>,
    /// The declared verification cells that name test cases.
    pub verification_rows: Vec<DeclaredRow>,
}

/// One table row that has an id and refers to others, such as a row of a Test
/// Matrix or a criterion whose verification cell names a test case.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeclaredRow {
    /// The path of the document that holds the row.
    pub document: String,
    /// The id of the row.
    pub id: String,
    /// The ids that the row refers to.
    pub names: BTreeSet<String>,
}

impl TraceModel {
    /// Load the selected modules, with the checks that the design matrix makes
    /// before it binds with their model.
    ///
    /// # Errors
    /// A module set that does not load, one that dropped declarations, and
    /// [`Error::TraceabilityModelUndeclared`] when none declares a model.
    pub fn load(selection: &ModuleSelection, scope: &ScopeRoot) -> Result<Self> {
        let registry = selection.resolve(scope, &mut Vec::new())?;
        require_design_matrix_compatible_model(&registry)?;
        let traceability = registry
            .traceability()
            .cloned()
            .ok_or(Error::TraceabilityModelUndeclared)?;
        Ok(Self {
            registry,
            traceability,
        })
    }

    /// The declared trace forms and scope.
    #[must_use]
    pub const fn traceability(&self) -> &TraceabilityModel {
        &self.traceability
    }

    /// The ids that `documents`, each a path below `spec/` with its text, declare.
    ///
    /// # Errors
    /// The temporary tree that Quire reads cannot be written, or Quire refuses the
    /// model.
    #[implements("FR-272-AC-16")]
    pub fn declared_ids<'a>(
        &self,
        documents: impl IntoIterator<Item = (&'a str, &'a str)>,
    ) -> Result<DeclaredIds> {
        let folder =
            tempfile::tempdir().map_err(|error| unwritten(&std::env::temp_dir(), &error))?;
        let root = folder.path();
        for (path, text) in documents {
            let projected = (path == "spec/tests.md")
                .then(|| test_index(text))
                .flatten();
            write_below(root, Path::new(path), projected.as_deref().unwrap_or(text))?;
        }
        let spec = Spec::from_path(&root.join(DOCUMENT_ROOT_DIR));
        // Without source symbols nothing backs a row, so the report lists each one.
        let report = quire_rs::coverage::compute_coverage_for_design_matrix(
            &spec,
            &self.registry,
            &SymbolGraph::default(),
            root,
        )
        .map_err(coverage_error)?;
        Ok(DeclaredIds::of(report, &self.traceability))
    }
}

/// Present the repository test-index form to Quire's Test Matrix declarations.
/// Only its frontmatter type changes in the temporary coverage input. Quire
/// still decides which source sections, columns and IDs the active model reads.
#[implements("FR-272-AC-16")]
fn test_index(text: &str) -> Option<String> {
    let document = parse_document(text);
    let frontmatter = document.frontmatter.as_ref()?;
    let id = frontmatter.get("id")?.as_str()?.strip_prefix("TM-")?;
    if frontmatter.get("type").and_then(Value::as_str) != Some("index")
        || !document.repeated_keys.is_empty()
        || id.is_empty()
        || !id.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    let summary = section(&document, "Test Case Summary")?;
    let is_case_table = |table: &quire_rs::TableResult| {
        ["Test ID", "Traces To"]
            .iter()
            .all(|column| table.headers.iter().any(|header| header == *column))
    };
    if !parse_tables(&summary.content).iter().any(is_case_table) {
        return None;
    }
    let mut frontmatter = document.frontmatter?;
    frontmatter.insert("type".to_owned(), Value::String("TestMatrix".to_owned()));
    let body = extract_frontmatter(text).body;
    Some(format!("---\n{}\n---\n{body}", Value::Object(frontmatter)))
}

/// Write one document. A Git tree can name a path that leaves the folder; such a
/// document is not written, so it declares nothing.
fn write_below(root: &Path, path: &Path, text: &str) -> Result<()> {
    if !path
        .components()
        .all(|part| matches!(part, Component::Normal(_)))
    {
        return Ok(());
    }
    let file = root.join(path);
    let folder = file.parent().unwrap_or(root);
    std::fs::create_dir_all(folder)
        .and_then(|()| std::fs::write(&file, text))
        .map_err(|error| unwritten(&file, &error))
}

fn unwritten(path: &Path, error: &std::io::Error) -> Error {
    Error::Io {
        path: path.to_owned(),
        reason: error.to_string(),
    }
}

impl DeclaredIds {
    fn of(report: CoverageReport, model: &TraceabilityModel) -> Self {
        let mut declared = Self::default();
        let minted = report.minted_targets.into_iter().map(|target| {
            if target.target == "test-case" {
                declared
                    .test_cases
                    .entry(target.id.clone())
                    .or_default()
                    .insert(target.document.clone());
            }
            (target.id, target.document)
        });
        let stated = report
            .obligations
            .iter()
            .map(|obligation| (obligation.id.clone(), obligation.document.clone()));
        for (id, document) in minted.chain(stated) {
            declared.documents.entry(id).or_default().insert(document);
        }
        let live = report
            .unbacked_rows
            .into_iter()
            .map(|row| (row.reference, row.document, row.row_id, row.target_ids));
        let retired = report
            .retired_rows
            .into_iter()
            .map(|row| (row.reference, row.document, row.row_id, row.target_ids));
        let verification_references: BTreeSet<_> = model
            .document_references
            .iter()
            .filter(|reference| reference.targets.as_slice() == ["test-case"])
            .map(|reference| reference.name.as_str())
            .collect();
        for (reference, document, id, names) in live.chain(retired) {
            let Some(id) = id else { continue };
            let is_case = declared
                .test_cases
                .get(&id)
                .is_some_and(|documents| documents.contains(&document));
            if let Some(row) = DeclaredRow::new(document, id, names) {
                if is_case {
                    declared.case_rows.push(row);
                } else if verification_references.contains(reference.as_str()) {
                    declared.verification_rows.push(row);
                }
            }
        }
        declared
            .verification_rows
            .extend(report.obligations.into_iter().filter_map(|obligation| {
                DeclaredRow::new(obligation.document, obligation.id, obligation.target_ids)
            }));
        declared
    }
}

impl DeclaredRow {
    fn new(document: String, id: String, names: Vec<String>) -> Option<Self> {
        // Quire lists the id of the row among the ids that can back it.
        let names: BTreeSet<_> = names.into_iter().filter(|name| *name != id).collect();
        (!names.is_empty()).then_some(Self {
            document,
            id,
            names,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use ix_trace_rs::trace;

    use super::TraceModel;
    use crate::ids::{ModuleRoot, ScopeRoot};
    use crate::modules::ModuleSelection;

    const REQUIREMENT: &str = "---\nid: FR-001\ntitle: Pump\ntype: FR\n---\n\n# FR-001: Pump\n\n\
        ## Acceptance Criteria\n\n\
        | ID | Criteria | Verification |\n| --- | --- | --- |\n\
        | FR-001-AC-1 | The pump stops. | Test (TC-002) |\n";

    #[trace("FR-272-AC-16")]
    #[test]
    fn a_criterion_is_declared_and_refers_to_its_test_case()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/repo");
        let scope = ScopeRoot::open(&root)?;
        let modules = ModuleSelection::Closed(vec![ModuleRoot::open(root)?]);
        let declared = TraceModel::load(&modules, &scope)?.declared_ids([
            ("spec/functional/FR-001.md", REQUIREMENT),
            ("../outside.md", REQUIREMENT),
        ])?;
        assert_eq!(
            declared.documents.get("FR-001-AC-1"),
            Some(&BTreeSet::from(["spec/functional/FR-001.md".to_owned()])),
            "{declared:?}"
        );
        assert!(
            declared
                .verification_rows
                .iter()
                .any(|row| row.id == "FR-001-AC-1" && row.names.contains("TC-002")),
            "{declared:?}"
        );
        Ok(())
    }
}
