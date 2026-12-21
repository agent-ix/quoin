// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Suggestions over records on disk, and rejections kept in the repository
//! (FR-264).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::trace;
use quoin_crosswalk::{
    REJECTIONS, Rejection, confirm, from_raw, mapped_records, read_rejections, reject, suggest,
};

const A: &str = "example.invalid/alpha@1";
const B: &str = "example.invalid/beta@2";

#[test]
#[trace("FR-264-AC-3")]
fn a_rejection_is_kept_in_the_repository_and_stops_the_suggestion() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    let control = repo.join("spec/controls/CTL-1.md");
    std::fs::create_dir_all(control.parent().unwrap()).unwrap();
    std::fs::write(
        &control,
        format!("---\nid: CTL-1\ntype: control\n---\n# CTL-1\n\n## Mappings\n\n| Set | Clause |\n|---|---|\n| `{A}` | `A-1` |\n"),
    )
    .unwrap();
    std::fs::write(repo.join("spec/notes.md"), "# not a record\n").unwrap();
    let crosswalks = from_raw(
        vec![(
            A.into(),
            "A-1".into(),
            B.into(),
            "B-1".into(),
            "partial".into(),
            None,
        )],
        BTreeMap::from([
            (A.to_owned(), BTreeSet::from(["A-1".to_owned()])),
            (B.to_owned(), BTreeSet::from(["B-1".to_owned()])),
        ]),
    );
    let records = mapped_records(&repo.join("spec")).unwrap();
    assert_eq!(records.len(), 1);
    assert_eq!(suggest(&records, &crosswalks, &[]).len(), 1);

    let rejection = Rejection {
        record: "CTL-1".into(),
        set: B.into(),
        clause: "B-1".into(),
        by: "ada".into(),
        reason: "covers transport only".into(),
    };
    reject(repo, rejection.clone()).unwrap();
    assert!(repo.join(REJECTIONS).exists());
    let kept = read_rejections(repo).unwrap();
    assert_eq!(kept, [rejection]);
    assert_eq!(suggest(&records, &crosswalks, &kept), []);
    assert!(
        reject(
            repo,
            Rejection {
                record: "CTL-1".into(),
                set: B.into(),
                clause: "B-1".into(),
                by: String::new(),
                reason: "x".into(),
            }
        )
        .is_err()
    );
}

#[test]
#[trace("FR-264-AC-2")]
fn a_confirmed_mapping_is_an_ordinary_row_and_no_longer_suggested() {
    let text = format!(
        "---\nid: CTL-1\ntype: control\n---\n# CTL-1\n\n## Mappings\n\n| Set | Clause |\n|---|---|\n| `{A}` | `A-1` |\n"
    );
    let updated = confirm(&text, B, "B-1").unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("CTL-1.md");
    std::fs::write(&path, updated).unwrap();
    let records = mapped_records(dir.path()).unwrap();
    let crosswalks = from_raw(
        vec![(
            A.into(),
            "A-1".into(),
            B.into(),
            "B-1".into(),
            "partial".into(),
            None,
        )],
        BTreeMap::from([
            (A.to_owned(), BTreeSet::from(["A-1".to_owned()])),
            (B.to_owned(), BTreeSet::from(["B-1".to_owned()])),
        ]),
    );
    assert_eq!(suggest(&records, &crosswalks, &[]), []);
}
