// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Exercise the evidence-store-to-file Test Result export command (FR-185).

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    reason = "test fixtures panic with the failed setup step"
)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

use ix_trace_rs::trace;
use serde_json::{Value, json};
use tempfile::TempDir;

use crate::monitoring_events::{first_version, placed};
use crate::monitoring_support::CRITERION;
use crate::tc_monitoring_series::{lose_a_first_close, lost_first_window};

const REVISION: &str = "0123456789abcdef0123456789abcdef01234567";

/// A signed criterion whose tag is on every test of the fixtures.
fn criterion(id: &str) -> Value {
    let binders = ["pass", "fail", "missing"].map(|test| {
        json!({"path": "tests/a.rs", "line": 1, "column": 1,
               "qualified_name": test, "kind": "test_function"})
    });
    json!({"id": id, "static_status": "tagged", "method": "Test", "binders": binders})
}

/// Write `suites.md` and a provenance envelope for the store as it is now.
///
/// `required` is the population the signed matrix declares, chosen by the test
/// (never read back from the bindings the export is judging). Each suite in
/// `suites` is listed with the digest of the one record under
/// `runs/<suite>/`, or a signed null when it has none.
fn write_provenance(
    evidence: &Path,
    required: &[&str],
    suites: &[&str],
    revision: &str,
) -> PathBuf {
    let criteria = required.iter().map(|id| criterion(id)).collect::<Vec<_>>();
    write_provenance_with_criteria(evidence, &criteria, suites, revision)
}

fn write_provenance_with_criteria(
    evidence: &Path,
    criteria: &[Value],
    suites: &[&str],
    revision: &str,
) -> PathBuf {
    let suites_md = b"# suites
";
    fs::write(evidence.join("suites.md"), suites_md).expect("suites written");
    let runs: Vec<Value> = suites
        .iter()
        .map(|suite| {
            let directory = evidence.join("runs").join(suite);
            let record = fs::read_dir(&directory)
                .ok()
                .and_then(|mut entries| entries.next())
                .map(|entry| entry.expect("entry").path());
            match record {
                Some(path) => json!({
                    "suite": suite,
                    "recordPath": path.strip_prefix(evidence).expect("under evidence").to_str().unwrap(),
                    "sha256": quoin_store::attachment::sha256_hex(&fs::read(&path).expect("record")),
                }),
                None => json!({
                    "suite": suite,
                    "recordPath": format!("runs/{suite}/absent.json"),
                    "sha256": null,
                }),
            }
        })
        .collect();
    let payload = json!({
        "version": 2,
        "sourceRevision": revision,
        "suiteDeclarationsSha256": quoin_store::attachment::sha256_hex(suites_md),
        "testMatrix": [{
            "id": "FR-1",
            "criteria": criteria,
        }],
        "runs": runs,
    });
    let envelope = github_bundle(&payload);
    let path = evidence.parent().expect("parent").join("provenance.json");
    fs::write(&path, envelope.to_string()).expect("provenance written");
    path
}

fn github_bundle(predicate: &Value) -> Value {
    let statement = json!({
        "_type": "https://in-toto.io/Statement/v1",
        "subject": [{"name":"artifact","digest":{"sha256":"a".repeat(64)}}],
        "predicateType": "application/vnd.agent-ix.execution-provenance.v2+json",
        "predicate": predicate,
    });
    json!({
        "dsseEnvelope": {
            "payloadType": "application/vnd.in-toto+json",
            "payload": base64::Engine::encode(
                &base64::engine::general_purpose::STANDARD,
                statement.to_string(),
            ),
            "signatures": [{"sig": "AAAA"}],
        },
        "verificationMaterial": {}
    })
}

/// The default scenario's population, written down independently of the bindings.
const FIXTURE_POPULATION: [&str; 3] = ["FR-1-AC-1", "FR-1-AC-2", "FR-1-AC-3"];
const FIXTURE_SUITES: [&str; 3] = ["suite-pass", "suite-fail", "suite-missing"];

fn invoke(subject: &Path, output: &Path, evidence: &Path) -> Output {
    let provenance = write_provenance(evidence, &FIXTURE_POPULATION, &FIXTURE_SUITES, REVISION);
    invoke_with(subject, output, evidence, &provenance)
}

fn invoke_with(subject: &Path, output: &Path, evidence: &Path, provenance: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_quoin"))
        .args([
            "evidence",
            "export-test-result",
            "--execution-provenance",
            provenance.to_str().expect("UTF-8 path"),
            "--subject",
            subject.to_str().expect("UTF-8 path"),
            "--output",
            output.to_str().expect("UTF-8 path"),
            "--evidence-dir",
            evidence.to_str().expect("UTF-8 path"),
        ])
        .output()
        .expect("quoin runs")
}

fn subject_file(root: &Path) -> PathBuf {
    let path = root.join("subject.json");
    fs::write(
        &path,
        json!([{ "name": "artifact", "digest": { "sha256": "a".repeat(64) }, "annotations": { "revision": REVISION } }]).to_string(),
    )
    .expect("subject written");
    path
}

fn fixture() -> (TempDir, PathBuf, PathBuf) {
    let root = tempfile::tempdir().expect("temporary root");
    let evidence = root.path().join("evidence");
    fs::create_dir_all(evidence.join("runs/suite-pass")).expect("pass run dir");
    fs::create_dir_all(evidence.join("runs/suite-fail")).expect("fail run dir");
    fs::write(
        evidence.join("bindings.json"),
        json!({
            "schemaVersion": 1,
            "bindings": [
                {"obligation":"FR-1-AC-1","suite":"suite-pass","symbols":["pass"]},
                {"obligation":"FR-1-AC-2","suite":"suite-fail","symbols":["fail"]},
                {"obligation":"FR-1-AC-3","suite":"suite-missing","symbols":["missing"]}
            ]
        })
        .to_string(),
    )
    .expect("bindings written");
    for (suite, symbol, outcome, obligation) in [
        ("suite-pass", "pass", "pass", "FR-1-AC-1"),
        ("suite-fail", "fail", "fail", "FR-1-AC-2"),
    ] {
        fs::write(
            evidence.join(format!("runs/{suite}/2026-11-13T12~3A00~3A00Z.json")),
            json!({
                "schemaVersion": 1,
                "suite": suite,
                "tool": "cargo test",
                "evidenceKind": "test",
                "timestamp": "2026-11-13T12:00:00Z",
                "entries": [{
                    "symbol": symbol,
                    "outcome": outcome,
                    "traceIds": [obligation]
                }]
            })
            .to_string(),
        )
        .expect("run written");
    }
    let subject = subject_file(root.path());
    (root, subject, evidence)
}

#[trace("FR-185-AC-1", "FR-185-AC-8")]
#[test]
fn tc_185_cli_exports_pass_fail_and_missing_run_classifications() {
    let (root, subject, evidence) = fixture();
    let output = root.path().join("statement.json");
    let result = invoke(&subject, &output, &evidence);
    assert_eq!(
        result.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let bytes = fs::read(output).expect("statement exists");
    assert!(bytes.starts_with(b"{\"_type\":\"https://in-toto.io/Statement/v1\",\"predicate\":"));
    assert_eq!(bytes.last(), Some(&b'}'));
    let statement: Value = serde_json::from_slice(&bytes).expect("statement is JSON");
    assert_eq!(
        statement.pointer("/predicate/result"),
        Some(&json!("FAILED"))
    );
    assert_eq!(
        statement.pointer("/predicate/passedTests"),
        Some(&json!(["FR-1-AC-1"]))
    );
    assert_eq!(
        statement.pointer("/predicate/failedTests"),
        Some(&json!(["FR-1-AC-2", "FR-1-AC-3"]))
    );
    assert_eq!(
        statement.pointer("/subject/0/digest/sha256"),
        Some(&json!("a".repeat(64)))
    );
}

/// Read the exported statement's three lists.
fn lists(output: &Path) -> (String, Value, Value, Value) {
    let statement: Value = serde_json::from_slice(&fs::read(output).expect("statement exists"))
        .expect("statement is JSON");
    let get = |name: &str| {
        statement
            .pointer(&format!("/predicate/{name}"))
            .cloned()
            .expect(name)
    };
    (
        get("result").as_str().expect("result").to_owned(),
        get("passedTests"),
        get("warnedTests"),
        get("failedTests"),
    )
}

/// A store where every declared obligation passes, so a complete PASSED is
/// reachable; used as the healthy control for every refusal below.
fn all_passing() -> (TempDir, PathBuf, PathBuf) {
    let (root, subject, evidence) = fixture();
    fs::write(
        evidence.join("bindings.json"),
        json!({
            "schemaVersion": 1,
            "bindings": [{"obligation":"FR-1-AC-1","suite":"suite-pass","symbols":["pass"]}]
        })
        .to_string(),
    )
    .expect("bindings");
    fs::remove_dir_all(evidence.join("runs/suite-fail")).expect("no failing suite");
    (root, subject, evidence)
}

/// Complete PASSED needs the declared population: the genuine one passes (the
/// control); an empty graph, an omitted obligation, a zero-symbol binding and
/// an empty matrix cannot, and each is checked against a population written
/// down in the test.
#[trace("FR-185-AC-10")]
#[test]
fn tc_1792_100_complete_pass_needs_the_declared_population() {
    let (root, subject, evidence) = all_passing();
    let output = root.path().join("statement.json");

    let provenance = write_provenance(&evidence, &["FR-1-AC-1"], &["suite-pass"], REVISION);
    assert_eq!(
        invoke_with(&subject, &output, &evidence, &provenance)
            .status
            .code(),
        Some(0)
    );
    let (result, passed, _, failed) = lists(&output);
    assert_eq!(
        (result.as_str(), passed, failed),
        ("PASSED", json!(["FR-1-AC-1"]), json!([]))
    );

    // Omitted obligation: declared in the matrix, absent from the bindings.
    let provenance = write_provenance(
        &evidence,
        &["FR-1-AC-1", "FR-1-AC-9"],
        &["suite-pass"],
        REVISION,
    );
    assert_eq!(
        invoke_with(&subject, &output, &evidence, &provenance)
            .status
            .code(),
        Some(0)
    );
    let (result, passed, _, failed) = lists(&output);
    assert_eq!(result, "FAILED");
    assert_eq!(passed, json!(["FR-1-AC-1"]));
    assert_eq!(failed, json!(["FR-1-AC-9"]));

    // Empty graph: no bindings at all, population still declared.
    fs::write(
        evidence.join("bindings.json"),
        json!({"schemaVersion": 1, "bindings": []}).to_string(),
    )
    .expect("empty graph");
    let provenance = write_provenance(&evidence, &["FR-1-AC-1"], &["suite-pass"], REVISION);
    assert_eq!(
        invoke_with(&subject, &output, &evidence, &provenance)
            .status
            .code(),
        Some(0)
    );
    let (result, passed, _, failed) = lists(&output);
    assert_eq!(
        (result.as_str(), passed, failed),
        ("FAILED", json!([]), json!(["FR-1-AC-1"]))
    );

    // Zero-symbol binding.
    fs::write(
        evidence.join("bindings.json"),
        json!({"schemaVersion": 1, "bindings": [
            {"obligation":"FR-1-AC-1","suite":"suite-pass","symbols":[]}
        ]})
        .to_string(),
    )
    .expect("zero-symbol binding");
    assert_eq!(
        invoke_with(&subject, &output, &evidence, &provenance)
            .status
            .code(),
        Some(0)
    );
    let (result, _, _, failed) = lists(&output);
    assert_eq!((result.as_str(), failed), ("FAILED", json!(["FR-1-AC-1"])));

    // An empty signed matrix refuses rather than passing vacuously.
    let empty = write_provenance(&evidence, &[], &["suite-pass"], REVISION);
    fs::remove_file(&output).expect("remove");
    assert_eq!(
        invoke_with(&subject, &output, &evidence, &empty)
            .status
            .code(),
        Some(2)
    );
    assert!(!output.exists());
}

/// Inspection obligations stay outside the in-toto Test Result population.
#[trace("FR-185-AC-10", "FR-186-AC-6")]
#[test]
fn tc_fr186_inspection_criterion_is_not_reported_as_a_test_result() {
    let (root, subject, evidence) = all_passing();
    let output = root.path().join("statement.json");
    let criteria = [
        criterion("FR-1-AC-1"),
        json!({"id":"FR-1-AC-3","static_status":"tagged","method":"Inspection"}),
    ];
    let provenance =
        write_provenance_with_criteria(&evidence, &criteria, &["suite-pass"], REVISION);

    let result = invoke_with(&subject, &output, &evidence, &provenance);
    assert_eq!(
        result.status.code(),
        Some(0),
        "inspection criteria must not be judged as missing Test bindings: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    let (verdict, passed, warned, failed) = lists(&output);
    assert_eq!(verdict, "PASSED");
    assert_eq!(passed, json!(["FR-1-AC-1"]));
    assert_eq!(warned, json!([]));
    assert_eq!(failed, json!([]));
}

/// Revision binding: a provenance for another revision refuses (the
/// old-run/new-subject case) and an unrelated subject refuses; the matching
/// revision is the healthy control. Nothing is written on refusal.
#[trace("FR-185-AC-12")]
#[test]
fn tc_1792_101_subject_and_provenance_revision_must_agree() {
    let (root, subject, evidence) = all_passing();
    let output = root.path().join("statement.json");
    let good = write_provenance(&evidence, &["FR-1-AC-1"], &["suite-pass"], REVISION);
    assert_eq!(
        invoke_with(&subject, &output, &evidence, &good)
            .status
            .code(),
        Some(0)
    );
    fs::remove_file(&output).expect("remove");

    let old = write_provenance(&evidence, &["FR-1-AC-1"], &["suite-pass"], &"f".repeat(40));
    let refused = invoke_with(&subject, &output, &evidence, &old);
    assert_eq!(refused.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&refused.stderr).contains("evidence_provenance_invalid"));
    assert!(!output.exists());

    // A subject with no revision annotation is an invalid subject.
    fs::write(
        &subject,
        json!([{ "name": "artifact", "digest": { "sha256": "a".repeat(64) } }]).to_string(),
    )
    .expect("subject");
    assert_eq!(
        invoke_with(&subject, &output, &evidence, &good)
            .status
            .code(),
        Some(2)
    );
    assert!(!output.exists());
}

/// Run records are bound by digest: a changed record, a missing record under a
/// non-null digest, or provenance/suite-declaration tampering refuses; a
/// signed null digest is a missing run (FAILED), not a refusal.
#[trace("FR-185-AC-11", "FR-185-AC-12")]
#[test]
fn tc_1792_102_runs_and_declarations_are_bound_by_digest() {
    let (root, subject, evidence) = all_passing();
    let output = root.path().join("statement.json");
    let provenance = write_provenance(&evidence, &["FR-1-AC-1"], &["suite-pass"], REVISION);
    assert_eq!(
        invoke_with(&subject, &output, &evidence, &provenance)
            .status
            .code(),
        Some(0)
    );
    fs::remove_file(&output).expect("remove");

    // Suite declarations changed after signing.
    fs::write(
        evidence.join("suites.md"),
        b"# tampered
",
    )
    .expect("tamper");
    assert_eq!(
        invoke_with(&subject, &output, &evidence, &provenance)
            .status
            .code(),
        Some(2)
    );
    assert!(!output.exists());
    fs::write(
        evidence.join("suites.md"),
        b"# suites
",
    )
    .expect("restore");

    // A run record rewritten after signing (old run content, same path).
    let record = evidence.join("runs/suite-pass/2026-11-13T12~3A00~3A00Z.json");
    let original = fs::read(&record).expect("record");
    fs::write(
        &record,
        String::from_utf8_lossy(&original).replace("cargo test", "other tool"),
    )
    .expect("rewrite");
    let changed = invoke_with(&subject, &output, &evidence, &provenance);
    assert_eq!(changed.status.code(), Some(3));
    assert!(!output.exists());

    // Non-null digest, record gone.
    fs::remove_file(&record).expect("remove record");
    assert_eq!(
        invoke_with(&subject, &output, &evidence, &provenance)
            .status
            .code(),
        Some(3)
    );
    assert!(!output.exists());

    // Signed null digest: a missing run, exported as FAILED.
    let null = write_provenance(&evidence, &["FR-1-AC-1"], &["suite-pass"], REVISION);
    assert_eq!(
        invoke_with(&subject, &output, &evidence, &null)
            .status
            .code(),
        Some(0)
    );
    let (result, _, _, failed) = lists(&output);
    assert_eq!((result.as_str(), failed), ("FAILED", json!(["FR-1-AC-1"])));

    // Missing provenance file refuses.
    fs::remove_file(&output).expect("remove");
    let absent = root.path().join("nope.json");
    assert_eq!(
        invoke_with(&subject, &output, &evidence, &absent)
            .status
            .code(),
        Some(2)
    );
    assert!(!output.exists());
}

/// A failed write leaves an existing output byte-for-byte unchanged.
#[cfg(unix)]
#[trace("FR-185-AC-6")]
#[test]
fn tc_1792_103_a_refused_or_failed_export_leaves_existing_output_unchanged() {
    let (root, subject, evidence) = all_passing();
    let output = root.path().join("statement.json");
    fs::write(&output, b"previous statement").expect("existing output");

    // Refusal (stale provenance revision) leaves it alone.
    let old = write_provenance(&evidence, &["FR-1-AC-1"], &["suite-pass"], &"e".repeat(40));
    assert_eq!(
        invoke_with(&subject, &output, &evidence, &old)
            .status
            .code(),
        Some(2)
    );
    assert_eq!(fs::read(&output).expect("output"), b"previous statement");

    // Write failure: the destination directory is read-only.
    let good = write_provenance(&evidence, &["FR-1-AC-1"], &["suite-pass"], REVISION);
    let locked = root.path().join("locked");
    fs::create_dir(&locked).expect("dir");
    let target = locked.join("statement.json");
    fs::write(&target, b"previous statement").expect("existing");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o500)).expect("read-only");
    let failed = invoke_with(&subject, &target, &evidence, &good);
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o700)).expect("restore");
    if failed.status.code() == Some(4) {
        assert_eq!(fs::read(&target).expect("output"), b"previous statement");
    } else {
        // Running as a user that bypasses directory permissions: no failure to observe.
        assert_eq!(failed.status.code(), Some(0));
    }
}

#[trace("FR-185-AC-9")]
#[test]
fn tc_185_cli_does_not_export_a_pass_for_an_unrelated_trace_id() {
    let (root, subject, evidence) = fixture();
    fs::write(
        evidence.join("bindings.json"),
        json!({
            "schemaVersion": 1,
            "bindings": [
                {"obligation":"FR-1-AC-1","suite":"suite-pass","symbols":["pass"]}
            ]
        })
        .to_string(),
    )
    .expect("single binding written");
    fs::write(
        evidence.join("runs/suite-pass/2026-11-13T12~3A00~3A00Z.json"),
        json!({
            "schemaVersion": 1,
            "suite": "suite-pass",
            "tool": "cargo test",
            "evidenceKind": "test",
            "timestamp": "2026-11-13T12:00:00Z",
            "entries": [{
                "symbol": "pass",
                "outcome": "pass",
                "traceIds": ["FR-1-AC-OTHER"]
            }]
        })
        .to_string(),
    )
    .expect("mismatched run written");

    let output = root.path().join("statement.json");
    let provenance = write_provenance(&evidence, &["FR-1-AC-1"], &["suite-pass"], REVISION);
    let result = invoke_with(&subject, &output, &evidence, &provenance);
    assert_eq!(
        result.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let statement: Value = serde_json::from_slice(&fs::read(output).expect("statement exists"))
        .expect("statement is JSON");
    assert_eq!(
        statement.pointer("/predicate/result"),
        Some(&json!("FAILED"))
    );
    assert_eq!(
        statement.pointer("/predicate/passedTests"),
        Some(&json!([]))
    );
    assert_eq!(
        statement.pointer("/predicate/failedTests"),
        Some(&json!(["FR-1-AC-1"]))
    );
}

#[trace("FR-185-AC-1", "FR-185-AC-8")]
#[test]
fn tc_185_a_later_duplicate_failure_cannot_be_hidden_by_a_pass() {
    let (root, subject, evidence) = fixture();
    fs::write(
        evidence.join("runs/suite-pass/2026-11-13T12~3A00~3A00Z.json"),
        json!({
            "schemaVersion": 1,
            "suite": "suite-pass",
            "tool": "cargo test",
            "evidenceKind": "test",
            "timestamp": "2026-11-13T12:00:00Z",
            "entries": [
                {"symbol": "pass", "outcome": "pass", "traceIds": ["FR-1-AC-1"]},
                {"symbol": "pass", "outcome": "fail", "traceIds": ["FR-1-AC-1"]}
            ]
        })
        .to_string(),
    )
    .expect("duplicate entries written");

    let output = root.path().join("statement.json");
    let result = invoke(&subject, &output, &evidence);
    assert_eq!(result.status.code(), Some(0));
    let statement: Value = serde_json::from_slice(&fs::read(output).expect("statement exists"))
        .expect("statement is JSON");
    assert_eq!(
        statement.pointer("/predicate/result"),
        Some(&json!("FAILED"))
    );
    assert_eq!(
        statement.pointer("/predicate/passedTests"),
        Some(&json!([]))
    );
    assert_eq!(
        statement.pointer("/predicate/failedTests"),
        Some(&json!(["FR-1-AC-1", "FR-1-AC-2", "FR-1-AC-3"]))
    );
}

#[trace("FR-185-AC-2")]
#[test]
fn tc_185_a_later_duplicate_skip_is_not_hidden_by_a_pass() {
    let (root, subject, evidence) = fixture();
    fs::write(
        evidence.join("bindings.json"),
        json!({
            "schemaVersion": 1,
            "bindings": [
                {"obligation":"FR-1-AC-1","suite":"suite-pass","symbols":["pass"]}
            ]
        })
        .to_string(),
    )
    .expect("single binding written");
    fs::write(
        evidence.join("runs/suite-pass/2026-11-13T12~3A00~3A00Z.json"),
        json!({
            "schemaVersion": 1,
            "suite": "suite-pass",
            "tool": "cargo test",
            "evidenceKind": "test",
            "timestamp": "2026-11-13T12:00:00Z",
            "entries": [
                {"symbol": "pass", "outcome": "pass", "traceIds": ["FR-1-AC-1"]},
                {"symbol": "pass", "outcome": "skip", "traceIds": ["FR-1-AC-1"]}
            ]
        })
        .to_string(),
    )
    .expect("duplicate entries written");

    let output = root.path().join("statement.json");
    let provenance = write_provenance(&evidence, &["FR-1-AC-1"], &["suite-pass"], REVISION);
    let result = invoke_with(&subject, &output, &evidence, &provenance);
    assert_eq!(result.status.code(), Some(0));
    let statement: Value = serde_json::from_slice(&fs::read(output).expect("statement exists"))
        .expect("statement is JSON");
    assert_eq!(
        statement.pointer("/predicate/result"),
        Some(&json!("WARNED"))
    );
    assert_eq!(
        statement.pointer("/predicate/passedTests"),
        Some(&json!([]))
    );
    assert_eq!(
        statement.pointer("/predicate/warnedTests"),
        Some(&json!(["FR-1-AC-1"]))
    );
    assert_eq!(
        statement.pointer("/predicate/failedTests"),
        Some(&json!([]))
    );
}

#[trace("FR-185-AC-3")]
#[test]
fn tc_185_invalid_subject_exits_two_without_output() {
    let root = tempfile::tempdir().expect("temporary root");
    let subject = root.path().join("subject.json");
    fs::write(
        &subject,
        r#"[{"name":"artifact","digest":{"sha256":"not-hex"}}]"#,
    )
    .expect("subject written");
    let output = root.path().join("statement.json");
    let result = invoke_with(
        &subject,
        &output,
        &root.path().join("missing-evidence"),
        &root.path().join("provenance.json"),
    );
    assert_eq!(result.status.code(), Some(2));
    assert!(!output.exists());
}

#[trace("FR-185-AC-6")]
#[test]
fn tc_185_invalid_store_names_path_and_leaves_no_output() {
    let (root, subject, evidence) = fixture();
    fs::write(evidence.join("runs/suite-pass/broken.json"), "{").expect("malformed run");
    let output = root.path().join("statement.json");
    let result = invoke(&subject, &output, &evidence);
    assert_eq!(result.status.code(), Some(3));
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(stderr.contains("evidence_store_invalid"), "{stderr}");
    assert!(stderr.contains("broken.json"), "{stderr}");
    assert!(!output.exists());

    fs::remove_file(evidence.join("runs/suite-pass/broken.json")).expect("remove malformed");
    fs::remove_file(evidence.join("bindings.json")).expect("remove bindings");
    let missing = invoke(&subject, &output, &evidence);
    assert_eq!(missing.status.code(), Some(3));
    let stderr = String::from_utf8_lossy(&missing.stderr);
    assert!(stderr.contains("evidence_store_invalid"), "{stderr}");
    assert!(stderr.contains("bindings.json"), "{stderr}");
    assert!(!output.exists());
}

/// A run dated ahead of the clock would stand for the newest of its suite.
#[trace("FR-030-AC-77")]
#[test]
fn tc_185_a_run_dated_ahead_of_the_clock_refuses_the_export() {
    let (root, subject, evidence) = fixture();
    let runs = evidence.join("runs/suite-pass");
    let stored = fs::read_to_string(runs.join("2026-11-13T12~3A00~3A00Z.json")).expect("run");
    let ahead = stored.replace("2026-11-13T12:00:00Z", "2099-01-01T00:00:00Z");
    fs::write(runs.join("2099-01-01T00~3A00~3A00Z.json"), ahead).expect("run written");
    let output = root.path().join("statement.json");
    let result = invoke(&subject, &output, &evidence);
    assert_eq!(result.status.code(), Some(3));
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(stderr.contains("2099-01-01T00~3A00~3A00Z.json"), "{stderr}");
    assert!(!output.exists());
}

#[cfg(unix)]
#[trace("FR-185-AC-6")]
#[test]
fn tc_185_an_unreadable_runs_directory_is_invalid_and_leaves_no_output() {
    use std::os::unix::fs::PermissionsExt;

    let (root, subject, evidence) = fixture();
    let runs = evidence.join("runs");
    fs::set_permissions(&runs, fs::Permissions::from_mode(0o000)).expect("runs are unreadable");
    let output = root.path().join("statement.json");
    let result = invoke(&subject, &output, &evidence);
    fs::set_permissions(&runs, fs::Permissions::from_mode(0o700)).expect("runs restored");

    assert_eq!(result.status.code(), Some(3));
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(stderr.contains("evidence_store_invalid"), "{stderr}");
    assert!(stderr.contains("runs"), "{stderr}");
    assert!(!output.exists());
}

#[trace("FR-185-AC-3")]
#[test]
fn tc_185_output_write_failure_exits_four() {
    let (root, subject, evidence) = fixture();
    let output = root.path().join("statement.json");
    fs::create_dir(&output).expect("output path is a directory");
    let result = invoke(&subject, &output, &evidence);
    assert_eq!(result.status.code(), Some(4));
    assert!(output.is_dir());
    assert!(String::from_utf8_lossy(&result.stderr).contains("evidence_output_write_failed"));
}

#[trace("FR-185-AC-4")]
#[test]
fn tc_185_reordered_store_records_produce_identical_bytes() {
    let (root, subject, evidence) = fixture();
    let first = root.path().join("first.json");
    let initial = invoke(&subject, &first, &evidence);
    assert_eq!(initial.status.code(), Some(0));

    let binding_path = evidence.join("bindings.json");
    let mut bindings: Value =
        serde_json::from_slice(&fs::read(&binding_path).expect("bindings")).expect("bindings JSON");
    bindings
        .get_mut("bindings")
        .and_then(Value::as_array_mut)
        .expect("binding array")
        .reverse();
    fs::write(&binding_path, bindings.to_string()).expect("reordered bindings");
    let second = root.path().join("second.json");
    let reordered = invoke(&subject, &second, &evidence);
    assert_eq!(reordered.status.code(), Some(0));
    assert_eq!(
        fs::read(first).expect("first output"),
        fs::read(second).expect("second output")
    );
}

#[trace("FR-185-AC-7")]
#[test]
fn tc_185_cli_export_path_has_no_git_network_or_process_api() {
    let source = fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("src/evidence/test_result.rs"),
    )
    .expect("export adapter source");
    for forbidden in [
        "std::process",
        "TcpStream",
        "UdpSocket",
        "reqwest",
        "Command::new(\"git\")",
    ] {
        assert!(
            !source.contains(forbidden),
            "export path contains {forbidden}"
        );
    }
}

/// A record for another suite cannot stand in for the suite the provenance
/// names: another suite's bytes listed under a suite refuse, rather than
/// overriding that suite's signed absence.
#[trace("FR-185-AC-12")]
#[test]
fn tc_1792_104_a_run_record_must_be_for_the_suite_that_names_it() {
    let (root, subject, evidence) = fixture();
    let output = root.path().join("statement.json");
    let pass_path = "runs/suite-pass/2026-11-13T12~3A00~3A00Z.json";
    let pass_digest =
        quoin_store::attachment::sha256_hex(&fs::read(evidence.join(pass_path)).expect("record"));
    let suites_md = b"# suites\n";
    fs::write(evidence.join("suites.md"), suites_md).expect("suites");
    let envelope = |runs: Value| {
        let payload = json!({
            "version": 2,
            "sourceRevision": REVISION,
            "suiteDeclarationsSha256": quoin_store::attachment::sha256_hex(suites_md),
            "testMatrix": [{"id": "FR-1",
                "criteria": [criterion("FR-1-AC-1")]}],
            "runs": runs,
        });
        let path = root.path().join("lying.json");
        fs::write(&path, github_bundle(&payload).to_string()).expect("envelope");
        path
    };
    // Control: the record listed under its own suite exports.
    let honest = envelope(json!([
        {"suite": "suite-pass", "recordPath": pass_path, "sha256": pass_digest}
    ]));
    assert_eq!(
        invoke_with(&subject, &output, &evidence, &honest)
            .status
            .code(),
        Some(0)
    );
    fs::remove_file(&output).expect("remove");

    // suite-pass's bytes filed under suite-fail's name.
    let lying = envelope(json!([
        {"suite": "suite-fail", "recordPath": pass_path, "sha256": pass_digest}
    ]));
    let refused = invoke_with(&subject, &output, &evidence, &lying);
    assert_eq!(refused.status.code(), Some(3));
    assert!(!output.exists());
}

/// `bindings.json` is not signed: re-pointing an obligation at a passing suite
/// cannot hide a digest-bound failure traced to that obligation.
#[trace("FR-185-AC-8")]
#[test]
fn tc_1792_105_edited_bindings_cannot_hide_a_bound_failure() {
    let (root, subject, evidence) = fixture();
    let output = root.path().join("statement.json");
    let provenance = write_provenance(
        &evidence,
        &["FR-1-AC-1", "FR-1-AC-2"],
        &["suite-pass", "suite-fail"],
        REVISION,
    );
    fs::write(
        evidence.join("bindings.json"),
        json!({"schemaVersion": 1, "bindings": [
            {"obligation": "FR-1-AC-1", "suite": "suite-pass", "symbols": ["pass"]},
            {"obligation": "FR-1-AC-2", "suite": "suite-pass", "symbols": ["pass"]}
        ]})
        .to_string(),
    )
    .expect("edited bindings");
    assert_eq!(
        invoke_with(&subject, &output, &evidence, &provenance)
            .status
            .code(),
        Some(0)
    );
    let (result, passed, _, failed) = lists(&output);
    assert_eq!(result, "FAILED");
    assert_eq!(passed, json!(["FR-1-AC-1"]));
    assert_eq!(failed, json!(["FR-1-AC-2"]));
}

/// The command reads the tests of the signed matrix, not those of the working
/// tree: a tag removed there afterwards changes no byte, and a signed matrix
/// without the test does.
#[trace("FR-185-AC-14", "FR-185-AC-15")]
#[test]
fn the_signed_matrix_and_not_the_working_tree_backs_a_test() {
    let (root, subject, evidence) = all_passing();
    let output = root.path().join("statement.json");
    let test = root.path().join("tests/a.rs");
    fs::create_dir(root.path().join("tests")).expect("tests");
    fs::write(&test, "#[trace(\"FR-1-AC-1\")]\n#[test]\nfn pass() {}\n").expect("test");
    let export = |provenance: &Path| {
        let result = invoke_with(&subject, &output, &evidence, provenance);
        assert_eq!(result.status.code(), Some(0));
        let bytes = fs::read(&output).expect("statement");
        fs::remove_file(&output).expect("remove");
        bytes
    };
    let named = write_provenance(&evidence, &["FR-1-AC-1"], &["suite-pass"], REVISION);
    let before = export(&named);
    fs::remove_file(&test).expect("the test is deleted");
    assert_eq!(export(&named), before);

    let bare = json!({
        "id": "FR-1-AC-1", "static_status": "untagged", "method": "Test",
        "binders": [], "test_case_binders": []
    });
    let unnamed = write_provenance_with_criteria(&evidence, &[bare], &["suite-pass"], REVISION);
    let statement: Value = serde_json::from_slice(&export(&unnamed)).expect("JSON");
    assert_eq!(
        statement.pointer("/predicate/warnedTests"),
        Some(&json!(["FR-1-AC-1"]))
    );
}

/// A test that carries a test case id of the criterion's row passes when the
/// signed matrix names it, fails when a complete matrix does not, and is warned
/// when the matrix was signed before the member existed.
#[trace("FR-185-AC-14", "FR-185-AC-16")]
#[test]
fn a_signed_matrix_with_and_without_the_test_case_binders() {
    let (root, subject, evidence) = all_passing();
    let store = evidence.join("bindings.json");
    let mut bindings: Value =
        serde_json::from_slice(&fs::read(&store).expect("the store")).expect("JSON");
    for binding in bindings
        .get_mut("bindings")
        .and_then(Value::as_array_mut)
        .expect("bindings")
    {
        let symbols = binding
            .get("symbols")
            .and_then(Value::as_array)
            .expect("symbols")
            .clone();
        let origins = symbols
            .iter()
            .map(|symbol| (symbol.as_str().expect("a name").to_owned(), json!("tagged")))
            .collect::<serde_json::Map<_, _>>();
        let binding = binding.as_object_mut().expect("a binding");
        binding.insert("origins".to_owned(), Value::Object(origins));
    }
    fs::write(&store, bindings.to_string()).expect("the store");
    let named = json!([{
        "path": "tests/a.rs", "line": 1, "column": 1, "qualified_name": "pass",
        "kind": "test_function", "ignored": false
    }]);
    for (member, list) in [
        (Some(named), "passedTests"),
        (Some(json!([])), "failedTests"),
        (None, "warnedTests"),
    ] {
        let mut criterion = json!({
            "id": "FR-1-AC-1", "static_status": "untagged", "method": "Test", "binders": []
        });
        if let Some(member) = member {
            let fields = criterion.as_object_mut().expect("a criterion");
            fields.insert("test_case_binders".to_owned(), member);
        }
        let provenance =
            write_provenance_with_criteria(&evidence, &[criterion], &["suite-pass"], REVISION);
        let output = root.path().join("statement.json");
        let result = invoke_with(&subject, &output, &evidence, &provenance);
        assert_eq!(result.status.code(), Some(0), "{list}");
        let statement: Value =
            serde_json::from_slice(&fs::read(&output).expect("statement")).expect("JSON");
        for each in ["passedTests", "failedTests", "warnedTests"] {
            let expected = if each == list {
                json!(["FR-1-AC-1"])
            } else {
                json!([])
            };
            let stated = statement.pointer(&format!("/predicate/{each}"));
            assert_eq!(stated, Some(&expected), "{list}: {each}");
        }
        fs::remove_file(&output).expect("remove");
    }
}

/// The provenance does not name the suite of the sessions, and no binding does.
#[trace("FR-185-AC-17")]
#[test]
fn tc_1555_151_a_monitoring_session_keeps_an_obligation_out_of_the_passed_tests() {
    use quoin_evidence::SuiteId;
    use quoin_evidence::paths::{ANALYSIS_REPORTS_DIR, record_path};

    for (name, passed, warned, failed) in [
        ("pass", json!(["FR-1-AC-1"]), json!([]), json!([])),
        ("incomplete", json!([]), json!(["FR-1-AC-1"]), json!([])),
        (
            "nothing-observed",
            json!([]),
            json!(["FR-1-AC-1"]),
            json!([]),
        ),
        ("violation", json!([]), json!([]), json!(["FR-1-AC-1"])),
        ("damaged", json!([]), json!([]), json!(["FR-1-AC-1"])),
        ("version 1", json!([]), json!(["FR-1-AC-1"]), json!([])),
    ] {
        let (root, subject, evidence) = all_passing();
        let output = root.path().join("statement.json");
        let shipped = match name {
            "damaged" | "version 1" => "pass",
            name => name,
        };
        let mut result = session_result(shipped, (1, 2), "FR-1-AC-1");
        if name == "version 1" {
            result = first_version(result);
        }
        store_session(&evidence, "WARD", &result, 2, "FR-1-AC-1");
        if name == "damaged" {
            let suite = SuiteId::new("WARD");
            let file = record_path(ANALYSIS_REPORTS_DIR, &suite, &session_time(2));
            fs::remove_file(evidence.join(file)).expect("removed");
        }
        let provenance = write_provenance(&evidence, &["FR-1-AC-1"], &["suite-pass"], REVISION);
        let exported = invoke_with(&subject, &output, &evidence, &provenance);
        let stderr = String::from_utf8_lossy(&exported.stderr);
        assert_eq!(exported.status.code(), Some(0), "{name}: {stderr}");
        let (_, found_passed, found_warned, found_failed) = lists(&output);
        assert_eq!(
            (found_passed, found_warned, found_failed),
            (passed, warned, failed),
            "{name}"
        );
        let names_it = stderr.contains("WARD") && stderr.contains("2026-03-02T12:00:00.000Z");
        assert_eq!(names_it, name != "pass", "{name}: {stderr}");
    }
}

fn session_time(day: u8) -> String {
    format!("2026-03-{day:02}T12:00:00.000Z")
}

/// A shipped session result over these days of March.
fn session_result(name: &str, days: (u8, u8), criterion: &str) -> Value {
    use agent_ix_monitoring_contracts::RESULTS_VALID;

    let (_, text) = RESULTS_VALID
        .iter()
        .find(|(valid, _)| *valid == name)
        .expect("a shipped result");
    let at = |day: u8| format!("2026-03-{day:02}T00:00:00Z");
    let mut result: Value = serde_json::from_str(text).expect("JSON");
    let members = result.as_object_mut().expect("an object");
    let period = json!({ "start": at(days.0), "end": at(days.1) });
    members.insert("period".to_owned(), period);
    members.insert("covered_until".to_owned(), json!(at(days.1)));
    placed(result, criterion)
}

#[trace("FR-280-AC-73")]
#[test]
fn tc_2610_021_the_export_warns_of_a_lost_first_close() {
    let ward = lose_a_first_close();
    let root = ward.site.home.path();
    let (subject, output) = (subject_file(root), root.join("statement.json"));
    let evidence = ward.site.evidence();
    let provenance = write_provenance(&evidence, &[CRITERION], &[], REVISION);
    let exported = invoke_with(&subject, &output, &evidence, &provenance);
    let stderr = String::from_utf8_lossy(&exported.stderr);
    assert_eq!(exported.status.code(), Some(0), "{stderr}");
    assert!(stderr.contains(&lost_first_window()), "{stderr}");
    assert!(!stderr.contains("paused"), "{stderr}");
}

/// Record a session at noon of a day of March, and leave the bindings as they were.
fn store_session(evidence: &Path, suite: &str, result: &Value, day: u8, criterion: &str) {
    use quoin_evidence::monitoring::{Contracts, SessionKey, read_result};
    use quoin_evidence::store::write_session;
    use quoin_evidence::{DiskEvidence, SuiteId};

    let contracts = Contracts::load().expect("the schemas compile");
    let result = read_result(&contracts, result.to_string().as_bytes()).expect("a valid result");
    let key = SessionKey {
        suite: SuiteId::new(suite),
        timestamp: session_time(day),
        criterion: criterion.to_owned(),
    };
    let bindings = fs::read(evidence.join("bindings.json")).expect("bindings");
    let mut store = DiskEvidence::at_path(evidence);
    write_session(&mut store, &key, &result, None).expect("a session");
    fs::write(evidence.join("bindings.json"), bindings).expect("no session binds");
}

fn record_session(evidence: &Path, suite: &str, name: &str, days: (u8, u8), criterion: &str) {
    let result = session_result(name, days, criterion);
    store_session(evidence, suite, &result, days.1, criterion);
}

/// A pass whose windows have the numbers from `first` to `last`, with this number of
/// events that its rule had to check.
fn numbered_pass(days: (u8, u8), (first, last): (u64, u64), watched: u64) -> Value {
    let mut result = session_result("pass", days, "FR-1-AC-1");
    let events = last - first;
    let count = |number: u64| json!({ "expected": number, "seen": number });
    let subjects = watched.max(1);
    let members = [
        ("windows", json!(1)),
        ("events", count(events)),
        ("subjects", count(subjects)),
        (
            "lines",
            json!({ "count": events + 1, "digest": format!("sha256:{}", "3".repeat(64)) }),
        ),
        (
            "span",
            json!({
                "first_sequence": first, "last_sequence": last,
                "opened": result.pointer("/period/start"), "closed": result.pointer("/period/end"),
            }),
        ),
        ("watched", json!({ "count": watched, "unclassified": 0 })),
    ];
    let object = result.as_object_mut().expect("an object");
    for (name, value) in members {
        object.insert(name.to_owned(), value);
    }
    if watched > 0 {
        let start = result.pointer("/period/start").cloned().expect("a start");
        let watched = result.pointer_mut("/watched").expect("the member");
        let object = watched.as_object_mut().expect("an object");
        object.insert("first".to_owned(), start.clone());
        object.insert("last".to_owned(), start);
    }
    result
}

/// The export of a store with a passing test and these sessions, recorded on one day
/// after the other from 2 March: the lists of passed, warned and failed tests, and what
/// was said beside them.
fn exported_with(sessions: &[(&str, Value)]) -> ([Value; 3], String) {
    let (root, subject, evidence) = all_passing();
    for (day, (suite, result)) in (2..).zip(sessions) {
        store_session(&evidence, suite, result, day, "FR-1-AC-1");
    }
    let provenance = write_provenance(&evidence, &["FR-1-AC-1"], &["suite-pass"], REVISION);
    let output = root.path().join("statement.json");
    let exported = invoke_with(&subject, &output, &evidence, &provenance);
    let stderr = String::from_utf8_lossy(&exported.stderr).into_owned();
    assert_eq!(exported.status.code(), Some(0), "{stderr}");
    let (_, passed, warned, failed) = lists(&output);
    ([passed, warned, failed], stderr)
}

/// Events 10 to 499 are in no session. A session that follows the one behind the hole
/// makes the state good again, and brings nothing back.
#[trace("FR-185-AC-17")]
#[test]
fn tc_2610_050_a_loss_that_a_later_session_healed_stays_in_the_warned_tests() {
    let warned = [json!([]), json!(["FR-1-AC-1"]), json!([])];
    let mut sessions = vec![
        ("WARD", numbered_pass((1, 2), (1, 9), 1)),
        ("WARD", numbered_pass((2, 3), (500, 502), 1)),
    ];
    let hole = "events 10 to 499";
    let (lists, stderr) = exported_with(&sessions);
    assert_eq!(lists, warned, "{stderr}");
    assert!(stderr.contains(hole), "{stderr}");
    assert!(stderr.contains("does not follow another one"), "{stderr}");

    sessions.push(("WARD", numbered_pass((3, 4), (503, 505), 1)));
    let (lists, stderr) = exported_with(&sessions);
    assert_eq!(lists, warned, "{stderr}");
    assert!(stderr.contains(hole), "{stderr}");
    assert!(!stderr.contains("does not follow another one"), "{stderr}");
}

/// A pass whose rule had nothing to check is no support, whoever recorded it.
#[trace("FR-185-AC-17", "FR-280-AC-49")]
#[test]
fn tc_2613_050_a_pass_with_nothing_to_check_is_in_the_warned_tests() {
    let (lists, stderr) = exported_with(&[("WARD", numbered_pass((1, 2), (1, 9), 0))]);
    assert_eq!(lists, [json!([]), json!(["FR-1-AC-1"]), json!([])]);
    assert!(stderr.contains("nothing to check"), "{stderr}");
}

/// The statement has no member for the rule, and only a person can say whether two
/// rules ask the same.
#[trace("FR-185-AC-19")]
#[test]
fn tc_2567_050_the_export_names_the_rule_of_every_suite_that_a_pass_rests_on() {
    let ward = numbered_pass((1, 2), (1, 9), 1);
    let mut lab = ward.clone();
    let rule = lab.pointer_mut("/rule").expect("the member");
    let rule = rule.as_object_mut().expect("an object");
    rule.insert("clause".to_owned(), json!("Weaker"));
    rule.insert(
        "digest".to_owned(),
        json!(format!("sha256:{}", "7".repeat(64))),
    );
    let sessions = [("WARD", ward), ("LAB", lab)];
    let (lists, stderr) = exported_with(&sessions);
    assert_eq!(lists, [json!(["FR-1-AC-1"]), json!([]), json!([])]);
    // The diagnostics are one JSON array on one line.
    let diagnostics: Vec<Value> = serde_json::from_str(stderr.trim()).expect("diagnostics");
    let named: Vec<&str> = diagnostics
        .iter()
        .filter_map(|it| it["message"].as_str())
        .filter(|message| message.contains("rests on the monitoring sessions of"))
        .collect();
    assert_eq!(named.len(), 2, "{stderr}");
    for (suite, session) in sessions {
        let line = named.iter().find(|line| line.contains(suite));
        let line = line.expect("a line for each suite");
        for member in ["clause", "digest", "request_digest"] {
            let stated = session.pointer(&format!("/rule/{member}"));
            let stated = stated.and_then(Value::as_str).expect("a text");
            assert!(line.contains(stated), "{stated} is not in {line}");
        }
    }
}

/// The sessions of the suite are about another criterion, so a binding to it
/// takes the pass of the other suite away.
#[trace("FR-185-AC-17", "FR-280-AC-29")]
#[test]
fn tc_1555_152_a_binding_to_sessions_about_another_criterion_fails_the_obligation() {
    let criteria = [
        json!({"id": "FR-1-AC-1", "static_status": "tagged", "method": "Test"}),
        json!({"id": "FR-1-AC-2", "static_status": "tagged", "method": "Inspection"}),
    ];
    let bind = |suite: &str, symbols: &[&str]| {
        let obligation = "FR-1-AC-1";
        json!({"obligation": obligation, "suite": suite, "symbols": symbols})
    };
    let tested = bind("suite-pass", &["pass"]);
    // A session made it, and an ordinary run took the place of all sessions.
    let replaced = bind("suite-pass", &["fsl-monitor-session:ward:Rule", "pass"]);
    let ward = ["WARD", "2026-03-02T12:00:00.000Z", "FR-1-AC-2"];
    let lost = ["the suite suite-pass holds no monitoring session"];
    let every = [&ward[..], &lost[..]].concat();
    for (bindings, words) in [
        (vec![tested.clone()], &[][..]),
        (vec![tested, bind("WARD", &["pass"])], &ward[..]),
        (vec![replaced], &lost[..]),
    ] {
        let (root, subject, evidence) = all_passing();
        let graph = json!({"schemaVersion": 1, "bindings": bindings});
        fs::write(evidence.join("bindings.json"), graph.to_string()).expect("bindings");
        record_session(&evidence, "WARD", "pass", (1, 2), "FR-1-AC-2");
        let provenance =
            write_provenance_with_criteria(&evidence, &criteria, &["suite-pass"], REVISION);
        let output = root.path().join("statement.json");
        let exported = invoke_with(&subject, &output, &evidence, &provenance);
        let stderr = String::from_utf8_lossy(&exported.stderr);
        assert_eq!(exported.status.code(), Some(0), "{words:?}: {stderr}");
        let (.., found) = lists(&output);
        let failed = if words.is_empty() {
            json!([])
        } else {
            json!(["FR-1-AC-1"])
        };
        assert_eq!(found, failed, "{words:?}");
        // WARD has no signed run either; the words are those of the state.
        for part in &every {
            assert_eq!(
                stderr.contains(part),
                words.contains(part),
                "{part}: {stderr}"
            );
        }
    }
}

/// The run of a session, from the root of the store.
fn session_run_file(suite: &str, day: u8) -> String {
    let suite = quoin_evidence::SuiteId::new(suite);
    quoin_evidence::paths::record_path(quoin_evidence::paths::RUNS_DIR, &suite, &session_time(day))
}

/// Either could hide a violation, so the export refuses as the audit stops.
#[trace("FR-185-AC-18")]
#[test]
fn tc_1555_153_a_session_that_could_hide_a_violation_refuses_the_export() {
    for (case, criterion, words) in [
        ("a sound session", "FR-1-AC-1", None),
        // No Test obligation, and still an id that the matrix knows.
        ("a criterion with another method", "FR-1-AC-2", None),
        ("a retired criterion", "FR-1-AC-3", None),
        ("an unknown criterion", "FR-1-AC-7", Some("FR-1-AC-7")),
        (
            "a document without its run",
            "FR-1-AC-1",
            Some("quoin evidence record"),
        ),
    ] {
        let (root, subject, evidence) = all_passing();
        record_session(&evidence, "WARD", "violation", (1, 2), criterion);
        if case == "a document without its run" {
            fs::remove_file(evidence.join(session_run_file("WARD", 2))).expect("removed");
        }
        let criteria = [
            json!({"id": "FR-1-AC-1", "static_status": "tagged", "method": "Test"}),
            json!({"id": "FR-1-AC-2", "static_status": "tagged", "method": "Inspection"}),
            json!({"id": "FR-1-AC-3", "static_status": "retired", "method": "Test"}),
        ];
        let provenance =
            write_provenance_with_criteria(&evidence, &criteria, &["suite-pass"], REVISION);
        let output = root.path().join("statement.json");
        let exported = invoke_with(&subject, &output, &evidence, &provenance);
        let stderr = String::from_utf8_lossy(&exported.stderr);
        let Some(words) = words else {
            assert_eq!(exported.status.code(), Some(0), "{case}: {stderr}");
            continue;
        };
        assert_eq!(exported.status.code(), Some(3), "{case}: {stderr}");
        for part in ["evidence_store_invalid", "WARD", words] {
            assert!(stderr.contains(part), "{case}: {part} is not in {stderr}");
        }
        assert!(!output.exists(), "{case}");
    }
}

/// The export reads no signature, so it takes nobody's word that a violation is
/// closed.
#[trace("FR-185-AC-17")]
#[test]
fn tc_1555_154_a_closed_violation_stays_in_the_failed_tests() {
    let (root, subject, evidence) = all_passing();
    record_session(&evidence, "WARD", "violation", (1, 2), "FR-1-AC-1");
    record_session(&evidence, "WARD", "pass", (2, 3), "FR-1-AC-1");
    let listed = ["runs", "analysis-reports"]
        .map(|family| session_run_file("WARD", 2).replacen("runs", family, 1))
        .map(|file| format!("spec/evidence/{file}"));
    let question = json!({ "id": "Q1", "text": "?", "finding": "pass", "note": "late" });
    let attestation = json!({
        "protocol": "quoin.inspection-attestation/v1",
        "targets": [{
            "target": {
                "source": "s", "document": "d", "id": "FR-1-AC-1", "origin": "criterion",
            },
            "material": listed,
            "questions": [question],
        }],
        "procedure": "read",
        "recording_tool": { "name": "recorder", "version": "1.0" },
        "ci_not_applicable_reason": "requires-human-judgement",
    });
    write_inspection(&evidence, &attestation.to_string());
    let output = root.path().join("statement.json");
    let provenance = write_provenance(&evidence, &["FR-1-AC-1"], &["suite-pass"], REVISION);
    let exported = invoke_with(&subject, &output, &evidence, &provenance);
    let stderr = String::from_utf8_lossy(&exported.stderr);
    assert_eq!(exported.status.code(), Some(0), "{stderr}");
    let (_, passed, warned, failed) = lists(&output);
    assert_eq!(
        [passed, warned, failed],
        [json!([]), json!([]), json!(["FR-1-AC-1"])]
    );
    assert!(
        stderr.contains("recorded a violation that is open"),
        "{stderr}"
    );
}

fn write_inspection(evidence: &Path, text: &str) {
    fs::create_dir_all(evidence.join("inspections")).expect("a directory");
    fs::write(evidence.join("inspections/a.json"), text).expect("written");
}

/// Nobody can say what an inspection lists that cannot be read.
#[trace("FR-185-AC-18")]
#[test]
fn tc_1555_155_an_unreadable_inspection_refuses_the_export_of_a_store_with_sessions() {
    for has_session in [false, true] {
        let (root, subject, evidence) = all_passing();
        if has_session {
            record_session(&evidence, "WARD", "pass", (1, 2), "FR-1-AC-1");
        }
        write_inspection(&evidence, "{");
        let output = root.path().join("statement.json");
        let provenance = write_provenance(&evidence, &["FR-1-AC-1"], &["suite-pass"], REVISION);
        let exported = invoke_with(&subject, &output, &evidence, &provenance);
        let stderr = String::from_utf8_lossy(&exported.stderr);
        let expected = if has_session { 3 } else { 0 };
        assert_eq!(exported.status.code(), Some(expected), "{stderr}");
        assert_eq!(
            stderr.contains("inspections/a.json"),
            has_session,
            "{stderr}"
        );
        assert_eq!(output.exists(), !has_session);
    }
}
