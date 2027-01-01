// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use quoin_quire::{
    ModuleRoot, ModuleSelection, ScopeRoot, coverage, design_join, design_matrix, validate,
};

use crate::ops::design_approval::model::{
    Input, QUOIN, Reference, RequirementRef, Submission, exact_nonempty,
};
use crate::ops::design_approval::reducer::{Coverage, Evidence, Fact, Validation};

use super::enrollment::{
    EnrolledRevision, Enrollment, bounded_git_read, digest, git_document, relative_path,
};
use super::store::Snapshot;

const MAX_FILES: usize = 2048;
const MAX_BYTES: usize = 32 * 1024 * 1024;

pub(super) fn read(
    enrollment: &Enrollment,
    enrolled: &EnrolledRevision,
    input: &Input,
    state: &Snapshot,
    evidence: &mut Evidence,
) {
    let requirements = match input {
        Input::Declaration(declaration) => &declaration.requirements,
        Input::Submission(_) => {
            let Some(stored) = state.revision(&enrolled.subject) else {
                return;
            };
            &stored.requirements
        }
        _ => return,
    };
    let Some(documents) = Documents::open(enrollment, enrolled) else {
        return;
    };
    let Some(validation) = documents.validate(enrolled) else {
        return;
    };
    evidence
        .references
        .push(documents.receipt("quire-validation", &validation.diagnostics));
    evidence.validation = Fact::Known(validation);
    evidence.scope_and_requirements = documents.scope(enrolled, requirements);
    if let Input::Submission(submission) = input {
        evidence.coverage = documents.design(enrolled, submission);
    }
}

struct Documents {
    _scratch: tempfile::TempDir,
    request: coverage::Request,
    files: BTreeMap<String, String>,
    ids: BTreeMap<String, Vec<String>>,
    digest: String,
}

impl Documents {
    fn open(enrollment: &Enrollment, enrolled: &EnrolledRevision) -> Option<Self> {
        let files = read_documents(&enrollment.document_repository, &enrolled.subject.revision)?;
        let scratch = tempfile::Builder::new()
            .prefix("m02-documents-")
            .tempdir_in(&enrollment.store)
            .ok()?;
        let mut ids = BTreeMap::<String, Vec<String>>::new();
        for (path, text) in &files {
            let output = scratch.path().join(path);
            fs::create_dir_all(output.parent()?).ok()?;
            fs::write(output, text).ok()?;
            if let Some(id) = document_id(text) {
                ids.entry(id).or_default().push(path.clone());
            }
        }
        let modules = enrollment
            .modules
            .iter()
            .map(|module| ModuleRoot::open(&module.root))
            .collect::<Result<Vec<_>, _>>()
            .ok()?;
        if modules.is_empty() {
            return None;
        }
        let digest = digest(crate::protocol::canonical_json(&files).ok()?.as_bytes());
        Some(Self {
            request: coverage::Request {
                scope: ScopeRoot::open(scratch.path()).ok()?,
                modules: ModuleSelection::Closed(modules),
            },
            _scratch: scratch,
            files,
            ids,
            digest,
        })
    }

    fn validate(&self, enrolled: &EnrolledRevision) -> Option<Validation> {
        let paths = enrolled
            .documents
            .iter()
            .map(|path| path.to_str())
            .collect::<Option<Vec<_>>>()?;
        if !exact_nonempty(paths.iter().copied())
            || paths.iter().any(|path| !self.files.contains_key(*path))
        {
            return None;
        }
        let outcome = validate::run(&validate::Request {
            scope: self.request.scope.clone(),
            modules: self.request.modules.clone(),
            documents: enrolled.documents.clone(),
            bundle_package: Some(enrolled.subject.specification.repository.clone()),
        })
        .ok()?;
        if !outcome
            .evaluations
            .iter()
            .map(|item| item.document.as_str())
            .eq(paths)
            || outcome
                .evaluations
                .iter()
                .any(|item| item.outcome == validate::DocumentOutcome::CouldNotRun)
        {
            return None;
        }
        let valid = outcome
            .evaluations
            .iter()
            .all(|item| item.outcome == validate::DocumentOutcome::Pass);
        let diagnostics = outcome
            .evaluations
            .iter()
            .flat_map(|item| {
                item.diagnostics
                    .iter()
                    .map(|diagnostic| format!("{}: {}", item.document, diagnostic.message))
            })
            .collect();
        Some(Validation {
            valid,
            diagnostics,
            source_digest: self.digest.clone(),
        })
    }

    fn scope(&self, enrolled: &EnrolledRevision, requirements: &[RequirementRef]) -> Fact<bool> {
        let required = exact_nonempty(requirements.iter().map(|value| &value.id))
            && requirements.iter().all(|value| {
                let Some(paths) = self.ids.get(&value.id) else { return false; };
                matches!(paths.as_slice(), [one] if enrolled.documents.iter().any(|path| one == &path.to_string_lossy()))
            });
        let scope = exact_nonempty(&enrolled.scope.paths)
            && enrolled
                .scope
                .paths
                .iter()
                .chain(&enrolled.scope.exclusions)
                .all(|path| {
                    relative_path(path)
                        && self
                            .files
                            .keys()
                            .any(|name| Path::new(name).starts_with(path))
                })
            && enrolled.documents.iter().all(|document| {
                enrolled
                    .scope
                    .paths
                    .iter()
                    .any(|scope| document.starts_with(scope))
                    && !enrolled
                        .scope
                        .exclusions
                        .iter()
                        .any(|exclusion| document.starts_with(exclusion))
            });
        Fact::Known(required && scope)
    }

    fn design(&self, enrolled: &EnrolledRevision, submission: &Submission) -> Fact<Coverage> {
        let (Ok(matrix), Ok(join)) = (
            design_matrix::compute(&self.request),
            design_join::compute(&self.request),
        ) else {
            return Fact::missing(QUOIN, "design-coverage/quire-linked-relations");
        };
        if !matrix.unread.is_empty()
            || !matrix.design_matrix.errors.is_empty()
            || !join.errors.is_empty()
        {
            return Fact::missing(QUOIN, "design-coverage/quire-linked-relations");
        }
        if !self.valid_inventory(enrolled) {
            return Fact::missing(QUOIN, "design-coverage/owner-inventory");
        }
        let linked =
            |relation: &str, request: &Path, target: &Path, id: &str| {
                let section = join
                    .relations
                    .iter()
                    .find(|section| section.name == relation)?;
                let row = section
                    .rows
                    .iter()
                    .find(|row| Path::new(&row.document.path) == request)?;
                if !row.dangling.is_empty()
                    || !row.kind_mismatch.is_empty()
                    || !matrix.design_matrix.entries.iter().any(|entry| {
                        Path::new(&entry.document) == request && entry.design.is_some()
                    })
                {
                    return None;
                }
                Some(row.linked.iter().any(|entry| {
                    serde_json::to_value(entry).is_ok_and(|value| {
                        value.get("id").and_then(serde_json::Value::as_str) == Some(id)
                            && value
                                .get("path")
                                .and_then(serde_json::Value::as_str)
                                .is_some_and(|path| Path::new(path) == target)
                            && value.get("resolution").and_then(serde_json::Value::as_str)
                                == Some("resolved")
                    })
                }))
            };
        let mut missing = Vec::new();
        for machine in &enrolled.governing_machines {
            let declared = submission
                .machines
                .iter()
                .filter(|id| **id == machine.id)
                .count();
            let Some(covered) = linked(
                &machine.relation,
                &machine.related_from,
                &machine.path,
                &machine.id,
            ) else {
                return Fact::missing(QUOIN, "design-coverage/governing-machine-relation");
            };
            if declared != 1 || !covered {
                missing.push(format!("governing machine {}", machine.id));
            }
        }
        for contract in &enrolled.boundary_contracts {
            let declared = submission
                .contracts
                .iter()
                .filter(|id| **id == contract.subject)
                .count();
            let Some(covered) = linked(
                &contract.relation,
                &contract.related_from,
                &contract.path,
                &contract.subject.specification_id,
            ) else {
                return Fact::missing(QUOIN, "design-coverage/boundary-contract-relation");
            };
            if declared != 1 || !covered {
                missing.push(format!(
                    "boundary contract {}",
                    contract.subject.specification_id
                ));
            }
        }
        let no_further_design = enrolled
            .design_assessment
            .as_ref()
            .filter(|assessment| {
                assessment.subject == enrolled.subject
                    && !enrolled.authors.contains(&assessment.decided_by)
                    && super::enrollment::reference(&assessment.original)
            })
            .map(|assessment| assessment.no_further_design);
        Fact::Known(Coverage {
            missing,
            no_further_design,
        })
    }

    fn valid_inventory(&self, enrolled: &EnrolledRevision) -> bool {
        unique_inventory(enrolled)
            && enrolled
                .governing_machines
                .iter()
                .all(|item| self.matches(&item.path, &item.id))
            && enrolled
                .boundary_contracts
                .iter()
                .all(|item| self.matches(&item.path, &item.subject.specification_id))
    }

    fn matches(&self, path: &Path, id: &str) -> bool {
        self.ids
            .get(id)
            .is_some_and(|names| matches!(names.as_slice(), [name] if Path::new(name) == path))
    }

    fn receipt(&self, kind: &str, diagnostics: &[String]) -> Reference {
        let bytes = crate::protocol::canonical_json(&(&self.digest, diagnostics))
            .unwrap_or_else(|_| self.digest.clone());
        Reference {
            kind: kind.into(),
            issuer: QUOIN.into(),
            issued_id: digest(bytes.as_bytes()),
        }
    }
}

fn unique_inventory(enrolled: &EnrolledRevision) -> bool {
    let mut items = BTreeSet::new();
    enrolled
        .governing_machines
        .iter()
        .all(|item| items.insert((&item.path, &item.id)))
        && enrolled
            .boundary_contracts
            .iter()
            .all(|item| items.insert((&item.path, &item.subject.specification_id)))
}

fn document_id(input: &str) -> Option<String> {
    let document = validate::frontmatter(input)?;
    document.get("id")?.as_str().map(ToOwned::to_owned)
}

fn read_documents(repo: &Path, revision: &str) -> Option<BTreeMap<String, String>> {
    let tree = bounded_git_read(
        repo,
        &["ls-tree", "-r", "-z", revision, "--", "spec"],
        2 * 1024 * 1024,
    )?;
    let mut files = BTreeMap::new();
    let mut total = 0_usize;
    for entry in std::str::from_utf8(&tree).ok()?.split_terminator('\0') {
        let (identity, path) = entry.split_once('\t')?;
        if !identity.starts_with("100644 blob ") && !identity.starts_with("100755 blob ") {
            return None;
        }
        if files.len() >= MAX_FILES || !relative_path(Path::new(path)) {
            return None;
        }
        let data = git_document(repo, revision, path)?;
        total = total.checked_add(data.len())?;
        if total > MAX_BYTES
            || files
                .insert(path.into(), String::from_utf8(data).ok()?)
                .is_some()
        {
            return None;
        }
    }
    (!files.is_empty()).then_some(files)
}
