// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

//! Frozen-input assurance report command (FR-239).

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use ix_trace_rs::trace;
use serde_json::{Value, json};

fn quoin(work: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_quoin"))
        .arg("dossier")
        .args(args)
        .current_dir(work)
        .output()
        .expect("quoin starts")
}

fn make_request(work: &Path, digest: &str) {
    let input_root = work.join("frozen");
    fs::create_dir_all(&input_root).unwrap();
    fs::write(input_root.join("run.json"), br#"{"result":"fail"}"#).unwrap();
    let request = json!({
        "protocol": "quoin.assurance-report-request/v1",
        "schemaVersion": 1,
        "operation": "generate",
        "inputRoot": "frozen",
        "outputDirectory": "report",
        "evidenceSetId": "pilot-1",
        "scope": "quoin smoke suite",
        "expectedPopulation": null,
        "subjects": [{
            "subjectId": "quoin",
            "name": "Quoin",
            "version": "0.40.1",
            "artifactName": "quoin",
            "sha256": "a".repeat(64),
            "sourceRevision": "0123456789abcdef"
        }],
        "inputs": [{
            "id": "run-1",
            "role": "test_run",
            "path": "run.json",
            "sha256": digest,
            "format": "json",
            "visibility": "public",
            "withheldReason": null,
            "sourceRevision": "0123456789abcdef",
            "runIdentity": "run-1",
            "relationships": []
        }],
        "priorManifest": null
    });
    fs::write(
        work.join("request.json"),
        serde_json::to_vec(&request).unwrap(),
    )
    .unwrap();
}

#[trace(
    "FR-239-AC-1",
    "FR-239-AC-2",
    "FR-239-AC-3",
    "FR-239-AC-11",
    "FR-100-AC-13"
)]
#[test]
fn command_writes_offline_views_and_refuses_a_digest_mismatch() {
    let work = tempfile::tempdir().unwrap();
    let bytes = br#"{"result":"fail"}"#;
    make_request(work.path(), &quoin_store::attachment::sha256_hex(bytes));
    let output = quoin(
        work.path(),
        &["assurance-report", "--request", "request.json"],
    );
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let response: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(response["operation"], "generate");
    for file in [
        "index.html",
        "assurance-report.json",
        "assurance-report.md",
        "workflow-summary.md",
        "manifest.json",
    ] {
        assert!(work.path().join("report").join(file).is_file(), "{file}");
    }
    let html = fs::read_to_string(work.path().join("report/index.html")).unwrap();
    assert!(html.contains("<input id=\"search\" type=\"search\""));
    assert!(html.contains("<details><summary>Frozen source content</summary>"));
    assert!(html.contains("@media print"));
    assert!(html.contains("q.addEventListener('input'"));
    assert!(!html.contains("src=\"http"));
    assert!(!html.contains("href=\"http"));
    assert!(!html.contains("url(http"));

    fs::remove_dir_all(work.path().join("report")).unwrap();
    make_request(work.path(), &"b".repeat(64));
    let refused = quoin(
        work.path(),
        &["assurance-report", "--request", "request.json"],
    );
    assert_eq!(refused.status.code(), Some(3));
    assert!(!work.path().join("report").exists());
    assert!(
        String::from_utf8_lossy(&refused.stderr).contains("DOSSIER_ASSURANCE_REPORT_INPUT_INVALID")
    );
}

#[allow(
    clippy::too_many_arguments,
    reason = "challenge fixture fields are explicit to make source identity and fault target reviewable"
)]
fn write_activity(
    work: &Path,
    id: &str,
    run_identity: &str,
    kind: &str,
    platform: &str,
    outcome: &str,
    target: Option<&str>,
    retry_of: Option<&str>,
) -> Value {
    let mut relationships = Vec::new();
    if let Some(target) = target {
        relationships.push(json!({"relation":"satisfies_expected","targetId":target}));
    }
    if let Some(retry_of) = retry_of {
        relationships.push(json!({"relation":"retry_of","targetId":retry_of}));
    }
    let record = json!({
        "schemaVersion": 1,
        "suite": "SUITE-KA-01",
        "tool": "challenge fixture producer",
        "evidenceKind": "test",
        "timestamp": "2026-12-06T12:00:00Z",
        "entries": [{"symbol":"TC-KA-01","outcome":outcome}]
    });
    let bytes = serde_json::to_vec(&record).unwrap();
    let path = format!("{id}.json");
    fs::write(work.join("frozen").join(&path), &bytes).unwrap();
    json!({
        "id": id,
        "role": "test_activity",
        "path": path,
        "sha256": quoin_store::attachment::sha256_hex(&bytes),
        "format": "json",
        "visibility": "public",
        "withheldReason": null,
        "sourceRevision": "challenge-rev-01",
        "runIdentity": run_identity,
        "subjectId": "quoin",
        "activityKind": kind,
        "platform": platform,
        "relationships": relationships
    })
}

#[trace("FR-239-AC-15", "FR-239-AC-18")]
#[test]
#[allow(
    clippy::too_many_lines,
    reason = "this known-answer case keeps its input and literal expected output in one reviewable oracle"
)]
fn independent_known_answer_population_preserves_retries_replay_and_exact_counts() {
    let work = tempfile::tempdir().unwrap();
    fs::create_dir_all(work.path().join("frozen")).unwrap();
    let mut request = json!({
        "protocol": "quoin.assurance-report-request/v1",
        "schemaVersion": 1,
        "operation": "generate",
        "inputRoot": "frozen",
        "outputDirectory": "report",
        "evidenceSetId": "PLAT-2153-KA-01",
        "scope": "independent known-answer challenge; synthetic evidence only",
        "expectedPopulation": {
            "declarationId": "KA-POP-01",
            "items": [
                {"itemId":"KA-ITEM-01","kind":"test_activity","subjectId":"quoin"},
                {"itemId":"KA-ITEM-02","kind":"test_activity","subjectId":"quoin"}
            ]
        },
        "subjects": [{
            "subjectId":"quoin","name":"Quoin","version":"0.40.1",
            "artifactName":"quoin","sha256":"a".repeat(64),"sourceRevision":"challenge-rev-01"
        }],
        "inputs": [],
        "priorManifest": null
    });
    let inputs = request["inputs"].as_array_mut().unwrap();
    inputs.push(write_activity(
        work.path(),
        "attempt-fail",
        "run-fail",
        "source_library",
        "Linux x86_64",
        "fail",
        Some("KA-ITEM-01"),
        None,
    ));
    inputs.push(write_activity(
        work.path(),
        "attempt-retry",
        "run-retry",
        "source_library",
        "Linux x86_64",
        "pass",
        Some("KA-ITEM-01"),
        Some("attempt-fail"),
    ));
    inputs.push(write_activity(
        work.path(),
        "attempt-replay",
        "run-replay",
        "source_library",
        "macOS arm64",
        "pass",
        Some("KA-ITEM-01"),
        None,
    ));
    inputs.push(write_activity(
        work.path(),
        "package-attempt",
        "run-package",
        "packaged_executable",
        "macOS arm64",
        "pass",
        Some("KA-ITEM-02"),
        None,
    ));
    fs::write(
        work.path().join("request.json"),
        serde_json::to_vec(&request).unwrap(),
    )
    .unwrap();

    let output = quoin(
        work.path(),
        &["assurance-report", "--request", "request.json"],
    );
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report_bytes = fs::read(work.path().join("report/assurance-report.json")).unwrap();
    let report: Value = serde_json::from_slice(&report_bytes).unwrap();
    let known_answer_report = include_str!("../fixtures/assurance-report/PLAT-2153-KA-01.json");
    assert_eq!(
        quoin_store::attachment::sha256_hex(known_answer_report.as_bytes()),
        "1c4af49fc6060834ead4c403852372ceed8c2020acc39a5ab3ec969462dba119"
    );
    assert_eq!(
        report,
        serde_json::from_str::<Value>(known_answer_report).unwrap()
    );

    // Literal expected values are authored here; no production population helper is called.
    assert_eq!(
        report["populationCompleteness"]["declarationId"],
        "KA-POP-01"
    );
    assert_eq!(report["populationCompleteness"]["state"], "complete");
    assert_eq!(report["populationCompleteness"]["expectedCount"], 2);
    assert_eq!(report["populationCompleteness"]["satisfiedCount"], 2);
    assert_eq!(
        report["populationCompleteness"]["expectedItemIds"],
        json!(["KA-ITEM-01", "KA-ITEM-02"])
    );
    assert_eq!(
        report["populationCompleteness"]["missingItemIds"],
        json!([])
    );
    let expected_activities = [
        (
            "attempt-fail",
            "source_library",
            "run-fail",
            "Linux x86_64",
            "fail",
            json!([{"relation":"satisfies_expected","targetId":"KA-ITEM-01"}]),
        ),
        (
            "attempt-replay",
            "source_library",
            "run-replay",
            "macOS arm64",
            "pass",
            json!([{"relation":"satisfies_expected","targetId":"KA-ITEM-01"}]),
        ),
        (
            "attempt-retry",
            "source_library",
            "run-retry",
            "Linux x86_64",
            "pass",
            json!([
                {"relation":"satisfies_expected","targetId":"KA-ITEM-01"},
                {"relation":"retry_of","targetId":"attempt-fail"}
            ]),
        ),
        (
            "package-attempt",
            "packaged_executable",
            "run-package",
            "macOS arm64",
            "pass",
            json!([{"relation":"satisfies_expected","targetId":"KA-ITEM-02"}]),
        ),
    ];
    assert_eq!(report["testActivities"].as_array().unwrap().len(), 4);
    for (activity, (id, kind, run, platform, outcome, relationships)) in report["testActivities"]
        .as_array()
        .unwrap()
        .iter()
        .zip(expected_activities)
    {
        assert_eq!(activity["sourceId"], id);
        assert_eq!(activity["subjectId"], "quoin");
        assert_eq!(activity["sourceRevision"], "challenge-rev-01");
        assert_eq!(activity["activityKind"], kind);
        assert_eq!(activity["runIdentity"], run);
        assert_eq!(activity["platform"], platform);
        assert_eq!(activity["record"]["entries"][0]["outcome"], outcome);
        assert_eq!(activity["relationships"], relationships);
    }
}

#[trace("FR-239-AC-15")]
#[test]
fn independent_fault_controls_find_omissions_wrong_joins_malformed_and_tampered_inputs() {
    for (case, target, malformed, tamper, expected_code, expected_missing) in [
        ("omission", None, false, false, Some(0), Some("KA-ITEM-01")),
        (
            "wrong-join",
            Some("KA-ITEM-OTHER"),
            false,
            false,
            Some(0),
            Some("KA-ITEM-01"),
        ),
        ("malformed", Some("KA-ITEM-01"), true, false, Some(3), None),
        (
            "tampered-bytes",
            Some("KA-ITEM-01"),
            false,
            true,
            Some(3),
            None,
        ),
    ] {
        let work = tempfile::tempdir().unwrap();
        fs::create_dir_all(work.path().join("frozen")).unwrap();
        let mut input = write_activity(
            work.path(),
            "activity-01",
            "run-01",
            "source_library",
            "Linux x86_64",
            "pass",
            if case == "omission" { None } else { target },
            None,
        );
        if malformed {
            fs::write(work.path().join("frozen/activity-01.json"), b"{not-json").unwrap();
            input["sha256"] = json!(quoin_store::attachment::sha256_hex(b"{not-json"));
        }
        if tamper {
            fs::write(work.path().join("frozen/activity-01.json"), b"{}").unwrap();
        }
        let request = json!({
            "protocol":"quoin.assurance-report-request/v1", "schemaVersion":1,
            "operation":"generate", "inputRoot":"frozen", "outputDirectory":"report",
            "evidenceSetId":format!("PLAT-2153-{case}"), "scope":"fault-control synthetic evidence",
            "expectedPopulation":{"declarationId":"KA-POP-01","items":[
                {"itemId":"KA-ITEM-01","kind":"test_activity","subjectId":"quoin"}
            ]},
            "subjects":[{"subjectId":"quoin","name":"Quoin","version":"0.40.1","artifactName":"quoin","sha256":"a".repeat(64),"sourceRevision":"challenge-rev-01"}],
            "inputs":[input], "priorManifest":null
        });
        fs::write(
            work.path().join("request.json"),
            serde_json::to_vec(&request).unwrap(),
        )
        .unwrap();
        let output = quoin(
            work.path(),
            &["assurance-report", "--request", "request.json"],
        );
        assert_eq!(
            output.status.code(),
            expected_code,
            "{case}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        if let Some(missing) = expected_missing {
            let report: Value = serde_json::from_slice(
                &fs::read(work.path().join("report/assurance-report.json")).unwrap(),
            )
            .unwrap();
            assert_eq!(
                report["populationCompleteness"]["state"], "incomplete",
                "{case}"
            );
            assert_eq!(
                report["populationCompleteness"]["expectedCount"], 1,
                "{case}"
            );
            assert_eq!(
                report["populationCompleteness"]["satisfiedCount"], 0,
                "{case}"
            );
            assert_eq!(
                report["populationCompleteness"]["missingItemIds"][0], missing,
                "{case}"
            );
        } else {
            assert!(
                !work.path().join("report").exists(),
                "{case} publishes no report"
            );
            assert!(
                String::from_utf8_lossy(&output.stderr)
                    .contains("DOSSIER_ASSURANCE_REPORT_INPUT_INVALID"),
                "{case}"
            );
        }
    }
}

#[trace("FR-239-AC-15")]
#[test]
#[allow(
    clippy::too_many_lines,
    reason = "the control keeps both literal report oracles beside the artifact swap"
)]
fn independent_swapped_artifact_files_change_activity_provenance() {
    let work = tempfile::tempdir().unwrap();
    fs::create_dir_all(work.path().join("frozen")).unwrap();
    let mut source_pass = write_activity(
        work.path(),
        "activity-pass",
        "run-pass",
        "source_library",
        "Linux x86_64",
        "pass",
        Some("KA-ITEM-01"),
        None,
    );
    let mut package_fail = write_activity(
        work.path(),
        "activity-fail",
        "run-fail",
        "packaged_executable",
        "macOS arm64",
        "fail",
        Some("KA-ITEM-02"),
        None,
    );
    let make_request = |evidence_set_id: &str, inputs: Vec<Value>| {
        json!({
            "protocol":"quoin.assurance-report-request/v1", "schemaVersion":1,
            "operation":"generate", "inputRoot":"frozen", "outputDirectory":"report",
            "evidenceSetId":evidence_set_id, "scope":"swapped artifact identity challenge",
            "expectedPopulation":{"declarationId":"KA-POP-01","items":[
                {"itemId":"KA-ITEM-01","kind":"test_activity","subjectId":"quoin"},
                {"itemId":"KA-ITEM-02","kind":"test_activity","subjectId":"quoin"}
            ]},
            "subjects":[{"subjectId":"quoin","name":"Quoin","version":"0.40.1","artifactName":"quoin","sha256":"a".repeat(64),"sourceRevision":"challenge-rev-01"}],
            "inputs":inputs, "priorManifest":null
        })
    };
    let write_request = |request: Value| {
        fs::write(
            work.path().join("request.json"),
            serde_json::to_vec(&request).unwrap(),
        )
        .unwrap();
    };
    let run_report = || {
        quoin(
            work.path(),
            &["assurance-report", "--request", "request.json"],
        )
    };

    write_request(make_request(
        "PLAT-2153-swap-baseline",
        vec![source_pass.clone(), package_fail.clone()],
    ));
    let baseline = run_report();
    assert_eq!(baseline.status.code(), Some(0));
    let baseline_report: Value = serde_json::from_slice(
        &fs::read(work.path().join("report/assurance-report.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(
        baseline_report["populationCompleteness"]["expectedCount"],
        2
    );
    assert_eq!(
        baseline_report["populationCompleteness"]["satisfiedCount"], 2,
        "population completeness follows the relationship claims"
    );
    let baseline_pass = baseline_report["testActivities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|activity| activity["sourceId"] == "activity-pass")
        .unwrap();
    assert_eq!(baseline_pass["record"]["entries"][0]["outcome"], "pass");
    let baseline_fail = baseline_report["testActivities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|activity| activity["sourceId"] == "activity-fail")
        .unwrap();
    assert_eq!(baseline_fail["record"]["entries"][0]["outcome"], "fail");

    std::mem::swap(&mut source_pass["path"], &mut package_fail["path"]);
    std::mem::swap(&mut source_pass["sha256"], &mut package_fail["sha256"]);
    fs::remove_dir_all(work.path().join("report")).unwrap();
    write_request(make_request(
        "PLAT-2153-swap-adversarial",
        vec![source_pass, package_fail],
    ));
    let swapped = run_report();
    assert_eq!(swapped.status.code(), Some(0));
    let swapped_report: Value = serde_json::from_slice(
        &fs::read(work.path().join("report/assurance-report.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(swapped_report["populationCompleteness"]["expectedCount"], 2);
    assert_eq!(
        swapped_report["populationCompleteness"]["satisfiedCount"], 2,
        "population completeness still follows the relationship claims"
    );
    assert_eq!(
        swapped_report["populationCompleteness"]["missingItemIds"],
        json!([])
    );
    assert_ne!(swapped_report, baseline_report);
    let swapped_pass = swapped_report["testActivities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|activity| activity["sourceId"] == "activity-pass")
        .unwrap();
    assert_eq!(
        swapped_pass["record"]["entries"][0]["outcome"], "fail",
        "the known-answer oracle catches the bytes assigned to activity-pass"
    );
    let swapped_fail = swapped_report["testActivities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|activity| activity["sourceId"] == "activity-fail")
        .unwrap();
    assert_eq!(
        swapped_fail["record"]["entries"][0]["outcome"], "pass",
        "the known-answer oracle catches the bytes assigned to activity-fail"
    );
}
