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
        "output": "#1 INITED cov: 1 ft: 2"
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
        "output": "#200 INITED cov: 5"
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
