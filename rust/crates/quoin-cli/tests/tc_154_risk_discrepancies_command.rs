// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

//! The `quoin risk discrepancies` command surface (FR-154, FR-155).
//!
//! The record types come from `spec-objects-safety`, read in place from
//! `SPEC_OBJECTS_SAFETY_DIR` or the checkout next to this repository.

mod installed_binary;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
#[cfg(feature = "nfr-100-performance-test")]
use std::time::{Duration, Instant};

use ix_trace_rs::trace;

fn module_root() -> PathBuf {
    let checkout = std::env::var_os("SPEC_OBJECTS_SAFETY_DIR").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../spec-objects-safety"),
        PathBuf::from,
    );
    let root = checkout.join("spec_objects_safety");
    assert!(
        root.join("manifest.yaml").is_file(),
        "the spec-objects-safety module is not at {}. These tests read its record types in \
         place and keep no copy: check out agent-ix/spec-objects-safety next to this \
         repository, or set SPEC_OBJECTS_SAFETY_DIR to its checkout",
        root.display()
    );
    root
}

fn discrepancies(scope: &Path, extra: &[&str]) -> Output {
    let executable =
        std::env::var_os("QUOIN_BIN").unwrap_or_else(|| installed_binary::quoin_binary().into());
    Command::new(executable)
        .args(["risk", "discrepancies"])
        .arg(scope)
        .arg("--module")
        .arg(module_root())
        .args(extra)
        .output()
        .unwrap()
}

fn put(dir: &Path, id: &str, kind: &str, front: &str, body: &str) {
    std::fs::create_dir_all(dir.join("spec")).unwrap();
    let text = format!(
        "---\nid: {id}\ntitle: \"{id}\"\ntype: {kind}\nobject: {kind}\n{front}---\n# [{id}] {id}\n\n{body}\
         \n## Properties\n\n| Field | Type | Multiplicity | Constraints |\n|---|---|---|---|\n| record_id | UUID | 1..1 | identity |\n"
    );
    std::fs::write(dir.join("spec").join(format!("{id}.md")), text).unwrap();
}

/// One `accepted` residual risk in the High region, which is outside the
/// acceptable region, with no benefit-risk record.
fn with_a_finding(dir: &Path) {
    put(
        dir,
        "POL-1",
        "acceptability_policy",
        "",
        "## Severity levels\n\n| Severity level |\n| --- |\n| Serious |\n\n\
         ## Probability levels\n\n| Probability level |\n| --- |\n| Likely |\n\n\
         ## Regions\n\n| Region | Outside acceptable |\n| --- | --- |\n| High | true |\n\n\
         ## Cells\n\n| Severity | Probability | Region |\n| --- | --- | --- |\n| Serious | Likely | High |\n",
    );
    put(
        dir,
        "EST-1",
        "risk_estimate",
        "phase: post_control\n",
        "## Judgement\n\n| Severity | Probability | Rationale |\n| --- | --- | --- |\n| Serious | Likely | why |\n\n\
         ## Provenance\n\n| Asserted by | Asserted at |\n| --- | --- |\n| Pat | 2026-01-01 |\n",
    );
    put(
        dir,
        "RR-1",
        "residual_risk",
        "relationships:\n  - target: EST-1\n    type: estimate\n  - target: POL-1\n    type: references\n",
        "## Determination\n\n| Decision | Rationale | Decided by |\n| --- | --- | --- |\n| accepted | r | Pat |\n",
    );
}

/// One accepted risk per file, all outside the policy's acceptable region.
#[cfg(feature = "nfr-100-performance-test")]
fn with_5000_residual_risks(dir: &Path) {
    put(
        dir,
        "POL-1",
        "acceptability_policy",
        "",
        "## Severity levels\n\n| Severity level |\n| --- |\n| Serious |\n\n\
         ## Probability levels\n\n| Probability level |\n| --- |\n| Likely |\n\n\
         ## Regions\n\n| Region | Outside acceptable |\n| --- | --- |\n| High | true |\n\n\
         ## Cells\n\n| Severity | Probability | Region |\n| --- | --- | --- |\n| Serious | Likely | High |\n",
    );
    put(
        dir,
        "EST-1",
        "risk_estimate",
        "phase: post_control\n",
        "## Judgement\n\n| Severity | Probability | Rationale |\n| --- | --- | --- |\n| Serious | Likely | why |\n\n\
         ## Provenance\n\n| Asserted by | Asserted at |\n| --- | --- |\n| Pat | 2026-01-01 |\n",
    );
    for index in 0..5_000 {
        put(
            dir,
            &format!("RR-{index:05}"),
            "residual_risk",
            "relationships:\n  - target: EST-1\n    type: estimate\n  - target: POL-1\n    type: references\n",
            "## Determination\n\n| Decision | Rationale | Decided by |\n| --- | --- | --- |\n| accepted | r | Pat |\n",
        );
    }
}

fn tree(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut files = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(path) = pending.pop() {
        for entry in std::fs::read_dir(&path).unwrap().flatten() {
            if entry.file_type().unwrap().is_dir() {
                pending.push(entry.path());
            } else {
                files.push((entry.path(), std::fs::read(entry.path()).unwrap()));
            }
        }
    }
    files.sort();
    files
}

#[trace("FR-154-AC-1", "FR-154-AC-2", "FR-154-AC-5", "FR-155-AC-12")]
#[test]
fn strict_exits_1_only_with_findings_and_changes_neither_the_report_nor_a_file() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("spec")).unwrap();
    with_a_finding(dir.path());
    let before = tree(dir.path());

    let plain = discrepancies(dir.path(), &["--format", "json"]);
    assert_eq!(plain.status.code(), Some(0));
    let report: serde_json::Value = serde_json::from_slice(&plain.stdout).unwrap();
    assert_eq!(
        report["findings"][0]["finding"],
        "accepted-outside-acceptable-region"
    );

    let strict = discrepancies(dir.path(), &["--format", "json", "--strict"]);
    assert_eq!(strict.status.code(), Some(1));
    assert_eq!(strict.stdout, plain.stdout);

    let markdown = discrepancies(dir.path(), &[]);
    let markdown_strict = discrepancies(dir.path(), &["--strict"]);
    assert_eq!(markdown.stdout, markdown_strict.stdout);
    assert!(
        String::from_utf8_lossy(&markdown.stdout).contains("the policy marks this cell as High")
    );

    assert_eq!(tree(dir.path()), before);
}

#[trace("FR-154-AC-4", "FR-154-AC-5")]
#[test]
fn an_empty_scope_exits_zero_even_when_strict() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("spec")).unwrap();
    let out = discrepancies(dir.path(), &["--strict", "--format", "json"]);
    assert_eq!(out.status.code(), Some(0));
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["findings"], serde_json::json!([]));
}

#[trace("FR-154-AC-9")]
#[test]
fn a_missing_scope_and_a_malformed_record_exit_2_with_and_without_strict() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("spec")).unwrap();
    for extra in [&[][..], &["--strict"][..]] {
        let out = discrepancies(&dir.path().join("absent"), extra);
        assert_eq!(out.status.code(), Some(2));
        assert!(String::from_utf8_lossy(&out.stderr).contains("absent"));
    }
    put(
        dir.path(),
        "RR-1",
        "residual_risk",
        "",
        "## Determination\n\n| Decision | Rationale | Decided by |\n| --- | --- | --- |\n| maybe | r | |\n",
    );
    for extra in [&[][..], &["--strict"][..]] {
        let out = discrepancies(dir.path(), extra);
        assert_eq!(out.status.code(), Some(2));
        assert_eq!(out.stdout, [] as [u8; 0]);
        assert!(String::from_utf8_lossy(&out.stderr).contains("RR-1"));
    }
    std::fs::remove_file(dir.path().join("spec").join("RR-1.md")).unwrap();
    std::fs::write(
        dir.path().join("spec").join("RR-2.md"),
        [0xff, 0xfe, 0x00, 0x41],
    )
    .unwrap();
    for extra in [&[][..], &["--strict"][..]] {
        let out = discrepancies(dir.path(), extra);
        assert_eq!(out.status.code(), Some(2));
        assert_eq!(out.stdout, [] as [u8; 0]);
        assert!(String::from_utf8_lossy(&out.stderr).contains("RR-2.md"));
    }
}

#[cfg(feature = "nfr-100-performance-test")]
#[test]
fn one_discrepancy_run_over_5000_residual_risks_finishes_within_10_seconds() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("spec")).unwrap();
    with_5000_residual_risks(dir.path());

    let started = Instant::now();
    let out = discrepancies(dir.path(), &["--no-project-config", "--format", "json"]);
    let elapsed = started.elapsed();
    eprintln!("one 5,000-record discrepancy run took {elapsed:?}");

    assert_eq!(out.status.code(), Some(0));
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let findings = report["findings"].as_array().unwrap();
    assert_eq!(
        findings.len(),
        5_000,
        "the measured report includes every record"
    );
    assert_eq!(
        findings.first().unwrap()["refs"]["residual_risk"],
        "RR-00000"
    );
    assert_eq!(
        findings.last().unwrap()["refs"]["residual_risk"],
        "RR-04999"
    );
    assert!(
        elapsed <= Duration::from_secs(10),
        "one run over 5,000 residual-risk records took {elapsed:?}, above 10 seconds"
    );
}

/// A module the test writes that declares only the record types the report
/// reads. It needs no module checkout, so the self-test runner can create it
/// (FR-235).
fn written_module(dir: &Path) -> PathBuf {
    let module = dir.join("module");
    std::fs::create_dir_all(&module).unwrap();
    std::fs::write(
        module.join("manifest.yaml"),
        "manifest_version: 1.0.0\nname: written-risk\nversion: 0.0.0\narchetypes: []\nobject_types:\n\
         - name: acceptability_policy\n- name: risk_estimate\n- name: residual_risk\n- name: benefit_risk\n",
    )
    .unwrap();
    module
}

#[trace("FR-154-AC-1", "FR-154-AC-2")]
#[test]
fn a_test_written_module_reports_an_accepted_risk_outside_the_acceptable_region() {
    let work = tempfile::tempdir().unwrap();
    let records = work.path().join("records");
    std::fs::create_dir(&records).unwrap();
    with_a_finding(&records);

    let out = Command::new(installed_binary::quoin_binary())
        .args(["risk", "discrepancies"])
        .arg(&records)
        .arg("--module")
        .arg(written_module(work.path()))
        .args(["--format", "json", "--strict"])
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(1),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(
        report,
        serde_json::json!({
            "attribution": "Regions come from the project's policy. Decisions come from the named person who made them.",
            "findings": [{
                "finding": "accepted-outside-acceptable-region",
                "refs": {
                    "residual_risk": "RR-1",
                    "estimate": "EST-1",
                    "decision": "accepted",
                    "region": "High",
                    "policy": "POL-1",
                    "benefit_risk": [],
                    "region_missing": null
                }
            }]
        })
    );
}
