// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Executable evidence for the semantic architecture record metrics (NFR-013).

#![allow(
    clippy::expect_used,
    reason = "test fixtures use expect as the failure report"
)]

use ix_trace_rs::trace;
use std::path::{Path, PathBuf};

const ARCH: &str = "docs/semantic-module-architecture";

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(3)
        .expect("crate is under rust/crates")
        .to_path_buf()
}

#[trace("NFR-013-M-1")]
#[test]
fn normative_architecture_records_name_their_governing_requirement_or_decision() {
    let base = root().join(ARCH);
    let index = std::fs::read_to_string(base.join("index.md")).expect("index reads");
    let normative: Vec<_> = index
        .lines()
        .filter(|line| line.contains("proposed normative"))
        .collect();
    for (file, requirement_ids) in [
        ("planes-and-authority.md", &["FR-117", "FR-119"][..]),
        ("ownership-and-boundaries.md", &["FR-118", "FR-050"][..]),
        ("dynamic-and-generated.md", &["FR-049"][..]),
    ] {
        let line = normative
            .iter()
            .find(|line| line.contains(&format!("({file})")))
            .expect("every normative record is indexed as proposed normative");
        let content = std::fs::read_to_string(base.join(file)).expect("record reads");
        for requirement in requirement_ids {
            assert!(
                line.contains(requirement),
                "index entry for {file} lacks {requirement}"
            );
            assert!(
                content.contains(requirement),
                "normative record {file} lacks {requirement}"
            );
        }
    }
}

#[trace("NFR-013-M-2")]
#[test]
fn architecture_index_links_resolve_to_existing_local_records() {
    let base = root().join(ARCH);
    for file in ["index.md", "adr/index.md"] {
        let document = std::fs::read_to_string(base.join(file)).expect("architecture index reads");
        for line in document.lines() {
            let Some(open) = line.find("](") else {
                continue;
            };
            let Some(close) = line[open + 2..].find(')') else {
                continue;
            };
            let target = &line[open + 2..open + 2 + close];
            if target.starts_with("http:")
                || target.starts_with("https:")
                || target.starts_with("ix:")
            {
                continue;
            }
            let path = target.split('#').next().unwrap_or(target);
            assert!(
                base.join(file)
                    .parent()
                    .expect("parent")
                    .join(path)
                    .exists(),
                "broken link in {file}: {target}"
            );
        }
    }
}

#[trace("NFR-013-M-3")]
#[test]
fn provisional_and_unresolved_decisions_are_not_presented_as_normative() {
    let base = root().join(ARCH);
    let index = std::fs::read_to_string(base.join("index.md")).expect("index reads");
    let ledger = std::fs::read_to_string(base.join("decision-ledger.md")).expect("ledger reads");
    let adr_index = std::fs::read_to_string(base.join("adr/index.md")).expect("ADR index reads");
    assert_eq!(
        adr_index
            .lines()
            .filter(|line| line.contains("| proposed |"))
            .count(),
        2,
        "every local ADR remains explicitly proposed until its promotion gate is met"
    );
    assert!(adr_index.contains("Named Quoin/Quire maintainer review on issue #289 PR"));
    let arch005 = ledger
        .lines()
        .find(|line| line.contains("`ARCH-005`"))
        .expect("ARCH-005 row exists");
    assert!(arch005.contains("provisional") && arch005.contains("gate `filament-core-data#9`"));
    assert!(
        !arch005.contains("| normative |"),
        "provisional ARCH-005 cannot be unqualified normative"
    );
    let arch006 = ledger
        .lines()
        .find(|line| line.contains("`ARCH-006`"))
        .expect("ARCH-006 row exists");
    assert!(arch006.contains("publication provisional"));
    assert!(index.contains("proposed normative"));
}
