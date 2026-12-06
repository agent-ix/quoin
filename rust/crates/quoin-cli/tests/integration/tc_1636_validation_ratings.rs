// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Supplier feature-rating status output and read-only behavior (PLAT-1636).

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    reason = "test assertions inspect fixed paths in validated JSON fixtures; a missing path is a failed test"
)]

use ix_trace_rs::trace;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

fn write(root: &Path, relative: &str, content: &str) {
    let path = root.join(relative);
    std::fs::create_dir_all(path.parent().expect("fixture has parent")).expect("parent created");
    std::fs::write(path, content).expect("fixture written");
}

fn snapshot(path: &Path, root: &Path, result: &mut BTreeMap<String, Vec<u8>>) {
    let entries = std::fs::read_dir(path).expect("tree readable");
    for entry in entries {
        let entry = entry.expect("entry readable");
        let child = entry.path();
        if child.is_dir() {
            snapshot(&child, root, result);
        } else {
            let relative = child
                .strip_prefix(root)
                .expect("file beneath tree")
                .to_string_lossy()
                .replace('\\', "/");
            result.insert(relative, std::fs::read(child).expect("file readable"));
        }
    }
}

fn invoke(root: &Path, json: bool) -> std::process::Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_quoin"));
    command
        .args(["validation", "ratings", "--repo"])
        .arg(root)
        .args(["--repo-id", "agent-ix/quoin"]);
    if json {
        command.arg("--json");
    }
    command.output().expect("quoin binary runs")
}

fn json_at<'a>(value: &'a Value, pointer: &str) -> &'a Value {
    value.pointer(pointer).unwrap_or(&Value::Null)
}

fn invoke_coverage(root: &Path) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_quoin"))
        .args(["validation", "ratings", "--coverage", "--json", "--repo"])
        .arg(root)
        .args(["--repo-id", "agent-ix/quoin"])
        .output()
        .expect("quoin binary runs")
}

#[trace("FR-235-AC-4")]
#[trace("FR-235-AC-11")]
#[test]
fn tc_235_ratings_coverage_reports_ratings_without_reading_selftest_assets() {
    let scratch = tempfile::tempdir().expect("temporary repository created");
    write(
        scratch.path(),
        "spec/functional/FR-001.md",
        "---\nid: FR-001\ntype: FR\n---\n| FR-001-AC-1 | One. | Test |\n",
    );
    write(
        scratch.path(),
        "spec/functional/FR-002.md",
        "---\nid: FR-002\ntype: FR\n---\n| FR-002-AC-1 | Two. | Test |\n",
    );
    write(
        scratch.path(),
        "spec/functional/FR-003.md",
        "---\nid: FR-003\ntype: FR\n---\n| FR-003-AC-1 | Three. | Test |\n",
    );
    write(
        scratch.path(),
        "spec/ratings/RR-1.md",
        "---\nid: RR-1\ntype: FeatureRiskRating\nscope: supplier\nrating: high_process_risk\nstatus: proposed\nrelationships:\n  - target: ix://agent-ix/quoin/FR-001\n    type: rates_feature\n---\n",
    );
    write(
        scratch.path(),
        "spec/ratings/RR-2.md",
        "---\nid: RR-2\ntype: FeatureRiskRating\nscope: supplier\nrating: not_high_process_risk\nstatus: proposed\nrelationships:\n  - target: ix://agent-ix/quoin/FR-002\n    type: rates_feature\n---\n",
    );
    let output = invoke_coverage(scratch.path());
    assert_eq!(output.status.code(), Some(0));
    let report: Value = serde_json::from_slice(&output.stdout).expect("coverage JSON parses");
    let features = report
        .get("features")
        .and_then(Value::as_array)
        .expect("features listed");
    let row = |id| {
        features
            .iter()
            .find(|item| item.get("feature_id").and_then(Value::as_str) == Some(id))
            .expect("feature listed")
    };
    assert_eq!(json_at(row("FR-001"), "/status"), "rated");
    assert_eq!(
        *json_at(row("FR-001"), "/rating_ids"),
        serde_json::json!(["RR-1"])
    );
    assert_eq!(
        json_at(row("FR-001"), "/rating_values/0/value"),
        "high_process_risk"
    );
    assert_eq!(json_at(row("FR-002"), "/status"), "rated", "{report}");
    assert_eq!(json_at(row("FR-003"), "/status"), "unrated");
    assert!(json_at(row("FR-001"), "/selftest_coverage").is_null());
    assert!(json_at(row("FR-001"), "/traced_criteria").is_null());
    assert!(json_at(&report, "/not_in_selftest").is_null());
    assert!(json_at(&report, "/invalid_markers").is_null());

    write(
        scratch.path(),
        "selftest/unlisted/run.sh",
        "#!/bin/sh\n# Trace: FR-999-AC-1\n# Trace: malformed\nexit 0\n",
    );
    let with_selftest_assets = invoke_coverage(scratch.path());
    assert_eq!(with_selftest_assets.status.code(), Some(0));
    assert_eq!(with_selftest_assets.stdout, output.stdout);
}

/// Provenance: SWM-393
#[trace("FR-235-AC-11")]
#[trace("FR-235-AC-15")]
#[test]
fn tc_235_ratings_coverage_reports_unreadable_spec_and_returns_partial() {
    let scratch = tempfile::tempdir().expect("temporary repository created");
    write(
        scratch.path(),
        "spec/functional/FR-001-broken.md",
        "---\nid: [invalid\ntype: FR\n---\nBroken frontmatter\n",
    );

    let output = invoke_coverage(scratch.path());
    assert_eq!(output.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&output.stdout).expect("coverage JSON parses");
    assert_eq!(
        json_at(&report, "/unreadable")
            .as_array()
            .expect("diagnostics listed")
            .len(),
        1
    );
    assert_eq!(
        json_at(&report, "/unreadable/0/path"),
        "spec/functional/FR-001-broken.md"
    );
    assert!(json_at(&report, "/unreadable/0/reason").as_str().is_some());
    assert_eq!(*json_at(&report, "/features"), serde_json::json!([]));

    let mut command = Command::new(env!("CARGO_BIN_EXE_quoin"));
    let human_output = command
        .args(["validation", "ratings", "--coverage", "--repo"])
        .arg(scratch.path())
        .args(["--repo-id", "agent-ix/quoin"])
        .output()
        .expect("quoin binary runs");
    assert_eq!(human_output.status.code(), Some(1));
    let stdout = String::from_utf8(human_output.stdout).expect("human output is UTF-8");
    assert!(stdout.contains("unreadable: spec/functional/FR-001-broken.md: "));
}

#[trace("PLAT-1636-AC-6")]
#[trace("PLAT-1636-AC-7")]
#[test]
fn tc_1636_ratings_reports_each_status_and_is_read_only() {
    let scratch = tempfile::tempdir().expect("temporary repository created");
    assert!(!scratch.path().join(".git").exists());
    write(
        scratch.path(),
        "spec/functional/FR-001-a.md",
        "---\nid: FR-001\ntype: FR\n---\nA\n",
    );
    write(
        scratch.path(),
        "spec/functional/FR-002-b.md",
        "---\nid: FR-002\ntype: FR\n---\nB\n",
    );
    write(
        scratch.path(),
        "spec/functional/FR-003-c.md",
        "---\nid: FR-003\ntype: FR\n---\nC\n",
    );
    write(
        scratch.path(),
        "spec/ratings/RR-1.md",
        "---\nid: RR-1\ntype: FeatureRiskRating\nscope: supplier\nrelationships:\n  - target: ix://agent-ix/quoin/FR-002\n    type: rates_feature\n---\n",
    );
    write(
        scratch.path(),
        "spec/ratings/RR-2.md",
        "---\nid: RR-2\ntype: FeatureRiskRating\nscope: supplier\nrelationships:\n  - target: ix://agent-ix/quoin/FR-002\n    type: rates_feature\n---\n",
    );
    write(
        scratch.path(),
        "spec/ratings/RR-adopter.md",
        "---\nid: RR-A\ntype: FeatureRiskRating\nscope: adopter\nrelationships:\n  - target: ix://agent-ix/quoin/FR-001\n    type: rates_feature\n---\n",
    );
    write(
        scratch.path(),
        "spec/ratings/RR-3.md",
        "---\nid: RR-3\ntype: FeatureRiskRating\nscope: supplier\nrelationships:\n  - target: ix://agent-ix/quoin/FR-003\n    type: rates_feature\n---\n",
    );
    write(
        scratch.path(),
        "spec/ratings/RR-external.md",
        "---\nid: RR-external\ntype: FeatureRiskRating\nscope: supplier\nrelationships:\n  - target: ix://agent-ix/other-repo/FR-001\n    type: rates_feature\n---\n",
    );
    let mut before = BTreeMap::new();
    snapshot(scratch.path(), scratch.path(), &mut before);

    let output = invoke(scratch.path(), true);
    assert_eq!(output.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&output.stdout).expect("JSON report parses");
    assert_eq!(report.as_object().expect("report is an object").len(), 2);
    let features = report
        .get("features")
        .and_then(Value::as_array)
        .expect("features listed");
    assert_eq!(
        features
            .iter()
            .map(|item| item
                .get("feature_id")
                .and_then(Value::as_str)
                .expect("feature ID is string"))
            .collect::<Vec<_>>(),
        ["FR-001", "FR-002", "FR-003"]
    );
    let state = |feature: &str| {
        features
            .iter()
            .find(|item| item.get("feature_id").and_then(Value::as_str) == Some(feature))
            .expect("feature state exists")
    };
    assert_eq!(json_at(state("FR-001"), "/status"), "unrated");
    assert_eq!(
        *json_at(state("FR-001"), "/rating_ids"),
        serde_json::json!([])
    );
    assert_eq!(json_at(state("FR-002"), "/status"), "rated_more_than_once");
    assert_eq!(
        *json_at(state("FR-002"), "/rating_ids"),
        serde_json::json!(["RR-1", "RR-2"])
    );
    assert_eq!(json_at(state("FR-003"), "/status"), "rated");
    assert_eq!(
        *json_at(state("FR-003"), "/rating_ids"),
        serde_json::json!(["RR-3"])
    );

    let mut after = BTreeMap::new();
    snapshot(scratch.path(), scratch.path(), &mut after);
    assert_eq!(
        before, after,
        "validation ratings does not modify the repository tree"
    );
}

/// Provenance: SWM-393
#[trace("PLAT-1636-AC-6")]
#[trace("PLAT-1636-AC-7")]
#[trace("FR-235-AC-15")]
#[test]
fn tc_1636_unreadable_input_is_reported_in_json_and_human_output() {
    let scratch = tempfile::tempdir().expect("temporary repository created");
    assert!(!scratch.path().join(".git").exists());
    write(
        scratch.path(),
        "spec/functional/FR-001-a.md",
        "---\nid: FR-001\ntype: FR\n---\nA\n",
    );
    write(
        scratch.path(),
        "spec/functional/FR-002-broken.md",
        "---\nid: [invalid\ntype: FR\n---\nBroken frontmatter\n",
    );

    let json_output = invoke(scratch.path(), true);
    assert_eq!(json_output.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&json_output.stdout).expect("JSON report parses");
    assert_eq!(json_at(&report, "/features/0/feature_id"), "FR-001");
    assert_eq!(json_at(&report, "/features/0/status"), "unrated");
    assert_eq!(
        json_at(&report, "/unreadable")
            .as_array()
            .expect("diagnostics listed")
            .len(),
        1
    );
    assert_eq!(
        json_at(&report, "/unreadable/0/path"),
        "spec/functional/FR-002-broken.md"
    );
    assert!(json_at(&report, "/unreadable/0/reason").as_str().is_some());

    let human_output = invoke(scratch.path(), false);
    assert_eq!(human_output.status.code(), Some(1));
    let stdout = String::from_utf8(human_output.stdout).expect("human output is UTF-8");
    assert!(stdout.contains("FR-001: unrated (rating IDs: none)"));
    assert!(stdout.contains("unreadable: spec/functional/FR-002-broken.md: "));
}

/// Provenance: SWM-373
#[trace("FR-235-AC-14")]
#[test]
fn tc_235_wrong_kind_supplier_target_emits_diagnostic_and_is_not_a_feature_rating() {
    let scratch = tempfile::tempdir().expect("temporary repository created");
    write(
        scratch.path(),
        "spec/functional/FR-001.md",
        "---\nid: FR-001\ntype: FR\n---\nRequirement.\n",
    );
    write(
        scratch.path(),
        "spec/intended-use/IU-001.md",
        "---\nid: IU-001\ntype: IntendedUse\n---\nIntended use.\n",
    );
    write(
        scratch.path(),
        "spec/ratings/RR-1.md",
        "---\nid: RR-1\ntype: FeatureRiskRating\nscope: supplier\nrelationships:\n  - target: ix://agent-ix/quoin/IU-001\n    type: rates_feature\n---\n",
    );

    let output = invoke(scratch.path(), true);
    assert_eq!(output.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&output.stdout).expect("ratings JSON parses");
    assert_eq!(
        report.get("features"),
        Some(&serde_json::json!([{
            "feature_id": "FR-001",
            "status": "unrated",
            "rating_ids": []
        }]))
    );
    let diagnostics: Value =
        serde_json::from_slice(&output.stderr).expect("diagnostics JSON parses");
    for (pointer, expected) in [
        ("/0/code", "target-kind-mismatch"),
        ("/0/context/path", "spec/ratings/RR-1.md"),
        ("/0/context/target", "ix://agent-ix/quoin/IU-001"),
        ("/0/context/actual_kind", "IntendedUse"),
    ] {
        assert_eq!(
            diagnostics.pointer(pointer).and_then(Value::as_str),
            Some(expected),
            "{pointer}: {diagnostics}"
        );
    }
}

/// Provenance: SWM-393
#[trace("FR-235-AC-15")]
#[test]
fn tc_235_unreadable_rating_path_includes_repository_spec_prefix() {
    let scratch = tempfile::tempdir().expect("temporary repository created");
    write(
        scratch.path(),
        "spec/functional/FR-001-broken.md",
        "---\nid: [invalid\ntype: FR\n---\nBroken frontmatter\n",
    );

    let json_output = invoke(scratch.path(), true);
    assert_eq!(json_output.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&json_output.stdout).expect("ratings JSON parses");
    assert_eq!(
        report.pointer("/unreadable/0/path").and_then(Value::as_str),
        Some("spec/functional/FR-001-broken.md")
    );

    let human_output = invoke(scratch.path(), false);
    assert_eq!(human_output.status.code(), Some(1));
    let stdout = String::from_utf8(human_output.stdout).expect("human output is UTF-8");
    assert!(stdout.contains("unreadable: spec/functional/FR-001-broken.md: "));
}
