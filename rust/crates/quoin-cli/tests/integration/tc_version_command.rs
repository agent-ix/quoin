// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The version string the build script bakes into the CLI.

#![allow(
    clippy::expect_used,
    reason = "in a test, a panic IS the failure report"
)]

#[path = "../../../quoin-cli-support/build_version.rs"]
mod build_version;

use std::path::Path;
use std::process::Command;

use ix_trace_rs::trace;

fn git(dir: &Path, args: &[&str]) {
    let status = Command::new("git")
        .current_dir(dir)
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "tag.gpgsign=false",
        ])
        .args(args)
        .status()
        .expect("git runs");
    assert!(status.success(), "git {args:?} failed");
}

#[trace("FR-002-AC-3", "FR-002-AC-4")]
#[test]
fn fr_002_ac_3_ac_4_normaliser_strips_the_v_and_falls_back_when_empty() {
    let normalize = |described| build_version::normalize_version(described, "9.8.7");

    assert_eq!(normalize(Some("v1.2.3\n")), "1.2.3");
    assert_eq!(normalize(Some("v1.2.3-4-gabc1234\n")), "1.2.3-4-gabc1234");
    assert_eq!(normalize(Some("\n")), "9.8.7");
    assert_eq!(normalize(None), "9.8.7");
}

#[trace("FR-002-AC-4")]
#[test]
fn fr_002_ac_4_a_dirty_tree_is_described_from_its_release_tag_only() {
    let repo = tempfile::tempdir().expect("tempdir");
    let dir = repo.path();
    git(dir, &["init", "-q", "-b", "trunk"]);
    std::fs::write(dir.join("file"), "one\n").expect("write");
    git(dir, &["add", "file"]);
    git(dir, &["commit", "-q", "-m", "one"]);
    git(dir, &["tag", "v1.2.3"]);
    git(dir, &["commit", "-q", "--allow-empty", "-m", "two"]);
    git(dir, &["tag", "plugin-v9.9.9"]);
    std::fs::write(dir.join("file"), "uncommitted\n").expect("write");

    let version = build_version::resolve_version(dir, "9.8.7");

    assert!(version.starts_with("1.2.3-1-g"), "{version}");
    assert!(!version.ends_with("-dirty"), "{version}");
}
