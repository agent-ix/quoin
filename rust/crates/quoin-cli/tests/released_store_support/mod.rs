// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The repository that the released stores of `fixtures/released-stores` were
//! recorded for, shared by the command that regenerates them and the tests that
//! read them.

#![allow(
    dead_code,
    reason = "the regeneration command and the tests each use a part"
)]

/// The releases whose stores are kept. Before 0.53.0 no release has the
/// `fsl-monitor` adapter.
pub(crate) const RELEASES: [&str; 3] = ["0.40.1", "0.46.0", "0.53.0"];
pub(crate) const MONITOR_RELEASE: &str = "0.53.0";

/// `FR-001-AC-1` stays healthy, AC-2 fails, the tag of the test of AC-3 is
/// removed, the test of AC-4 is deleted, AC-5 is refuted by a differential
/// report, AC-6 has a violated monitor clause and AC-7 is skipped later.
pub(crate) const SPEC: &str = "---\nid: FR-001\ntype: FR\ntitle: Fixture\n---\n\n## Acceptance Criteria\n\n| ID | Criteria | Verification |\n|----|----------|--------------|\n| FR-001-AC-1 | It works. |  |\n| FR-001-AC-2 | It holds. |  |\n| FR-001-AC-3 | It is kept. |  |\n| FR-001-AC-4 | It stays. |  |\n| FR-001-AC-5 | It agrees. |  |\n| FR-001-AC-6 | It is watched. |  |\n| FR-001-AC-7 | It runs. |  |\n";

/// The source when the release recorded it.
pub(crate) const RECORDED_SOURCE: &str = "#[trace(\"FR-001-AC-1\")]\n#[test]\nfn works() {}\n#[trace(\"FR-001-AC-2\")]\n#[test]\nfn holds() {}\n#[trace(\"FR-001-AC-3\")]\n#[test]\nfn kept() {}\n#[trace(\"FR-001-AC-4\")]\n#[test]\nfn gone() {}\n#[trace(\"FR-001-AC-7\")]\n#[test]\nfn runs() {}\n";

/// The source today: `kept` lost its tag, `gone` is deleted and `runs` is skipped.
pub(crate) const SOURCE_TODAY: &str = "#[trace(\"FR-001-AC-1\")]\n#[test]\nfn works() {}\n#[trace(\"FR-001-AC-2\")]\n#[test]\nfn holds() {}\n#[test]\nfn kept() {}\n#[trace(\"FR-001-AC-7\")]\n#[test]\n#[ignore]\nfn runs() {}\n";

/// The tests of `UNIT` with their criterion.
pub(crate) const TESTS: [(&str, &str); 5] = [
    ("works", "FR-001-AC-1"),
    ("holds", "FR-001-AC-2"),
    ("kept", "FR-001-AC-3"),
    ("gone", "FR-001-AC-4"),
    ("runs", "FR-001-AC-7"),
];

/// Results of the `entries` adapter in which the named tests pass, except those
/// in `failed`.
pub(crate) fn results(tests: &[(&str, &str)], failed: &[&str]) -> String {
    let entries: Vec<_> = tests
        .iter()
        .map(|(symbol, criterion)| {
            let outcome = if failed.contains(symbol) {
                "fail"
            } else {
                "pass"
            };
            serde_json::json!({
                "symbol": symbol,
                "outcome": outcome,
                "path": "tests/t.rs",
                "traceIds": [criterion],
            })
        })
        .collect();
    serde_json::json!({ "entries": entries }).to_string()
}

/// A scan with one finding.
pub(crate) const SARIF: &str = r#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"scanner","rules":[{"id":"r1"}]}},"results":[{"ruleId":"r1","level":"error","message":{"text":"no"},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"tests/t.rs"},"region":{"startLine":3}}}]}]}]}"#;

/// A monitor summary with one violated clause, and the log it was made from.
pub(crate) const VIOLATION: &str = r#"{"format":"filament.monitor-summary/1","clauses":[{"clause":"watched","settled":false,"category":"violation","basis":"closed-scope","disposition":{"category":"violation","stage":"evaluate"},"settlement":{"step":"0","trigger":"finish"}}],"records":2,"refused":0}"#;
pub(crate) const LOG: &str = concat!(
    r#"{"observation":{"sample":{"kind":{"integer":"0"},"actor":{"kind":"string","text":"u1"},"item":{"kind":"string","text":"r1"},"action":{"kind":"string","text":"read"},"classification":{"kind":"string","text":""}}},"stamp":"0"}"#,
    "\n{\"end\":true}\n"
);
