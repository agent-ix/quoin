// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The record reader and the systems reader give every table (FR-029).

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "in a test, a panic IS the failure report"
)]

use std::path::Path;

use ix_trace_rs::trace;
use quoin_quire::coverage::Request;
use quoin_quire::ids::{ModuleRoot, ScopeRoot};
use quoin_quire::records::{self, Document, Table};
use quoin_quire::{ModuleSelection, systems};

/// The levels and texts of the headings above a table, and its section.
type Placed<'a> = (Vec<(u8, &'a str)>, Option<&'a str>);

/// A repository with the one record `FR-001` that has this body.
fn repository(body: &str) -> (tempfile::TempDir, ModuleSelection) {
    let modules =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/module-no-traceability");
    let work = tempfile::tempdir().unwrap();
    std::fs::create_dir(work.path().join("spec")).unwrap();
    std::fs::write(
        work.path().join("spec/FR-001.md"),
        format!("---\nid: FR-001\ntype: FR\n---\n{body}"),
    )
    .unwrap();
    let selection = ModuleSelection::Closed(vec![ModuleRoot::open(&modules).unwrap()]);
    (work, selection)
}

fn read(body: &str) -> Document {
    let (work, selection) = repository(body);
    let mut corpus = records::read_documents(work.path(), &selection, &[]).unwrap();
    corpus.documents.remove(0)
}

/// A table whose one row holds `id`.
fn table(id: &str) -> String {
    format!("| ID | Criteria |\n| --- | --- |\n| {id} | text of {id} |\n")
}

/// The id of each table's first row.
fn ids<'a>(tables: impl IntoIterator<Item = &'a Table>) -> Vec<&'a str> {
    tables
        .into_iter()
        .map(|table| table.rows[0][0].as_str())
        .collect()
}

fn all(document: &Document) -> Vec<&str> {
    ids(document.all_tables.iter().map(|placed| &placed.table))
}

#[trace("FR-029-AC-28")]
#[test]
fn every_table_of_a_section_is_given_in_document_order() {
    const HEADING: &str = "Acceptance Criteria";
    let [one, two] = ["A-1", "A-2"].map(table);
    for (case, body, first) in [
        (
            "a sentence between",
            format!("## {HEADING}\n\n{one}\nMore of them.\n\n{two}"),
            "A-1",
        ),
        (
            "a sub-heading",
            format!("## {HEADING}\n\n{one}\n### Errors\n\n{two}"),
            "A-1",
        ),
        (
            "the same heading twice",
            format!("## {HEADING}\n\n{one}\n## Other\n\ntext\n\n## {HEADING}\n\n{two}"),
            "A-2",
        ),
    ] {
        let document = read(&format!("# FR-001: x\n\n{body}"));
        assert_eq!(ids(document.tables_of(HEADING)), ["A-1", "A-2"], "{case}");
        assert_eq!(all(&document), ["A-1", "A-2"], "{case}");
        // The older member is as before.
        assert_eq!(ids([&document.tables[HEADING]]), [first], "{case}");
    }

    let control = read(&format!("# FR-001: x\n\n## {HEADING}\n\n{one}"));
    assert_eq!(all(&control), ["A-1"]);
    assert_eq!(control.all_tables[0].table, control.tables[HEADING]);
    assert_eq!(control.tables_of("Other").count(), 0);
}

/// Provenance: PLAT-2814
#[trace("FR-029-AC-30")]
#[test]
fn the_text_below_every_heading_is_given_in_document_order() {
    let document = read(
        "before\n\n# FR-001: x\n\ntitle\n\n## Parts\n\none\n\n### Small\n\ntwo\n\n## Other\n\nthree\n\n## Parts\n\nfour\n",
    );
    let texts: Vec<&str> = document
        .all_sections
        .iter()
        .map(|placed| placed.text.trim())
        .collect();
    assert_eq!(texts, ["before", "title", "one", "two", "three", "four"]);
    let parts: Vec<(&str, &str)> = document
        .sections_of("Parts")
        .map(|placed| {
            let own = placed.headings.last().unwrap();
            (own.text.as_str(), placed.text.trim())
        })
        .collect();
    assert_eq!(
        parts,
        [("Parts", "one"), ("Small", "two"), ("Parts", "four")]
    );
    // The older member is as before.
    assert_eq!(document.sections["Parts"].trim(), "four");
}

#[trace("FR-029-AC-28")]
#[test]
fn a_table_is_given_with_the_headings_above_it() {
    let [before, title, section, below, last] =
        ["BEFORE", "TITLE", "SECTION", "BELOW", "LAST"].map(table);
    let document = read(&format!(
        "{before}\n# FR-001: x\n\n{title}\n## Parts\n\n{section}\n### Small\n\n#### Bolts\n\n{below}\n## Ports\n\n{last}"
    ));
    let placed: Vec<Placed<'_>> = document
        .all_tables
        .iter()
        .map(|placed| {
            let headings = placed
                .headings
                .iter()
                .map(|heading| (heading.level, heading.text.as_str()))
                .collect();
            (headings, placed.section())
        })
        .collect();
    let title = (1, "FR-001: x");
    assert_eq!(
        all(&document),
        ["BEFORE", "TITLE", "SECTION", "BELOW", "LAST"]
    );
    assert_eq!(
        placed,
        [
            (vec![], None),
            (vec![title], None),
            (vec![title, (2, "Parts")], Some("Parts")),
            (
                vec![title, (2, "Parts"), (3, "Small"), (4, "Bolts")],
                Some("Parts")
            ),
            (vec![title, (2, "Ports")], Some("Ports")),
        ]
    );
}

#[trace("FR-029-AC-28")]
#[test]
fn a_table_in_a_fenced_code_block_is_an_example_and_not_given() {
    let [example, real, last] = ["EXAMPLE", "REAL", "LAST"].map(table);
    let document = read(&format!(
        "# FR-001: x\n\n## Parts\n\n```markdown\n{example}```\n\n{real}\n~~~\n{example}~~~\n{last}"
    ));
    assert_eq!(all(&document), ["REAL", "LAST"]);
}

#[trace("FR-029-AC-29")]
#[test]
fn every_systems_table_of_a_document_is_read() {
    let part = |name: &str| {
        format!(
            "| Owner | Declared Type | Multiplicity |\n| --- | --- | --- |\n| {name} | Engine | 1 |\n"
        )
    };
    let [first, second, below, again] = ["P-1", "P-2", "P-3", "P-4"].map(part);
    let (work, modules) = repository(&format!(
        "# FR-001: x\n\n## Parts\n\n{first}\nAnd one more.\n\n{second}\n### Small\n\n{below}\n## Notes\n\ntext\n\n## Parts\n\n{again}"
    ));
    let loaded = systems::load(&Request {
        scope: ScopeRoot::open(work.path()).unwrap(),
        modules,
    })
    .unwrap();
    let owners: Vec<&str> = loaded
        .parts
        .iter()
        .map(|part| part.owner.as_str())
        .collect();
    assert_eq!(owners, ["P-1", "P-2", "P-3", "P-4"]);
}
