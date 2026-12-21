// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Security testing evidence intake through the versioned evidence boundary.

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use std::fs;

use ix_trace_rs::trace;
use quoin_core::runtime::{RuntimeSettings, dispatch};
use serde_json::{Value, json};

fn repo() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir_all(dir.path().join("spec/evidence")).unwrap();
    dir
}

fn request(
    repo: &tempfile::TempDir,
    suite: &str,
    adapter: &str,
    tool: &str,
    results: &str,
) -> Value {
    dispatch(
        "evidence.record",
        &json!({
            "repo": repo.path(),
            "suite": suite,
            "tool": tool,
            "timestamp": "2026-12-21T00:00:00Z",
            "adapter": adapter,
            "results": results,
        }),
        &RuntimeSettings::default(),
    )
    .unwrap()
    .payload
}

/// Each security test adapter keeps its typed fields and qualified links in
/// both the record response and the stored scan consumed by verification.
#[trace("FR-271-AC-1", "FR-271-AC-2", "FR-271-AC-3", "FR-271-AC-4")]
#[test]
fn tc_fr271_pen_test_and_fuzzer_records_keep_typed_context_and_links() {
    let dir = repo();
    let pen_test = json!({
        "schemaVersion": "pen-test-evidence-v1",
        "scope": ["api://payments"],
        "tester": "independent-assessor",
        "independent": true,
        "startedAt": "2026-12-20T10:00:00Z",
        "endedAt": "2026-12-20T11:00:00Z",
        "findings": [{
            "findingId": "PT-001",
            "vulnerabilityRef": "ix://agent-ix/quoin/VULN-001",
            "retest": "open",
            "severity": "high",
            "message": "Input validation bypass",
        }],
    })
    .to_string();
    let response = request(&dir, "SUITE-PEN", "pen-test", "pen-test 1.0.0", &pen_test);
    assert_eq!(response["kind"], "scan", "{response}");
    assert_eq!(response["security_test"]["testType"], "pen-test");
    assert_eq!(
        response["security_test"]["findings"][0]["vulnerabilityRef"],
        "ix://agent-ix/quoin/VULN-001"
    );
    let stored: Value =
        serde_json::from_str(&fs::read_to_string(response["scan_path"].as_str().unwrap()).unwrap())
            .unwrap();
    assert_eq!(stored["securityTest"], response["security_test"]);
    let audit = dispatch(
        "evidence.audit_inputs",
        &json!({"repo": dir.path()}),
        &RuntimeSettings::default(),
    )
    .unwrap()
    .payload;
    assert_eq!(audit["scans"][0]["securityTest"], response["security_test"]);

    let fuzz = json!({
        "schemaVersion": "fuzzing-evidence-v1",
        "target": "parser::fuzz_target",
        "harness": "libfuzzer",
        "durationSeconds": 600,
        "corpus": "sha256:corpus-a",
        "anomalyRefs": [{
            "artifact": "artifacts/crash-1",
            "anomalyRef": "ix://agent-ix/quoin/ANOMALY-001",
        }],
        "output": "#144 NEW cov: 3 ft: 7 corp: 2/9B exec/s: 10 rss: 31MB\nTest unit written to artifacts/crash-1",
    })
    .to_string();
    let response = request(&dir, "SUITE-FUZZ", "cargo-fuzz", "cargo-fuzz 0.12.0", &fuzz);
    assert_eq!(response["security_test"]["testType"], "fuzzing");
    assert_eq!(response["security_test"]["coverage"][0]["name"], "edges");
    assert_eq!(
        response["security_test"]["crashes"][0]["anomalyRef"],
        "ix://agent-ix/quoin/ANOMALY-001"
    );
    assert_eq!(response["findings"][0]["path"], "artifacts/crash-1");

    let libfuzzer = json!({
        "schemaVersion": "fuzzing-evidence-v1",
        "target": "parser::clean_target",
        "harness": "libfuzzer",
        "durationSeconds": 90,
        "corpus": "sha256:corpus-clean",
        "anomalyRefs": [],
        "output": "#200 INITED cov: 5 ft: 11 corp: 4/10B exec/s: 20 rss: 31MB",
    })
    .to_string();
    let response = request(
        &dir,
        "SUITE-LIBFUZZER",
        "libfuzzer",
        "libfuzzer 1.0.0",
        &libfuzzer,
    );
    assert_eq!(response["security_test"]["target"], "parser::clean_target");
    assert_eq!(response["findings"], json!([]));

    let afl = json!({
        "schemaVersion": "fuzzing-evidence-v1",
        "target": "parser::afl_target",
        "harness": "afl++",
        "durationSeconds": 120,
        "corpus": "sha256:corpus-b",
        "anomalyRefs": [{
            "artifact": "queue/crash-2",
            "anomalyRef": "ix://agent-ix/quoin/ANOMALY-002",
        }],
        "output": "paths_total : 12\nedges_found : 90\nunique_crashes : 1\n",
    })
    .to_string();
    let response = request(&dir, "SUITE-AFL", "afl++", "afl++ 4.31.0", &afl);
    assert_eq!(response["security_test"]["coverage"][1]["value"], 12);
    assert_eq!(
        response["security_test"]["crashes"][0]["artifact"],
        "queue/crash-2"
    );
}

/// A crash cannot be recorded when its anomaly link count disagrees with the
/// producer's crash output.
#[trace("FR-271-AC-5")]
#[test]
fn tc_fr271_fuzz_crash_requires_a_matching_anomaly_reference() {
    let dir = repo();
    let fuzz = json!({
        "schemaVersion": "fuzzing-evidence-v1",
        "target": "parser::fuzz_target",
        "harness": "libfuzzer",
        "durationSeconds": 10,
        "corpus": "sha256:corpus-a",
        "anomalyRefs": [],
        "output": "#144 NEW cov: 3 ft: 7 corp: 2/9B exec/s: 10 rss: 31MB\nTest unit written to artifacts/crash-1",
    })
    .to_string();
    let error = dispatch(
        "evidence.record",
        &json!({
            "repo": dir.path(),
            "suite": "SUITE-REFUSAL",
            "tool": "cargo-fuzz 0.12.0",
            "timestamp": "2026-12-21T00:00:00Z",
            "adapter": "cargo-fuzz",
            "results": fuzz,
        }),
        &RuntimeSettings::default(),
    )
    .unwrap_err()
    .to_string();
    assert!(error.contains("crash artifacts do not match"), "{error}");
    assert!(!dir.path().join("spec/evidence/scans").exists());

    let pen_test = json!({
        "schemaVersion": "pen-test-evidence-v1",
        "scope": ["api://payments"],
        "tester": "independent-assessor",
        "independent": true,
        "startedAt": "2026-12-21T11:00:00Z",
        "endedAt": "2026-12-21T10:00:00Z",
        "findings": [],
    })
    .to_string();
    let error = dispatch(
        "evidence.record",
        &json!({
            "repo": dir.path(),
            "suite": "SUITE-BAD-PEN",
            "tool": "pen-test 1.0.0",
            "timestamp": "2026-12-21T00:00:00Z",
            "adapter": "pen-test",
            "results": pen_test,
        }),
        &RuntimeSettings::default(),
    )
    .unwrap_err()
    .to_string();
    assert!(error.contains("increasing UTC instants"), "{error}");
    assert!(!dir.path().join("spec/evidence/scans").exists());
}
