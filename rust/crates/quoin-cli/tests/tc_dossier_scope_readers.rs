// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The record readers of the threat-model, records-of-processing and
//! acceptability-policy dossier sources read `<scope>/spec` only (FR-162-AC-15,
//! FR-191-AC-42). Each test writes a record of the type the document reads in
//! `spec/` and an identical one outside it, and expects only the first.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use ix_trace_rs::trace;

const MODULE: &str = "name: dossier-reader-fixture
artifact_types:
  - name: processing_activity
  - name: threat_model
";

fn record(id: &str, kind: &str) -> String {
    format!("---\nid: {id}\ntitle: {id}\ntype: {kind}\n---\n\n{id}\n")
}

fn generate(work: &Path, doc: &str) -> (Output, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_quoin"))
        .args([
            "dossier",
            "generate",
            "--doc",
            doc,
            "--version",
            "1",
            "--module",
            "module",
            "--json",
        ])
        .current_dir(work)
        .output()
        .expect("quoin starts");
    let text = fs::read_dir(work.join("dossier")).map_or_else(
        |_| String::new(),
        |entries| {
            entries
                .map(|entry| fs::read_to_string(entry.unwrap().path()).unwrap_or_default())
                .collect::<String>()
        },
    );
    (output, text)
}

fn scope(kind: &str) -> tempfile::TempDir {
    let work = tempfile::tempdir().unwrap();
    fs::create_dir_all(work.path().join("spec")).unwrap();
    fs::create_dir_all(work.path().join("module")).unwrap();
    fs::write(work.path().join("module/manifest.yaml"), MODULE).unwrap();
    fs::write(work.path().join("spec/KEPT-1.md"), record("KEPT-1", kind)).unwrap();
    for directory in ["skills/example", "tests/fixtures"] {
        let path = work.path().join(directory);
        fs::create_dir_all(&path).unwrap();
        fs::write(path.join("DECOY-1.md"), record("DECOY-1", kind)).unwrap();
    }
    work
}

#[trace("FR-162-AC-15", "FR-191-AC-42")]
#[test]
fn threat_model_and_records_of_processing_read_only_spec() {
    for (doc, kind) in [
        ("threat-model", "threat_model"),
        ("records-of-processing", "processing_activity"),
    ] {
        let work = scope(kind);
        let (output, text) = generate(work.path(), doc);
        assert!(text.contains("KEPT-1"), "{doc}: {output:?} {text}");
        assert!(!text.contains("DECOY-1"), "{doc}: {text}");
    }
}
