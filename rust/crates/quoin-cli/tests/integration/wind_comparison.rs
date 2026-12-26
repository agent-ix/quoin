// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The published comparison of the wind farm window (FR-293).

#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "fixture and result assertions"
)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use ix_trace_rs::trace;
use quoin_core::access_comparison::Line;
use serde_json::{Value, json};

use super::{access_modules, field_lineage::FAMILIES};

const BEGIN: &str = "<!-- output of quoin access-comparison: begin -->\n\n";
const END: &str = "\n<!-- output of quoin access-comparison: end -->\n";

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

fn example() -> PathBuf {
    repository().join("docs/examples/wind-farm-maintenance-window")
}

#[test]
#[trace("FR-293-AC-14")]
fn the_published_table_is_the_output_of_the_command() {
    let scratch = tempfile::tempdir().expect("module directory");
    let roots = access_modules::roots(scratch.path(), FAMILIES);
    access_modules::strict(&roots);
    let mut command = Command::new(env!("CARGO_BIN_EXE_quoin"));
    command
        .args(["access-comparison", "--request"])
        .arg(example().join("requests/window-comparison.json"));
    for root in roots {
        command.arg("--module").arg(root);
    }
    let output = command.output().expect("run Quoin");
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let diagnostics: Value = serde_json::from_slice(&output.stderr).expect("diagnostics");
    assert_eq!(diagnostics[0]["code"], "CORE_REJECTED");
    let printed = String::from_utf8(output.stdout).expect("UTF-8 report");

    let document = fs::read_to_string(example().join("replay/README.md")).expect("document");
    let (_, rest) = document.split_once(BEGIN).expect("begin of the output");
    let (published, _) = rest.split_once(END).expect("end of the output");
    assert!(
        printed == published,
        "replay/README.md is not the output of the command, which is:\n{printed}"
    );
}

#[test]
#[trace("FR-293-AC-14")]
fn the_audit_logs_hold_the_rows_and_the_coverage_of_the_fixture() {
    for (name, kind) in [
        ("audit-t7-open", "complete"),
        ("audit-t7-expired", "partial"),
    ] {
        let artifact = repository()
            .join("tests/fixtures/wind-reference/v1/artifacts")
            .join(name)
            .with_extension("json");
        let text = fs::read_to_string(artifact).expect("fixture");
        let fixture: Value = serde_json::from_str(&text).expect("fixture JSON");
        let snapshot = &fixture["snapshot"];
        let is_complete = snapshot["completeness"] == "full";
        assert_eq!(kind == "complete", is_complete, "{name}");
        let period = json!({
            "start": snapshot["coverage"]["from"],
            "end": snapshot["coverage"]["until"],
        });
        let mut expected = vec![json!({ "log": {
            "schema": "quoin.activity-log/v1",
            "export_id": snapshot["record_id"],
            "source": snapshot["source_id"],
            "exported_at": snapshot["known_at"],
            "items": snapshot["equipment_ids"],
            "coverage": { kind: [period] },
        }})];
        let rows = fixture["rows"].as_array().expect("fixture rows");
        expected.extend(rows.iter().map(|row| {
            json!({ "row": {
                "id": row["record_id"],
                "time": row["occurred_at"],
                "actor": row["actor_id"],
                "action": row["action"],
                "item": row["equipment_id"],
                "event": row["event"],
                "attempt": row["attempt_id"],
                "destination": row["recipient"],
            }})
        }));
        expected.push(json!({ "end": { "rows": rows.len() } }));
        let expected: Vec<_> = (expected.iter())
            .map(|line| Line::read(line.to_string().as_bytes()).expect("line of the fixture"))
            .collect();

        let log = example().join("replay").join(name).with_extension("jsonl");
        let log = fs::read_to_string(log).expect("example log");
        let lines: Vec<_> = (log.lines())
            .map(|line| Line::read(line.as_bytes()).expect("line of the example"))
            .collect();
        assert_eq!(lines, expected, "{name}");
    }
}
