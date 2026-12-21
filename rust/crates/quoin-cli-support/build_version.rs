// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Resolve the version baked into the CLI, shared by `build.rs` and its
//! regression test.

use std::path::Path;
use std::process::Command;

use ix_trace_rs::implements;

/// Describe `dir` from its release tags only, so a `plugin-v*` tag never names
/// the CLI build.
#[implements("FR-002-AC-4")]
pub(crate) fn resolve_version(dir: &Path, package_version: &str) -> String {
    let described = Command::new("git")
        .current_dir(dir)
        .args(["describe", "--tags", "--match", "v[0-9]*"])
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| String::from_utf8(output.stdout).ok());
    normalize_version(described.as_deref(), package_version)
}

/// Strip the leading `v` from a description, or fall back to the package
/// version when there is none.
#[implements("FR-002-AC-3")]
#[implements("FR-002-AC-4")]
pub(crate) fn normalize_version(described: Option<&str>, package_version: &str) -> String {
    described
        .map(|version| version.trim().trim_start_matches('v'))
        .filter(|version| !version.is_empty())
        .unwrap_or(package_version)
        .to_owned()
}
