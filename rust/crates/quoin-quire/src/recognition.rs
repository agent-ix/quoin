// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Which modules a run loaded, and the criteria that the documents state and none
//! of those modules recognizes (FR-283).
//!
//! A criterion that no module recognizes gives no obligation, and a report without
//! an obligation says nothing about it. The engine cannot tell this from a document
//! without a criterion, so a run says here what it did not recognize.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use globset::{Glob, GlobSet, GlobSetBuilder};
use ix_trace_rs::implements;
use quire_rs::TableResult;
use quire_rs::combinatorial::split_values;
use quire_rs::traceability::{
    CombinatorialColumns, ObligationSource, SectionNames, TraceTarget, TraceabilityModel,
};
use quoin_quire_types::{Recognition, UnrecognizedCriterion};

use crate::coverage::Request;

const MEASUREMENTS: &str = "Measurement and Evaluation";
const CONFIGURATIONS: &str = "Configuration Dimensions";
const ID: &str = "ID";

/// A section whose rows state criteria because `spec-artifacts-process` reads them.
struct CriteriaSection {
    document_types: &'static [&'static str],
    heading: &'static str,
    /// The columns without which that module reads no row of a table.
    columns: &'static [&'static str],
}

static CRITERIA_SECTIONS: [CriteriaSection; 4] = [
    CriteriaSection {
        document_types: &["FR", "NFR", "interface"],
        heading: "Acceptance Criteria",
        columns: &[ID, "Criteria"],
    },
    CriteriaSection {
        document_types: &["FR"],
        heading: "Constraints",
        columns: &[ID, "Constraint"],
    },
    CriteriaSection {
        document_types: &["NFR"],
        heading: MEASUREMENTS,
        columns: &["Metric"],
    },
    CriteriaSection {
        document_types: &["FR"],
        heading: CONFIGURATIONS,
        columns: &["Dimension", "Values"],
    },
];

/// A criterion as a document states it.
struct Stated<'a> {
    criterion: UnrecognizedCriterion,
    document_type: Option<&'a str>,
    /// The heading of the [`CriteriaSection`] that it is in.
    section: Option<&'static str>,
    /// Whether a loaded module reads that section and leaves this document out.
    is_left_out: bool,
}

/// Read what the loaded modules recognized of the scope.
#[implements(
    "FR-283-AC-2",
    "FR-283-AC-9",
    "FR-283-AC-10",
    "FR-283-AC-11",
    "FR-283-AC-15",
    "FR-283-AC-16",
    "FR-283-AC-17",
    "FR-283-AC-19"
)]
pub(crate) fn of(
    request: &Request,
    registry: &quire_rs::Registry,
    spec: &quire_rs::Spec,
    obligations: &[quire_rs::Obligation],
) -> Recognition {
    let model = registry.traceability();
    let counted = counted(model, spec, request.scope.as_path());
    let mut spaces: BTreeSet<String> = counted
        .iter()
        .filter(|row| row.section == Some(CONFIGURATIONS))
        .map(|row| row.criterion.document.clone())
        .collect();
    let mut stated = authored(request, model, spec);
    // A document has one configuration space. Its table is named when there is none.
    stated.retain(|row| {
        row.section != Some(CONFIGURATIONS) || spaces.insert(row.criterion.document.clone())
    });
    stated.extend(counted);

    let mut recognized: BTreeSet<&str> = BTreeSet::new();
    for row in obligations {
        recognized.insert(row.id.as_str());
        recognized.extend(ids_in(&row.id));
    }
    // A document can name its criterion again in another section.
    for row in stated.iter().filter(|row| row.is_left_out) {
        recognized.extend(ids_in(&row.criterion.id));
    }
    let read = read_sections(model, &stated, obligations);

    let mut seen = BTreeSet::new();
    let mut unrecognized = Vec::new();
    let mut own_types = Vec::new();
    for row in &stated {
        let criterion = &row.criterion;
        let is_recognized = row.is_left_out
            || recognized.contains(criterion.id.as_str())
            || read.contains(criterion);
        if is_recognized || !seen.insert(criterion) {
            continue;
        }
        let is_default_type = row.document_type.is_some_and(|document_type| {
            let mut sections = CRITERIA_SECTIONS.iter();
            sections.any(|section| section.document_types.contains(&document_type))
        });
        if is_default_type {
            unrecognized.push(criterion.clone());
        } else {
            own_types.push(criterion.clone());
        }
    }
    for criteria in [&mut unrecognized, &mut own_types] {
        criteria.sort_by(|left, right| left.document.cmp(&right.document));
    }
    Recognition {
        modules: registry.module_names().map(str::to_owned).collect(),
        is_ambient: request.modules.is_ambient(&request.scope),
        unrecognized,
        own_types,
    }
}

/// The criteria of each section for which the run derived as many obligations as the
/// section has rows. A module can give such rows ids of its own form.
fn read_sections<'a>(
    model: Option<&TraceabilityModel>,
    stated: &'a [Stated<'_>],
    obligations: &[quire_rs::Obligation],
) -> BTreeSet<&'a UnrecognizedCriterion> {
    let mut sections: BTreeMap<(&str, &str), Vec<&Stated<'_>>> = BTreeMap::new();
    for row in stated {
        if let Some(section) = row.section {
            let key = (row.criterion.document.as_str(), section);
            sections.entry(key).or_default().push(row);
        }
    }
    let mut read = BTreeSet::new();
    for ((document, heading), rows) in sections {
        let document_type = rows.first().and_then(|row| row.document_type);
        let sources: BTreeSet<&str> = sources_of(model, document_type, heading)
            .map(|(source, _)| source.name.as_str())
            .collect();
        let derived: BTreeSet<&str> = obligations
            .iter()
            .filter(|row| row.document == document && sources.contains(row.source.as_str()))
            .map(|row| row.id.as_str())
            .collect();
        if derived.len() >= rows.len() {
            read.extend(rows.iter().map(|row| &row.criterion));
        }
    }
    read
}

/// The criteria that the tables of the documents state: each row with an id of its
/// own, and each row or table of a [`CriteriaSection`] that lacks an id or a column.
fn authored<'a>(
    request: &Request,
    model: Option<&TraceabilityModel>,
    spec: &'a quire_rs::Spec,
) -> Vec<Stated<'a>> {
    let excluded = model.and_then(|model| excluded_documents(&model.exclude));
    let headings = CRITERIA_SECTIONS
        .each_ref()
        .map(|section| SectionNames::from(section.heading));
    let mut stated = Vec::new();
    for document in spec.documents() {
        let document_type = document.concept_type();
        let sections: Vec<(&SectionNames, &'static CriteriaSection)> = headings
            .iter()
            .zip(&CRITERIA_SECTIONS)
            .filter(|(_, section)| {
                document_type.is_some_and(|name| section.document_types.contains(&name))
            })
            .collect();
        let has_own_id = !document.id.is_empty()
            && ["-AC-", "-CON-"]
                .iter()
                .any(|kind| document.raw().contains(&format!("{}{kind}", document.id)));
        if sections.is_empty() && !has_own_id {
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
        let texts = quire_rs::sections(body, None).into_iter();
        let texts = texts.map(|section| (section.heading.as_str(), section.content.as_str()));
        for (heading, text) in preamble.into_iter().chain(texts) {
            let tables = quire_rs::parse_tables(&without_code_blocks(text));
            if tables.is_empty() {
                continue;
            }
            let is_left_out = leaves_out(model, document_type, heading, &path);
            let mut state = |id: String, section: Option<&'static str>| {
                stated.push(Stated {
                    criterion: UnrecognizedCriterion {
                        id,
                        document: path.clone(),
                    },
                    document_type,
                    section,
                    is_left_out,
                });
            };
            if let Some((_, section)) = sections.iter().find(|(names, _)| names.matches(heading)) {
                for id in stated_in(section, &tables) {
                    state(id, Some(section.heading));
                }
            }
            if has_own_id {
                for id in tables.iter().flat_map(|table| own_ids(&document.id, table)) {
                    state(id.to_owned(), None);
                }
            }
        }
    }
    stated
}

/// The criteria that a section of the default modules states with these tables. A row
/// that the engine counts is left to [`counted`]. The caller drops a table of dimensions
/// when the engine counts a configuration space for the document.
fn stated_in(section: &CriteriaSection, tables: &[TableResult]) -> Vec<String> {
    let is_complete = |table: &TableResult| {
        let mut columns = section.columns.iter();
        columns.all(|column| position(table, column).is_some())
    };
    // Beside a table with every column, one without them is a legend.
    let has_complete = tables.iter().any(is_complete);
    let rows: Vec<(&TableResult, &Vec<String>)> = tables
        .iter()
        .filter(|table| !has_complete || is_complete(table))
        .flat_map(|table| table.rows.iter().map(move |row| (table, row)))
        .collect();
    let is_empty = |row: &[String]| row.iter().all(|cell| cell.trim().is_empty());
    if section.heading == CONFIGURATIONS {
        let filled = rows.iter().filter(|(_, row)| !is_empty(row));
        let states_nothing = match filled.collect::<Vec<_>>().as_slice() {
            [] => true,
            // One dimension has no combinations to cover, and is no mistake.
            [(table, row)] => {
                cell(table, row, "Dimension").is_some()
                    && cell(table, row, "Values")
                        .is_some_and(|values| split_values(values).len() > 1)
            }
            _ => false,
        };
        return (!states_nothing)
            .then(|| format!("{CONFIGURATIONS} table"))
            .into_iter()
            .collect();
    }
    let mut stated = Vec::new();
    for (index, (table, row)) in rows.into_iter().enumerate() {
        let unnamed = format!("{} row {}", section.heading, index + 1);
        if is_empty(row) {
            continue;
        }
        if section.heading == MEASUREMENTS {
            if cell(table, row, "Metric").is_none() {
                stated.push(unnamed);
            }
            continue;
        }
        let id_cell = cell(table, row, ID);
        let named = id_cell.or_else(|| row.first().map(String::as_str));
        let ids = named.map(ids_in).unwrap_or_default();
        if ids.is_empty() {
            stated.push(id_cell.map_or(unnamed, str::to_owned));
        } else {
            stated.extend(ids.into_iter().map(str::to_owned));
        }
    }
    stated
}

/// The ids of the document's own criteria that the rows of a table begin with, or have
/// in the column `ID`.
fn own_ids<'a>(document: &'a str, table: &'a TableResult) -> impl Iterator<Item = &'a str> {
    let rows = table.rows.iter();
    let cells = rows.flat_map(move |row| {
        let first = row.first().map(String::as_str);
        [first, cell(table, row, ID)].into_iter().flatten()
    });
    cells.flat_map(move |cell| criterion_ids(document, cell))
}

/// Where a table has this column. The engine ignores the case too.
fn position(table: &TableResult, column: &str) -> Option<usize> {
    let mut headers = table.headers.iter();
    headers.position(|header| header.trim().eq_ignore_ascii_case(column))
}

/// The cell of a row in this column, when there is one with a text.
fn cell<'a>(table: &TableResult, row: &'a [String], column: &str) -> Option<&'a str> {
    let text = row.get(position(table, column)?)?.trim();
    (!text.is_empty()).then_some(text)
}

/// The criteria whose ids the engine counts, with the declarations that
/// `spec-artifacts-process` makes for them. The engine counts here too, so a
/// criterion has the same id with and without that module.
fn counted(
    model: Option<&TraceabilityModel>,
    spec: &quire_rs::Spec,
    root: &Path,
) -> Vec<Stated<'static>> {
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
        parameters: BTreeMap::new(),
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
    rows.into_iter()
        .map(|row| {
            let (document_type, section) = if row.source == MEASUREMENTS {
                ("NFR", MEASUREMENTS)
            } else {
                ("FR", CONFIGURATIONS)
            };
            Stated {
                is_left_out: leaves_out(model, Some(document_type), section, &row.document),
                criterion: UnrecognizedCriterion {
                    id: row.id,
                    document: row.document,
                },
                document_type: Some(document_type),
                section: Some(section),
            }
        })
        .collect()
}

/// The obligation sources of the model that read this section of this document type,
/// each with the trace target that it takes the section from.
fn sources_of<'a>(
    model: Option<&'a TraceabilityModel>,
    document_type: Option<&'a str>,
    heading: &'a str,
) -> impl Iterator<Item = (&'a ObligationSource, Option<&'a TraceTarget>)> {
    let sources = model.into_iter().flat_map(|model| {
        model.obligations.iter().map(move |source| {
            let target = source.target.as_ref().and_then(|name| {
                let mut targets = model.trace_targets.iter();
                targets.find(|target| target.name == *name)
            });
            (source, target)
        })
    });
    sources.filter(move |(source, target)| {
        let (archetype, section) = target.map_or_else(
            || (source.archetype.as_deref(), source.section.as_ref()),
            |target| (Some(target.archetype.as_str()), target.section.as_ref()),
        );
        document_type.is_some()
            && archetype == document_type
            && section.is_some_and(|section| section.matches(heading))
    })
}

/// Whether a loaded module reads this section of this document type and leaves this
/// document out by a declaration, which is its own decision.
fn leaves_out(
    model: Option<&TraceabilityModel>,
    document_type: Option<&str>,
    heading: &str,
    path: &str,
) -> bool {
    sources_of(model, document_type, heading).any(|(source, target)| {
        let of_target = target.map(|target| target.exclude.as_slice());
        [source.exclude.as_slice(), of_target.unwrap_or_default()]
            .into_iter()
            .filter(|patterns| !patterns.is_empty())
            .filter_map(excluded_documents)
            .any(|set| set.is_match(path))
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

/// The ids that a cell begins with, whatever the documents are that they belong to.
fn ids_in(cell: &str) -> Vec<&str> {
    let mut ids = Vec::new();
    let mut rest = cell.trim_start_matches(is_between_ids);
    while let Some((id, after)) = leading_document(rest).and_then(|name| leading_id(name, rest)) {
        ids.push(id);
        rest = after.trim_start_matches(is_between_ids);
    }
    ids
}

/// The document whose criterion a text begins with.
fn leading_document(text: &str) -> Option<&str> {
    let documents = ["-AC-", "-CON-"]
        .iter()
        .filter_map(|kind| text.split_once(kind))
        .map(|(document, _)| document);
    let document = documents.min_by_key(|document| document.len())?;
    (!document.is_empty() && !document.contains(char::is_whitespace)).then_some(document)
}

/// The ids `<document>-AC-<number>` and `<document>-CON-<number>` that a cell begins
/// with. More than one can stand there, as a list or as the ends of a range.
fn criterion_ids<'a>(document: &str, cell: &'a str) -> Vec<&'a str> {
    let mut ids = Vec::new();
    let mut rest = cell.trim_start_matches(is_between_ids);
    while let Some((id, after)) = leading_id(document, rest) {
        ids.push(id);
        rest = after.trim_start_matches(is_between_ids);
    }
    ids
}

/// The id that a text begins with, and the text after it.
fn leading_id<'a>(document: &str, text: &'a str) -> Option<(&'a str, &'a str)> {
    let kind = text.strip_prefix(document)?;
    let number = kind
        .strip_prefix("-AC-")
        .or_else(|| kind.strip_prefix("-CON-"))?;
    if !number.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let after = number.trim_start_matches(|c: char| c.is_ascii_alphanumeric());
    text.split_at_checked(text.len() - after.len())
}

/// Whether a character can stand before an id or between two of them: a space, the
/// mark of a list or a range, or Markdown.
fn is_between_ids(character: char) -> bool {
    character.is_whitespace() || ",;/&.\u{2013}*`[](".contains(character)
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
    use super::{
        CRITERIA_SECTIONS, TraceTarget, criterion_ids, ids_in, stated_in, without_code_blocks,
    };
    use crate::coverage::{Request, compute};
    use crate::ids::{ModuleRoot, ScopeRoot};
    use crate::modules::ModuleSelection;
    use ix_trace_rs::trace;
    use quoin_quire_types::{CRITERIA_MODULE, Recognition, UnrecognizedCriterion};
    use std::collections::BTreeSet;
    use std::path::PathBuf;

    #[trace("FR-283-AC-11", "FR-283-AC-17")]
    #[test]
    fn a_cell_states_each_id_that_it_begins_with() {
        let cases: [(&str, &[&str]); 13] = [
            ("FR-001-AC-1", &["FR-001-AC-1"]),
            ("**FR-001-AC-1** (new)", &["FR-001-AC-1"]),
            ("`FR-001-CON-12`", &["FR-001-CON-12"]),
            ("[FR-001-AC-1](#a)", &["FR-001-AC-1"]),
            ("FR-001-AC-1a", &["FR-001-AC-1a"]),
            (
                "FR-001-AC-8, FR-001-AC-11",
                &["FR-001-AC-8", "FR-001-AC-11"],
            ),
            (
                "FR-001-AC-8..FR-001-AC-11",
                &["FR-001-AC-8", "FR-001-AC-11"],
            ),
            ("FR-001-CON-1/FR-001-AC-1", &["FR-001-CON-1", "FR-001-AC-1"]),
            ("FR-001-AC-1 replaces FR-001-AC-2", &["FR-001-AC-1"]),
            ("FR-001-AC-", &[]),
            ("FR-001-VC-1", &[]),
            ("see FR-001-AC-1", &[]),
            ("", &[]),
        ];
        for (cell, ids) in cases {
            assert_eq!(criterion_ids("FR-001", cell), ids, "{cell}");
            assert_eq!(ids_in(cell), ids, "{cell}");
        }
        for other in ["FR-0011-AC-1", "FR-002-AC-1"] {
            assert!(criterion_ids("FR-001", other).is_empty(), "{other}");
            assert_eq!(ids_in(other), [other]);
        }
        assert_eq!(
            ids_in("interface-001-AC-1, FR-002-AC-3"),
            ["interface-001-AC-1", "FR-002-AC-3"]
        );
    }

    /// The engine drops such a table too, and it reads every table when none is
    /// complete.
    #[trace("FR-283-AC-15")]
    #[test]
    fn a_legend_states_nothing_beside_a_complete_table() {
        let [criteria, ..] = &CRITERIA_SECTIONS;
        let table = |text: &str| {
            let mut tables = quire_rs::parse_tables(text);
            tables.pop().expect("a table")
        };
        let legend = table("| Term | Meaning |\n|---|---|\n| It | The pump. |\n");
        let complete =
            table("| id | CRITERIA |\n|---|---|\n| AC1 | It works. |\n| | It stops. |\n");
        assert_eq!(
            stated_in(criteria, &[complete, legend.clone()]),
            ["AC1", "Acceptance Criteria row 2"]
        );
        assert_eq!(
            stated_in(criteria, &[legend]),
            ["Acceptance Criteria row 1"]
        );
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
            own_types: Vec::new(),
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

    /// A module of a customer can count the rows of a section in its own way. As long as
    /// it gives an obligation for every row, nothing is left to say about them.
    #[trace("FR-283-AC-15")]
    #[test]
    fn a_section_with_ids_of_another_form_is_recognized() {
        let model = |column: &str| {
            format!(
                "  obligations:\n    - name: rule\n      archetype: FR\n      section: Constraints\n      id_format: \"{{document}}-RULE-{{row}}\"\n      statement_column: {column}\n    - name: ac\n      archetype: FR\n      section: Acceptance Criteria\n      id_format: \"{{document}}-GOAL-{{row}}\"\n      statement_column: Criteria\n"
            )
        };
        assert_eq!(recognition(&model("Constraint")), partial(&[]));
        assert_eq!(
            recognition(&model("Rule")),
            partial(&[
                ("FR-001-CON-1", "spec/FR-001.md"),
                ("FR-002-CON-1", "spec/drafts/FR-002.md"),
            ])
        );
    }

    /// Both for the module alone, and for all default modules together, so that another
    /// one with a source of its own is noticed.
    #[trace("FR-283-AC-20")]
    #[test]
    fn the_fixed_sections_are_those_of_the_pinned_modules() {
        let home = std::env::var_os("IX_HOME").map_or_else(
            || std::env::home_dir().expect("a home").join(".ix"),
            PathBuf::from,
        );
        let scope = tempfile::tempdir().expect("a scope");
        let scope = ScopeRoot::open(scope.path()).expect("a scope");
        let defaults: Vec<&str> = include_str!("../../../../default-modules.yaml")
            .lines()
            .filter_map(|line| line.trim_start().strip_prefix("- name: "))
            .collect();
        assert!(defaults.contains(&CRITERIA_MODULE), "{defaults:?}");
        let fixed: BTreeSet<(String, String, Vec<String>)> = CRITERIA_SECTIONS
            .iter()
            .flat_map(|section| {
                section.document_types.iter().map(|document_type| {
                    (
                        (*document_type).to_owned(),
                        section.heading.to_owned(),
                        section
                            .columns
                            .iter()
                            .map(|&name| name.to_owned())
                            .collect(),
                    )
                })
            })
            .collect();
        for names in [&[CRITERIA_MODULE][..], &defaults] {
            let roots = names.iter().map(|name| {
                ModuleRoot::open(home.join("filament/modules").join(name)).expect(
                    "this test needs the default modules: run `quoin module ensure-defaults`",
                )
            });
            let registry = ModuleSelection::Closed(roots.collect())
                .resolve(&scope, &mut Vec::new())
                .unwrap_or_else(|error| panic!("{names:?}: {error}"));
            let model = registry.traceability().expect("a traceability model");
            let mut declared = BTreeSet::new();
            for source in &model.obligations {
                let target = source.target.as_ref().map(|name| {
                    let mut targets = model.trace_targets.iter();
                    targets
                        .find(|target| target.name == *name)
                        .expect("a declared target")
                });
                let (archetype, section) = target.map_or_else(
                    || (source.archetype.clone(), source.section.as_ref()),
                    |target| (Some(target.archetype.clone()), target.section.as_ref()),
                );
                let columns: Vec<String> = match &source.combinatorial {
                    Some(space) => {
                        vec![space.dimension_column.clone(), space.values_column.clone()]
                    }
                    None => target
                        .and_then(TraceTarget::id_column)
                        .into_iter()
                        .chain([source.statement_column.as_str()])
                        .map(str::to_owned)
                        .collect(),
                };
                for heading in section.expect("a section").names() {
                    declared.insert((
                        archetype.clone().expect("a document type"),
                        heading.clone(),
                        columns.clone(),
                    ));
                }
            }
            assert_eq!(declared, fixed, "{names:?}");
        }
    }
}
