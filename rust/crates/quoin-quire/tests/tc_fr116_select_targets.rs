// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The targets a job observes are resolved through the FR-078 selection.

#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "test fixtures use expect and indexing as the failure report"
)]

use ix_trace_rs::trace;
use quoin_quire::coverage::Request as ScopeRequest;
use quoin_quire::evidence::select_targets;
use quoin_quire::{ModuleSelection, ids};
use std::path::PathBuf;

fn scope_at(root: &std::path::Path) -> ScopeRequest {
    ScopeRequest {
        scope: ids::ScopeRoot::open(root).expect("fixture scope exists"),
        modules: ModuleSelection::Closed(vec![
            ids::ModuleRoot::open(root).expect("fixture module exists"),
        ]),
    }
}

fn copy_tree(source: &std::path::Path, destination: &std::path::Path) {
    std::fs::create_dir_all(destination).expect("root");
    for item in std::fs::read_dir(source).expect("directory") {
        let item = item.expect("entry");
        let target = destination.join(item.file_name());
        if item.file_type().expect("type").is_dir() {
            copy_tree(&item.path(), &target);
        } else {
            std::fs::copy(item.path(), target).expect("copy");
        }
    }
}

#[trace("FR-116-AC-13", "FR-116-AC-14")]
#[test]
fn an_id_resolves_to_its_one_row_and_otherwise_to_its_own_cause() {
    let source = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/analysis");
    let temporary = tempfile::tempdir().expect("temporary");
    copy_tree(&source, temporary.path());
    std::fs::write(
        temporary.path().join("spec/FR-002-other.md"),
        "---\nid: FR-002\ntype: FR\ntitle: Duplicate rendered target\n---\n\n## Acceptance Criteria\n\n| ID | Criteria | Verification |\n|----|----------|--------------|\n| FR-001-AC-1 | The same rendered criterion appears in another source document. | Analysis |\n",
    )
    .expect("duplicate row");
    let ids = ["FR-001-AC-2", "FR-001-AC-1", "FR-999-AC-1", "FR-001-AC-2"]
        .map(str::to_owned)
        .to_vec();
    let (targets, unresolved) =
        select_targets(&scope_at(temporary.path()), &ids).expect("selection");
    assert_eq!(targets.len(), 1, "{targets:?}");
    assert_eq!(targets[0].id, "FR-001-AC-2");
    let causes = unresolved
        .iter()
        .map(|item| (item.id.as_str(), item.cause))
        .collect::<Vec<_>>();
    assert_eq!(
        causes,
        [
            ("FR-001-AC-1", "ambiguous-target"),
            ("FR-999-AC-1", "invalid-target")
        ]
    );
}
