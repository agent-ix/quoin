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
use quoin_evidence::adapters::parse_libfuzzer;
use serde_json::{Value, json};

fn repo() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir_all(dir.path().join("spec/evidence")).unwrap();
    crate::suite_registry::declare_suites(
        dir.path(),
        &[
            "SUITE-AFL",
            "SUITE-AFL-METRIC-MISSING",
            "SUITE-BAD-AFL-ALIAS",
            "SUITE-BAD-AFL-COUNT",
            "SUITE-BAD-AFL-WRAPPER",
            "SUITE-BAD-PEN",
            "SUITE-FUZZ",
            "SUITE-FUZZ-BAD-STATUS",
            "SUITE-FUZZ-LINK-MISSING",
            "SUITE-FUZZ-MALFORMED-UNIT",
            "SUITE-FUZZ-MISSING",
            "SUITE-FUZZ-NO-PROGRESS",
            "SUITE-FUZZ-TRUNCATED-UNIT",
            "SUITE-LIBFUZZER",
            "SUITE-LIBFUZZER-WRAPPER",
            "SUITE-PEN",
            "SUITE-PEN-BAD-LINK",
            "SUITE-PEN-FINDING-MISSING",
            "SUITE-PEN-MISSING",
            "SUITE-REFUSAL",
            "SUITE-SLOW",
            "SUITE-SLOW-PREFIX-CRASH",
            "SUITE-ZERO",
        ],
    );
    dir
}

fn request(
    repo: &tempfile::TempDir,
    suite: &str,
    adapter: &str,
    tool: &str,
    results: &str,
) -> Value {
    let mut input = json!({
        "repo": repo.path(),
        "suite": suite,
        "tool": tool,
        "timestamp": "2026-12-21T00:00:00Z",
        "results": results,
    });
    if !adapter.is_empty() {
        input["adapter"] = json!(adapter);
    }
    dispatch("evidence.record", &input, &RuntimeSettings::default())
        .unwrap()
        .payload
}

fn rejected(
    repo: &tempfile::TempDir,
    suite: &str,
    adapter: &str,
    tool: &str,
    results: &Value,
) -> String {
    dispatch(
        "evidence.record",
        &json!({
            "repo": repo.path(),
            "suite": suite,
            "tool": tool,
            "timestamp": "2026-12-21T00:00:00Z",
            "adapter": adapter,
            "results": results.to_string(),
        }),
        &RuntimeSettings::default(),
    )
    .unwrap_err()
    .to_string()
}

/// A penetration test keeps its typed fields and qualified links in both the
/// record response and the stored scan consumed by verification.
#[trace("FR-278-AC-1", "FR-278-AC-4")]
#[test]
fn tc_fr278_pen_test_records_keep_typed_context_and_links() {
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
            "vulnerabilityRef": "ix://agent-ix/quoin/spec/security/VULN-001",
            "retest": "open",
            "severity": "high",
            "message": "Input validation bypass",
        }],
    })
    .to_string();
    let response = request(&dir, "SUITE-PEN", "pen-test", "pen-test 1.0.0", &pen_test);
    assert_eq!(response["kind"], "scan", "{response}");
    assert_eq!(
        response["security_test"],
        json!({
            "testType": "pen-test",
            "scope": ["api://payments"],
            "tester": "independent-assessor",
            "independent": true,
            "started_at": "2026-12-20T10:00:00Z",
            "ended_at": "2026-12-20T11:00:00Z",
            "findings": [{
                "findingId": "PT-001",
                "vulnerabilityRef": "ix://agent-ix/quoin/spec/security/VULN-001",
                "retest": "open"
            }]
        })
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
}

/// A libFuzzer campaign keeps its typed fields and links each crash to its
/// anomaly, whether `cargo fuzz` or libFuzzer reported it.
#[trace("FR-278-AC-2", "FR-278-AC-4")]
#[test]
fn tc_fr278_libfuzzer_records_keep_typed_context_and_links() {
    let dir = repo();
    let fuzz = json!({
        "schemaVersion": "fuzzing-evidence-v1",
        "target": "parser::fuzz_target",
        "harness": "libfuzzer",
        "durationSeconds": 600,
        "corpus": "sha256:corpus-a",
        "anomalyRefs": [{
            "artifact": "artifacts/crash-1",
            "anomalyRef": "ix://agent-ix/quoin/spec/anomalies/ANOM-001",
        }],
        "output": "#1 INITED cov: 1\n#144 NEW cov: 3 ft: 7 corp: 2/9b exec/s: 10 rss: 31MB\nartifact_prefix='/tmp/corpus/'; Test unit written to artifacts/crash-1",
    })
    .to_string();
    let response = request(&dir, "SUITE-FUZZ", "", "cargo fuzz 0.12.0", &fuzz);
    assert_eq!(
        response["security_test"],
        json!({
            "testType": "fuzzing",
            "target": "parser::fuzz_target",
            "harness": "libfuzzer",
            "duration_seconds": 600,
            "corpus": "sha256:corpus-a",
            "corpus_count": 2,
            "corpus_size": "9b",
            "coverage": [
                {"name": "edges", "value": 3},
                {"name": "features", "value": 7}
            ],
            "crashes": [{
                "artifact": "artifacts/crash-1",
                "anomalyRef": "ix://agent-ix/quoin/spec/anomalies/ANOM-001"
            }]
        })
    );
    assert_eq!(response["findings"][0]["path"], "artifacts/crash-1");

    let libfuzzer = json!({
        "schemaVersion": "fuzzing-evidence-v1",
        "target": "parser::clean_target",
        "harness": "libfuzzer",
        "durationSeconds": 90,
        "corpus": "sha256:corpus-clean",
        "anomalyRefs": [],
        "anomalyRefs": [{
            "artifact": "artifacts/libfuzzer-crash",
            "anomalyRef": "ix://agent-ix/quoin/spec/anomalies/ANOM-003"
        }],
        "output": "#200 INITED cov: 5 ft: 11 corp: 4/10b exec/s: 20 rss: 31MB\nartifact_prefix='/tmp/libfuzzer/'; Test unit written to artifacts/libfuzzer-crash",
    })
    .to_string();
    let response = request(&dir, "SUITE-LIBFUZZER", "", "LibFuzzer 1.0.0", &libfuzzer);
    assert_eq!(response["security_test"]["target"], "parser::clean_target");
    assert_eq!(response["security_test"]["harness"], "libfuzzer");
    assert_eq!(response["security_test"]["duration_seconds"], 90);
    assert_eq!(response["security_test"]["corpus"], "sha256:corpus-clean");
    assert_eq!(response["security_test"]["corpus_count"], 4);
    assert_eq!(response["security_test"]["corpus_size"], "10b");
    assert_eq!(
        response["security_test"]["coverage"],
        json!([
            {"name": "edges", "value": 5},
            {"name": "features", "value": 11}
        ])
    );
    assert_eq!(response["findings"][0]["path"], "artifacts/libfuzzer-crash");
}

/// An AFL++ `fuzzer_stats` report keeps its metrics and links its crash.
#[trace("FR-278-AC-3", "FR-278-AC-4")]
#[test]
fn tc_fr278_afl_records_keep_typed_metrics_and_links() {
    let dir = repo();
    let afl = json!({
        "schemaVersion": "fuzzing-evidence-v1",
        "target": "parser::afl_target",
        "harness": "afl++",
        "durationSeconds": 120,
        "corpus": "sha256:corpus-b",
        "anomalyRefs": [{
            "artifact": "queue/crash-2",
            "anomalyRef": "ix://agent-ix/quoin/spec/anomalies/ANOM-002",
        }],
        "output": "saved_crashes : 1\ncorpus_count : 22\nexecs_done : 900\nedges_found : 90\n",
    })
    .to_string();
    let response = request(&dir, "SUITE-AFL", "", "AFL-FUZZ 4.31.0", &afl);
    assert_eq!(
        response["security_test"]["coverage"],
        json!([
            {"name": "edges_found", "value": 90}
        ])
    );
    assert_eq!(
        response["security_test"]["execution_metrics"],
        json!([
            {"name": "saved_crashes", "value": 1},
            {"name": "corpus_count", "value": 22},
            {"name": "execs_done", "value": 900}
        ])
    );
    assert_eq!(
        response["security_test"]["crashes"][0]["artifact"],
        "queue/crash-2"
    );
}

/// A crash cannot be recorded when its anomaly link count disagrees with the
/// producer's crash output.
#[trace("FR-278-AC-5")]
#[test]
fn tc_fr278_fuzz_crash_requires_a_matching_anomaly_reference() {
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
    let error = rejected(
        &dir,
        "SUITE-REFUSAL",
        "cargo-fuzz",
        "cargo fuzz 0.12.0",
        &serde_json::from_str(&fuzz).unwrap(),
    );
    assert!(error.contains("crash artifacts do not match"), "{error}");
    assert!(!dir.path().join("spec/evidence/scans").exists());

    let pen_test = json!({
        "schemaVersion": "pen-test-evidence-v1",
        "scope": ["api://payments"],
        "tester": "independent-assessor",
        "independent": true,
        "startedAt": "2026-12-21T11:00:00Z",
        "endedAt": "2026-12-21T10:00:00Z",
        "findings": [{
            "findingId": "PT-BAD-DATE",
            "vulnerabilityRef": "ix://agent-ix/quoin/spec/security/VULN-001",
            "retest": "open"
        }],
    })
    .to_string();
    let error = rejected(
        &dir,
        "SUITE-BAD-PEN",
        "pen-test",
        "pen-test 1.0.0",
        &serde_json::from_str(&pen_test).unwrap(),
    );
    assert!(error.contains("increasing UTC instants"), "{error}");
    assert!(!dir.path().join("spec/evidence/scans").exists());
    assert!(!dir.path().join("spec/evidence/bindings.json").exists());

    let afl = json!({
        "schemaVersion": "fuzzing-evidence-v1",
        "target": "parser::afl_target",
        "harness": "afl++",
        "durationSeconds": 120,
        "corpus": "sha256:corpus-b",
        "anomalyRefs": [],
        "output": "saved_crashes : 1\ncorpus_count : 22\nexecs_done : 900\nedges_found : 90\n"
    });
    let error = rejected(&dir, "SUITE-BAD-AFL-COUNT", "afl++", "afl++ 4.31c", &afl);
    assert!(
        error.contains("saved_crashes does not match anomalyRefs"),
        "{error}"
    );
    assert!(!dir.path().join("spec/evidence/scans").exists());
    assert!(!dir.path().join("spec/evidence/bindings.json").exists());

    let error = rejected(
        &dir,
        "SUITE-BAD-AFL-ALIAS",
        "",
        "not-afl-fuzz 4.31c",
        &json!({
            "schemaVersion": "fuzzing-evidence-v1",
            "target": "parser::afl_target",
            "harness": "afl++",
            "durationSeconds": 120,
            "corpus": "sha256:corpus-b",
            "anomalyRefs": [],
            "output": "saved_crashes : 0\ncorpus_count : 22\nexecs_done : 900\nedges_found : 90"
        }),
    );
    assert!(error.contains("CORE_BAD_REQUEST"), "{error}");
    assert!(!dir.path().join("spec/evidence/scans").exists());
    assert!(!dir.path().join("spec/evidence/bindings.json").exists());

    let error = rejected(
        &dir,
        "SUITE-BAD-AFL-WRAPPER",
        "afl++",
        "afl-fuzz wrapper 4.31c",
        &json!({
            "schemaVersion": "fuzzing-evidence-v1",
            "target": "parser::afl_target",
            "harness": "afl++",
            "durationSeconds": 120,
            "corpus": "sha256:corpus-b",
            "anomalyRefs": [],
            "output": "saved_crashes : 0\ncorpus_count : 22\nexecs_done : 900\nedges_found : 90"
        }),
    );
    assert!(error.contains("CORE_REFUSED"), "{error}");
    assert!(!dir.path().join("spec/evidence/scans").exists());
    assert!(!dir.path().join("spec/evidence/runs").exists());
    assert!(!dir.path().join("spec/evidence/bindings.json").exists());
}

#[trace("FR-278-AC-2", "FR-278-AC-5")]
#[test]
fn tc_fr278_slow_libfuzzer_unit_is_not_a_crash() {
    let dir = repo();
    let fuzz = json!({
        "schemaVersion": "fuzzing-evidence-v1",
        "target": "parser::slow_target",
        "harness": "libfuzzer",
        "durationSeconds": 60,
        "corpus": "sha256:corpus-slow",
        "anomalyRefs": [],
        "output": "#100 INITED cov: 1 ft: 2\nSlowest unit: 5 s:\nartifact_prefix='/tmp/fuzz/'; Test unit written to /tmp/fuzz/slow-unit-abc\n#101 DONE cov: 1 ft: 2"
    });
    let response = request(&dir, "SUITE-SLOW", "", "libFuzzer 1.0.0", &fuzz.to_string());
    assert_eq!(response["findings"], json!([]));
    assert_eq!(response["security_test"]["crashes"], json!([]));
}

#[trace("FR-278-AC-2", "FR-278-AC-5")]
#[test]
fn tc_fr278_crash_path_named_slow_unit_still_requires_and_keeps_link() {
    let dir = repo();
    let fuzz = json!({
        "schemaVersion": "fuzzing-evidence-v1",
        "target": "parser::fuzz_target",
        "harness": "libfuzzer",
        "durationSeconds": 60,
        "corpus": "sha256:corpus-slow-prefix",
        "anomalyRefs": [{
            "artifact": "artifacts/slow-unit-real-crash",
            "anomalyRef": "ix://agent-ix/quoin/spec/anomalies/ANOM-001"
        }],
        "output": "#100 INITED cov: 1 ft: 2\nartifact_prefix='/tmp/fuzz/'; Test unit written to artifacts/slow-unit-real-crash"
    });
    let response = request(
        &dir,
        "SUITE-SLOW-PREFIX-CRASH",
        "",
        "libFuzzer 1.0.0",
        &fuzz.to_string(),
    );
    assert_eq!(
        response["security_test"]["crashes"][0]["artifact"],
        "artifacts/slow-unit-real-crash"
    );
    assert_eq!(
        response["security_test"]["crashes"][0]["anomalyRef"],
        "ix://agent-ix/quoin/spec/anomalies/ANOM-001"
    );
}

#[trace("FR-278-AC-5")]
#[test]
fn tc_fr278_fuzzer_identity_rejects_wrapper_for_declared_alias() {
    let dir = repo();
    let fuzz = json!({
        "schemaVersion": "fuzzing-evidence-v1",
        "target": "parser::fuzz_target",
        "harness": "libfuzzer",
        "durationSeconds": 10,
        "corpus": "sha256:corpus-a",
        "anomalyRefs": [],
        "output": "#1 INITED cov: 1 ft: 2\n#1 DONE cov: 1 ft: 2"
    });
    let error = rejected(
        &dir,
        "SUITE-LIBFUZZER-WRAPPER",
        "libfuzzer",
        "libfuzzer wrapper 1.0.0",
        &fuzz,
    );
    assert!(error.contains("result tool identity"), "{error}");
    assert!(!dir.path().join("spec/evidence/scans").exists());
}

#[trace("FR-278-AC-2")]
#[test]
fn tc_fr278_omitted_zero_libfuzzer_counter_is_zero() {
    let dir = repo();
    let fuzz = json!({
        "schemaVersion": "fuzzing-evidence-v1",
        "target": "parser::zero_target",
        "harness": "libfuzzer",
        "durationSeconds": 60,
        "corpus": "sha256:corpus-zero",
        "anomalyRefs": [],
        "output": "#200 INITED cov: 5\n#200 DONE cov: 5"
    });
    let response = request(&dir, "SUITE-ZERO", "", "libFuzzer 1.0.0", &fuzz.to_string());
    assert_eq!(
        response["security_test"]["coverage"],
        json!([
            {"name": "edges", "value": 5},
            {"name": "features", "value": 0}
        ])
    );
}

#[trace("FR-278-AC-1", "FR-278-AC-5")]
#[test]
fn tc_fr278_pen_test_envelopes_refuse_missing_fields_and_bad_links() {
    let dir = repo();
    let mut pen_test = json!({
        "schemaVersion": "pen-test-evidence-v1",
        "scope": ["api://payments"],
        "tester": "independent-assessor",
        "independent": true,
        "startedAt": "2026-12-20T10:00:00Z",
        "endedAt": "2026-12-20T11:00:00Z",
        "findings": [{
            "findingId": "PT-001",
            "vulnerabilityRef": "ix://agent-ix/quoin/spec/security/VULN-001",
            "retest": "open"
        }]
    });
    for field in [
        "schemaVersion",
        "scope",
        "tester",
        "independent",
        "startedAt",
        "endedAt",
        "findings",
    ] {
        let mut missing = pen_test.clone();
        missing.as_object_mut().unwrap().remove(field);
        let error = rejected(
            &dir,
            "SUITE-PEN-MISSING",
            "pen-test",
            "pen-test 1.0.0",
            &missing,
        );
        assert!(error.contains("pen-test report"), "{field}: {error}");
        assert!(!dir.path().join("spec/evidence/scans").exists());
    }
    for field in ["findingId", "vulnerabilityRef", "retest"] {
        let mut missing = pen_test.clone();
        missing["findings"][0]
            .as_object_mut()
            .unwrap()
            .remove(field);
        let error = rejected(
            &dir,
            "SUITE-PEN-FINDING-MISSING",
            "pen-test",
            "pen-test 1.0.0",
            &missing,
        );
        assert!(error.contains("pen-test report"), "{field}: {error}");
    }
    pen_test["findings"][0]["vulnerabilityRef"] = json!("ix://hello");
    let error = rejected(
        &dir,
        "SUITE-PEN-BAD-LINK",
        "pen-test",
        "pen-test 1.0.0",
        &pen_test,
    );
    assert!(error.contains("qualified vulnerabilityRef"), "{error}");
    assert!(!dir.path().join("spec/evidence/scans").exists());
    assert!(!dir.path().join("spec/evidence/bindings.json").exists());
}

#[trace("FR-278-AC-2", "FR-278-AC-5")]
#[test]
fn tc_fr278_fuzz_envelopes_refuse_missing_fields_and_malformed_output() {
    let dir = repo();
    let fuzz = json!({
        "schemaVersion": "fuzzing-evidence-v1",
        "target": "parser::fuzz_target",
        "harness": "libfuzzer",
        "durationSeconds": 20,
        "corpus": "sha256:corpus-a",
        "anomalyRefs": [{
            "artifact": "artifacts/crash-1",
            "anomalyRef": "ix://agent-ix/quoin/spec/anomalies/ANOM-001"
        }],
        "output": "#144 NEW cov: 3 ft: 7 corp: 2/9B exec/s: 10 rss: 31MB\\nTest unit written to artifacts/crash-1"
    });
    for field in [
        "schemaVersion",
        "target",
        "harness",
        "durationSeconds",
        "corpus",
        "anomalyRefs",
        "output",
    ] {
        let mut missing = fuzz.clone();
        missing.as_object_mut().unwrap().remove(field);
        let error = rejected(
            &dir,
            "SUITE-FUZZ-MISSING",
            "libfuzzer",
            "libFuzzer 1.0.0",
            &missing,
        );
        assert!(
            error.contains("fuzzing evidence envelope"),
            "{field}: {error}"
        );
        assert!(!dir.path().join("spec/evidence/scans").exists());
    }
    for field in ["artifact", "anomalyRef"] {
        let mut missing = fuzz.clone();
        missing["anomalyRefs"][0]
            .as_object_mut()
            .unwrap()
            .remove(field);
        let error = rejected(
            &dir,
            "SUITE-FUZZ-LINK-MISSING",
            "libfuzzer",
            "libFuzzer 1.0.0",
            &missing,
        );
        assert!(
            error.contains("fuzzing evidence envelope"),
            "{field}: {error}"
        );
    }
    let mut malformed = fuzz.clone();
    malformed["output"] = json!("cov: 4 ft: 5");
    let error = rejected(
        &dir,
        "SUITE-FUZZ-NO-PROGRESS",
        "libfuzzer",
        "libFuzzer 1.0.0",
        &malformed,
    );
    assert!(error.contains("malformed libFuzzer progress"), "{error}");
    malformed["output"] = json!("#144 NEW cov: 3 ft: 7\nTest unit written to ");
    let error = rejected(
        &dir,
        "SUITE-FUZZ-TRUNCATED-UNIT",
        "libfuzzer",
        "libFuzzer 1.0.0",
        &malformed,
    );
    assert!(error.contains("malformed Test unit written to"), "{error}");
    malformed["output"] = json!("#144 JUNK cov: 3 ft: 7");
    let error = rejected(
        &dir,
        "SUITE-FUZZ-BAD-STATUS",
        "libfuzzer",
        "libFuzzer 1.0.0",
        &malformed,
    );
    assert!(error.contains("progress status"), "{error}");
    malformed["output"] =
        json!("#145 INITED cov: 3 ft: 7\nother-prefix; Test unit written to artifacts/crash-1");
    let error = rejected(
        &dir,
        "SUITE-FUZZ-MALFORMED-UNIT",
        "libfuzzer",
        "libFuzzer 1.0.0",
        &malformed,
    );
    assert!(error.contains("malformed Test unit written to"), "{error}");
    assert!(!dir.path().join("spec/evidence/scans").exists());
    assert!(!dir.path().join("spec/evidence/bindings.json").exists());
}

#[trace("FR-278-AC-5")]
#[test]
fn tc_fr278_afl_stats_refuse_each_missing_metric() {
    let dir = repo();
    let afl_output = "saved_crashes : 0\ncorpus_count : 22\nexecs_done : 900\nedges_found : 90\n";
    for field in ["saved_crashes", "corpus_count", "execs_done", "edges_found"] {
        let output = afl_output
            .lines()
            .filter(|line| !line.starts_with(field))
            .collect::<Vec<_>>()
            .join("\n");
        let missing = json!({
            "schemaVersion": "fuzzing-evidence-v1",
            "target": "parser::afl_target",
            "harness": "afl++",
            "durationSeconds": 90,
            "corpus": "sha256:corpus-b",
            "anomalyRefs": [],
            "output": output
        });
        let error = rejected(
            &dir,
            "SUITE-AFL-METRIC-MISSING",
            "",
            "afl-fuzz 4.31c",
            &missing,
        );
        assert!(
            error.contains(&format!("fuzzer_stats has no valid {field}")),
            "{error}"
        );
    }
    assert!(!dir.path().join("spec/evidence/scans").exists());
    assert!(!dir.path().join("spec/evidence/bindings.json").exists());
}

/// The logs under `tests/fixtures/evidence/libfuzzer/` are real libFuzzer output
/// (see the README beside them).
macro_rules! log {
    ($name:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../tests/fixtures/evidence/libfuzzer/",
            $name,
            ".log"
        ))
    };
}

fn campaign(harness: &str, output: &str, artifacts: &[&str]) -> Value {
    let links: Vec<Value> = artifacts
        .iter()
        .map(|artifact| json!({"artifact": artifact, "anomalyRef": "ix://agent-ix/quoin/spec/anomalies/ANOM-001"}))
        .collect();
    json!({
        "schemaVersion": "fuzzing-evidence-v1",
        "target": "parser::fuzz_target",
        "harness": harness,
        "durationSeconds": 20,
        "corpus": "sha256:corpus-a",
        "anomalyRefs": links,
        "output": output
    })
}

/// The path of the first input the log says it saved.
fn saved(log: &str) -> &str {
    let line = log
        .lines()
        .find(|line| line.contains("Test unit written to "))
        .unwrap();
    line.split_once("Test unit written to ").unwrap().1
}

fn without(log: &str, text: &str) -> String {
    log.lines()
        .filter(|line| !line.contains(text))
        .collect::<Vec<_>>()
        .join("\n")
}

fn refused_log(output: &str) -> String {
    let dir = repo();
    let error = rejected(
        &dir,
        "SUITE-FUZZ",
        "libfuzzer",
        "libFuzzer 1.0.0",
        &campaign("libfuzzer", output, &[]),
    );
    assert!(!dir.path().join("spec/evidence/scans").exists());
    error
}

#[trace("FR-278-AC-8")]
#[test]
fn tc_fr278_a_failed_libfuzzer_run_is_a_crash_or_is_refused() {
    for (log, said) in [
        (log!("crash"), "ERROR: AddressSanitizer"),
        (log!("panic"), "ERROR: libFuzzer: deadly signal"),
        (log!("timeout"), "ERROR: libFuzzer: timeout"),
        (log!("oom"), "ERROR: libFuzzer: out-of-memory"),
        (log!("leak"), "ERROR: LeakSanitizer"),
    ] {
        let error = refused_log(log);
        assert!(
            error.contains("do not match anomalyRefs"),
            "{said}: {error}"
        );
        let error = refused_log(&without(log, "Test unit written to"));
        assert!(error.contains(said), "{said}: {error}");

        let artifact = saved(log);
        let response = request(
            &repo(),
            "SUITE-FUZZ",
            "libfuzzer",
            "libFuzzer 1.0.0",
            &campaign("libfuzzer", log, &[artifact]).to_string(),
        );
        assert_eq!(response["findings"][0]["path"], artifact, "{said}");
    }
    let error = refused_log(log!("crash-at-start"));
    assert!(error.contains("ERROR: AddressSanitizer"), "{error}");

    // Hand-written after the format of the sanitizers, on a run that ends
    // regularly.
    let row = "#8 INITED cov: 3 ft: 7 corp: 2/9b exec/s: 0 rss: 31Mb\n";
    let end =
        "#90 DONE cov: 3 ft: 7 corp: 2/9b exec/s: 45 rss: 31Mb\nDone 90 runs in 2 second(s)\n";
    for (before, after, said) in [
        (
            "parse.c:7:12: runtime error: signed integer overflow: 2147483647 + 1 cannot be represented in type 'int'\n",
            "",
            "signed integer overflow",
        ),
        (
            "WARNING: ThreadSanitizer: data race (pid=7)\nSUMMARY: ThreadSanitizer: data race parse.c:7 in parse\n",
            "",
            "data race",
        ),
        (
            "",
            "==7==ERROR: LeakSanitizer: detected memory leaks\nSUMMARY: AddressSanitizer: 8 byte(s) leaked in 1 allocation(s).\n",
            "detected memory leaks",
        ),
    ] {
        let error = refused_log(&format!("{row}{before}{end}{after}"));
        assert!(error.contains(said), "{said}: {error}");
    }
}

#[trace("FR-278-AC-9")]
#[test]
fn tc_fr278_a_libfuzzer_run_without_an_end_is_refused() {
    let clean = log!("clean");
    let store = |output: &str| {
        request(
            &repo(),
            "SUITE-FUZZ",
            "libfuzzer",
            "libFuzzer 1.0.0",
            &campaign("libfuzzer", output, &[]).to_string(),
        )
    };
    let response = store(clean);
    assert_eq!(response["findings"], json!([]));
    assert!(response.get("unrepresented").is_none(), "{response}");

    let cut: String = clean
        .lines()
        .take_while(|line| !line.contains("DONE"))
        .flat_map(|line| [line, "\n"])
        .collect();
    assert!(cut.contains("cov:"), "the cut log still has a progress row");
    let error = refused_log(&cut);
    assert!(error.contains("run 1 has no end"), "{error}");
    let error = refused_log(&format!("{clean}{cut}"));
    assert!(error.contains("run 2 has no end"), "{error}");

    let response = store(log!("interrupted"));
    assert_eq!(response["findings"], json!([]));
    let named = response["unrepresented"][0]["reason"].as_str().unwrap();
    assert!(named.contains("run interrupted; exiting"), "{named}");
}

/// Hand-written after the format of AFL++ 4.31c.
#[trace("FR-278-AC-10")]
#[test]
fn tc_fr278_afl_hangs_are_a_finding() {
    let stats = "start_time        : 1797900000\nexecs_done        : 900\ncorpus_count      : 22\nedges_found       : 90\nsaved_crashes     : 0\n";
    let store = |output: String| {
        request(
            &repo(),
            "SUITE-AFL",
            "afl++",
            "afl++ 4.31c",
            &campaign("afl++", &output, &[]).to_string(),
        )
    };
    let clean = store(format!("{stats}saved_hangs       : 0\n"));
    assert_eq!(clean["findings"], json!([]));
    assert!(clean.get("unrepresented").is_none(), "{clean}");
    assert_eq!(
        clean["security_test"]["execution_metrics"][3],
        json!({"name": "saved_hangs", "value": 0})
    );

    let hung = store(format!("{stats}saved_hangs       : 9\n"));
    assert_eq!(hung["findings"][0]["ruleId"], "afl-hangs", "{hung}");
    let message = hung["findings"][0]["message"].as_str().unwrap();
    assert!(message.contains('9'), "{message}");

    let silent = store(stats.to_owned());
    assert_eq!(silent["unrepresented"][0]["state"], "missing", "{silent}");

    for (output, said) in [
        (format!("{stats}saved_hangs"), "line 6"),
        (format!("{stats}saved_hangs : many"), "saved_hangs"),
        (stats.replace("900", "0"), "execs_done"),
    ] {
        let error = rejected(
            &repo(),
            "SUITE-AFL",
            "afl++",
            "afl++ 4.31c",
            &campaign("afl++", &output, &[]),
        );
        assert!(error.contains(said), "{said}: {error}");
    }
}

/// Hand-written after the format of libFuzzer.
#[trace("FR-278-AC-12")]
#[test]
fn tc_fr278_a_run_that_reached_no_new_code_is_stored_with_its_warning() {
    let run = |warning: &str| {
        format!(
            "INFO: Seed: 7\n{warning}#9 INITED cov: 1 ft: 1\n#9 DONE cov: 1 ft: 1\nDone 9 runs in 0 second(s)\n"
        )
    };
    let warned = run(
        "WARNING: no interesting inputs were found so far. Is the code instrumented for coverage?\n",
    );
    let notes = |output: &str| {
        let campaign = campaign("libfuzzer", output, &[]).to_string();
        parse_libfuzzer(&campaign).unwrap().notes
    };
    assert_eq!(
        notes(&format!("{}{warned}", run(""))),
        [
            "run 2: WARNING: no interesting inputs were found so far. Is the code instrumented for coverage?"
        ]
    );
    assert_eq!(notes(&run("")), Vec::<String>::new());
}

/// Hand-written after the format of libFuzzer.
#[trace("FR-278-AC-11")]
#[test]
fn tc_fr278_a_libfuzzer_run_without_an_execution_is_refused() {
    let run = |count: u32| {
        format!(
            "INFO: Seed: 7\n#{count} INITED cov: 1 ft: 1\n#{count} DONE cov: 1 ft: 1\nDone {count} runs in 0 second(s)\n"
        )
    };
    let error = refused_log(&run(0));
    assert!(error.contains("run 1 states 0 executions"), "{error}");
    let error = refused_log(&format!("{}{}", run(1), run(0)));
    assert!(error.contains("run 2 states 0 executions"), "{error}");
    let response = request(
        &repo(),
        "SUITE-FUZZ",
        "libfuzzer",
        "libFuzzer 1.0.0",
        &campaign("libfuzzer", &run(1), &[]).to_string(),
    );
    assert_eq!(response["findings"], json!([]));
}

/// A penetration test that found nothing is stored and binds what it discharges; one
/// that does not say what was tested, or by whom, is still refused.
#[trace("FR-278-AC-13")]
#[test]
fn tc_fr278_pen_test_without_findings_is_recorded_and_bound() {
    let dir = repo();
    let clean = json!({
        "schemaVersion": "pen-test-evidence-v1",
        "scope": ["api://payments"],
        "tester": "independent-assessor",
        "independent": true,
        "startedAt": "2026-12-20T10:00:00Z",
        "endedAt": "2026-12-20T11:00:00Z",
        "findings": [],
    });
    for (field, value) in [("scope", json!([])), ("tester", json!(" "))] {
        let mut blank = clean.clone();
        blank[field] = value;
        let error = rejected(&dir, "SUITE-PEN", "pen-test", "pen-test 1.0.0", &blank);
        assert!(
            error.contains("scope and tester are required"),
            "{field}: {error}"
        );
        assert!(!dir.path().join("spec/evidence/scans").exists());
    }
    let response = dispatch(
        "evidence.record",
        &json!({
            "repo": dir.path(),
            "suite": "SUITE-PEN",
            "tool": "pen-test 1.0.0",
            "timestamp": "2026-12-21T00:00:00Z",
            "adapter": "pen-test",
            "results": clean.to_string(),
            "discharges": ["FR-001-AC-1"],
            "obligations": [{"id": "FR-001-AC-1", "statement": "It works."}],
        }),
        &RuntimeSettings::default(),
    )
    .unwrap()
    .payload;
    assert_eq!(response["findings"], json!([]), "{response}");
    assert_eq!(response["bound"], json!(["FR-001-AC-1"]), "{response}");
    assert_eq!(response["vacuous"], false, "{response}");
    assert_eq!(response["security_test"]["findings"], json!([]));
    let stored: Value =
        serde_json::from_str(&fs::read_to_string(response["scan_path"].as_str().unwrap()).unwrap())
            .unwrap();
    assert_eq!(stored["securityTest"], response["security_test"]);
}
