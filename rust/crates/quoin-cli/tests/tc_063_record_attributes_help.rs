// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The `.gitattributes` line the record help advises covers a stored record.

#![allow(
    clippy::expect_used,
    reason = "integration-test assertions use panics as the failure report"
)]

use std::process::Command;

use ix_trace_rs::trace;

#[trace("FR-063-AC-18")]
#[test]
fn the_advised_attributes_line_unsets_text_on_a_stored_record() {
    for command in ["record-digest", "write-record"] {
        let help = Command::new(env!("CARGO_BIN_EXE_quoin"))
            .args(["change-assurance", command, "--help"])
            .output()
            .expect("the native quoin binary runs");
        let help = String::from_utf8(help.stdout).expect("help is UTF-8");
        let line = help
            .lines()
            .map(str::trim)
            .find(|line| line.ends_with(" -text"))
            .expect("the help states a .gitattributes line");

        let repo = tempfile::tempdir().expect("scratch repository");
        let git = |args: &[&str]| {
            let output = Command::new("git")
                .arg("-C")
                .arg(repo.path())
                .args(args)
                .output()
                .expect("git runs");
            assert!(output.status.success(), "git {args:?}");
            String::from_utf8(output.stdout).expect("git output is UTF-8")
        };
        git(&["init", "--quiet"]);
        std::fs::write(repo.path().join(".gitattributes"), format!("{line}\n"))
            .expect("attributes written");
        // The path `write-record` retains revision 1 of record `CA-001` at.
        let record = "spec/evidence/change-assurance/records/CA-001/1.json";
        assert_eq!(
            git(&["check-attr", "text", "--", record]),
            format!("{record}: text: unset\n"),
            "{command} advises `{line}`"
        );
    }
}
