// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The shipped `quoin validate` command keeps findings advisory until strict.

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "test assertions report command-contract failures"
)]

mod installed_binary;
#[cfg(unix)]
mod seeded_fault;

use ix_trace_rs::trace;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

fn materialize(root: &Path, files: &BTreeMap<String, Vec<String>>) {
    for (relative, lines) in files {
        let path = root.join(relative);
        std::fs::create_dir_all(path.parent().expect("fixture path has a parent"))
            .expect("fixture parent is created");
        std::fs::write(path, lines.join("\n")).expect("fixture file is written");
    }
}

fn invoke(root: &Path, strict: bool) -> std::process::Output {
    let mut command = Command::new(installed_binary::quoin_binary());
    command.args(["validate", "--repo"]);
    command.arg(root);
    command.arg("--json");
    if strict {
        command.arg("--strict");
    }
    command.output().expect("the native quoin binary runs")
}

/// The findings of a run that exited with `code`, whose whole standard output
/// is the one report.
fn report(output: &std::process::Output, code: i32) -> Value {
    assert_eq!(
        output.status.code(),
        Some(code),
        "the exit status of validate"
    );
    let mut report: Value = serde_json::from_slice(&output.stdout).expect("one JSON report");
    let findings = report["findings"].take();
    assert_eq!(report, json!({ "findings": null }));
    findings
}

/// A gate that only counts matches of the text its claim forbids is reported
/// once it is wired into the build, and is silent while unwired. The finding
/// remains advisory unless the explicit strict flag turns it into a partial
/// command result.
#[trace("FR-043-AC-20")]
#[test]
fn tc_521_validate_keeps_findings_advisory_until_strict() {
    let scratch = tempfile::tempdir().unwrap();
    materialize(
        scratch.path(),
        &BTreeMap::from([(
            "scripts/check.sh".to_owned(),
            vec![
                "#!/bin/sh".to_owned(),
                "# Gate for FR-001-AC-1: no production symbol shall call `unwrap`.".to_owned(),
                "grep -rn \"unwrap()\" src/ | wc -l".to_owned(),
            ],
        )]),
    );
    assert_eq!(report(&invoke(scratch.path(), true), 0), json!([]));

    materialize(
        scratch.path(),
        &BTreeMap::from([(
            "Makefile".to_owned(),
            vec!["gate:".to_owned(), "\t./scripts/check.sh".to_owned()],
        )]),
    );
    let advisory = report(&invoke(scratch.path(), false), 0);
    assert_eq!(report(&invoke(scratch.path(), true), 1), advisory);

    let findings = advisory.as_array().unwrap();
    assert_eq!(findings.len(), 1, "{advisory}");
    let finding = &findings[0];
    assert_eq!(finding["kind"], "gate-that-gates-nothing");
    assert_eq!(finding["obligation"], "FR-001-AC-1");
    assert_eq!(finding["path"], "scripts/check.sh");
    assert_eq!(finding["line"], 3);
    assert_eq!(finding["wiredBy"], "Makefile");
    assert!(finding["summary"].as_str().unwrap().contains("only counts"));
    assert!(
        finding["remedy"]
            .as_str()
            .unwrap()
            .contains("exit non-zero")
    );
}

/// Validate and catalog: a tool that misses the gate that cannot fail.
#[cfg(unix)]
#[trace("FR-297-AC-5")]
#[test]
fn a_tool_that_reports_no_finding_fails_the_validate_check() {
    seeded_fault::require_failure(
        "tc_521_validate_keeps_findings_advisory_until_strict",
        "the exit status of validate",
        r#"if [ "$1" = validate ]; then echo '{"findings":[]}'; exit 0; fi
exec "$REAL" "$@""#,
    );
}
