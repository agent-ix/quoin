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
use quoin_modules::{IxHome, MarketplaceManifest};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use super::tc_2512_recorded_failures::ACCESS_LOG;

const DEFAULT_MODULES: &str = include_str!("../../../../../default-modules.yaml");
/// The default module that knows the document types, but no criterion.
const TYPES: &str = "spec-artifacts-iso";
/// The default module that says what a criterion is.
const CRITERIA: &str = "spec-artifacts-process";
/// A module of the customer that does the work of both.
const OWN: &str = "customer-artifacts";
/// A module of the customer that recognizes criteria of a type of its own only.
const OWN_TYPE: &str = "customer-rules";

/// Two document types and a declared vocabulary with one value.
const TYPES_BODY: &str = "version: 1.0.0\ndescription: Fixture\nartifact_types:\n  - name: FR\n    grammar_ref: iso-spec-core\n    defaults:\n      id_pattern: FR-{next:03d}\n  - name: NFR\n    grammar_ref: iso-spec-core\n    frontmatter_schema_ref: schemas/nfr.json\n    defaults:\n      id_pattern: NFR-{next:03d}\ntraceability:\n  vocabulary_coverage:\n    - name: quality-characteristics\n      from: NFR\n      field: quality_attribute\n      check: vocabulary-coverage\n";
const NFR_SCHEMA: &str =
    r#"{"type":"object","properties":{"quality_attribute":{"enum":["security"]}}}"#;
/// The members of a `traceability` model that say what a criterion is.
const CRITERIA_MODEL: &str = "  trace_targets:\n    - name: acceptance-criterion\n      archetype: FR\n      section: Acceptance Criteria\n      id_column: ID\n  obligations:\n    - name: acceptance-criterion\n      target: acceptance-criterion\n      statement_column: Criteria\n";
const REQUIREMENT: &str = "---\nid: FR-001\ntype: FR\ntitle: Fixture\n---\n\n## Acceptance Criteria\n\n| ID | Criteria |\n|----|----------|\n| FR-001-AC-1 | It works. |\n";
const QUALITY: &str = "---\nid: NFR-001\ntype: NFR\ntitle: Fixture\nquality_attribute: security\n---\n\n# NFR-001\n\nText.\n";
const MEASURED: &str = "---\nid: NFR-001\ntype: NFR\ntitle: Fixture\nquality_attribute: security\n---\n\n## Measurement and Evaluation\n\n| Metric | Target | Threshold | Method |\n|--------|--------|-----------|--------|\n| Start time | 1 s | 2 s | Test |\n";
const BINDINGS: &str = r#"{"schemaVersion":1,"bindings":[{"obligation":"FR-009-AC-7","suite":"SUITE-1","symbols":["a_test"]}]}"#;

fn write(root: &Path, relative: &str, text: &str) {
    let path = root.join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn copy_folder(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap().map(Result::unwrap) {
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy_folder(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

fn default_modules() -> Vec<String> {
    let manifest = MarketplaceManifest::from_yaml(DEFAULT_MODULES).unwrap();
    let entries = manifest.enabled_entries();
    entries.map(|entry| entry.name.to_string()).collect()
}

/// A document of this type with one acceptance criterion.
fn stating(kind: &str) -> String {
    REQUIREMENT
        .replace("type: FR", &format!("type: {kind}"))
        .replace("FR-001", &format!("{kind}-001"))
}

/// What a module of the fixture declares after its name.
fn body(module: &str) -> String {
    let model = format!(
        "version: 1.0.0\ndescription: Fixture\nartifact_types:\n  - name: TYPE\n    grammar_ref: iso-spec-core\n    defaults:\n      id_pattern: TYPE-{{next:03d}}\ntraceability:\n{CRITERIA_MODEL}"
    );
    match module {
        TYPES => TYPES_BODY.to_owned(),
        CRITERIA => model.replace("TYPE", "PLAN"),
        OWN => format!("{TYPES_BODY}{CRITERIA_MODEL}"),
        OWN_TYPE => model
            .replace("TYPE", "CUST")
            .replace("archetype: FR", "archetype: CUST"),
        _ => "version: 1.0.0\ndescription: Fixture\n".to_owned(),
    }
}

/// A repository, and an install with some modules.
struct Site {
    repo: tempfile::TempDir,
    home: tempfile::TempDir,
    installed: Vec<String>,
}

impl Site {
    /// The site with these modules recorded and on disk.
    fn new<T: AsRef<str>>(installed: &[T]) -> Self {
        let site = Self {
            repo: tempfile::tempdir().unwrap(),
            home: tempfile::tempdir().unwrap(),
            installed: installed.iter().map(|name| name.as_ref().into()).collect(),
        };
        std::fs::create_dir_all(site.repo.path().join("spec")).unwrap();
        crate::suite_registry::declare_suites(site.repo.path(), &["SUITE-1"]);
        for name in &site.installed {
            let folder = site.folder(name);
            let text = format!("name: {name}\n{}", body(name));
            write(&folder, "manifest.yaml", &text);
            write(&folder, "schemas/nfr.json", NFR_SCHEMA);
        }
        site.record();
        site
    }

    /// The site with every default module.
    fn complete() -> Self {
        Self::new(&default_modules())
    }

    /// A site with a copy of the default modules that this machine has installed.
    fn pinned() -> Self {
        let configured = std::env::var("IX_HOME").ok();
        let modules =
            IxHome::resolve(configured.as_deref(), std::env::home_dir().as_deref()).modules_dir();
        let mut site = Self::new::<&str>(&[]);
        for name in default_modules() {
            let installed = modules.join(&name);
            assert!(
                installed.join("manifest.yaml").is_file(),
                "this test needs the default modules: run `quoin module ensure-defaults`"
            );
            copy_folder(&installed, &site.folder(&name));
            site.installed.push(name);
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

    /// Record a passing run for this criterion, with nothing left to evaluate.
    fn discharging(self, criterion: &str) -> Self {
        let summary = json!({
            "format": "filament.monitor-summary/1", "records": 2, "refused": 0,
            "clauses": [{
                "clause": "A", "settled": false, "category": "success", "basis": "closed-scope",
                "disposition": { "category": "success", "stage": "evaluate" },
                "settlement": { "step": "0", "trigger": "finish" }
            }],
        });
        write(self.home.path(), "log", ACCESS_LOG);
        write(self.home.path(), "results", &summary.to_string());
        let [log, results] = ["log", "results"].map(|name| self.home.path().join(name));
        let suite = format!("SUITE-{criterion}");
        crate::suite_registry::declare_suites(self.repo.path(), &[&suite]);
        let record = [
            "evidence",
            "record",
            "--suite",
            &suite,
            "--adapter",
            "fsl-monitor",
            "--tool",
            "fsl monitor 1.0.0",
            "--timestamp",
            "2026-12-22T00:00:01Z",
            "--log",
            log.to_str().unwrap(),
            "--results",
            results.to_str().unwrap(),
            "--discharges",
            criterion,
        ];
        for arguments in [
            &record[..],
            &["evidence", "inspect-mocks", "--suite", &suite],
        ] {
            let output = self.quoin(arguments);
            assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
        }
        self
    }

    /// Run Quoin with these roots, and without the variables of the caller.
    fn quoin_in(&self, ix_home: &Path, config_root: Option<&Path>, arguments: &[&str]) -> Output {
        let mut command = Command::new(env!("CARGO_BIN_EXE_quoin"));
        command
            .current_dir(self.repo.path())
            .args(arguments)
            .env("HOME", self.home.path())
            .env("IX_HOME", ix_home)
            .env_remove("IX_FILAMENT_MODULES_PATH")
            .env_remove("IX_SCHEMA_PATH")
            .env_remove("IX_CONFIG_ROOT")
            .env_remove("QUOIN_MODULE_PATHS")
            .env("GIT_CEILING_DIRECTORIES", self.repo.path());
        if let Some(root) = config_root {
            command.env("IX_CONFIG_ROOT", root);
        }
        command.output().expect("the native quoin binary runs")
    }

    fn quoin(&self, arguments: &[&str]) -> Output {
        self.quoin_in(self.home.path(), None, arguments)
    }

    fn strict_audit(&self) -> Output {
        self.quoin(&["evidence", "audit", "--strict"])
    }

    fn json_audit(&self) -> Value {
        let output = self.quoin(&["evidence", "audit", "--json"]);
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
        serde_json::from_slice(&output.stdout).unwrap()
    }
}

/// The repair command that a message names, for the modules below `root`.
fn ensure_defaults(root: &Path) -> String {
    format!(
        "`quoin module ensure-defaults --config-root {}`",
        root.display()
    )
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
    assert!(errors.contains("QM036_MODULE_MISSING"), "{errors}");
    let folder = site.folder(CRITERIA);
    assert!(
        errors.contains(&format!(
            "default module {CRITERIA} is recorded as installed, but {} holds no manifest.yaml",
            folder.display()
        )),
        "{errors}"
    );
    assert!(
        errors.contains(&ensure_defaults(site.home.path())),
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
    assert!(stderr(&output).contains("QM036_MODULE_MISSING"));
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
        assert!(!errors.contains("QM036_MODULE_MISSING"), "{errors}");
        assert!(errors.contains("requirements-not-recognized"), "{errors}");
        assert!(
            errors.contains("no loaded module recognizes (1): FR-001-AC-1 in spec/FR-001.md"),
            "{errors}"
        );
        assert!(errors.contains(CRITERIA), "{errors}");
        assert!(!errors.contains(TYPES), "it is loaded: {errors}");
        assert!(
            errors.contains(&ensure_defaults(site.home.path())),
            "{errors}"
        );
    }
}

/// Everything that the audit sees is healthy. The module that is missing would have
/// shown the rest.
#[trace("FR-283-AC-2", "FR-283-AC-11")]
#[test]
fn a_module_that_recognizes_some_criteria_does_not_hide_the_others() {
    for (path, text, criterion) in [
        ("spec/FR-001.md", REQUIREMENT, "FR-001-AC-1"),
        ("spec/NFR-001.md", MEASURED, "NFR-001-M-1"),
    ] {
        let site = Site::new(&[TYPES, OWN_TYPE])
            .with("spec/CUST-001.md", &stating("CUST"))
            .discharging("CUST-001-AC-1");
        let whole = site.strict_audit();
        assert_eq!(whole.status.code(), Some(0), "{}", stderr(&whole));

        let site = site.with(path, text);
        let output = site.strict_audit();
        let errors = stderr(&output);
        assert_eq!(output.status.code(), Some(1), "{errors}");
        assert!(
            errors.contains(&format!("(1): {criterion} in {path}")),
            "{errors}"
        );
        assert!(errors.contains(CRITERIA), "{errors}");
        assert!(!stdout(&output).contains("nothing to report"));
        assert_eq!(
            site.json_audit()["criteriaNotAudited"],
            json!([{ "id": criterion, "document": path }])
        );
    }
}

#[trace("FR-283-AC-3")]
#[test]
fn bound_evidence_without_a_recognized_criterion_does_not_pass_a_strict_audit() {
    let site = Site::new(&[TYPES]).with("spec/evidence/bindings.json", BINDINGS);
    let output = site.strict_audit();
    let errors = stderr(&output);
    assert_eq!(output.status.code(), Some(1), "{errors}");
    assert!(errors.contains("(1): FR-009-AC-7"), "{errors}");
}

/// Every module is there and the other criterion is healthy, so only the binding
/// can fail the audit.
#[trace("FR-283-AC-3")]
#[test]
fn a_binding_to_a_withdrawn_criterion_does_not_pass_a_strict_audit() {
    let site = Site::complete()
        .with("spec/FR-001.md", REQUIREMENT)
        .discharging("FR-001-AC-1");
    let whole = site.strict_audit();
    assert_eq!(whole.status.code(), Some(0), "{}", stderr(&whole));

    let path = site.repo.path().join("spec/evidence/bindings.json");
    let mut store: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let stale: Value = serde_json::from_str(BINDINGS).unwrap();
    store["bindings"]
        .as_array_mut()
        .unwrap()
        .push(stale["bindings"][0].clone());
    std::fs::write(&path, store.to_string()).unwrap();
    let output = site.strict_audit();
    let errors = stderr(&output);
    assert_eq!(output.status.code(), Some(1), "{errors}");
    assert!(errors.contains("(1): FR-009-AC-7"), "{errors}");
    assert!(errors.contains("spec/evidence/bindings.json"), "{errors}");
    assert!(!errors.contains("ensure-defaults"), "{errors}");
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
        for code in [
            "QM036_MODULE_MISSING",
            "requirements-not-recognized",
            "criteria-not-audited",
        ] {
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
    let site = |installed: &[&str]| {
        Site::new(installed)
            .with("spec/FR-001.md", REQUIREMENT)
            .discharging("FR-001-AC-1")
    };
    let expected = site(&[OWN]).strict_audit();
    assert_eq!(expected.status.code(), Some(0), "{}", stderr(&expected));
    assert!(stdout(&expected).contains("1 obligation(s) with healthy evidence"));

    let removed = site(&[OWN, CRITERIA]).removing(CRITERIA);
    let gone = site(&[OWN, CRITERIA]).losing(CRITERIA);
    let own = gone.folder(OWN);
    let named = [
        "evidence",
        "audit",
        "--strict",
        "--module",
        own.to_str().unwrap(),
    ];
    for output in [removed.strict_audit(), gone.quoin(&named)] {
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
        assert_eq!(stdout(&output), stdout(&expected));
        assert!(!stderr(&output).contains("QM036_MODULE_MISSING"));
        assert!(!stderr(&output).contains("requirements-not-recognized"));
    }
}

#[trace("FR-283-AC-6")]
#[test]
fn without_strict_the_report_says_it_and_the_exit_status_stays() {
    let site = Site::new(&[TYPES, CRITERIA]).with("spec/NFR-001.md", QUALITY);
    let report = site.json_audit();
    assert!(report.get("requirementsNotSeen").is_none(), "{report}");
    assert!(report.get("criteriaNotAudited").is_none(), "{report}");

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

    let report = site.json_audit();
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
    assert!(errors.contains("QM036_MODULE_MISSING"), "{errors}");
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
    assert!(errors.contains("QM036_MODULE_MISSING"), "{errors}");
    assert!(errors.contains(CRITERIA), "{errors}");
    let advisory = site.quoin(&["completeness", "--bundle", bundle.to_str().unwrap()]);
    assert_eq!(advisory.status.code(), Some(0), "{}", stderr(&advisory));
}

/// A person with a complete installation has nothing to repair.
#[track_caller]
fn assert_passes_with_a_note(site: &Site) {
    let output = site.strict_audit();
    let errors = stderr(&output);
    assert_eq!(output.status.code(), Some(0), "{errors}");
    let note = "read by no installed module, not audited (1): US-001-AC-1 in spec/US-001.md";
    assert!(errors.contains(note), "{errors}");
    assert!(stdout(&output).contains(note), "{}", stdout(&output));
    assert!(!stdout(&output).contains("nothing to report"));
    let report = site.json_audit();
    assert_eq!(
        report["criteriaNotAudited"],
        json!([{ "id": "US-001-AC-1", "document": "spec/US-001.md" }])
    );
    assert!(report.get("requirementsNotSeen").is_none(), "{report}");
}

#[trace("FR-283-AC-10")]
#[test]
fn rows_of_an_own_type_pass_a_strict_audit_with_a_visible_note() {
    let site = Site::complete()
        .with("spec/FR-001.md", REQUIREMENT)
        .discharging("FR-001-AC-1")
        .with("spec/US-001.md", &stating("US"));
    assert_passes_with_a_note(&site);
    assert_passes_with_a_note(&Site::pinned().with("spec/US-001.md", &stating("US")));
}

/// The pinned modules depend on each other, which modules made up for a test do not
/// show.
#[trace("FR-283-AC-12")]
#[test]
fn a_pinned_module_that_is_not_there_is_named_when_the_audit_fails() {
    for module in [
        "spec-objects-security",
        "spec-objects-architecture",
        CRITERIA,
    ] {
        for is_removed in [true, false] {
            let site = Site::pinned().with("spec/FR-001.md", REQUIREMENT);
            let seen = site.strict_audit();
            assert!(stdout(&seen).contains("FR-001-AC-1"), "{}", stderr(&seen));

            let site = if is_removed {
                let removed = site.quoin(&["module", "remove", module]);
                assert_eq!(removed.status.code(), Some(0), "{}", stderr(&removed));
                site
            } else {
                site.losing(module)
            };
            let case = format!("{module}, removed: {is_removed}");
            let output = site.strict_audit();
            let errors = stderr(&output);
            assert_ne!(output.status.code(), Some(0), "{case}: {errors}");
            assert!(errors.contains(module), "{case}: {errors}");
            assert!(
                errors.contains(&ensure_defaults(site.home.path())),
                "{case}: {errors}"
            );
            // It goes on over a relation without its record keys.
            let matrix = site.quoin(&["matrix"]);
            let errors = stderr(&matrix);
            assert!(
                matrix.status.code() == Some(0) || errors.contains(module),
                "{case}: {errors}"
            );
        }
    }
}

#[trace("FR-283-AC-12", "FR-212-AC-10")]
#[test]
fn an_audit_without_any_model_names_the_default_modules() {
    let site = Site::new::<&str>(&[]).with("spec/FR-001.md", REQUIREMENT);
    let output = site.strict_audit();
    let errors = stderr(&output);
    assert_ne!(output.status.code(), Some(0), "{errors}");
    assert!(errors.contains(CRITERIA), "{errors}");
    assert!(
        errors.contains(&ensure_defaults(site.home.path())),
        "{errors}"
    );
}

/// The audit, the doctor and the repair speak of one root.
#[trace("FR-283-AC-13", "FR-004-AC-5", "FR-212-AC-14")]
#[test]
fn the_config_root_selects_the_modules_and_the_repair() {
    let empty = tempfile::tempdir().unwrap();
    let site = Site::complete()
        .with("spec/FR-001.md", REQUIREMENT)
        .with("spec/NFR-001.md", QUALITY);
    let run = |is_flag: bool, root: &Path, ix_home: &Path, arguments: &[&str]| {
        if is_flag {
            let flag = ["--config-root", root.to_str().unwrap()];
            site.quoin_in(ix_home, None, &[&flag[..], arguments].concat())
        } else {
            site.quoin_in(ix_home, Some(root), arguments)
        }
    };
    let audit = ["evidence", "audit", "--strict"];
    let doctor = ["module", "doctor"];
    let bundle = site.repo.path().join("spec");
    let completeness = [
        "completeness",
        "--strict",
        "--bundle",
        bundle.to_str().unwrap(),
    ];
    for is_flag in [true, false] {
        // Every module is below the config root, and none below `IX_HOME`.
        let found = |arguments: &[&str]| run(is_flag, site.home.path(), empty.path(), arguments);
        let output = found(&audit);
        assert!(
            stdout(&output).contains("no evidence is bound to FR-001-AC-1"),
            "{}",
            stderr(&output)
        );
        assert!(!stderr(&output).contains("requirements-not-recognized"));
        assert_eq!(found(&doctor).status.code(), Some(0));
        assert_eq!(found(&completeness).status.code(), Some(0));

        // The other way round, the installed ones are not the ones in use.
        for arguments in [&audit[..], &doctor] {
            let output = run(is_flag, empty.path(), site.home.path(), arguments);
            let errors = stderr(&output);
            assert_eq!(output.status.code(), Some(1), "{errors}");
            assert!(errors.contains(CRITERIA), "{errors}");
            assert!(errors.contains(&ensure_defaults(empty.path())), "{errors}");
        }
    }
}

#[trace("FR-283-AC-14", "FR-212-AC-13")]
#[test]
fn a_module_that_cannot_be_read_fails_the_audit_and_the_doctor() {
    let site = Site::complete().with("spec/NFR-001.md", QUALITY);
    for command in [
        &["evidence", "audit", "--strict"][..],
        &["module", "doctor"],
    ] {
        let whole = site.quoin(command);
        assert_eq!(whole.status.code(), Some(0), "{}", stderr(&whole));
    }
    write(&site.folder(CRITERIA), "manifest.yaml", "name: [\n");
    for command in [
        &["evidence", "audit", "--strict"][..],
        &["module", "doctor"],
    ] {
        let output = site.quoin(command);
        let errors = stderr(&output);
        assert_eq!(output.status.code(), Some(1), "{errors}");
        assert!(errors.contains("QM036_MODULE_MISSING"), "{errors}");
        let folder = site.folder(CRITERIA);
        assert!(
            errors.contains(&format!("{} cannot be read as a module", folder.display())),
            "{errors}"
        );
        let repair = format!(
            "`quoin module install {} --config-root {}`",
            pinned_source(CRITERIA),
            site.home.path().display()
        );
        assert!(errors.contains(&repair), "{errors}");
        assert!(!errors.contains("quoin module remove"), "{errors}");
    }

    // A module that is not a default one gets its recorded source, and the printed
    // command repairs it.
    let site = Site::complete();
    let source = tempfile::tempdir().unwrap();
    write(
        source.path(),
        "manifest.yaml",
        "name: own-extra\nversion: 1.0.0\ndescription: Fixture\n",
    );
    let argument = format!("path:{}", source.path().canonicalize().unwrap().display());
    let installed = site.quoin(&["module", "install", &argument]);
    assert_eq!(installed.status.code(), Some(0), "{}", stderr(&installed));
    write(&site.folder("own-extra"), "manifest.yaml", "name: [\n");

    let output = site.quoin(&["module", "doctor"]);
    let errors = stderr(&output);
    assert_eq!(output.status.code(), Some(1), "{errors}");
    let repair = format!(
        "quoin module install {argument} --config-root {}",
        site.home.path().display()
    );
    assert!(errors.contains(&format!("`{repair}`")), "{errors}");
    assert!(!errors.contains("quoin module remove"), "{errors}");

    let arguments: Vec<&str> = repair.split(' ').skip(1).collect();
    let repaired = site.quoin(&arguments);
    assert_eq!(repaired.status.code(), Some(0), "{}", stderr(&repaired));
    let after = site.quoin(&["module", "doctor"]);
    assert_eq!(after.status.code(), Some(0), "{}", stderr(&after));
}

/// The install argument of the source that this build pins for a default module.
fn pinned_source(name: &str) -> String {
    let manifest = MarketplaceManifest::from_yaml(DEFAULT_MODULES).unwrap();
    let entry = manifest
        .enabled_entries()
        .find(|entry| entry.name.to_string() == name);
    entry.and_then(|entry| entry.source.install_arg()).unwrap()
}

/// The kinds of rows that `spec-artifacts-process` reads, and rows of a type that it
/// does not read. An example in a code block states nothing.
#[trace("FR-283-AC-11")]
#[test]
fn each_kind_of_criterion_counts_and_an_example_does_not() {
    let site = Site::new(&[TYPES])
        .with(
            "spec/FR-001.md",
            &format!(
                "{REQUIREMENT}\n```markdown\n| ID | Criteria |\n|----|----------|\n| FR-001-AC-9 | An example. |\n```\n\n## Constraints\n\n| ID | Constraint |\n|----|------------|\n| FR-001-CON-1 | It is small. |\n\n## Configuration Dimensions\n\n| Dimension | Values |\n|-----------|--------|\n| target | linux, wasm |\n| features | default, full |\n"
            ),
        )
        .with("spec/NFR-001.md", MEASURED)
        .with("spec/US-001.md", &stating("US"));
    let report = site.json_audit();
    let found = report["criteriaNotAudited"].as_array().unwrap();
    let mut ids: Vec<&str> = found
        .iter()
        .map(|row| row["id"].as_str().unwrap())
        .collect();
    ids.sort_unstable();
    assert_eq!(
        ids,
        [
            "FR-001-AC-1",
            "FR-001-CFG-1",
            "FR-001-CON-1",
            "NFR-001-M-1",
            "US-001-AC-1"
        ]
    );
    let sentence = report["requirementsNotSeen"][0].as_str().unwrap();
    assert!(sentence.contains("no loaded module recognizes (4): "));
    let note = "not audited (1): US-001-AC-1 in spec/US-001.md";
    assert!(stdout(&site.quoin(&["evidence", "audit"])).contains(note));
}

/// A module leaves out a folder for its whole model, or for one section and type.
#[trace("FR-283-AC-9")]
#[test]
fn an_exclusion_hides_only_the_rows_that_it_is_about() {
    let draft = REQUIREMENT.replace("FR-001", "FR-002");
    let audit = |from: &str, to: &str| {
        let site = Site::new(&[TYPES, OWN_TYPE])
            .with("spec/drafts/FR-002.md", &draft)
            .with("spec/drafts/CUST-001.md", &stating("CUST"));
        let manifest = body(OWN_TYPE).replace(from, to);
        assert_ne!(manifest, body(OWN_TYPE));
        write(
            &site.folder(OWN_TYPE),
            "manifest.yaml",
            &format!("name: {OWN_TYPE}\n{manifest}"),
        );
        site.strict_audit()
    };
    let whole = audit(
        "  trace_targets:\n",
        "  exclude: [\"spec/drafts/**\"]\n  trace_targets:\n",
    );
    assert_eq!(whole.status.code(), Some(0), "{}", stderr(&whole));

    let one = audit(
        "      id_column: ID\n",
        "      id_column: ID\n      exclude: [\"spec/drafts/**\"]\n",
    );
    let errors = stderr(&one);
    assert_eq!(one.status.code(), Some(1), "{errors}");
    assert!(
        errors.contains("(1): FR-002-AC-1 in spec/drafts/FR-002.md"),
        "{errors}"
    );
}

/// The `Acceptance Criteria` table that a requirement of the type `FR` has, so that
/// the engine does not name its criteria as not read.
fn acceptance(id: &str) -> String {
    format!(
        "\n## Acceptance Criteria\n\n| ID | Criteria |\n|----|----------|\n| {id}-AC-1 | It works. |\n"
    )
}

/// A module reads each of these sections, and gives no obligation for the row. The
/// legend beside the table of `FR-002` states nothing.
#[trace("FR-283-AC-15")]
#[test]
fn a_table_that_the_module_cannot_read_is_named() {
    let unread = REQUIREMENT.replace("| Criteria |", "| Criterion |");
    let without_an_id = REQUIREMENT
        .replace("FR-001-AC-1", " ")
        .replace("FR-001", "FR-002");
    let dimensions = String::from(
        "---\nid: FR-003\ntype: FR\ntitle: Fixture\n---\n\n## Configuration Dimensions\n\n| Dimension | Options |\n|-----------|---------|\n| target | linux, wasm |\n| features | default, full |\n",
    ) + &acceptance("FR-003");
    let measured = MEASURED.replace("| Metric |", "| Measure |");
    for (case, site) in [
        ("fixture modules", Site::complete()),
        ("pinned modules", Site::pinned()),
    ] {
        let site = site
            .with("spec/FR-001.md", &unread)
            .with(
                "spec/FR-002.md",
                &format!(
                    "{without_an_id}\n| Term | Meaning |\n|------|---------|\n| It | The pump. |\n"
                ),
            )
            .with("spec/FR-003.md", &dimensions)
            .with("spec/NFR-001.md", &measured)
            .discharging("FR-003-AC-1");
        let output = site.strict_audit();
        let errors = stderr(&output);
        assert_eq!(output.status.code(), Some(0), "{case}: {errors}");
        let note = "not audited (4): FR-001-AC-1 in spec/FR-001.md";
        assert!(errors.contains(note), "{case}: {errors}");
        assert!(
            stdout(&output).contains(note),
            "{case}: {}",
            stdout(&output)
        );
        assert_eq!(
            site.json_audit()["criteriaNotAudited"],
            json!([
                { "id": "FR-001-AC-1", "document": "spec/FR-001.md" },
                { "id": "Acceptance Criteria row 1", "document": "spec/FR-002.md" },
                { "id": "Configuration Dimensions table", "document": "spec/FR-003.md" },
                { "id": "Measurement and Evaluation row 1", "document": "spec/NFR-001.md" },
            ]),
            "{case}"
        );
    }
}

/// Each repository has only such rows, so nothing else can fail the audit.
#[trace("FR-283-AC-16")]
#[test]
fn a_criterion_counts_whatever_its_spelling_and_its_column() {
    let interface = REQUIREMENT
        .replace("id: FR-001", "id: interface_001")
        .replace("type: FR", "type: interface")
        .replace("FR-001-AC-1", "interface-001-AC-1");
    let second = REQUIREMENT
        .replace("| ID | Criteria |", "| Nr | ID | Criteria |")
        .replace("|----|----------|", "|----|----|----------|")
        .replace("| FR-001-AC-1 |", "| 1 | FR-001-AC-1 |");
    for (path, text, criterion) in [
        ("spec/interface-001.md", interface, "interface-001-AC-1"),
        ("spec/FR-001.md", second, "FR-001-AC-1"),
    ] {
        let site = Site::new(&[TYPES]).with(path, &text);
        let output = site.strict_audit();
        let errors = stderr(&output);
        assert_eq!(output.status.code(), Some(1), "{errors}");
        assert!(
            errors.contains(&format!("(1): {criterion} in {path}")),
            "{errors}"
        );
        assert!(errors.contains(CRITERIA), "{errors}");
    }
}

/// A list and a range, in a section that states no criterion of its own.
#[trace("FR-283-AC-17")]
#[test]
fn a_cell_with_several_ids_names_each_of_them() {
    let text = format!(
        "{REQUIREMENT}| FR-001-AC-2 | It stops. |\n\n## Tests\n\n| Criteria | Test |\n|----------|------|\n| FR-001-AC-1, FR-001-AC-2 | TC-1 |\n| FR-001-AC-1..FR-001-AC-2 | TC-2 |\n"
    );
    for site in [Site::complete(), Site::new(&[OWN])] {
        let report = site.with("spec/FR-001.md", &text).json_audit();
        assert!(report.get("criteriaNotAudited").is_none(), "{report}");
        assert!(report.get("requirementsNotSeen").is_none(), "{report}");
    }
    let report = Site::new(&[TYPES])
        .with("spec/FR-001.md", &text)
        .json_audit();
    assert_eq!(
        report["criteriaNotAudited"],
        json!([
            { "id": "FR-001-AC-1", "document": "spec/FR-001.md" },
            { "id": "FR-001-AC-2", "document": "spec/FR-001.md" },
        ])
    );
}

/// No default module reads the rows of `US`, so there is nothing that a person could
/// name or install.
#[trace("FR-283-AC-18")]
#[test]
fn rows_of_an_own_type_fail_no_audit_with_a_module_selection() {
    let site = Site::new(&[OWN])
        .with("spec/FR-001.md", REQUIREMENT)
        .discharging("FR-001-AC-1")
        .with("spec/US-001.md", &stating("US"));
    let own = site.folder(OWN);
    let named = site.quoin(&[
        "evidence",
        "audit",
        "--strict",
        "--module",
        own.to_str().unwrap(),
    ]);
    // The repository is the module now.
    copy_folder(&own, site.repo.path());
    let itself = site.strict_audit();
    for output in [named, itself] {
        let errors = stderr(&output);
        assert_eq!(output.status.code(), Some(0), "{errors}");
        let note = "read by no loaded module, not audited (1): US-001-AC-1 in spec/US-001.md";
        assert!(errors.contains(note), "{errors}");
        assert!(stdout(&output).contains(note), "{}", stdout(&output));
    }

    let site = Site::new(&[TYPES]).with("spec/US-001.md", &stating("US"));
    assert_passes_with_a_note(&site);

    // The missing module does read the rows of `FR`.
    let site = site.with("spec/FR-001.md", REQUIREMENT);
    let types = site.folder(TYPES);
    let output = site.quoin(&[
        "evidence",
        "audit",
        "--strict",
        "--module",
        types.to_str().unwrap(),
    ]);
    let errors = stderr(&output);
    assert_eq!(output.status.code(), Some(1), "{errors}");
    assert!(
        errors.contains("(1): FR-001-AC-1 in spec/FR-001.md"),
        "{errors}"
    );
    assert!(errors.contains(CRITERIA), "{errors}");
}

/// A requirement whose only section is a table of configuration dimensions.
fn dimensions(rows: &str) -> String {
    format!(
        "---\nid: FR-001\ntype: FR\ntitle: Fixture\n---\n\n## Configuration Dimensions\n\n| Dimension | Values |\n|-----------|--------|\n{rows}"
    )
}

/// Values are separated by commas, so these tables leave no pair of dimensions to
/// combine. One dimension alone has no combinations by its nature.
#[trace("FR-283-AC-19")]
#[test]
fn a_table_of_dimensions_without_a_pair_is_named() {
    let slash = "| target | linux/wasm |\n| features | default/full |\n";
    let empty = "| target | |\n| features | default, full |\n";
    let single = "| target | linux, wasm |\n";
    for rows in [slash, empty] {
        for (modules, site) in [("fixture", Site::complete()), ("pinned", Site::pinned())] {
            let text = dimensions(rows) + &acceptance("FR-001");
            let site = site
                .with("spec/FR-001.md", &text)
                .discharging("FR-001-AC-1");
            let output = site.strict_audit();
            let errors = stderr(&output);
            assert_eq!(output.status.code(), Some(0), "{modules}: {errors}");
            let note = "not audited (1): Configuration Dimensions table in spec/FR-001.md";
            assert!(errors.contains(note), "{modules}, {rows}: {errors}");
            let text = stdout(&output);
            assert!(text.contains(note), "{modules}, {rows}: {text}");
            assert!(!text.contains("nothing to report"), "{modules}: {text}");
        }
    }
    let report = Site::complete()
        .with("spec/FR-001.md", &dimensions(single))
        .json_audit();
    assert!(report.get("criteriaNotAudited").is_none(), "{report}");
    // A row that the engine drops does not name the table that still has a pair.
    let rows = format!("{single}| features | default, full |\n| mode | fast/slow |\n");
    let report = Site::new(&[TYPES])
        .with("spec/FR-001.md", &dimensions(&rows))
        .json_audit();
    assert_eq!(
        report["criteriaNotAudited"],
        json!([{ "id": "FR-001-CFG-1", "document": "spec/FR-001.md" }])
    );
}

/// A requirement without an `Acceptance Criteria` table: the engine reports that it
/// did not read its criteria, and a strict audit does not pass over that.
#[trace("FR-029-AC-37")]
#[test]
fn a_requirement_without_acceptance_criteria_does_not_pass_a_strict_audit() {
    for (modules, site) in [("fixture", Site::complete()), ("pinned", Site::pinned())] {
        let site = site.with("spec/FR-001.md", &dimensions("| target | linux, wasm |\n"));
        let output = site.strict_audit();
        let errors = stderr(&output);
        assert_eq!(output.status.code(), Some(1), "{modules}: {errors}");
        for part in ["document-unreadable", "FR-001.md", "criteria were not read"] {
            assert!(errors.contains(part), "{modules}: {errors}");
        }
    }
}

/// An `NFR` can state its requirement in `Measurement and Evaluation` alone: the
/// absence of an `Acceptance Criteria` section does not make it unread.
#[trace("FR-029-AC-37")]
#[test]
fn a_requirement_with_only_a_measurement_table_passes_a_strict_audit() {
    let site = Site::pinned()
        .with("spec/NFR-001.md", MEASURED)
        .discharging("NFR-001-M-1");
    let output = site.strict_audit();
    let errors = stderr(&output);
    assert_eq!(output.status.code(), Some(0), "{errors}");
    assert!(!errors.contains("document-unreadable"), "{errors}");
}
