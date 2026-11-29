// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! FR-096 check that the boundary type sources name no foreign runtime type.

#![allow(
    clippy::expect_used,
    reason = "test assertions intentionally panic on a violated contract"
)]

use ix_trace_rs::trace;
use std::path::Path;

#[trace("FR-096-AC-7")]
#[test]
fn generated_boundary_type_sources_exclude_foreign_runtime_types_and_reject_a_planted_type() {
    fn check_type_surface(source: &str) -> Result<(), String> {
        let forbidden = [
            "NodeRuntime",
            "NodeObject",
            "NpmRuntimeValue",
            "OclifCommand",
        ];
        forbidden
            .into_iter()
            .find(|name| {
                source
                    .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                    .any(|t| t == *name)
            })
            .map_or(Ok(()), |name| Err(name.to_owned()))
    }

    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut pending = vec![root];
    let mut files = Vec::new();
    while let Some(directory) = pending.pop() {
        for entry in std::fs::read_dir(directory).expect("boundary source directory is readable") {
            let path = entry.expect("directory entry is readable").path();
            if path.is_dir() {
                pending.push(path);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                files.push(path);
            }
        }
    }
    assert!(!files.is_empty(), "boundary source population is non-empty");
    for path in files {
        let source = std::fs::read_to_string(&path).expect("boundary source is UTF-8");
        assert_eq!(check_type_surface(&source), Ok(()), "{}", path.display());
    }

    assert_eq!(
        check_type_surface("pub struct NodeRuntime { value: String }"),
        Err("NodeRuntime".to_owned())
    );
}
