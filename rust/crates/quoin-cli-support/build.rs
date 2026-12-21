// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Bake Quoin's source version into the shared evidence readers.

use std::path::Path;

mod build_git;
mod build_version;

fn main() {
    let directory = Path::new(".");
    // Watch Git's backing paths because linked worktrees expose .git as a file.
    for path in build_git::watched_paths(directory) {
        println!("cargo:rerun-if-changed={}", path.display());
    }
    let version = build_version::resolve_version(directory, env!("CARGO_PKG_VERSION"));
    println!("cargo:rustc-env=QUOIN_VERSION={version}");
}
