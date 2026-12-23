// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Which modules a run loaded, and the criteria that the documents state and none
//! of those modules recognizes (FR-283).
//!
//! A criterion that no module recognizes gives no obligation, and a report without
//! an obligation says nothing about it. The engine cannot tell this from a document
//! without a criterion, so a run says here what it did not recognize.

use std::collections::BTreeSet;
use std::path::Path;

use globset::{Glob, GlobSet, GlobSetBuilder};
use ix_trace_rs::implements;
use quire_rs::traceability::{CombinatorialColumns, ObligationSource, TraceabilityModel};
use quoin_quire_types::{Recognition, UnrecognizedCriterion};

use crate::coverage::Request;

const MEASUREMENTS: &str = "Measurement and Evaluation";
const CONFIGURATIONS: &str = "Configuration Dimensions";

/// A criterion as a document states it.
struct Stated {
    criterion: UnrecognizedCriterion,
    /// Whether a loaded module reads that section of that document type.
    is_read: bool,
}

/// Read what the loaded modules recognized of the scope.
#[implements("FR-283-AC-2", "FR-283-AC-9", "FR-283-AC-10", "FR-283-AC-11")]
pub(crate) fn of(
    request: &Request,
    registry: &quire_rs::Registry,
    spec: &quire_rs::Spec,
    obligations: &[quire_rs::Obligation],
) -> Recognition {
    let model = registry.traceability();
    let root = request.scope.as_path();
    let mut stated = authored(request, model, spec);
    stated.extend(counted(model, spec, root));
    let mut recognized: BTreeSet<&str> = obligations.iter().map(|row| row.id.as_str()).collect();
    // A document can name its criterion again in another section.
    let is_read = stated.iter().filter(|row| row.is_read);
    recognized.extend(is_read.map(|row| row.criterion.id.as_str()));
    let mut seen = BTreeSet::new();
    let mut unrecognized: Vec<UnrecognizedCriterion> = stated
        .iter()
        .map(|row| &row.criterion)
        .filter(|criterion| !recognized.contains(criterion.id.as_str()) && seen.insert(*criterion))
        .cloned()
        .collect();
    unrecognized.sort_by(|left, right| left.document.cmp(&right.document));
    Recognition {
        modules: registry.module_names().map(str::to_owned).collect(),
        is_ambient: request.modules.is_ambient(&request.scope),
        unrecognized,
    }
}

/// The rows that carry an id of their own: acceptance criteria and constraints.
fn authored(
    request: &Request,
    model: Option<&TraceabilityModel>,
    spec: &quire_rs::Spec,
) -> Vec<Stated> {
    let excluded = model.and_then(|model| excluded_documents(&model.exclude));
    let mut stated = Vec::new();
    for document in spec.documents() {
        let has_criterion = ["-AC-", "-CON-"]
            .iter()
            .any(|kind| document.raw().contains(&format!("{}{kind}", document.id)));
        if document.id.is_empty() || !has_criterion {
            continue;
        }
        let path = request.scope.relativize(&document.path).map_or_else(
            |_| document.path.display().to_string(),
            |path| path.as_str().to_owned(),
        );
        if excluded.as_ref().is_some_and(|set| set.is_match(&path)) {
            continue;
        }
        let body = document.body();
        let preamble = body.preamble.as_deref().map(|text| ("", text));
        let sections = quire_rs::sections(body, None).into_iter();
        let sections = sections.map(|section| (section.heading.as_str(), section.content.as_str()));
        for (heading, text) in preamble.into_iter().chain(sections) {
            let is_read = reads(model, document.concept_type(), heading);
            let tables = quire_rs::parse_tables(&without_code_blocks(text));
            let rows = tables.iter().flat_map(|table| &table.rows);
            let ids = rows.filter_map(|row| criterion_id(&document.id, row.first()?));
            stated.extend(ids.map(|id| Stated {
                criterion: UnrecognizedCriterion {
                    id: id.to_owned(),
                    document: path.clone(),
                },
                is_read,
            }));
        }
    }
    stated
}

/// The criteria whose ids the engine counts, with the declarations that
/// `spec-artifacts-process` makes for them. The engine counts here too, so a
/// criterion has the same id with and without that module.
fn counted(model: Option<&TraceabilityModel>, spec: &quire_rs::Spec, root: &Path) -> Vec<Stated> {
    let source = |archetype: &str, section: &str, id_format: &str, column: &str| ObligationSource {
        name: section.to_owned(),
        target: None,
        archetype: Some(archetype.to_owned()),
        section: Some(section.into()),
        id_format: Some(id_format.to_owned()),
        exclude: Vec::new(),
        statement_column: column.to_owned(),
        method_column: None,
        criticality_column: None,
        criticality_field: None,
        parameters: std::collections::BTreeMap::new(),
        combinatorial: None,
    };
    let declared = TraceabilityModel {
        exclude: model.map_or_else(Vec::new, |model| model.exclude.clone()),
        obligations: vec![
            source("NFR", MEASUREMENTS, "{document}-M-{row}", "Metric"),
            ObligationSource {
                combinatorial: Some(CombinatorialColumns {
                    dimension_column: "Dimension".to_owned(),
                    values_column: "Values".to_owned(),
                    excludes_column: Some("Excludes".to_owned()),
                    strength: 2,
                }),
                ..source("FR", CONFIGURATIONS, "{document}-CFG-{row}", "Dimension")
            },
        ],
        ..TraceabilityModel::default()
    };
    let (rows, _) = quire_rs::obligation::derive(spec, root, &declared);
    let is_read = [("NFR", MEASUREMENTS), ("FR", CONFIGURATIONS)]
        .map(|(kind, section)| (section, reads(model, Some(kind), section)));
    rows.into_iter()
        .map(|row| Stated {
            is_read: is_read
                .iter()
                .any(|(section, is_read)| *section == row.source && *is_read),
            criterion: UnrecognizedCriterion {
                id: row.id,
                document: row.document,
            },
        })
        .collect()
}

/// Whether a loaded module derives obligations from this section of this document
/// type. What it leaves out there is its own decision.
fn reads(model: Option<&TraceabilityModel>, document_type: Option<&str>, heading: &str) -> bool {
    let (Some(model), Some(document_type)) = (model, document_type) else {
        return false;
    };
    model.obligations.iter().any(|source| {
        let target = source.target.as_ref().and_then(|name| {
            let mut targets = model.trace_targets.iter();
            targets.find(|target| target.name == *name)
        });
        let (archetype, section) = target.map_or_else(
            || (source.archetype.as_deref(), source.section.as_ref()),
            |target| (Some(target.archetype.as_str()), target.section.as_ref()),
        );
        archetype == Some(document_type) && section.is_some_and(|section| section.matches(heading))
    })
}

/// The document globs of a model, or `None` when there is none. The engine
/// validated each glob when it loaded the module.
fn excluded_documents(patterns: &[String]) -> Option<GlobSet> {
    let mut set = GlobSetBuilder::new();
    for pattern in patterns {
        set.add(Glob::new(pattern).ok()?);
    }
    set.build().ok()
}

/// The criterion that a first cell states: `<document>-AC-<number>` or
/// `<document>-CON-<number>`.
fn criterion_id<'a>(document: &str, cell: &'a str) -> Option<&'a str> {
    let id = cell.split_whitespace().next()?;
    let id = id.trim_matches(|c: char| matches!(c, '*' | '`'));
    let kind = id.strip_prefix(document)?;
    let number = kind
        .strip_prefix("-AC-")
        .or_else(|| kind.strip_prefix("-CON-"))?;
    number
        .starts_with(|c: char| c.is_ascii_digit())
        .then_some(id)
}

/// The text with each line of a fenced code block emptied: a table in one is an
/// example.
fn without_code_blocks(text: &str) -> String {
    let mut open: Option<(char, usize)> = None;
    let mut lines = Vec::new();
    for line in text.split('\n') {
        let trimmed = line.trim();
        let mark = trimmed.chars().next().unwrap_or_default();
        let rest = trimmed.trim_start_matches(mark);
        let run = trimmed.len() - rest.len();
        let is_inside = open.is_some();
        match open {
            Some((opening, length)) => {
                if mark == opening && run >= length && rest.is_empty() {
                    open = None;
                }
            }
            // With a backtick after it, a run of backticks is code in a sentence.
            None if run >= 3 && (mark == '~' || (mark == '`' && !rest.contains(mark))) => {
                open = Some((mark, run));
            }
            None => {}
        }
        lines.push(if is_inside || open.is_some() {
            ""
        } else {
            line
        });
    }
    lines.join("\n")
}

#[cfg(test)]
#[allow(
    clippy::expect_used,
    clippy::panic,
    reason = "test fixtures may panic, and a panic is the failure report"
)]
mod tests {
    use super::{criterion_id, without_code_blocks};
    use crate::coverage::{Request, compute};
    use crate::ids::{ModuleRoot, ScopeRoot};
    use crate::modules::ModuleSelection;
    use ix_trace_rs::trace;
    use quoin_quire_types::{Recognition, UnrecognizedCriterion};

    #[trace("FR-283-AC-11")]
    #[test]
    fn a_first_cell_with_the_documents_own_id_states_a_criterion() {
        for (cell, id) in [
            ("FR-001-AC-1", Some("FR-001-AC-1")),
            ("**FR-001-AC-1** (new)", Some("FR-001-AC-1")),
            ("`FR-001-CON-12`", Some("FR-001-CON-12")),
            ("FR-001-AC-", None),
            ("FR-001-VC-1", None),
            ("FR-0011-AC-1", None),
            ("FR-002-AC-1", None),
            ("see FR-001-AC-1", None),
            ("", None),
        ] {
            assert_eq!(criterion_id("FR-001", cell), id, "{cell}");
        }
    }

    #[trace("FR-283-AC-11")]
    #[test]
    fn a_code_block_ends_at_a_fence_of_its_own_kind_and_length() {
        assert_eq!(without_code_blocks("a\n```md\nb\n```\nc"), "a\n\n\n\nc");
        assert_eq!(
            without_code_blocks("````\n```\nb\n~~~~\n````\nc"),
            "\n\n\n\n\nc"
        );
        assert_eq!(without_code_blocks("a\n~~~\nb"), "a\n\n");
        assert_eq!(without_code_blocks("a `b` c\n``d``"), "a `b` c\n``d``");
        assert_eq!(without_code_blocks("```a``` b\nc"), "```a``` b\nc");
    }

    /// What a run over one draft and one other document recognizes, with a module
    /// that says this about its model.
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
            write(
                path,
                &format!(
                    "---\nid: {id}\ntype: FR\ntitle: F\n---\n\n## Acceptance Criteria\n\n| ID | Criteria |\n|----|----------|\n| {id}-AC-1 | It works. |\n\n## Constraints\n\n| ID | Constraint |\n|----|------------|\n| {id}-CON-1 | It is small. |\n"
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

    fn partial(unrecognized: &[(&str, &str)]) -> Recognition {
        let criterion = |(id, document): &(&str, &str)| UnrecognizedCriterion {
            id: (*id).to_owned(),
            document: (*document).to_owned(),
        };
        Recognition {
            modules: vec!["partial".to_owned()],
            is_ambient: false,
            unrecognized: unrecognized.iter().map(criterion).collect(),
        }
    }

    #[trace("FR-283-AC-9", "FR-283-AC-11")]
    #[test]
    fn what_no_source_reads_is_unrecognized_unless_the_model_excludes_it() {
        let model = "  trace_targets:\n    - name: ac\n      archetype: FR\n      section: Acceptance Criteria\n      id_column: ID\n      exclude: [\"spec/drafts/**\"]\n  obligations:\n    - name: ac\n      target: ac\n      statement_column: Criteria\n";
        let main = "spec/FR-001.md";
        let draft = "spec/drafts/FR-002.md";
        assert_eq!(
            recognition(""),
            partial(&[
                ("FR-001-AC-1", main),
                ("FR-001-CON-1", main),
                ("FR-002-AC-1", draft),
                ("FR-002-CON-1", draft),
            ])
        );
        // The exclusion is about the criteria of the drafts, not their constraints.
        assert_eq!(
            recognition(model),
            partial(&[("FR-001-CON-1", main), ("FR-002-CON-1", draft)])
        );
        assert_eq!(
            recognition(&format!("  exclude: [\"spec/drafts/**\"]\n{model}")),
            partial(&[("FR-001-CON-1", main)])
        );
    }
}
