// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `quoin dossier` without `--module` reads record types from the installed
//! modules (FR-191).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use ix_trace_rs::trace;

const MODULE: &str = "name: dossier-installed-fixture
version: 0.1.0
artifact_types:
  - name: FR
  - name: ADR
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

const REQUIREMENT: &str = "---
id: FR-001
type: FR
title: Installed requirement
---

## Description

The system SHALL search.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-001-AC-1 | A query returns results. | Test |

## Parts

| Owner | Declared Type | Multiplicity |
|-------|---------------|--------------|
| PART-A | Engine | 1 |
";

const DECISION: &str = "---
id: ADR-001
type: ADR
title: Use a queue
status: accepted
---
";

const SOFTWARE: &str = r#"{"schema_version":1,"id":"sw","record_type":"software_description","software_id":"SW","name":"Software","architecture_part_ids":["FR-001"],"architecture_decision_ids":["ADR-001"]}"#;

struct Fixture {
    root: tempfile::TempDir,
}

impl Fixture {
    /// A repository, an empty process home, and nothing installed.
    fn new() -> Self {
        let fixture = Self {
            root: tempfile::tempdir().unwrap(),
        };
        fs::create_dir_all(fixture.path("home")).unwrap();
        fixture.write("repo/spec/FR-001.md", REQUIREMENT);
        fixture.write("repo/spec/ADR-001.md", DECISION);
        fixture.write(
            "repo/dossier/sources/software_description/sw.json",
            SOFTWARE,
        );
        fixture
    }

    fn path(&self, relative: &str) -> PathBuf {
        self.root.path().join(relative)
    }

    fn write(&self, relative: &str, text: &str) {
        let path = self.path(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn install(&self, ix_home: &str) {
        self.write(
            &format!("{ix_home}/filament/modules/fixture/manifest.yaml"),
            MODULE,
        );
    }

    fn quoin(&self, env: &[(&str, &Path)], args: &[&str]) -> Output {
        let mut command = Command::new(env!("CARGO_BIN_EXE_quoin"));
        command
            .arg("dossier")
            .args(args)
            .current_dir(self.path("repo"))
            .env("HOME", self.path("home"))
            .env_remove("IX_CONFIG_ROOT")
            .env_remove("IX_HOME")
            .env_remove("QUOIN_MODULE_PATHS")
            .env_remove("IX_FILAMENT_MODULES_PATH")
            .env_remove("IX_SCHEMA_PATH");
        for (name, value) in env {
            command.env(name, value);
        }
        command.output().expect("quoin starts")
    }

    fn document(&self, id: &str) -> String {
        fs::read_to_string(self.path(&format!("repo/dossier/{id}.md"))).unwrap()
    }
}

const GENERATE: [&str; 11] = [
    "generate",
    "--version",
    "1",
    "--doc",
    "srs",
    "--doc",
    "architecture",
    "--doc",
    "software-design-specification",
    "--doc",
    "trace-matrix",
];

/// Every document whose records are read through modules (FR-191).
const READS_MODULES: [&str; 11] = [
    "srs",
    "architecture",
    "trace-matrix",
    "verification-report",
    "risk-management",
    "risk-management-plan",
    "threat-model",
    "records-of-processing",
    "vulnerability-management-plan",
    "software-design-specification",
    "security-controls",
];

const BROKEN_MANIFEST: &str = "- not\n- a mapping\n";

/// The four documents of [`GENERATE`] list what the fixture module reads.
fn assert_generated_from_the_module(fixture: &Fixture, output: &Output) {
    // The fixture records no criticality, so the documents are incomplete.
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(
        fixture
            .document("DOS-SRS")
            .contains("## FR-001: Installed requirement")
    );
    let architecture = fixture.document("DOS-ARCH");
    assert!(architecture.contains("| PART-A |"), "{architecture}");
    assert!(
        architecture.contains("| ADR-001 | Use a queue | accepted |"),
        "{architecture}"
    );
    let design = fixture.document("DOS-SDS");
    assert!(!design.contains("source_reference_unresolved"), "{design}");
    assert!(design.contains("ADR-001"), "{design}");
    assert!(fixture.document("DOS-TRACE").contains("FR-001"));
}

fn assert_modules_failure(fixture: &Fixture, output: &Output, document: &str) {
    assert_eq!(output.status.code(), Some(3), "{document}: {output:?}");
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["source_failure"]["source"], "modules", "{document}");
    assert!(!fixture.path("repo/dossier").join("DOS-SRS.md").exists());
    let written = fs::read_dir(fixture.path("repo/dossier"))
        .unwrap()
        .filter(|entry| entry.as_ref().unwrap().path().is_file())
        .count();
    assert_eq!(written, 0, "{document}");
}

#[trace("FR-191-AC-33")]
#[test]
fn without_module_the_installed_modules_under_ix_home_are_read() {
    let fixture = Fixture::new();
    fixture.install("ix-home");
    let output = fixture.quoin(&[("IX_HOME", &fixture.path("ix-home"))], &GENERATE);

    assert_generated_from_the_module(&fixture, &output);
}

#[trace("FR-191-AC-33")]
#[test]
fn ix_config_root_selects_the_installed_modules_ahead_of_ix_home() {
    let fixture = Fixture::new();
    fixture.install("config-root");
    fs::create_dir_all(fixture.path("ix-home")).unwrap();
    let output = fixture.quoin(
        &[
            ("IX_CONFIG_ROOT", &fixture.path("config-root")),
            ("IX_HOME", &fixture.path("ix-home")),
        ],
        &GENERATE,
    );

    assert_generated_from_the_module(&fixture, &output);
}

#[trace("FR-191-AC-33")]
#[test]
fn an_explicit_module_replaces_the_installed_modules() {
    let fixture = Fixture::new();
    fixture.install("ix-home");
    fs::create_dir_all(fixture.path("empty-module")).unwrap();
    let empty = fixture.path("empty-module");
    let output = fixture.quoin(
        &[("IX_HOME", &fixture.path("ix-home"))],
        &[
            "generate",
            "--version",
            "1",
            "--doc",
            "srs",
            "--module",
            empty.to_str().unwrap(),
        ],
    );

    assert_eq!(output.status.code(), Some(3), "{output:?}");
    assert!(!fixture.path("repo/dossier/DOS-SRS.md").exists());
}

#[trace("FR-191-AC-34")]
#[test]
fn the_scopes_own_module_is_read_without_any_installed_module() {
    let fixture = Fixture::new();
    fixture.write("repo/manifest.yaml", MODULE);
    let output = fixture.quoin(&[], &["generate", "--version", "1", "--doc", "srs"]);

    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(fixture.document("DOS-SRS").contains("## FR-001:"));
}

#[trace("FR-191-AC-35")]
#[test]
fn config_root_names_where_installed_modules_are_found() {
    let fixture = Fixture::new();
    fixture.install("flag-root");
    let root = fixture.path("flag-root");
    let output = fixture.quoin(
        &[],
        &[
            "generate",
            "--version",
            "1",
            "--doc",
            "srs",
            "--config-root",
            root.to_str().unwrap(),
        ],
    );

    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(fixture.document("DOS-SRS").contains("## FR-001:"));
}

#[trace("FR-191-AC-36")]
#[test]
fn export_passes_quire_only_the_modules_the_caller_named() {
    let fixture = Fixture::new();
    fixture.install("ix-home");
    fixture.write("named/manifest.yaml", MODULE);
    let quire = fixture.path("fake-quire");
    let arguments = fixture.path("quire-args");
    quoin_test_support::write_script(
        &quire,
        format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"{}\"\nwhile [ $# -gt 0 ]; do\n  if [ \"$1\" = --output ]; then echo out > \"$2\"; fi\n  shift\ndone\n",
            arguments.display()
        )
        .as_bytes(),
    )
    .unwrap();
    let home = fixture.path("ix-home");
    let env: [(&str, &Path); 1] = [("IX_HOME", &home)];
    let generated = fixture.quoin(&env, &["generate", "--version", "1", "--doc", "srs"]);
    assert_eq!(generated.status.code(), Some(1), "{generated:?}");
    for git in [
        &["init", "-q"][..],
        &["add", "."],
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "-qm",
            "dossier",
        ],
    ] {
        let status = Command::new("git")
            .args(git)
            .current_dir(fixture.path("repo"))
            .status()
            .unwrap();
        assert!(status.success(), "git {git:?}");
    }
    let output_path = fixture.path("out.pdf");
    let export = [
        "export",
        "--version",
        "1",
        "--doc",
        "srs",
        "--to",
        "pdf",
        "--output",
        output_path.to_str().unwrap(),
        "--quire",
        quire.to_str().unwrap(),
    ];
    let passed_modules = || {
        let recorded = fs::read_to_string(&arguments).unwrap();
        let lines: Vec<&str> = recorded.lines().collect();
        lines
            .windows(2)
            .filter(|pair| pair[0] == "--module")
            .map(|pair| pair[1].to_owned())
            .collect::<Vec<_>>()
    };

    // The document is incomplete, so a successful export exits 1.
    let output = fixture.quoin(&env, &export);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert_eq!(passed_modules(), Vec::<String>::new());

    let named = fixture.path("named");
    let named = named.to_str().unwrap();
    let mut with_module = export.to_vec();
    with_module.extend(["--module", named]);
    let output = fixture.quoin(&env, &with_module);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert_eq!(passed_modules(), [named]);
}

#[trace("FR-191-AC-37")]
#[test]
fn an_unreadable_installed_manifest_does_not_stop_documents_that_read_no_module() {
    for (kind, id) in [
        ("rmm", "DOS-RMM"),
        ("anomalies", "DOS-ANOM"),
        ("release-record", "DOS-REL"),
        ("software-description", "DOS-SW"),
        ("documentation-level-decision", "DOS-DL"),
        ("device-description", "DOS-DEV"),
    ] {
        let fixture = Fixture::new();
        fixture.write(
            "ix-home/filament/modules/broken/manifest.yaml",
            BROKEN_MANIFEST,
        );
        let output = fixture.quoin(
            &[("IX_HOME", &fixture.path("ix-home"))],
            &["generate", "--version", "1", "--doc", kind],
        );

        assert!(
            matches!(output.status.code(), Some(0 | 1)),
            "{kind}: {output:?}"
        );
        assert!(
            fixture.path(&format!("repo/dossier/{id}.md")).is_file(),
            "{kind}"
        );
    }
}

#[trace("FR-191-AC-38")]
#[test]
fn with_no_installed_module_every_reading_document_fails_the_same_way() {
    let fixture = Fixture::new();
    fixture.write("ambient/fixture/manifest.yaml", MODULE);
    fs::create_dir_all(fixture.path("ix-home")).unwrap();
    for kind in READS_MODULES {
        let output = fixture.quoin(
            &[
                ("IX_HOME", &fixture.path("ix-home")),
                ("IX_FILAMENT_MODULES_PATH", &fixture.path("ambient")),
            ],
            &["generate", "--version", "1", "--doc", kind, "--json"],
        );

        assert_modules_failure(&fixture, &output, kind);
    }
}

#[trace("FR-191-AC-38")]
#[test]
fn an_unloadable_module_catalog_is_a_modules_source_failure() {
    let fixture = Fixture::new();
    fixture.write(
        "ix-home/filament/modules/broken/manifest.yaml",
        BROKEN_MANIFEST,
    );
    for kind in READS_MODULES {
        let output = fixture.quoin(
            &[("IX_HOME", &fixture.path("ix-home"))],
            &["generate", "--version", "1", "--doc", kind, "--json"],
        );

        assert_modules_failure(&fixture, &output, kind);
    }
}
