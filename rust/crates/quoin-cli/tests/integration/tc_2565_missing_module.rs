// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! A strict audit fails when it cannot see the criteria of the project, and a
//! project without criteria or with modules of its own keeps its answer (FR-283).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use ix_trace_rs::trace;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// The default module that knows the document types, but no criterion.
const TYPES: &str = "spec-artifacts-iso";
/// The default module that says what a criterion is.
const CRITERIA: &str = "spec-artifacts-process";
/// A module of the customer.
const OWN: &str = "customer-artifacts";

/// Two document types and a declared vocabulary with one value.
const TYPES_BODY: &str = "version: 1.0.0\ndescription: Fixture\nartifact_types:\n  - name: FR\n    grammar_ref: iso-spec-core\n    defaults:\n      id_pattern: FR-{next:03d}\n  - name: NFR\n    grammar_ref: iso-spec-core\n    frontmatter_schema_ref: schemas/nfr.json\n    defaults:\n      id_pattern: NFR-{next:03d}\ntraceability:\n  vocabulary_coverage:\n    - name: quality-characteristics\n      from: NFR\n      field: quality_attribute\n      check: vocabulary-coverage\n";
const NFR_SCHEMA: &str =
    r#"{"type":"object","properties":{"quality_attribute":{"enum":["security"]}}}"#;
/// The members of a `traceability` model that say what a criterion is.
const CRITERIA_MODEL: &str = "  trace_targets:\n    - name: acceptance-criterion\n      archetype: FR\n      section: Acceptance Criteria\n      id_column: ID\n  obligations:\n    - name: acceptance-criterion\n      target: acceptance-criterion\n      statement_column: Criteria\n";
const REQUIREMENT: &str = "---\nid: FR-001\ntype: FR\ntitle: Fixture\n---\n\n## Acceptance Criteria\n\n| ID | Criteria |\n|----|----------|\n| FR-001-AC-1 | It works. |\n";
const QUALITY: &str = "---\nid: NFR-001\ntype: NFR\ntitle: Fixture\nquality_attribute: security\n---\n\n# NFR-001\n\nText.\n";
const BINDINGS: &str = r#"{"schemaVersion":1,"bindings":[{"obligation":"FR-009-AC-7","suite":"SUITE-1","symbols":["a_test"]}]}"#;

fn write(root: &Path, relative: &str, text: &str) {
    let path = root.join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// A repository, and an install with some modules.
struct Site {
    repo: tempfile::TempDir,
    home: tempfile::TempDir,
    installed: Vec<&'static str>,
}

impl Site {
    /// The site with these modules recorded and on disk.
    fn new(installed: &[&'static str]) -> Self {
        let site = Self {
            repo: tempfile::tempdir().unwrap(),
            home: tempfile::tempdir().unwrap(),
            installed: installed.to_vec(),
        };
        std::fs::create_dir_all(site.repo.path().join("spec")).unwrap();
        for name in installed {
            let body = match *name {
                TYPES => TYPES_BODY.to_owned(),
                CRITERIA => format!(
                    "version: 1.0.0\ndescription: Fixture\nartifact_types:\n  - name: PLAN\n    grammar_ref: iso-spec-core\n    defaults:\n      id_pattern: PLAN-{{next:03d}}\ntraceability:\n{CRITERIA_MODEL}"
                ),
                _ => format!("{TYPES_BODY}{CRITERIA_MODEL}"),
            };
            let folder = site.folder(name);
            write(&folder, "manifest.yaml", &format!("name: {name}\n{body}"));
            write(&folder, "schemas/nfr.json", NFR_SCHEMA);
        }
        site.record();
        site
    }

    fn folder(&self, name: &str) -> PathBuf {
        self.home.path().join("filament/modules").join(name)
    }

    fn record(&self) {
        let plugins: Vec<Value> = self
            .installed
            .iter()
            .map(|name| {
                let folder = self.folder(name);
                json!({
                    "name": name, "source": { "type": "path", "path": folder },
                    "resolvedPath": folder, "targetPath": folder,
                    "installedAt": "2026-01-01T00:00:00Z",
                })
            })
            .collect();
        let registry = json!({ "schemaVersion": 1, "plugins": plugins });
        write(
            self.home.path(),
            "filament/registry.json",
            &registry.to_string(),
        );
    }

    fn with(self, path: &str, text: &str) -> Self {
        write(self.repo.path(), path, text);
        self
    }

    /// Delete the files of a module and keep its record.
    fn losing(self, name: &str) -> Self {
        std::fs::remove_dir_all(self.folder(name)).unwrap();
        self
    }

    /// Remove a module as `quoin module remove` does: the files and the record.
    fn removing(mut self, name: &str) -> Self {
        self.installed.retain(|installed| *installed != name);
        self.record();
        self.losing(name)
    }

    fn quoin(&self, arguments: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_quoin"))
            .current_dir(self.repo.path())
            .args(arguments)
            .env("HOME", self.home.path())
            .env("IX_HOME", self.home.path())
            .env_remove("IX_FILAMENT_MODULES_PATH")
            .env_remove("IX_SCHEMA_PATH")
            .env_remove("IX_CONFIG_ROOT")
            .env_remove("QUOIN_MODULE_PATHS")
            .env("GIT_CEILING_DIRECTORIES", self.repo.path())
            .output()
            .expect("the native quoin binary runs")
    }

    fn strict_audit(&self) -> Output {
        self.quoin(&["evidence", "audit", "--strict"])
    }
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// Provenance: PLAT-2565.
#[trace("FR-283-AC-1")]
#[test]
fn a_missing_default_module_does_not_pass_a_strict_audit() {
    let site = Site::new(&[TYPES, CRITERIA]).with("spec/FR-001.md", REQUIREMENT);
    // With its files, the audit sees the criterion and reports it.
    let seen = site.strict_audit();
    assert!(stdout(&seen).contains("FR-001-AC-1"), "{}", stderr(&seen));

    let site = site.losing(CRITERIA);
    let output = site.strict_audit();
    let errors = stderr(&output);
    assert_eq!(output.status.code(), Some(1), "{errors}");
    assert!(errors.contains("QM033_MODULE_MISSING"), "{errors}");
    let folder = site.folder(CRITERIA);
    assert!(
        errors.contains(&format!(
            "default module {CRITERIA} is recorded as installed, but {} holds no manifest.yaml",
            folder.display()
        )),
        "{errors}"
    );
    assert!(
        errors.contains("`quoin module ensure-defaults`"),
        "{errors}"
    );
}

/// A module of the customer also says what a criterion is, and it recognizes none
/// here. The audit still cannot speak for the criteria of the missing module.
#[trace("FR-283-AC-1")]
#[test]
fn a_missing_module_fails_a_strict_audit_beside_a_module_with_criteria() {
    let site = Site::new(&[OWN, CRITERIA]).losing(CRITERIA);
    let output = site.strict_audit();
    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    assert!(stderr(&output).contains("QM033_MODULE_MISSING"));
}

#[trace("FR-283-AC-2")]
#[test]
fn criteria_that_no_module_recognizes_do_not_pass_a_strict_audit() {
    for site in [
        Site::new(&[TYPES, CRITERIA]).removing(CRITERIA),
        Site::new(&[TYPES]),
    ] {
        let site = site.with("spec/FR-001.md", REQUIREMENT);
        let output = site.strict_audit();
        let errors = stderr(&output);
        assert_eq!(output.status.code(), Some(1), "{errors}");
        assert!(!errors.contains("QM033_MODULE_MISSING"), "{errors}");
        assert!(errors.contains("requirements-not-recognized"), "{errors}");
        assert!(
            errors.contains("criteria are stated in spec/FR-001.md"),
            "{errors}"
        );
        assert!(errors.contains(CRITERIA), "{errors}");
        assert!(!errors.contains(TYPES), "it is loaded: {errors}");
        assert!(
            errors.contains("`quoin module ensure-defaults`"),
            "{errors}"
        );
        assert!(errors.contains("--module"), "{errors}");
    }
}

#[trace("FR-283-AC-3")]
#[test]
fn bound_evidence_without_a_recognized_criterion_does_not_pass_a_strict_audit() {
    let site = Site::new(&[TYPES]).with("spec/evidence/bindings.json", BINDINGS);
    let output = site.strict_audit();
    let errors = stderr(&output);
    assert_eq!(output.status.code(), Some(1), "{errors}");
    assert!(
        errors.contains("the evidence store binds evidence to FR-009-AC-7"),
        "{errors}"
    );
}

#[trace("FR-283-AC-4")]
#[test]
fn a_repository_without_criteria_passes_a_strict_audit() {
    for site in [
        Site::new(&[TYPES, CRITERIA]),
        Site::new(&[TYPES, CRITERIA]).removing(CRITERIA),
        Site::new(&[TYPES]),
    ] {
        let site = site.with("spec/NFR-001.md", QUALITY);
        let output = site.strict_audit();
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
        for code in ["QM033_MODULE_MISSING", "requirements-not-recognized"] {
            assert!(!stderr(&output).contains(code), "{}", stderr(&output));
        }
        assert!(!stdout(&output).contains("did not see"));
    }
}

/// The check of the install must not fail an audit on its own account.
#[trace("FR-283")]
#[test]
fn an_unreadable_install_registry_is_reported_and_fails_no_audit() {
    let site = Site::new(&[TYPES, CRITERIA]).with("spec/NFR-001.md", QUALITY);
    write(site.home.path(), "filament/registry.json", "not JSON");
    let output = site.strict_audit();
    let errors = stderr(&output);
    assert_eq!(output.status.code(), Some(0), "{errors}");
    assert!(
        errors.contains("could not check the installed modules"),
        "{errors}"
    );
}

#[trace("FR-283-AC-5")]
#[test]
fn a_customer_with_modules_of_their_own_keeps_the_answer() {
    let never_installed = Site::new(&[OWN]).with("spec/FR-001.md", REQUIREMENT);
    let expected = never_installed.strict_audit();
    assert!(stdout(&expected).contains("FR-001-AC-1"));
    assert!(!stdout(&expected).contains("did not see"));

    let removed = Site::new(&[OWN, CRITERIA])
        .removing(CRITERIA)
        .with("spec/FR-001.md", REQUIREMENT);
    let gone = Site::new(&[OWN, CRITERIA])
        .losing(CRITERIA)
        .with("spec/FR-001.md", REQUIREMENT);
    let own = gone.folder(OWN);
    let named = [
        "evidence",
        "audit",
        "--strict",
        "--module",
        own.to_str().unwrap(),
    ];
    for output in [removed.strict_audit(), gone.quoin(&named)] {
        assert_eq!(output.status.code(), expected.status.code());
        assert_eq!(stdout(&output), stdout(&expected));
        assert!(!stderr(&output).contains("QM033_MODULE_MISSING"));
        assert!(!stderr(&output).contains("requirements-not-recognized"));
    }
}

#[trace("FR-283-AC-6")]
#[test]
fn without_strict_the_report_says_it_and_the_exit_status_stays() {
    let site = Site::new(&[TYPES, CRITERIA]).with("spec/NFR-001.md", QUALITY);
    let json = site.quoin(&["evidence", "audit", "--json"]);
    let report: Value = serde_json::from_slice(&json.stdout).unwrap();
    assert!(report.get("requirementsNotSeen").is_none(), "{report}");

    let site = site.losing(CRITERIA);
    let text = site.quoin(&["evidence", "audit"]);
    assert_eq!(text.status.code(), Some(0), "{}", stderr(&text));
    let sentence = format!("default module {CRITERIA} is recorded as installed, but ");
    assert!(
        stdout(&text).contains("Requirements that this audit did not see:"),
        "{}",
        stdout(&text)
    );
    assert!(stdout(&text).contains(&sentence), "{}", stdout(&text));

    let json = site.quoin(&["evidence", "audit", "--json"]);
    assert_eq!(json.status.code(), Some(0), "{}", stderr(&json));
    let report: Value = serde_json::from_slice(&json.stdout).unwrap();
    let not_seen = report["requirementsNotSeen"].as_array().unwrap();
    assert_eq!(not_seen.len(), 1, "{report}");
    assert!(not_seen[0].as_str().unwrap().starts_with(&sentence));
}

#[trace("FR-283-AC-7")]
#[test]
fn the_matrix_names_the_missing_module_and_keeps_its_exit_status() {
    let site = Site::new(&[TYPES, CRITERIA]).with("spec/FR-001.md", REQUIREMENT);
    let whole = site.quoin(&["matrix"]);
    let site = site.losing(CRITERIA);
    let output = site.quoin(&["matrix"]);
    assert_eq!(output.status.code(), whole.status.code());
    let errors = stderr(&output);
    assert!(errors.contains("QM033_MODULE_MISSING"), "{errors}");
    assert!(errors.contains(CRITERIA), "{errors}");
}

#[trace("FR-283-AC-8")]
#[test]
fn a_missing_module_fails_strict_completeness() {
    let site = Site::new(&[TYPES, CRITERIA]).with("spec/NFR-001.md", QUALITY);
    let bundle = site.repo.path().join("spec");
    let strict = [
        "completeness",
        "--strict",
        "--bundle",
        bundle.to_str().unwrap(),
    ];
    let whole = site.quoin(&strict);
    assert_eq!(whole.status.code(), Some(0), "{}", stdout(&whole));

    let site = site.losing(CRITERIA);
    let output = site.quoin(&strict);
    assert_eq!(output.status.code(), Some(1), "{}", stdout(&output));
    let errors = stderr(&output);
    assert!(errors.contains("QM033_MODULE_MISSING"), "{errors}");
    assert!(errors.contains(CRITERIA), "{errors}");
    let advisory = site.quoin(&["completeness", "--bundle", bundle.to_str().unwrap()]);
    assert_eq!(advisory.status.code(), Some(0), "{}", stderr(&advisory));
}
