// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Stores that released versions of Quoin wrote, read by this one.
//!
//! `fixtures/released-stores` holds what the released `quoin` 0.40.1 and 0.53.0
//! wrote for the repository below: `works` and `holds` pass at second 1,
//! `holds` fails at second 2, mocks are inspected, and a scan reports one
//! finding. Never write them anew with this version: they stand for the stores
//! that customers have.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use ix_trace_rs::trace;
use serde_json::{Value, json};

use crate::tc_2512_recorded_failures::Fixture;

const VERSIONS: [&str; 2] = ["v0.40.1", "v0.53.0"];
const SPEC: &str = "---\nid: FR-001\ntype: FR\ntitle: Fixture\n---\n\n## Acceptance Criteria\n\n| ID | Criteria | Verification |\n|----|----------|--------------|\n| FR-001-AC-1 | It works. |  |\n| FR-001-AC-2 | It holds. |  |\n";
const TESTS: &str = "#[trace(\"FR-001-AC-1\")]\n#[test]\nfn works() {}\n#[trace(\"FR-001-AC-2\")]\n#[test]\nfn holds() {}\n";

fn files(root: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut found = BTreeMap::new();
    let mut folders = vec![root.to_owned()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(&folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else {
                let name = path.strip_prefix(root).unwrap().to_str().unwrap();
                found.insert(name.to_owned(), fs::read(&path).unwrap());
            }
        }
    }
    found
}

/// A repository with the store of that release, and the files of the store.
fn repository(version: &str) -> (Fixture, BTreeMap<String, Vec<u8>>) {
    let fixture = Fixture::new();
    let root = fixture.repo.path();
    fs::write(root.join("spec/FR-001.md"), SPEC).unwrap();
    fs::write(root.join("tests/t.rs"), TESTS).unwrap();
    let released = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/released-stores")
        .join(version);
    let before = files(&released);
    assert_eq!(before.len(), 5, "{version}");
    for (name, bytes) in &before {
        let path = root.join("spec/evidence").join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }
    (fixture, before)
}

fn failed(at: u32) -> Value {
    json!([{
        "obligation": "FR-001-AC-2",
        "suite": "UNIT",
        "symbol": "holds",
        "outcome": "fail",
        "timestamp": format!("2026-12-20T00:00:0{at}Z"),
    }])
}

#[trace("FR-032-AC-1", "FR-032-AC-39", "FR-030-AC-47")]
#[test]
fn a_released_store_keeps_its_verdicts() {
    for version in VERSIONS {
        let (fixture, before) = repository(version);
        let audit = fixture.json();
        assert_eq!(audit["recordedFailures"], failed(2), "{version}");
        let findings = audit["findings"].as_array().unwrap();
        let found: Vec<_> = findings
            .iter()
            .map(|it| {
                (
                    it["obligation"].as_str(),
                    it["kind"].as_str(),
                    it["cause"].as_str(),
                )
            })
            .collect();
        let expected = (
            Some("FR-001-AC-2"),
            Some("stale-evidence"),
            Some("failed-run"),
        );
        assert_eq!(found, [expected], "{version}");
        // These releases did not say which tests they inspected for mocks.
        assert_eq!(audit["healthy"], json!([]), "{version}");
        let open = &audit["unevaluated"];
        assert_eq!(open.as_array().unwrap().len(), 1, "{version}");
        assert_eq!(open[0]["obligation"], "FR-001-AC-1", "{version}");
        assert_eq!(open[0]["check"], "mocked-confirmation", "{version}");
        assert_eq!(
            files(&fixture.repo.path().join("spec/evidence")),
            before,
            "{version}"
        );

        // This version's inspection closes that, and changes nothing else.
        assert!(
            fixture
                .quoin(&["evidence", "inspect-mocks", "--suite", "UNIT"])
                .status
                .success()
        );
        let audit = fixture.json();
        assert_eq!(audit["healthy"], json!(["FR-001-AC-1"]), "{version}");
        assert_eq!(audit["recordedFailures"], failed(2), "{version}");
        assert_eq!(audit["findings"].as_array().unwrap().len(), 1, "{version}");
    }
}

#[trace("FR-030-AC-8", "FR-030-AC-12", "FR-030-AC-56")]
#[test]
fn nothing_in_a_released_store_is_lost_by_recording_and_collecting() {
    for version in VERSIONS {
        let (fixture, before) = repository(version);
        let store = fixture.repo.path().join("spec/evidence");
        let entries = json!({ "entries": [
            { "symbol": "works", "outcome": "pass", "path": "tests/t.rs", "traceIds": ["FR-001-AC-1"] },
        ]});
        fixture.record(
            "UNIT-2",
            1,
            ["entries", "cargo-nextest 0.9.100"],
            &entries.to_string(),
            &[],
        );
        let mut after = files(&store);
        let graph: Value = serde_json::from_slice(&after["bindings.json"]).unwrap();
        let bound: Vec<_> = graph["bindings"]
            .as_array()
            .unwrap()
            .iter()
            .map(|it| {
                (
                    it["obligation"].as_str(),
                    it["suite"].as_str(),
                    &it["symbols"],
                )
            })
            .collect();
        let (works, holds) = (json!(["works"]), json!(["holds"]));
        for expected in [
            (Some("FR-001-AC-1"), Some("UNIT"), &works),
            (Some("FR-001-AC-2"), Some("UNIT"), &holds),
            (Some("FR-001-AC-1"), Some("UNIT-2"), &works),
        ] {
            assert!(
                bound.contains(&expected),
                "{version}: {expected:?} in {bound:?}"
            );
        }
        assert_eq!(bound.len(), 3, "{version}");
        for (name, bytes) in before.iter().filter(|(name, _)| *name != "bindings.json") {
            assert_eq!(after.get(name), Some(bytes), "{version}: {name}");
        }

        assert!(fixture.quoin(&["evidence", "gc"]).status.success());
        after = files(&store);
        assert!(after.contains_key("scans/SCAN/2026-12-20T00~3A00~3A03Z.json"));
        assert!(after.contains_key("runs/UNIT/2026-12-20T00~3A00~3A02Z.json"));
        // The latest pass of `holds`, which fails in the newest run: the matrix
        // names it, so it stays too.
        assert!(after.contains_key("runs/UNIT/2026-12-20T00~3A00~3A01Z.json"));
        assert_eq!(fixture.json()["recordedFailures"], failed(2), "{version}");
    }
}
