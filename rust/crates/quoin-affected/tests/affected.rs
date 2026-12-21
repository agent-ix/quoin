// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Affected releases over a real git history with release snapshots (FR-261).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

use ix_trace_rs::trace;
use quoin_affected::{
    AffectedError, Query, Request, SCHEMA, State, answer, query_from_osv, render_markdown,
    verifications_from,
};

fn git(repo: &Path, arguments: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args([
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "tag.gpgsign=false",
            "-c",
            "init.defaultBranch=main",
        ])
        .args(arguments)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .expect("git runs");
    assert!(
        output.status.success(),
        "git {arguments:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

fn write(repo: &Path, path: &str, text: &str) {
    let file = repo.join(path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, text).unwrap();
}

fn snapshot(rows: &[(&str, &str)]) -> String {
    let rows = rows
        .iter()
        .map(|(purl, version)| {
            serde_json::json!({
                "purl": purl,
                "version": version,
                "group": "other",
                "support_status": {"value": "unknown", "origin": "none"},
                "end_of_support": {"value": "unknown", "origin": "none"}
            })
        })
        .collect::<Vec<_>>();
    serde_json::json!({
        "protocol": "quoin.release-snapshot/v1",
        "tool_identity": {"name": "quoin", "version": "0.0.0"},
        "clean_tree_precondition": "not_verified",
        "as_of": "2026-11-01T00:00:00Z",
        "baseline_commit": "baseline",
        "previous_release": null,
        "coverage": [],
        "evidence_freshness": {"bound": 0, "stale": 0, "suspect": 0, "undischarged": 0, "no run evidence": 0},
        "open_findings": [],
        "soup": {"rows": rows, "not_assessed": []},
        "vulnerabilities": [],
        "anomalies": [],
        "change_records": []
    })
    .to_string()
}

/// Four releases: v0.9.0 with no snapshot, v1.0.0 shipping widget 1.2.0,
/// v1.1.0 shipping widget 1.4.3, v1.2.0 without widget. A later commit
/// changes the work tree so that only git history can give the right answer.
fn history() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    git(repo, &["init", "-q"]);
    write(repo, "src/main.rs", "fn main() {}\n");
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "start"]);
    git(repo, &["tag", "v0.9.0"]);
    for (tag, rows) in [
        (
            "v1.0.0",
            vec![
                ("pkg:cargo/widget@1.2.0", "1.2.0"),
                ("pkg:cargo/other@3.0.0", "3.0.0"),
            ],
        ),
        ("v1.1.0", vec![("pkg:cargo/widget@1.4.3", "1.4.3")]),
        ("v1.2.0", vec![("pkg:cargo/other@3.1.0", "3.1.0")]),
    ] {
        write(
            repo,
            &format!("release/{tag}.md"),
            &format!("# Release {tag}\n"),
        );
        write(repo, &format!("release/{tag}.json"), &snapshot(&rows));
        git(repo, &["add", "-A"]);
        git(repo, &["commit", "-q", "-m", tag]);
        git(repo, &["tag", "-a", "-m", tag, tag]);
    }
    write(repo, "release/v1.0.0.json", "{}");
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "later"]);
    dir
}

fn query() -> Query {
    query_from_osv(
        r#"{"id":"EXAMPLE-2026-0001","aliases":["CVE-2026-0001"],
           "affected":[{"package":{"purl":"pkg:cargo/widget"},
             "ranges":[{"type":"SEMVER","events":[{"introduced":"1.0.0"},{"fixed":"1.4.3"}]}]}]}"#,
    )
    .unwrap()
}

fn run(repo: &Path, verifications: &str) -> quoin_affected::Answer {
    let verifications = verifications_from(verifications)
        .unwrap()
        .into_iter()
        .map(|v| (v.tag.clone(), v))
        .collect::<BTreeMap<_, _>>();
    answer(&Request {
        repo,
        tag_pattern: "v*",
        query: query(),
        verifications,
        as_of: "2026-12-21T00:00:00Z",
        repository: Some("example/product"),
    })
    .unwrap()
}

const VERIFY: &str = r#"[
  {"status":"released","tag":"v1.0.0","approver":"Ada Example","signed_at":"2026-11-02T00:00:00Z",
   "release":{"id":"REL-1","name":"1.0.0","snapshot_path":"release/v1.0.0.json"}},
  {"status":"not_released","tag":"v1.2.0","reasons":["tag_unsigned"]}
]"#;

#[test]
#[trace("FR-261-AC-1", "FR-261-AC-3")]
fn each_release_is_answered_from_the_snapshot_in_its_own_commit() {
    let dir = history();
    let result = run(dir.path(), VERIFY);
    assert_eq!(result.schema, SCHEMA);
    let state = |tag: &str| {
        result
            .releases
            .iter()
            .find(|release| release.tag == tag)
            .unwrap()
            .clone()
    };
    let v100 = state("v1.0.0");
    assert_eq!(v100.state, State::Affected);
    assert_eq!(v100.components[0].version, "1.2.0");
    assert_eq!(v100.snapshot_path.as_deref(), Some("release/v1.0.0.json"));
    assert_eq!(state("v1.1.0").state, State::NotAffected);
    assert_eq!(
        state("v1.1.0").snapshot_path.as_deref(),
        Some("release/v1.1.0.json")
    );
    assert_eq!(state("v1.2.0").state, State::NotPresent);
    let v090 = state("v0.9.0");
    assert_eq!(v090.state, State::Unknown);
    assert!(v090.detail.unwrap().contains("no release snapshot"));
}

#[test]
#[trace("FR-261-AC-4")]
fn signed_release_results_are_carried_and_counted() {
    let dir = history();
    let result = run(dir.path(), VERIFY);
    let v100 = result.releases.iter().find(|r| r.tag == "v1.0.0").unwrap();
    assert_eq!(v100.verification, "released");
    assert_eq!(v100.approver.as_deref(), Some("Ada Example"));
    let v110 = result.releases.iter().find(|r| r.tag == "v1.1.0").unwrap();
    assert_eq!(v110.verification, "not_checked");
    let v120 = result.releases.iter().find(|r| r.tag == "v1.2.0").unwrap();
    assert_eq!(v120.verification, "not_released");
    assert_eq!(result.summary.affected, 1);
    assert_eq!(result.summary.affected_verified, 1);
    assert_eq!(result.summary.unknown, 1);
}

#[test]
#[trace("FR-261-AC-5")]
fn the_answer_is_deterministic() {
    let dir = history();
    let first = run(dir.path(), VERIFY);
    let second = run(dir.path(), VERIFY);
    assert_eq!(
        serde_json::to_string(&first).unwrap(),
        serde_json::to_string(&second).unwrap()
    );
    let markdown = render_markdown(&first);
    assert!(markdown.contains(
        "| v1.0.0 | affected | pkg:cargo/widget@1.2.0 \\(affected\\) | released by Ada Example |"
    ));
    assert!(markdown.contains("1 affected (1 with a verified signed release)"));
}

#[test]
#[trace("FR-261-AC-6")]
fn an_empty_query_is_refused() {
    let dir = history();
    let error = answer(&Request {
        repo: dir.path(),
        tag_pattern: "v*",
        query: Query {
            advisory: None,
            aliases: Vec::new(),
            packages: Vec::new(),
        },
        verifications: BTreeMap::new(),
        as_of: "2026-12-21T00:00:00Z",
        repository: None,
    })
    .unwrap_err();
    assert_eq!(error, AffectedError::EmptyQuery);
}
