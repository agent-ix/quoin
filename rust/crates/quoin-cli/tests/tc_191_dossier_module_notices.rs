// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Which module-load notices fail the `flow-findings` source (FR-191).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use ix_trace_rs::trace;

const M3_KINDS: [&str; 2] = ["threat-model", "records-of-processing"];

/// `widgets` is in no edge vocabulary, so the load has an advisory to report.
const ADVISORY: &str = "name: dossier-advisory
artifact_types:
  - name: FR
    allowed_links: [widgets]
";

/// `broken` names a schema file the module lacks, so it does not load.
const BROKEN: &str = "name: dossier-broken
artifact_types:
  - name: FR
  - name: broken
    frontmatter_schema_ref: schemas/missing.json
";

fn generate(work: &Path, manifest: &str, kind: &str) -> Output {
    fs::create_dir_all(work.join("spec")).unwrap();
    fs::create_dir_all(work.join("module")).unwrap();
    fs::write(work.join("module/manifest.yaml"), manifest).unwrap();
    Command::new(env!("CARGO_BIN_EXE_quoin"))
        .args([
            "dossier",
            "generate",
            "--doc",
            kind,
            "--version",
            "1",
            "--module",
            "module",
            "--json",
        ])
        .current_dir(work)
        .output()
        .expect("quoin starts")
}

#[trace("FR-191-AC-39")]
#[test]
fn an_advisory_module_notice_does_not_fail_the_source() {
    for kind in M3_KINDS {
        let work = tempfile::tempdir().unwrap();
        let output = generate(work.path(), ADVISORY, kind);
        // Exit 1: written, with the gaps an empty repository has.
        assert_eq!(
            output.status.code(),
            Some(1),
            "{kind}: {} {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(work.path().join("dossier").is_dir(), "{kind}");
    }
}

#[trace("FR-191-AC-40")]
#[test]
fn an_archetype_that_does_not_load_fails_the_source() {
    for kind in M3_KINDS {
        let work = tempfile::tempdir().unwrap();
        let output = generate(work.path(), BROKEN, kind);
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert_eq!(output.status.code(), Some(3), "{kind}: {stdout}");
        assert!(
            stdout.contains("archetype 'broken'") && stdout.contains("did not load"),
            "{kind}: {stdout}"
        );
        assert!(!work.path().join("dossier").exists(), "{kind}");
    }
}
