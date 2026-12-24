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
#[trace("FR-032-AC-59", "FR-032-AC-58", "FR-034-AC-9", "FR-278-AC-13")]
#[test]
fn strict_audit_names_a_criterion_with_scan_evidence_only() {
    let error = json!([{"ruleId": "S001", "level": "error", "message": {"text": "sql injection"}}]);
    for (adapter, tool, results, expected) in [
        ("sarif", "semgrep 1.2.3", sarif(&error), "1 finding (error)"),
        ("sarif", "semgrep 1.2.3", sarif(&json!([])), "no findings"),
        (
            "pen-test",
            "pen-test 1.0.0",
            pen_test("open"),
            "1 finding (high)",
        ),
        (
            "pen-test",
            "pen-test 1.0.0",
            clean_pen_test(),
            "no findings",
        ),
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

/// Record a passing run of `works`, whose source text is `test`, and inspect it.
fn record_test(fixture: &Fixture, suite: &str, at: u32, outcome: &str, test: &str) {
    let file = format!("tests/{}.rs", suite.to_lowercase());
    fs::write(fixture.repo.path().join(&file), test).unwrap();
    let name = format!("{}_works", suite.to_lowercase());
    let entry = json!({"symbol": name, "outcome": outcome, "path": file});
    let results = json!({ "entries": [entry] }).to_string();
    fixture.record(suite, at, ["entries", "t 1.0.0"], &results, &[]);
    fixture.quoin(&["evidence", "inspect-mocks", "--suite", suite]);
}

fn strict(fixture: &Fixture) -> (Option<i32>, String) {
    let strict = fixture.quoin(&["evidence", "audit", "--module", ".", "--strict"]);
    (
        strict.status.code(),
        String::from_utf8(strict.stdout).unwrap(),
    )
}

fn pen_test(retest: &str) -> Value {
    json!({
        "schemaVersion": "pen-test-evidence-v1",
        "scope": ["api://payments"],
        "tester": "independent-assessor",
        "independent": true,
        "startedAt": "2026-12-20T10:00:00Z",
        "endedAt": "2026-12-20T11:00:00Z",
        "findings": [{
            "findingId": "PT-001",
            "vulnerabilityRef": "ix://agent-ix/quoin/spec/security/VULN-001",
            "retest": retest,
            "severity": "high",
            "message": "Input validation bypass",
        }],
    })
}

fn clean_pen_test() -> Value {
    let mut report = pen_test("closed");
    report["findings"] = json!([]);
    report
}

/// A passing test beside a clean scan decides. An open finding of the scan stays
/// beside it, whatever its severity word, until a retest closes it.
#[trace("FR-032-AC-59", "FR-032-AC-58", "FR-034-AC-44", "FR-278-AC-13")]
#[test]
fn an_open_finding_of_a_scan_stays_beside_a_passing_test() {
    let found = |level: &str| {
        sarif(&json!([{"ruleId": "S001", "level": level, "message": {"text": "sql injection"}}]))
    };
    let stated = |member: &str, value: &Value| {
        let mut result = json!({"ruleId": "S001", "level": "error"});
        result[member] = value.clone();
        sarif(&json!([result]))
    };
    for (adapter, tool, results, open) in [
        ("sarif", "semgrep 1.2.3", sarif(&json!([])), None),
        (
            "sarif",
            "semgrep 1.2.3",
            found("error"),
            Some("1 open finding (error)"),
        ),
        (
            "sarif",
            "semgrep 1.2.3",
            found("warning"),
            Some("1 open finding (warning)"),
        ),
        (
            "pen-test",
            "pen-test 1.0.0",
            pen_test("open"),
            Some("1 open finding (high)"),
        ),
        (
            "pen-test",
            "pen-test 1.0.0",
            pen_test("not_retested"),
            Some("1 open finding (high)"),
        ),
        ("pen-test", "pen-test 1.0.0", pen_test("closed"), None),
        ("pen-test", "pen-test 1.0.0", clean_pen_test(), None),
        // What a SARIF result says about itself.
        (
            "sarif",
            "semgrep 1.2.3",
            stated("kind", &json!("pass")),
            None,
        ),
        (
            "sarif",
            "semgrep 1.2.3",
            stated("kind", &json!("review")),
            Some("1 open finding (error)"),
        ),
        (
            "sarif",
            "semgrep 1.2.3",
            stated("suppressions", &json!([{"kind": "inSource"}])),
            None,
        ),
        (
            "sarif",
            "semgrep 1.2.3",
            stated(
                "suppressions",
                &json!([{"kind": "external", "status": "accepted"}, {"kind": "external", "status": "rejected"}]),
            ),
            Some("1 open finding (error)"),
        ),
        (
            "sarif",
            "semgrep 1.2.3",
            stated("suppressions", &json!([])),
            Some("1 open finding (error)"),
        ),
    ] {
        let fixture = Fixture::new();
        record_scan(&fixture, adapter, tool, &results);
        let unit = format!("#[trace(\"{ID}\")]\n#[test]\nfn unit_works() {{}}\n");
        record_test(&fixture, "UNIT", 2, "pass", &unit);
        let (status, text) = strict(&fixture);
        let audit = fixture.json();
        assert_eq!(status, Some(i32::from(open.is_some())), "{text}");
        let healthy = if open.is_none() {
            json!([ID])
        } else {
            json!([])
        };
        assert_eq!(audit["healthy"], healthy, "{audit}");
        if let Some(open) = open {
            assert!(text.contains("[not-evaluated] scan-result: "), "{text}");
            assert!(text.contains(open), "{open}: {text}");
            assert_eq!(audit["unevaluated"][0]["suites"], json!(["SCAN"]));
        }
    }
}

/// Neither a scan nor a suite whose bound test was skipped is the real suite beside a
/// mocked one.
#[trace("FR-032-AC-15")]
#[test]
fn only_a_passing_test_without_a_stand_in_outweighs_a_mocked_one() {
    for (has_scan, other, is_healthy) in [
        (false, None, false),
        (true, None, false),
        (false, Some("skip"), false),
        (true, Some("skip"), false),
        (true, Some("pass"), true),
    ] {
        let fixture = Fixture::new();
        let spec = fixture.repo.path().join("spec/FR-001.md");
        let text = fs::read_to_string(&spec).unwrap();
        fs::write(
            &spec,
            text.replace("It works.", "MockPanel can stop the pump."),
        )
        .unwrap();
        let mocked =
            format!("#[trace(\"{ID}\")]\n#[test]\nfn unit_works() {{ MockPanel::stop(); }}\n");
        record_test(&fixture, "UNIT", 2, "pass", &mocked);
        if let Some(outcome) = other {
            let real = format!("#[trace(\"{ID}\")]\n#[test]\nfn real_works() {{}}\n");
            // A pass binds the test first, so the later skip is one of a bound test.
            record_test(&fixture, "REAL", 3, "pass", &real);
            record_test(&fixture, "REAL", 4, outcome, &real);
        }
        if has_scan {
            record_scan(&fixture, "sarif", "semgrep 1.2.3", &sarif(&json!([])));
        }
        let (status, text) = strict(&fixture);
        let label = format!("scan {has_scan}, other {other:?}: {text}");
        assert_eq!(status == Some(0), is_healthy, "{label}");
        assert_eq!(text.contains("mocked-confirmation"), !is_healthy, "{label}");
    }
}

/// Two suites are two independent lines only when a bound test passed in each.
#[trace("FR-094-AC-6")]
#[test]
fn a_skipped_suite_is_no_independent_line_of_evidence() {
    for (outcome, is_healthy) in [("pass", true), ("skip", false)] {
        let fixture = Fixture::new();
        let home = fixture.repo.path();
        let policy = json!({"schemaVersion": 1, "profile": "AP-1", "requirements": [{
            "id": "IND-1", "obligation": ID, "dimensions": ["actor"], "rationale": "two actors"
        }]});
        let policy_path = home.join("policy.json");
        fs::write(&policy_path, policy.to_string()).unwrap();
        for (at, suite, actor, outcome) in [
            (1, "UNIT", "ann", "pass"),
            (2, "REAL", "bob", "pass"),
            (3, "REAL", "bob", outcome),
        ] {
            let name = suite.to_lowercase();
            let file = format!("tests/{name}.rs");
            let test = format!("#[trace(\"{ID}\")]\n#[test]\nfn {name}_works() {{}}\n");
            fs::write(home.join(&file), test).unwrap();
            let lineage = home.join("lineage.json");
            fs::write(&lineage, json!({ "actor": actor }).to_string()).unwrap();
            let entry =
                json!({"symbol": format!("{name}_works"), "outcome": outcome, "path": file});
            let results = json!({ "entries": [entry] }).to_string();
            let extra = ["--lineage", lineage.to_str().unwrap()];
            fixture.record(suite, at, ["entries", "t 1.0.0"], &results, &extra);
            fixture.quoin(&["evidence", "inspect-mocks", "--suite", suite]);
        }
        let mut audit = vec!["evidence", "audit", "--module", ".", "--strict"];
        audit.extend(["--independence-policy", policy_path.to_str().unwrap()]);
        let output = fixture.quoin(&audit);
        let text = String::from_utf8(output.stdout).unwrap();
        assert_eq!(output.status.code() == Some(0), is_healthy, "{text}");
        let is_found = text.contains("insufficient-independence");
        assert_eq!(is_found, !is_healthy, "{text}");
    }
}
