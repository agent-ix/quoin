// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Static analysis as evidence: Clippy, named exceptions and the source that was read (FR-310).

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "integration-test assertions use panics as the failure report"
)]

use std::path::Path;
use std::process::{Command, Output};

use ix_trace_rs::trace;
use serde_json::Value;

const FOUND: &str = include_str!("../../../../../tests/fixtures/evidence/cargo-clippy-found.json");
const CLEAN: &str = include_str!("../../../../../tests/fixtures/evidence/cargo-clippy-clean.json");
const DENIED: &str =
    include_str!("../../../../../tests/fixtures/evidence/cargo-clippy-denied.json");

const MODULE: &str = r"name: quoin-cli-fr310-fixture
version: 0.1.0
description: Fixture for FR-310
artifact_types:
  - name: FR
    grammar_ref: iso-spec-core
    defaults:
      id_pattern: FR-{next:03d}
traceability:
  trace_targets:
    - name: acceptance-criterion
      archetype: FR
      section: Acceptance Criteria
      id_column: ID
  obligations:
    - name: acceptance-criterion
      target: acceptance-criterion
      statement_column: Criteria
      method_column: Verification
";
const SPEC: &str = "---\nid: FR-001\ntype: FR\ntitle: One\n---\n\n## Acceptance Criteria\n\n| ID | Criteria | Verification |\n|----|----------|--------------|\n| FR-001-AC-1 | The code keeps the rules. | Analysis |\n";
const SOURCE: &str = "crates/meter/src/lib.rs";
const CODE: &str = "// a meter\n";

struct Fixture {
    repo: tempfile::TempDir,
    home: tempfile::TempDir,
}

impl Fixture {
    /// A Git repository with one criterion, the suite `LINT` and the file that the scans name.
    fn new() -> Self {
        let it = Self {
            repo: tempfile::tempdir().unwrap(),
            home: tempfile::tempdir().unwrap(),
        };
        it.write("manifest.yaml", MODULE);
        it.write("spec/FR-001-example.md", SPEC);
        it.write(SOURCE, CODE);
        crate::suite_registry::declare_suites(it.repo.path(), &["LINT"]);
        it.write(
            "spec/evidence/footprints.yaml",
            "protocol: quoin.evidence-footprint/v1\nsuites:\n  LINT: [crates]\n",
        );
        assert!(it.git(&["init", "-q", "."]).status.success());
        it
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.repo.path().join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn git(&self, arguments: &[&str]) -> Output {
        Command::new("git")
            .current_dir(self.repo.path())
            .args(arguments)
            .output()
            .unwrap()
    }

    fn object(&self) -> String {
        let id = self.git(&["hash-object", SOURCE]).stdout;
        String::from_utf8(id).unwrap().trim().to_owned()
    }

    fn accept(&self, line: u64, object: &str, name: &str) {
        self.write(
            "spec/evidence/scan-exceptions.yaml",
            &format!(
                "protocol: quoin.scan-exceptions/v1\nexceptions:\n  - suite: LINT\n    rule: clippy::float_cmp\n    path: {SOURCE}\n    line: {line}\n    object: \"{object}\"\n    name: {name}\n    reason: The limit is a whole number that a float holds exactly.\n    date: 2026-12-01\n"
            ),
        );
    }

    fn quoin(&self, arguments: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_quoin"))
            .current_dir(self.repo.path())
            .env("IX_HOME", self.home.path())
            .env(
                "GIT_CEILING_DIRECTORIES",
                self.repo.path().parent().unwrap(),
            )
            .args(arguments)
            .output()
            .unwrap()
    }

    /// Record `text` as a Clippy scan that `FR-001-AC-1` rests on.
    fn attempt(&self, text: &str) -> Output {
        let results = self.home.path().join("clippy.json");
        std::fs::write(&results, text).unwrap();
        self.quoin(&[
            "evidence",
            "record",
            "--module",
            ".",
            "--suite",
            "LINT",
            "--tool",
            "clippy 0.1.100",
            "--discharges",
            "FR-001-AC-1",
            "--results",
            results.to_str().unwrap(),
            "--json",
        ])
    }

    fn record(&self, text: &str) -> Value {
        let output = self.attempt(text);
        assert!(output.status.success(), "{}", said(&output));
        serde_json::from_slice(&output.stdout).unwrap()
    }

    /// Why the audit does not call the criterion healthy.
    fn reasons(&self) -> String {
        let output = self.quoin(&["evidence", "audit", "--module", ".", "--json"]);
        let report = serde_json::from_slice::<Value>(&output.stdout);
        assert!(report.is_ok(), "{}", said(&output));
        let report = report.unwrap();
        let checks = report["unevaluated"].as_array().unwrap();
        let reasons = checks.iter().map(|it| it["reason"].as_str().unwrap());
        reasons.collect::<Vec<_>>().join("\n")
    }
}

fn said(output: &Output) -> String {
    let text = [&output.stdout, &output.stderr].map(|it| String::from_utf8_lossy(it).into_owned());
    text.join("\n")
}

fn scans(repo: &Path) -> usize {
    std::fs::read_dir(repo.join("spec/evidence/scans/LINT")).map_or(0, Iterator::count)
}

#[test]
#[trace("FR-310-AC-1")]
fn each_lint_is_a_finding_at_its_place_and_the_checked_packages_are_named() {
    let it = Fixture::new();
    let found = it.record(FOUND);
    let rows: Vec<_> = found["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            (
                row["ruleId"].as_str().unwrap(),
                row["line"].as_u64().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            ("clippy::float_cmp", 5),
            ("clippy::needless_return", 14),
            ("clippy::needless_range_loop", 11)
        ]
    );
    assert_eq!(found["findings"][0]["path"], SOURCE);
    assert_eq!(found["findings"][0]["severity"], "warning");
    let stored =
        std::fs::read_to_string(it.repo.path().join(found["scan_path"].as_str().unwrap())).unwrap();
    let stored: Value = serde_json::from_str(&stored).unwrap();
    assert_eq!(stored["ruleset"], "packages meter@0.3.0, panel@0.1.0");
    // The same lint of a second target of the crate is one finding.
    let twice = format!("{}\n{FOUND}", FOUND.lines().next().unwrap());
    assert_eq!(it.record(&twice)["findings"].as_array().unwrap().len(), 3);
}

#[test]
#[trace("FR-310-AC-2")]
fn a_run_that_did_not_reach_every_crate_is_refused_and_a_clean_one_is_kept() {
    let it = Fixture::new();
    let without_end = CLEAN.lines().take(2).collect::<Vec<_>>().join("\n");
    let only_end = CLEAN.lines().last().unwrap();
    for (text, reason) in [
        (DENIED, "did not reach the crates"),
        (without_end.as_str(), "no `build-finished` line"),
        (only_end, "checked nothing"),
        ("Checking meter v0.3.0", "not JSON"),
    ] {
        let output = it.attempt(text);
        assert!(!output.status.success(), "{text}");
        assert!(said(&output).contains(reason), "{}", said(&output));
        assert_eq!(scans(it.repo.path()), 0, "{text}");
    }
    let clean = it.record(CLEAN);
    assert_eq!(clean["findings"], serde_json::json!([]));
    let note = clean["notes"][0].as_str().unwrap();
    assert!(note.contains("does not say which lints were on"), "{note}");
}

#[test]
#[trace("FR-310-AC-3", "FR-310-AC-5")]
fn an_exception_closes_one_finding_in_one_version_of_the_file() {
    let it = Fixture::new();
    let object = it.object();
    it.accept(5, &object, "Robin Example");
    let found = it.record(FOUND);
    let first = &found["findings"][0];
    assert_eq!(first["closed"], "excepted");
    assert_eq!(first["accepted"]["name"], "Robin Example");
    assert_eq!(first["accepted"]["date"], "2026-12-01");
    assert!(
        first["accepted"]["reason"]
            .as_str()
            .unwrap()
            .contains("whole number")
    );
    assert!(found["findings"][1].get("closed").is_none());

    // Another line, another version of the file, a file that has changed since.
    let of = |found: &Value| {
        assert!(found["findings"][0].get("closed").is_none(), "{found}");
        found["notes"].to_string()
    };
    it.accept(6, &object, "Robin Example");
    assert!(of(&it.record(FOUND)).contains("no such open finding"));
    it.accept(5, &"0".repeat(40), "Robin Example");
    assert!(of(&it.record(FOUND)).contains("not the version that it names"));
    it.accept(5, &object, "Robin Example");
    it.write(SOURCE, "// another meter\n");
    assert!(of(&it.record(FOUND)).contains("not applied"));
}

#[test]
#[trace("FR-310-AC-4")]
fn an_exception_without_a_person_a_reason_or_a_date_is_refused() {
    let it = Fixture::new();
    it.accept(5, &it.object(), "Robin Example");
    let file = "spec/evidence/scan-exceptions.yaml";
    let good = std::fs::read_to_string(it.repo.path().join(file)).unwrap();
    for (from, to, field) in [
        ("name: Robin Example", "name: \" \"", "name"),
        ("    name: Robin Example\n", "", "name"),
        (
            "reason: The limit is a whole number that a float holds exactly.",
            "reason: \"\"",
            "reason",
        ),
        ("2026-12-01", "2026-13-01", "date"),
        ("path: crates", "path: ../crates", "path"),
    ] {
        it.write(file, &good.replace(from, to));
        let output = it.attempt(FOUND);
        assert!(!output.status.success(), "{to}");
        assert!(said(&output).contains(field), "{}", said(&output));
        assert_eq!(scans(it.repo.path()), 0, "{to}");
    }
}

#[test]
#[trace("FR-310-AC-6", "FR-310-AC-7")]
fn a_scan_of_other_code_does_not_speak_for_the_code_as_it_is_now() {
    let it = Fixture::new();
    let found = it.record(CLEAN);
    let object = &found["source"]["objects"]["crates"];
    assert_eq!(object["mode"], "040000");
    assert!(!it.reasons().contains("does not speak for the files"));

    it.write(SOURCE, "// another meter\n");
    let reasons = it.reasons();
    assert!(
        reasons.contains("does not speak for the files as they are now: LINT (clippy 0.1.100): changed since: crates"),
        "{reasons}"
    );
    it.write(SOURCE, CODE);
    assert!(!it.reasons().contains("does not speak for the files"));

    // Without a declaration nobody knows what the scan read, and the record says nothing.
    std::fs::remove_file(it.repo.path().join("spec/evidence/footprints.yaml")).unwrap();
    assert!(it.record(CLEAN).get("source").is_none());
}
