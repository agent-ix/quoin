// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `quoin evidence audit` for a criterion that only a scan speaks for
//! (FR-032, "A scan alone gives no verdict").

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use std::fs;

use ix_trace_rs::trace;
use serde_json::{Value, json};

use crate::tc_2512_recorded_failures::Fixture;

const ID: &str = "FR-001-AC-1";

fn sarif(results: &Value) -> Value {
    let driver = json!({"name": "semgrep", "rules": [{"id": "S001"}]});
    json!({"version": "2.1.0", "runs": [{"tool": {"driver": driver}, "results": results}]})
}

fn record_scan(fixture: &Fixture, adapter: &str, tool: &str, results: &Value) {
    let path = fixture.repo.path().join("results.json");
    fs::write(&path, results.to_string()).unwrap();
    let mut arguments = vec!["evidence", "record", "--module", ".", "--suite", "SCAN"];
    arguments.extend(["--adapter", adapter, "--tool", tool, "--discharges", ID]);
    arguments.extend(["--timestamp", "2026-12-22T00:00:01Z"]);
    arguments.extend(["--results", path.to_str().unwrap()]);
    let output = fixture.quoin(&arguments);
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{said}");
}

/// A scan that found an error, a clean one and a penetration test with an open finding
/// each leave the criterion named and not evaluated, and `--strict` fails.
#[trace("FR-032-AC-57", "FR-032-AC-58", "FR-034-AC-9")]
#[test]
fn strict_audit_names_a_criterion_with_scan_evidence_only() {
    let error = json!([{"ruleId": "S001", "level": "error", "message": {"text": "sql injection"}}]);
    let pen_test = json!({
        "schemaVersion": "pen-test-evidence-v1",
        "scope": ["api://payments"],
        "tester": "independent-assessor",
        "independent": true,
        "startedAt": "2026-12-20T10:00:00Z",
        "endedAt": "2026-12-20T11:00:00Z",
        "findings": [{
            "findingId": "PT-001",
            "vulnerabilityRef": "ix://agent-ix/quoin/spec/security/VULN-001",
            "retest": "open",
            "severity": "high",
            "message": "Input validation bypass",
        }],
    });
    for (adapter, tool, results, expected) in [
        ("sarif", "semgrep 1.2.3", sarif(&error), "1 finding (error)"),
        ("sarif", "semgrep 1.2.3", sarif(&json!([])), "no findings"),
        ("pen-test", "pen-test 1.0.0", pen_test, "1 finding (high)"),
    ] {
        let fixture = Fixture::new();
        record_scan(&fixture, adapter, tool, &results);
        let strict = fixture.quoin(&["evidence", "audit", "--module", ".", "--strict"]);
        let text = String::from_utf8(strict.stdout).unwrap();
        assert_eq!(strict.status.code(), Some(1), "{text}");
        assert!(
            text.contains("[not-evaluated] scan-result: FR-001-AC-1: "),
            "{text}"
        );
        assert!(text.contains(expected), "{expected}: {text}");
        let audit = fixture.json();
        assert_eq!(audit["healthy"], json!([]), "{audit}");
        assert_eq!(audit["findings"], json!([]), "{audit}");
        assert_eq!(audit["unevaluated"].as_array().unwrap().len(), 1, "{audit}");
        assert_eq!(audit["unevaluated"][0]["suites"], json!(["SCAN"]));
    }
}

/// A passing test beside the scan gives the auditor something to decide.
#[trace("FR-032-AC-57")]
#[test]
fn a_test_beside_the_scan_decides() {
    let fixture = Fixture::new();
    let test = format!("#[trace(\"{ID}\")]\n#[test]\nfn works() {{}}\n");
    fs::write(fixture.repo.path().join("tests/a.rs"), test).unwrap();
    record_scan(&fixture, "sarif", "semgrep 1.2.3", &sarif(&json!([])));
    let entry = json!({"symbol": "works", "outcome": "pass", "path": "tests/a.rs"});
    let results = json!({ "entries": [entry] }).to_string();
    fixture.record("UNIT", 2, ["entries", "t 1.0.0"], &results, &[]);
    fixture.quoin(&["evidence", "inspect-mocks", "--suite", "UNIT"]);
    let strict = fixture.quoin(&["evidence", "audit", "--module", ".", "--strict"]);
    let text = String::from_utf8(strict.stdout).unwrap();
    assert_eq!(strict.status.code(), Some(0), "{text}");
    assert_eq!(fixture.json()["healthy"], json!([ID]));
}
