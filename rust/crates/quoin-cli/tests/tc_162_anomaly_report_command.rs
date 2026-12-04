// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

//! The `quoin anomaly report` command surface (FR-162 to FR-164, NFR-035).
//!
//! Anomaly documents are the fixtures `spec-artifacts-process` ships
//! (FR-014 to FR-016), read in place from `SPEC_ARTIFACTS_PROCESS_DIR` or the
//! checkout next to this one; nothing is copied into this repository. The
//! commit sequences are authored here, in a throwaway repository with fixed
//! author and dates, so the output is reproducible; commit hashes are replaced
//! by their order of appearance before the snapshot comparison.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use ix_trace_rs::trace;

fn fixtures() -> PathBuf {
    let root = std::env::var_os("SPEC_ARTIFACTS_PROCESS_DIR").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../spec-artifacts-process"),
        PathBuf::from,
    );
    let root = std::fs::canonicalize(&root).unwrap_or_else(|error| {
        panic!(
            "the spec-artifacts-process checkout is not at {}: {error}. These tests read \
             the documents that repository ships in place and keep no copy: check out \
             agent-ix/spec-artifacts-process next to this repository, or set \
             SPEC_ARTIFACTS_PROCESS_DIR to its checkout",
            root.display()
        )
    });
    let dir = root.join("tests/fixtures/anomaly");
    assert!(
        dir.is_dir(),
        "the anomaly fixtures are not at {}: update the spec-artifacts-process checkout \
         to a commit that ships them (FR-014 to FR-016)",
        dir.display()
    );
    dir
}

fn fixture(group: &str, name: &str, id: &str) -> String {
    std::fs::read_to_string(fixtures().join(group).join(format!("{name}.md")))
        .unwrap()
        .replace("id: AN-001", &format!("id: {id}"))
}

struct Repo {
    dir: tempfile::TempDir,
    tick: u32,
}

impl Repo {
    fn new() -> Self {
        let repo = Self {
            dir: tempfile::tempdir().unwrap(),
            tick: 0,
        };
        for args in [
            &["init", "-q", "-b", "main"][..],
            &["config", "user.name", "Fixture Author"],
            &["config", "user.email", "fixture@example.invalid"],
            &["config", "commit.gpgsign", "false"],
        ] {
            repo.git(args);
        }
        repo
    }

    fn git(&self, args: &[&str]) {
        let status = Command::new("git")
            .arg("-C")
            .arg(self.dir.path())
            .args(args)
            .status()
            .unwrap();
        assert!(status.success(), "git {args:?}");
    }

    fn write(&self, rel: &str, text: &str) {
        let path = self.dir.path().join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn commit(&mut self, rel: &str, text: &str) {
        self.write(rel, text);
        self.git(&["add", "-A"]);
        self.tick += 1;
        let date = format!("2026-01-01T00:{:02}:00+00:00", self.tick);
        let status = Command::new("git")
            .arg("-C")
            .arg(self.dir.path())
            .args(["commit", "-q", "-m", "step"])
            .env("GIT_AUTHOR_DATE", &date)
            .env("GIT_COMMITTER_DATE", &date)
            .status()
            .unwrap();
        assert!(status.success());
    }

    fn quoin(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_quoin"))
            .current_dir(self.dir.path())
            .args(args)
            .output()
            .unwrap()
    }
}

/// The shipped corpus plus one anomaly for each case FR-162 names, committed.
fn repo() -> Repo {
    let mut repo = Repo::new();
    let corpus = fixtures().join("corpus/spec");
    let mut files = Vec::new();
    collect(&corpus, &mut files);
    files.sort();
    for file in &files {
        let rel = Path::new("spec").join(file.strip_prefix(&corpus).unwrap());
        repo.write(
            rel.to_str().unwrap(),
            &std::fs::read_to_string(file).unwrap(),
        );
    }
    repo.commit("README.md", "corpus\n");
    let cases = [
        ("AN-001", "valid", "identified-severity"),
        ("AN-002", "valid", "identified"),
        ("AN-003", "valid", "assessed"),
        ("AN-004", "valid", "rationale-resolved-with"),
        ("AN-005", "valid", "closed-fixed"),
        ("AN-006", "valid", "closed-wont-fix-rationale"),
        ("AN-007", "valid", "closed-wont-fix"),
        ("AN-008", "valid", "closed-duplicate"),
        ("AN-009", "valid", "two-hazards"),
        ("AN-010", "valid", "none"),
        ("AN-011", "invalid", "closed-unassessed"),
        ("AN-012", "invalid", "dangling-requirement"),
        ("AN-013", "valid", "rationale-assessed-without"),
    ];
    for (id, group, name) in cases {
        repo.commit(
            &format!("spec/anomalies/{id}.md"),
            &fixture(group, name, id),
        );
    }
    // A mapping error: no `safety_impact`, so no record.
    let broken = fixture("valid", "assessed", "AN-014")
        .lines()
        .filter(|line| !line.starts_with("safety_impact:"))
        .collect::<Vec<_>>()
        .join("\n");
    repo.commit("spec/anomalies/AN-014.md", &broken);
    // A working-tree-only edit of AN-003's status and rationale: pending.
    repo.write(
        "spec/anomalies/AN-003.md",
        &fixture("valid", "rationale-resolved-with", "AN-003"),
    );
    repo
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect(&path, out);
        } else {
            out.push(path);
        }
    }
}

/// Replace each 40-hex commit hash by `<commit-N>`, N by order of first appearance.
fn normalise(text: &str) -> String {
    let mut seen: Vec<String> = Vec::new();
    let mut out = String::new();
    let mut rest = text;
    while !rest.is_empty() {
        let hex = rest.chars().take_while(char::is_ascii_hexdigit).count();
        if hex == 40 {
            let hash = &rest[..40];
            let at = seen.iter().position(|h| h == hash).unwrap_or_else(|| {
                seen.push(hash.to_owned());
                seen.len() - 1
            });
            let _ = write!(out, "<commit-{}>", at + 1);
            rest = &rest[40..];
        } else {
            let step = rest.chars().next().unwrap().len_utf8().max(hex);
            out.push_str(&rest[..step]);
            rest = &rest[step..];
        }
    }
    out
}

fn snapshot(name: &str, actual: &str) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/snapshots")
        .join(name);
    if std::env::var_os("UPDATE_SNAPSHOTS").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, actual).unwrap();
    }
    let expected = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("{}: {error}; run with UPDATE_SNAPSHOTS=1", path.display()));
    assert_eq!(actual, expected, "snapshot {name}");
}

fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).unwrap()
}

#[trace("FR-162-AC-13", "FR-162-AC-12")]
#[test]
fn the_markdown_and_json_match_their_snapshots_over_one_corpus() {
    let repo = repo();
    let markdown = repo.quoin(&["anomaly", "report"]);
    assert_eq!(markdown.status.code(), Some(1), "AN-014 is unreadable");
    assert!(
        markdown.stderr.is_empty(),
        "pending, absent and not-applicable values emit no diagnostic"
    );
    snapshot("anomaly-report.md", &normalise(&stdout(&markdown)));
    let json = repo.quoin(&["anomaly", "report", "--json"]);
    assert_eq!(json.status.code(), Some(1));
    snapshot("anomaly-report.json", &normalise(&stdout(&json)));
}

#[trace("FR-162-AC-11", "NFR-035-AC-5")]
#[test]
fn two_runs_give_the_same_bytes_in_both_formats() {
    let repo = repo();
    for args in [
        &["anomaly", "report"][..],
        &["anomaly", "report", "--json"],
        &["anomaly", "report", "--fail-on", "unassessed", "--json"],
    ] {
        assert_eq!(stdout(&repo.quoin(args)), stdout(&repo.quoin(args)));
    }
}

#[trace("FR-162-AC-9")]
#[test]
fn an_unreadable_document_exits_non_zero_and_an_empty_scope_exits_zero() {
    let repo = repo();
    let out = repo.quoin(&["anomaly", "report", "--json"]);
    assert_eq!(out.status.code(), Some(1));
    let json: serde_json::Value = serde_json::from_str(&stdout(&out)).unwrap();
    assert_eq!(
        json["unreadable"],
        serde_json::json!([{ "path": "spec/anomalies/AN-014.md", "code": "missing" }])
    );
    let empty = tempfile::tempdir().unwrap();
    std::fs::create_dir(empty.path().join("spec")).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_quoin"))
        .args(["anomaly", "report"])
        .arg(empty.path())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(stdout(&out).matches("\nnone\n").count(), 5);
}

#[trace("FR-164-AC-1", "FR-164-AC-12")]
#[test]
fn fail_on_unassessed_exits_non_zero_and_names_each_anomaly() {
    let repo = repo();
    let out = repo.quoin(&["anomaly", "report", "--fail-on", "unassessed", "--json"]);
    assert_eq!(out.status.code(), Some(1));
    let json: serde_json::Value = serde_json::from_str(&stdout(&out)).unwrap();
    let failures = json["gate"]["failures"].as_array().unwrap();
    let ids = failures
        .iter()
        .map(|f| f["anomaly"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(ids, ["AN-001", "AN-002", "AN-011"]);
    assert_eq!(failures[0]["path"], "spec/anomalies/AN-001.md");
    assert_eq!(json["gate"]["modes"], serde_json::json!(["unassessed"]));
    assert_ne!(
        json["anomalies"].as_array().unwrap().as_slice(),
        [] as [serde_json::Value; 0]
    );
}

#[trace("FR-164-AC-3", "FR-164-AC-6")]
#[test]
fn fail_on_unjustified_impacting_names_the_open_impacting_anomalies_without_a_rationale() {
    let repo = repo();
    let out = repo.quoin(&[
        "anomaly",
        "report",
        "--fail-on",
        "unjustified-impacting",
        "--fail-on",
        "unassessed",
    ]);
    assert_eq!(out.status.code(), Some(1));
    let text = stdout(&out);
    for line in [
        "- unassessed: AN-001 (spec/anomalies/AN-001.md)",
        "- unjustified-impacting: AN-007 (spec/anomalies/AN-007.md)",
        "- unjustified-impacting: AN-009 (spec/anomalies/AN-009.md)",
        "- unjustified-impacting: AN-012 (spec/anomalies/AN-012.md)",
        "- unjustified-impacting: AN-013 (spec/anomalies/AN-013.md)",
    ] {
        assert!(text.contains(line), "{line}\n{text}");
    }
    // AN-003's working tree carries a rationale; AN-004 has one too.
    assert!(!text.contains("- unjustified-impacting: AN-003"));
    assert!(!text.contains("- unjustified-impacting: AN-004"));
    assert!(!text.contains("- unjustified-impacting: AN-006"));
}

#[trace("FR-164-AC-2", "FR-164-AC-9", "FR-164-AC-11")]
#[test]
fn a_passing_gate_exits_zero_with_the_full_report_and_no_gate_without_fail_on() {
    let mut repo = Repo::new();
    repo.commit(
        "spec/anomalies/AN-001.md",
        &fixture("valid", "rationale-assessed-with", "AN-001"),
    );
    let out = repo.quoin(&[
        "anomaly",
        "report",
        "--fail-on",
        "unassessed",
        "--fail-on",
        "unjustified-impacting",
    ]);
    assert_eq!(out.status.code(), Some(0));
    let text = stdout(&out);
    assert!(text.contains("| AN-001 "));
    assert!(
        text.contains("No anomaly fails the evaluated modes: unassessed, unjustified-impacting.")
    );
    let plain = repo.quoin(&["anomaly", "report"]);
    assert_eq!(plain.status.code(), Some(0));
    assert!(!stdout(&plain).contains("## Gate"));

    let unassessed = repo_with_identified();
    let out = unassessed.quoin(&["anomaly", "report"]);
    assert_eq!(out.status.code(), Some(0), "no --fail-on, no gate");
}

fn repo_with_identified() -> Repo {
    let mut repo = Repo::new();
    repo.commit(
        "spec/anomalies/AN-001.md",
        &fixture("valid", "identified", "AN-001"),
    );
    repo
}

#[trace("FR-164-AC-10")]
#[test]
fn an_unknown_fail_on_value_is_refused_naming_the_modes_and_prints_no_report() {
    let repo = repo_with_identified();
    let out = repo.quoin(&["anomaly", "report", "--fail-on", "nonsense"]);
    assert_eq!(
        out.status.code(),
        Some(3),
        "a parser refusal, not a gate failure"
    );
    assert_eq!(out.stdout, [] as [u8; 0]);
    let err = String::from_utf8(out.stderr).unwrap();
    assert!(
        err.contains("unassessed") && err.contains("unjustified-impacting"),
        "{err}"
    );
}

#[trace("FR-163-AC-3", "NFR-035-AC-1")]
#[test]
fn no_anomaly_command_offers_to_write_a_rationale_and_a_run_writes_no_file() {
    let repo = repo();
    for args in [
        &["anomaly", "--help"][..],
        &["anomaly", "check", "--help"],
        &["anomaly", "refs", "--help"],
        &["anomaly", "report", "--help"],
    ] {
        let help = stdout(&repo.quoin(args)).to_lowercase();
        for word in ["write", "fill", "suggest", "create", "edit", "default"] {
            assert!(
                !help.contains(&format!("{word} a release rationale")),
                "{help}"
            );
            assert!(!help.contains(&format!("--{word}")), "{help}");
        }
    }
    let status = |repo: &Repo| {
        let out = Command::new("git")
            .arg("-C")
            .arg(repo.dir.path())
            .args(["status", "--porcelain", "-uall"])
            .output()
            .unwrap();
        String::from_utf8(out.stdout).unwrap()
    };
    let before = status(&repo);
    let _ = repo.quoin(&["anomaly", "report", "--fail-on", "unassessed"]);
    assert_eq!(status(&repo), before);
}

#[trace("FR-136-AC-13")]
#[test]
fn check_prints_a_fixing_change_line_for_each_document() {
    let repo = repo();
    // The scope is the repository root, and the module root is a real one: the
    // check derives the corpus obligations.
    let module = fixtures()
        .ancestors()
        .nth(3)
        .unwrap()
        .join("spec_artifacts_process");
    let out = repo.quoin(&[
        "anomaly",
        "check",
        ".",
        "--module",
        module.to_str().unwrap(),
    ]);
    let text = stdout(&out);
    assert!(
        text.lines().any(
            |l| l.starts_with("./spec/anomalies/AN-004.md: fixingChange ")
                && l.contains("Fixture Author")
                && l.contains("unsigned (N)")
        ),
        "{text}"
    );
    assert!(
        text.contains("./spec/anomalies/AN-001.md: fixingChange absent"),
        "{text}"
    );
}

#[trace("FR-162-AC-15")]
#[test]
fn a_scope_without_a_spec_directory_fails_naming_the_document_root() {
    let scope = tempfile::tempdir().unwrap();
    std::fs::create_dir(scope.path().join("docs")).unwrap();
    for subcommand in ["report", "check"] {
        let out = Command::new(env!("CARGO_BIN_EXE_quoin"))
            .args(["anomaly", subcommand])
            .arg(scope.path())
            .output()
            .unwrap();
        assert_ne!(out.status.code(), Some(0), "{subcommand}: {out:?}");
        let text = String::from_utf8_lossy(&out.stdout) + String::from_utf8_lossy(&out.stderr);
        assert!(text.contains("spec"), "{subcommand}: {text}");
    }
}
