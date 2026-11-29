// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Boundary refusals leave the repository untouched (FR-096).

#![allow(
    clippy::unwrap_used,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use ix_cli_kit::exit::Outcome;
use ix_trace_rs::trace;
use quoin_core::dispatch::read_request;
use quoin_core::error::CoreErrorCode;
use quoin_core::runtime::{RuntimeSettings, dispatch};
use serde_json::json;

/// Every path under `root`, with file contents.
fn tree(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut found = BTreeMap::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        for entry in std::fs::read_dir(directory).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                found.insert(path.clone(), Vec::new());
                pending.push(path);
            } else {
                let bytes = std::fs::read(&path).unwrap();
                found.insert(path, bytes);
            }
        }
    }
    found
}

#[trace("FR-096-AC-3")]
#[test]
fn unknown_operations_malformed_json_and_escaping_paths_refuse_without_writing() {
    let scratch = tempfile::tempdir().unwrap();
    let repo = scratch.path().join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    std::fs::write(scratch.path().join("outside.bin"), b"outside").unwrap();
    let before = tree(scratch.path());
    let root = repo.to_str().unwrap();
    let settings = RuntimeSettings::default();

    let unknown =
        dispatch("measurement.nonesuch", &json!({ "repo": root }), &settings).unwrap_err();
    assert_eq!(unknown.code, CoreErrorCode::UnknownOp);
    assert_eq!(unknown.outcome(), Outcome::Invalid);

    for malformed in [&b"{\"repo\": "[..], b"[1]", b"\xff"] {
        let refused = read_request(malformed).unwrap_err();
        assert_eq!(refused.code, CoreErrorCode::BadJson);
        assert_eq!(refused.outcome(), Outcome::Invalid);
    }

    let escaping = dispatch(
        "measurement.attach",
        &json!({ "repo": root, "path": "../outside.bin", "media_type": "application/x-profile" }),
        &settings,
    )
    .unwrap_err();
    assert_eq!(escaping.code, CoreErrorCode::BadRequest);
    assert!(
        escaping.message.contains("QM-ATTACHMENT-INVALID"),
        "{escaping}"
    );
    assert_eq!(escaping.outcome(), Outcome::Invalid);

    assert_eq!(tree(scratch.path()), before);
}

/// A root that is left through a symlink: as the source of a read, and as the
/// store a write would land in.
#[cfg(unix)]
#[trace("FR-096-AC-3")]
#[test]
fn a_symlink_leading_out_of_the_root_is_refused_without_writing() {
    let scratch = tempfile::tempdir().unwrap();
    let repo = scratch.path().join("repo");
    let outside = scratch.path().join("outside");
    std::fs::create_dir_all(repo.join("spec")).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("secret.bin"), b"outside").unwrap();
    std::fs::write(repo.join("inside.bin"), b"inside").unwrap();
    std::os::unix::fs::symlink(outside.join("secret.bin"), repo.join("link.bin")).unwrap();
    std::os::unix::fs::symlink(&outside, repo.join("spec/evidence")).unwrap();
    let before = tree(scratch.path());
    let attach = |source: &str| {
        dispatch(
            "measurement.attach",
            &json!({
                "repo": repo.to_str().unwrap(),
                "path": source,
                "media_type": "application/x-profile"
            }),
            &RuntimeSettings::default(),
        )
        .unwrap_err()
    };

    let read = attach("link.bin");
    assert_eq!(read.code, CoreErrorCode::BadRequest);
    assert_eq!(read.outcome(), Outcome::Invalid);
    assert!(read.message.contains("is a symbolic link"), "{read}");

    let write = attach("inside.bin");
    assert_eq!(write.code, CoreErrorCode::Refused);
    assert_eq!(write.outcome(), Outcome::Refused);
    assert!(write.message.contains("is a symlink"), "{write}");

    assert_eq!(tree(scratch.path()), before);
}
