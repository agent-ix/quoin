// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The `.gitattributes` line the record help advises covers a stored record.

#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "integration-test assertions use panics as the failure report"
)]

use std::path::Path;
use std::process::Command;

use ix_trace_rs::trace;

/// Run `program` in `directory`, returning its stdout.
fn run(program: &str, directory: &Path, args: &[&str]) -> String {
    let output = Command::new(program)
        .current_dir(directory)
        .args(args)
        .output()
        .expect("the command runs");
    assert!(
        output.status.success(),
        "{program} {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("output is UTF-8")
}

#[trace("FR-063-AC-18")]
#[test]
fn the_advised_attributes_line_unsets_text_on_a_stored_record() {
    let quoin = env!("CARGO_BIN_EXE_quoin");
    let sample = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../docs/examples/regulated-baseline/project/change-assurance-record.json");
    let repo = tempfile::tempdir().expect("scratch repository");
    let written = run(
        quoin,
        repo.path(),
        &[
            "change-assurance",
            "write-record",
            "--repo",
            ".",
            "--input",
            sample.to_str().expect("UTF-8 path"),
            "--json",
        ],
    );
    let written: serde_json::Value = serde_json::from_str(&written).expect("write-record JSON");
    let record = Path::new(written["path"].as_str().expect("record path"));
    let record = record
        .strip_prefix(".")
        .unwrap_or(record)
        .to_str()
        .expect("UTF-8 path");
    run("git", repo.path(), &["init", "--quiet"]);

    for command in ["record-digest", "write-record"] {
        let help = run(quoin, repo.path(), &["change-assurance", command, "--help"]);
        let line = help
            .lines()
            .map(str::trim)
            .find(|line| line.ends_with(" -text"))
            .expect("the help states a .gitattributes line");
        std::fs::write(repo.path().join(".gitattributes"), format!("{line}\n"))
            .expect("attributes written");
        assert_eq!(
            run("git", repo.path(), &["check-attr", "text", "--", record]),
            format!("{record}: text: unset\n"),
            "{command} advises `{line}`"
        );
    }
}
