// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The record reader keeps the repository of a link target (FR-029).

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "in a test, a panic IS the failure report"
)]

use std::path::Path;

use ix_trace_rs::trace;
use quoin_quire::ids::ModuleRoot;
use quoin_quire::{ModuleSelection, records};

#[trace("FR-029-AC-27")]
#[test]
fn a_link_keeps_its_target_as_written_beside_its_short_id() {
    let modules =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/module-no-traceability");
    let work = tempfile::tempdir().unwrap();
    std::fs::create_dir(work.path().join("spec")).unwrap();
    let targets = [
        ("StR-001", "traces_to"),
        ("ix://Example-Org/pump/StR-001", "traces_to"),
        ("ix://example-org/pump/StR-001", "traces_to"),
        ("ix://example-org/web-shop/StR-001", "traces_to"),
    ];
    let entries = targets
        .iter()
        .rev()
        .map(|(target, kind)| format!("  - target: \"{target}\"\n    type: \"{kind}\"\n"))
        .collect::<Vec<_>>()
        .concat();
    std::fs::write(
        work.path().join("spec/FR-001.md"),
        format!(
            "---\nid: FR-001\ntype: FR\nrelationships:\n{entries}  - target: \"StR-002\"\n---\n\n# FR-001: x\n"
        ),
    )
    .unwrap();
    let selection = ModuleSelection::Closed(vec![ModuleRoot::open(&modules).unwrap()]);
    let corpus = records::read_documents(work.path(), &selection, &[]).unwrap();
    let document = &corpus.documents[0];

    let links: Vec<_> = document
        .links()
        .into_iter()
        .map(|link| (link.target, link.id, link.kind))
        .collect();
    let mut expected: Vec<_> = targets
        .iter()
        .map(|(target, kind)| {
            (
                (*target).to_owned(),
                "StR-001".to_owned(),
                (*kind).to_owned(),
            )
        })
        .collect();
    expected.insert(
        1,
        (
            "StR-002".to_owned(),
            "StR-002".to_owned(),
            "references".to_owned(),
        ),
    );
    assert_eq!(links, expected);
    assert_eq!(
        document.edges,
        [
            ("StR-001".to_owned(), "traces_to".to_owned()),
            ("StR-002".to_owned(), "references".to_owned()),
        ]
    );
}
