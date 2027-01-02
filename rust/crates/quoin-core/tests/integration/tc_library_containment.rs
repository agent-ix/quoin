// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The library half of `quoin-core` holds no host capability, checked by the
//! shared Engineering Assurance auditor rather than by a local one.
//!
//! The boundary rule is that [`crate::runtime`] is the sole host-capability
//! construction surface. Everything decidable lives in the library so it is
//! unit-testable without spawning a process. Prose is not a gate. A single
//! `std::fs::read_to_string` added to `ops/` would pass every existing test,
//! pass clippy, and quietly make the boundary untestable without a filesystem.
//!
//! The audit is `engineering_assurance::source_audit`, consumed, not regrown.
//! quoin does not own a second syn-based Rust source auditor; when this one
//! does not fit, the answer is a ticket in agent-ix/engineering-assurance.

use ix_trace_rs::trace;
use std::path::{Path, PathBuf};

use engineering_assurance::source_audit::{
    RustSourceAuditRole, RustSourceFindingCategory, audit_rust_source,
};

/// The explicit production host constructor, with its submodules, is
/// capability-bearing boundary code. Everything else under `src/` is the
/// reusable, filesystem-free engine.
const BOUNDARY: [&str; 2] = ["src/runtime.rs", "src/runtime"];

/// A test module in a file of its own that reads a pinned schema from a local
/// Git library, and the line of its parent that compiles it in tests alone.
/// The audit reads one file, so it cannot see that line.
const TEST_SOURCE: [&str; 2] = [
    "src/ops/design_approval/reducer_tests.rs",
    "src/ops/design_approval/reducer.rs",
];
const TEST_ONLY: &str = "#[cfg(test)]\n#[path = \"reducer_tests.rs\"]\nmod tests;";

fn crate_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf()
}

/// Collect every `.rs` file under `dir`, so a module added tomorrow is audited
/// without anyone remembering to extend a list. A hard-coded list is the
/// failure mode this walk exists to avoid.
fn library_sources(root: &Path, dir: &Path, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<std::io::Result<Vec<_>>>()?;
    entries.sort();
    for path in entries {
        if BOUNDARY.iter().any(|boundary| path == root.join(boundary)) {
            continue;
        }
        if path.is_dir() {
            library_sources(root, &path, out)?;
        } else if path.extension().is_some_and(|ext| ext == "rs")
            && path != root.join(TEST_SOURCE[0])
        {
            out.push(path);
        }
    }
    Ok(())
}

/// Provenance: quoin#373
#[trace("FR-096")]
#[test]
fn tc_373_the_library_half_names_no_host_capability() {
    let root = crate_root();
    let mut sources = Vec::new();
    let walk = library_sources(&root, &root.join("src"), &mut sources);
    let mut offences = match walk {
        Ok(()) => Vec::new(),
        Err(error) => vec![format!("src/: unwalkable ({error})")],
    };

    let parent = std::fs::read_to_string(root.join(TEST_SOURCE[1])).unwrap_or_default();
    if !parent.contains(TEST_ONLY) {
        offences.push(format!("{} is not for tests alone", TEST_SOURCE[0]));
    }

    for path in &sources {
        let relative = path.strip_prefix(&root).unwrap_or(path).display();
        let bytes = match std::fs::read(path) {
            Ok(bytes) => bytes,
            // Not a panic: the workspace lints `clippy::panic` in tests as
            // well as production, and an unreadable source belongs in the same
            // report as a containment breach rather than aborting it.
            Err(error) => {
                offences.push(format!("{relative}: unreadable ({error})"));
                continue;
            }
        };

        let findings = match audit_rust_source(&bytes, RustSourceAuditRole::ReusableLibrary) {
            Ok(findings) => findings,
            Err(error) => {
                offences.push(format!("{relative}: {} ({error})", error.code()));
                continue;
            }
        };

        for finding in findings {
            if finding.category() == RustSourceFindingCategory::ForbiddenCapability {
                offences.push(format!("{relative}: {:?}", finding.capability()));
            }
        }
    }

    assert_eq!(
        offences,
        Vec::<String>::new(),
        "the library half acquired a host capability; move it into runtime.rs or \
         state why the boundary now needs it"
    );
}
