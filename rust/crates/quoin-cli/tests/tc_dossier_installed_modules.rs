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

const GENERATE: [&str; 9] = [
    "generate",
    "--version",
    "1",
    "--doc",
    "srs",
    "--doc",
    "architecture",
    "--doc",
    "software-design-specification",
];

#[trace("FR-191-AC-33")]
#[test]
fn without_module_the_installed_modules_under_ix_home_are_read() {
    let fixture = Fixture::new();
    fixture.install("ix-home");
    let output = fixture.quoin(&[("IX_HOME", &fixture.path("ix-home"))], &GENERATE);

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
}

#[trace("FR-191-AC-33")]
#[test]
fn ix_config_root_selects_the_installed_modules_ahead_of_ix_home() {
    let fixture = Fixture::new();
    fixture.install("config-root");
    fs::create_dir_all(fixture.path("ix-home")).unwrap();
    let env = [
        ("IX_CONFIG_ROOT", fixture.path("config-root")),
        ("IX_HOME", fixture.path("ix-home")),
    ];
    let env: Vec<(&str, &Path)> = env
        .iter()
        .map(|(name, path)| (*name, path.as_path()))
        .collect();
    // `trace-matrix` takes the other source path: it resolved modules itself,
    // without these two variables.
    let output = fixture.quoin(
        &env,
        &[
            "generate",
            "--version",
            "1",
            "--doc",
            "srs",
            "--doc",
            "trace-matrix",
        ],
    );

    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(fixture.document("DOS-SRS").contains("## FR-001:"));
    assert!(fixture.document("DOS-TRACE").contains("FR-001"));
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

#[trace("FR-191-AC-33")]
#[test]
fn an_unloadable_module_catalog_is_a_modules_source_failure() {
    let fixture = Fixture::new();
    fixture.write(
        "ix-home/filament/modules/broken/manifest.yaml",
        "- not\n- a mapping\n",
    );
    let output = fixture.quoin(
        &[("IX_HOME", &fixture.path("ix-home"))],
        &["generate", "--version", "1", "--doc", "srs", "--json"],
    );

    assert_eq!(output.status.code(), Some(3), "{output:?}");
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["source_failure"]["source"], "modules");
    assert!(!fixture.path("repo/dossier/DOS-SRS.md").exists());
}
