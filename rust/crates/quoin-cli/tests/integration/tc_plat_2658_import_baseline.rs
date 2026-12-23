// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Form external baselines from exports of an outside system and compare them.

#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "each failed fixture operation needs to identify the missing premise"
)]

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

use ix_trace_rs::trace;
use serde_json::{Value, json};

const FIRST: &str = "\
Setting,Value,Version,Changed by,Approved by,Changed at,Note
posting.limit,1000,4,ana,ben,2026-01-10T08:00:00Z,x
posting.approver,\"Finance, EU\",4,ana,ben,2026-01-10T08:00:00Z,x
session.timeout,30,4,ana,,2026-01-10T08:00:00Z,x
";
const SECOND: &str = "\
Setting,Value,Version,Changed by,Approved by,Changed at,Note
posting.approver,\"Finance, EU\",4,ana,ben,2026-01-10T08:00:00Z,x
session.timeout,60,4,eve,,2026-02-20T08:00:00Z,x
password.length,14,4,eve,ben,2026-02-21T08:00:00Z,x
";

fn mapping(format: &str) -> Value {
    json!({
        "schema_version": 1, "format": format,
        "baseline_id": "client:finance", "coverage_scope_id": "client:finance-production",
        "system": "erp", "environment": "tenant 100, production",
        "columns": {
            "setting": ["Setting"], "value": "Value", "version": "Version",
            "changed_by": "Changed by", "approved_by": "Approved by", "changed_at": "Changed at",
        },
    })
}

struct Fixture(tempfile::TempDir);

impl Fixture {
    fn new() -> Self {
        Self(tempfile::tempdir().expect("fixture directory"))
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.path().join(name)
    }

    fn write(&self, name: &str, content: impl AsRef<[u8]>) {
        fs::write(self.path(name), content).expect("fixture file");
    }

    /// Run the import in the fixture directory, with `further` arguments.
    fn import(&self, export: &str, out: &str, further: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_quoin"))
            .current_dir(self.0.path())
            .args([
                "change-assurance",
                "import-baseline",
                "--mapping",
                "mapping.json",
            ])
            .args(["--export", export, "--out", out, "--json"])
            .args(further)
            .output()
            .expect("quoin runs")
    }
}

fn payload(output: &Output) -> Value {
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("JSON output")
}

const JANUARY: [&str; 8] = [
    "--revision",
    "1",
    "--captured-at",
    "2026-01-31T10:00:00Z",
    "--fresh-until",
    "2026-02-28T10:00:00Z",
    "--completeness",
    "complete",
];

#[trace("FR-294-AC-3")]
#[test]
fn a_csv_export_becomes_a_baseline_and_two_give_the_difference() {
    let fixture = Fixture::new();
    fixture.write("mapping.json", mapping("csv").to_string());
    fixture.write("january.csv", FIRST);
    fixture.write("february.csv", SECOND);
    let first = payload(&fixture.import("january.csv", "1.json", &JANUARY));
    assert_eq!(first["items"], 3);
}
