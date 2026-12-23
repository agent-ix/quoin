// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Which modules the engine loaded by itself, and the documents whose criteria
//! none of them recognized (FR-283).
//!
//! A report without an obligation has two meanings: the scope states no
//! criterion, or the module that defines what a criterion is was not loaded. The
//! engine cannot tell them apart, so a run says here what it saw.

use globset::{Glob, GlobSet, GlobSetBuilder};
use ix_trace_rs::implements;

use crate::coverage::Request;

/// What one run recognized of its scope.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Recognition {
    /// The names of the loaded modules when the engine found them by itself, and
    /// `None` when the caller or the scope named them.
    pub ambient_modules: Option<Vec<String>>,
    /// The scope-relative documents that state a criterion, when the run derived
    /// no obligation at all. Empty otherwise.
    pub unrecognized_documents: Vec<String>,
}

impl Recognition {
    /// Read both from what the run already loaded.
    #[implements("FR-283-AC-2", "FR-283-AC-9")]
    pub(crate) fn of(
        request: &Request,
        registry: &quire_rs::Registry,
        spec: &quire_rs::Spec,
        obligations: &[quire_rs::Obligation],
    ) -> Self {
        let ambient_modules = request
            .modules
            .is_ambient(&request.scope)
            .then(|| registry.module_names().map(str::to_owned).collect());
        let mut unrecognized_documents = Vec::new();
        if obligations.is_empty() {
            let excluded = registry.traceability().and_then(excluded_paths);
            for document in spec.documents() {
                let path = request.scope.relativize(&document.path).map_or_else(
                    |_| document.path.display().to_string(),
                    |path| path.as_str().to_owned(),
                );
                let is_excluded = excluded.as_ref().is_some_and(|set| set.is_match(&path));
                if !is_excluded && states_a_criterion(&document.id, document.raw()) {
                    unrecognized_documents.push(path);
                }
            }
            unrecognized_documents.sort();
        }
        Self {
            ambient_modules,
            unrecognized_documents,
        }
    }
}

/// The document globs that the loaded modules exclude, or `None` when there is
/// none. The engine validated each glob when it loaded the module.
fn excluded_paths(model: &quire_rs::traceability::TraceabilityModel) -> Option<GlobSet> {
    let targets = model.trace_targets.iter().map(|target| &target.exclude);
    let sources = model.obligations.iter().map(|source| &source.exclude);
    let mut set = GlobSetBuilder::new();
    for pattern in [&model.exclude]
        .into_iter()
        .chain(targets)
        .chain(sources)
        .flatten()
    {
        set.add(Glob::new(pattern).ok()?);
    }
    set.build().ok()
}

/// Whether a table row of `text` starts with `<id>-AC-<number>`.
fn states_a_criterion(id: &str, text: &str) -> bool {
    let prefix = format!("{id}-AC-");
    let is_criterion = |cell: &String| {
        let cell = cell.trim_matches(|c: char| c.is_whitespace() || matches!(c, '*' | '`'));
        cell.strip_prefix(&prefix)
            .is_some_and(|number| number.starts_with(|c: char| c.is_ascii_digit()))
    };
    !id.is_empty()
        && text.contains(&prefix)
        && quire_rs::parse_tables(text)
            .iter()
            .flat_map(|table| &table.rows)
            .any(|row| row.first().is_some_and(is_criterion))
}

#[cfg(test)]
#[allow(
    clippy::expect_used,
    clippy::panic,
    reason = "test fixtures may panic, and a panic is the failure report"
)]
mod tests {
    use super::{Recognition, states_a_criterion};
    use crate::coverage::{Request, compute};
    use crate::ids::{ModuleRoot, ScopeRoot};
    use crate::modules::ModuleSelection;
    use ix_trace_rs::trace;

    const CRITERION: &str = "| ID | Criteria |\n|----|----------|\n| FR-001-AC-1 | It works. |\n";

    #[trace("FR-283-AC-2")]
    #[test]
    fn only_a_row_that_starts_with_the_documents_own_id_states_a_criterion() {
        assert!(states_a_criterion("FR-001", CRITERION));
        let bold = CRITERION.replace("FR-001-AC-1", "**FR-001-AC-1**");
        assert!(states_a_criterion("FR-001", &bold));
        assert!(!states_a_criterion("FR-002", CRITERION));
        assert!(!states_a_criterion("", CRITERION));
        assert!(!states_a_criterion("FR-001", "See FR-001-AC-1.\n"));
        let other = CRITERION.replace("FR-001-AC-1 | It works.", "It works. | FR-001-AC-1");
        assert!(!states_a_criterion("FR-001", &other));
    }

    /// A module that loads and has a model, but does not say what a criterion is.
    fn recognition(model: &str) -> Recognition {
        let repo = tempfile::tempdir().expect("a repository");
        let write = |path: &str, text: &str| {
            let path = repo.path().join(path);
            std::fs::create_dir_all(path.parent().expect("a parent")).expect("a directory");
            std::fs::write(path, text).expect("a fixture file");
        };
        write(
            "module/manifest.yaml",
            &format!(
                "name: partial\nversion: 0.1.0\ndescription: Fixture\nartifact_types:\n  - name: FR\n    grammar_ref: iso-spec-core\n    defaults:\n      id_pattern: FR-{{next:03d}}\ntraceability:\n  trace_tags:\n    markers:\n      - name: rust-trace\n        language: rust\n        pattern: '#\\[trace\\(([^)]*)\\)\\]'\n        template: \"#[trace({{ids}})]\"\n{model}"
            ),
        );
        for (path, id) in [
            ("spec/FR-001.md", "FR-001"),
            ("spec/drafts/FR-002.md", "FR-002"),
        ] {
            let rows = CRITERION.replace("FR-001", id);
            write(
                path,
                &format!(
                    "---\nid: {id}\ntype: FR\ntitle: F\n---\n\n## Acceptance Criteria\n\n{rows}"
                ),
            );
        }
        let outcome = compute(&Request {
            scope: ScopeRoot::open(repo.path()).expect("a scope"),
            modules: ModuleSelection::Closed(vec![
                ModuleRoot::open(repo.path().join("module")).expect("a module"),
            ]),
        })
        .unwrap_or_else(|error| panic!("coverage: {error}"));
        outcome.recognition
    }

    #[trace("FR-283-AC-2", "FR-283-AC-9")]
    #[test]
    fn a_module_without_obligations_leaves_the_documents_that_it_does_not_exclude() {
        assert_eq!(
            recognition(""),
            Recognition {
                ambient_modules: None,
                unrecognized_documents: vec![
                    "spec/FR-001.md".to_owned(),
                    "spec/drafts/FR-002.md".to_owned()
                ],
            }
        );
        assert_eq!(
            recognition("  exclude:\n    - \"spec/drafts/**\"\n").unrecognized_documents,
            ["spec/FR-001.md"]
        );
    }

    #[trace("FR-283-AC-4")]
    #[test]
    fn nothing_is_left_when_a_criterion_is_recognized() {
        let model = "  trace_targets:\n    - name: ac\n      archetype: FR\n      section: Acceptance Criteria\n      id_column: ID\n  obligations:\n    - name: ac\n      target: ac\n      statement_column: Criteria\n";
        assert_eq!(recognition(model), Recognition::default());
    }
}
