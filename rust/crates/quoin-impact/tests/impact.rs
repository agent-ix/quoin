// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `quoin impact` over a real git history (FR-260).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

use std::fmt::Write as _;
use std::path::Path;
use std::process::Command;

use ix_trace_rs::trace;
use quoin_impact::{
    EvidenceState, ImpactError, Reason, Report, Request, SCHEMA, compute, render_markdown,
};

const SET: &str = "example.invalid/std@1";
/// The store path of [`SET`]: each component is escaped (`.` is `~2E`) and
/// lowercased (FR-133).
const SET_DIR: &str = "spec/evidence/discharge/example~2einvalid/std/1";

fn git(repo: &Path, arguments: &[&str], date: &str) -> String {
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
            "init.defaultBranch=main",
        ])
        .args(arguments)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_COMMITTER_DATE", date)
        .env("GIT_AUTHOR_DATE", date)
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

fn record(id: &str, kind: &str, cites: &[&str], clauses: &[&str], body: &str) -> String {
    let mut text = format!("---\nid: {id}\ntype: {kind}\ntitle: \"{id} title\"\n");
    if !cites.is_empty() {
        text.push_str("relationships:\n");
        for target in cites {
            let _ = write!(
                text,
                "  - target: \"ix://example.invalid/corpus/{target}\"\n    type: \"implements\"\n"
            );
        }
    }
    let _ = write!(text, "---\n\n# {id}\n\n{body}\n");
    if !clauses.is_empty() {
        text.push_str("\n## Mappings\n\n| Set | Clause |\n|---|---|\n");
        for clause in clauses {
            let _ = writeln!(text, "| `{SET}` | `{clause}` |");
        }
    }
    text
}

fn fact(clause: &str, attested_at: &str) -> String {
    serde_json::json!({
        "schemaVersion": "discharge-fact-record-v1",
        "clauseSet": {"authority": "example.invalid", "id": "std", "version": "1"},
        "fact": {
            "kind": "direct",
            "clauseId": clause,
            "evidenceRefs": [format!("evidence://runs/SUITE-1/{}", clause.to_ascii_lowercase())],
            "attestation": {
                "attestedBy": "reviewer-1",
                "authority": "quality-lead",
                "attestedAt": attested_at,
                "expiresAt": "2027-12-01T00:00:00.000Z"
            }
        }
    })
    .to_string()
}

fn commit(repo: &Path, message: &str, date: &str) -> String {
    git(repo, &["add", "-A"], date);
    git(repo, &["commit", "-q", "-m", message], date);
    git(repo, &["rev-parse", "HEAD"], date)
}

/// Base: a policy cited by a control, a requirement traced from code and cited
/// by a second control, and an unrelated control. Head: the policy's body and
/// the traced code change. The store holds a fact attested before head for
/// C-1, one attested after head for C-3, and none for C-2.
fn history() -> (tempfile::TempDir, String, String) {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    let base_date = "2026-11-01T00:00:00Z";
    let head_date = "2026-12-01T12:00:00Z";
    git(repo, &["init", "-q"], base_date);
    write(
        repo,
        "spec/policy/POL-1.md",
        &record("POL-1", "GovernancePolicy", &[], &[], "Keep backups."),
    );
    write(
        repo,
        "spec/controls/CTL-1.md",
        &record("CTL-1", "control", &["POL-1"], &["C-1"], "Nightly backup."),
    );
    write(
        repo,
        "spec/functional/FR-001.md",
        &record("FR-001", "FR", &[], &["C-2"], "Store backups."),
    );
    write(
        repo,
        "spec/controls/CTL-2.md",
        &record("CTL-2", "control", &["FR-001"], &["C-3"], "Backup check."),
    );
    write(
        repo,
        "spec/controls/CTL-9.md",
        &record("CTL-9", "control", &[], &["C-9"], "Unrelated."),
    );
    write(
        repo,
        "src/backup.rs",
        "#[trace(\"FR-001-AC-1\")]\nfn backup() {}\n",
    );
    write(
        repo,
        &format!("{SET_DIR}/c-1.json"),
        &fact("C-1", "2026-11-15T00:00:00.000Z"),
    );
    write(
        repo,
        &format!("{SET_DIR}/c-3.json"),
        &fact("C-3", "2026-12-02T00:00:00.000Z"),
    );
    let base = commit(repo, "base", base_date);
    write(
        repo,
        "spec/policy/POL-1.md",
        &record(
            "POL-1",
            "GovernancePolicy",
            &[],
            &[],
            "Keep backups for 30 days.",
        ),
    );
    write(
        repo,
        "src/backup.rs",
        "#[trace(\"FR-001-AC-1\")]\nfn backup() { compress(); }\n",
    );
    let head = commit(repo, "head", head_date);
    (dir, base, head)
}

fn run(repo: &Path, base: &str, head: &str) -> Report {
    compute(&Request {
        repo,
        base,
        head,
        scope: "spec",
        repository: Some("example/repo"),
    })
    .unwrap()
}

#[test]
#[trace("FR-260-AC-1")]
fn a_policy_change_reaches_the_controls_that_cite_it_and_their_clauses() {
    let (dir, base, head) = history();
    let report = run(dir.path(), &base, &head);
    assert_eq!(report.schema, SCHEMA);
    assert_eq!(report.changed_at, "2026-12-01T12:00:00Z");
    let pol = report.records.iter().find(|r| r.id == "POL-1").unwrap();
    assert_eq!(pol.reason, Reason::Changed);
    let ctl = report.records.iter().find(|r| r.id == "CTL-1").unwrap();
    assert_eq!(ctl.reason, Reason::Cites);
    assert_eq!(ctl.via, vec!["POL-1".to_owned()]);
    let c1 = report.clauses.iter().find(|c| c.clause == "C-1").unwrap();
    assert_eq!(c1.set, SET);
    assert_eq!(c1.mapped_by, vec!["CTL-1".to_owned()]);
    assert!(!report.records.iter().any(|r| r.id == "CTL-9"));
    assert!(!report.clauses.iter().any(|c| c.clause == "C-9"));
}

#[test]
#[trace("FR-260-AC-2")]
fn a_code_change_reaches_the_record_its_trace_tag_names() {
    let (dir, base, head) = history();
    let report = run(dir.path(), &base, &head);
    let fr = report.records.iter().find(|r| r.id == "FR-001").unwrap();
    assert_eq!(fr.reason, Reason::NamedInChangedFile);
    assert_eq!(fr.via, vec!["src/backup.rs".to_owned()]);
    let ctl2 = report.records.iter().find(|r| r.id == "CTL-2").unwrap();
    assert_eq!(ctl2.reason, Reason::Cites);
    let clauses = report
        .clauses
        .iter()
        .map(|c| c.clause.as_str())
        .collect::<Vec<_>>();
    assert_eq!(clauses, ["C-1", "C-2", "C-3"]);
}

#[test]
#[trace("FR-260-AC-4")]
fn evidence_attested_before_the_change_is_stale_and_none_is_missing() {
    let (dir, base, head) = history();
    let report = run(dir.path(), &base, &head);
    let state = |clause: &str| {
        report
            .clauses
            .iter()
            .find(|c| c.clause == clause)
            .unwrap()
            .clone()
    };
    let c1 = state("C-1");
    assert_eq!(c1.evidence, EvidenceState::Stale);
    assert_eq!(
        c1.fact.unwrap().evidence_refs,
        vec!["evidence://runs/SUITE-1/c-1".to_owned()]
    );
    assert_eq!(state("C-2").evidence, EvidenceState::Missing);
    assert_eq!(state("C-3").evidence, EvidenceState::AttestedAfterChange);
}

#[test]
#[trace("FR-260-AC-3")]
fn a_mapping_removed_by_the_change_is_still_reached() {
    let (dir, base, _) = history();
    let repo = dir.path();
    write(
        repo,
        "spec/controls/CTL-9.md",
        &record("CTL-9", "control", &[], &[], "Unrelated, now unmapped."),
    );
    let head = commit(repo, "unmap", "2026-12-05T00:00:00Z");
    let report = run(repo, &base, &head);
    let c9 = report.clauses.iter().find(|c| c.clause == "C-9").unwrap();
    assert_eq!(c9.mapped_by, vec!["CTL-9".to_owned()]);
}

#[test]
#[trace("FR-260-AC-5")]
fn the_report_is_deterministic_and_writes_nothing() {
    let (dir, base, head) = history();
    let status_before = git(
        dir.path(),
        &["status", "--porcelain"],
        "2026-12-01T12:00:00Z",
    );
    let first = render_markdown(&run(dir.path(), &base, &head));
    let second = render_markdown(&run(dir.path(), &base, &head));
    assert_eq!(first, second);
    assert_eq!(
        serde_json::to_string(&run(dir.path(), &base, &head)).unwrap(),
        serde_json::to_string(&run(dir.path(), &base, &head)).unwrap()
    );
    assert_eq!(
        git(
            dir.path(),
            &["status", "--porcelain"],
            "2026-12-01T12:00:00Z"
        ),
        status_before
    );
    assert!(first.contains("| example.invalid/std@1 | C-1 | stale |"));
    assert!(!first.to_lowercase().contains("compliant"));
}

#[test]
#[trace("FR-260-AC-6")]
fn an_unknown_revision_is_refused() {
    let (dir, base, _) = history();
    let error = compute(&Request {
        repo: dir.path(),
        base: &base,
        head: "no-such-branch",
        scope: "spec",
        repository: None,
    })
    .unwrap_err();
    assert_eq!(
        error,
        ImpactError::UnknownRevision("no-such-branch".to_owned())
    );
    assert_eq!(error.code(), "impact.unknown_revision");
}
