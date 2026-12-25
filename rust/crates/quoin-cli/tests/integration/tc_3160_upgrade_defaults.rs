// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `quoin module ensure-defaults` moves the default modules that an older Quoin
//! installed, and leaves the modules of a person alone (FR-212).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use std::path::Path;
use std::process::{Command, Output};

use ix_trace_rs::trace;
use quoin_modules::{CommitSha, MarketplaceManifest};
use serde_json::Value;

const DEFAULT_MODULES: &str = include_str!("../../../../../default-modules.yaml");

/// The default modules of Quoin 0.46.0.
const OLD_DEFAULTS: [&str; 9] = [
    "github:agent-ix/engineering-assurance//engineering_assurance@v0.14.0",
    "github:agent-ix/spec-artifacts-iso//spec_artifacts_iso@v0.30.0",
    "github:agent-ix/spec-artifacts-app//spec_artifacts_app@v0.10.1",
    "github:agent-ix/spec-artifacts-process//spec_artifacts_process@v0.42.0",
    "github:agent-ix/spec-objects-business//spec_objects_business@v0.15.0",
    "github:agent-ix/spec-objects-architecture//spec_objects_architecture@v0.15.0",
    "github:agent-ix/spec-objects-operational//spec_objects_operational@v0.11.0",
    "github:agent-ix/spec-objects-security//spec_objects_security@v0.20.0",
    "github:agent-ix/spec-objects-safety//spec_objects_safety@v0.11.0",
];
/// The module that a person installed.
const OWN: &str = "spec-objects-fixture";

const SPEC: &str = "---
id: FR-001
type: FR
title: Stored payloads
---

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-001-AC-1 | Every stored payload shall round-trip through the reader unchanged. | Test |
";
const RESULTS: &str = r#"{"entries":[{"symbol":"a","outcome":"pass","traceIds":["FR-001-AC-1"]}]}"#;

fn quoin(home: &Path, repo: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_quoin"))
        .args(arguments)
        .current_dir(repo)
        .env("IX_HOME", home)
        .env("GIT_CEILING_DIRECTORIES", repo.parent().unwrap())
        .env_remove("IX_CONFIG_ROOT")
        .env_remove("IX_FILAMENT_MODULES_PATH")
        .env_remove("IX_SCHEMA_PATH")
        .output()
        .expect("the native quoin binary runs")
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn run(home: &Path, repo: &Path, arguments: &[&str]) -> String {
    let output = quoin(home, repo, arguments);
    let errors = stderr(&output);
    assert_eq!(
        output.status.code(),
        Some(0),
        "quoin {arguments:?}: {errors}"
    );
    errors
}

fn records(home: &Path) -> Vec<Value> {
    let text = std::fs::read_to_string(home.join("filament/registry.json")).unwrap();
    serde_json::from_str::<Value>(&text).unwrap()["plugins"]
        .as_array()
        .unwrap()
        .clone()
}

fn record_of(home: &Path, name: &str) -> Value {
    let records = records(home);
    let found = records.iter().find(|record| record["name"] == name);
    found.unwrap_or_else(|| panic!("{name}")).clone()
}

fn record_arguments(results: &str) -> [&str; 12] {
    [
        "evidence",
        "record",
        "--repo",
        ".",
        "--suite",
        "SUITE-1",
        "--tool",
        "custom 1.0.0",
        "--results",
        results,
        "--timestamp",
        "2026-11-23T00:00:00Z",
    ]
}

#[trace("FR-212-AC-17", "FR-212-AC-19", "FR-212-AC-20")]
#[test]
fn an_upgrade_from_quoin_0_46_0_moves_every_default_module_to_its_pin() {
    let (home, repo) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (home, repo) = (home.path(), repo.path());
    std::fs::create_dir_all(repo.join("spec")).unwrap();
    crate::suite_registry::declare_suites(repo, &["SUITE-1"]);
    std::fs::write(repo.join("spec/FR-001-payloads.md"), SPEC).unwrap();
    let results = home.join("results.json");
    std::fs::write(&results, RESULTS).unwrap();
    let results = results.display().to_string();

    let own = format!(
        "path:{}",
        quire_fixtures::module_ok_dir()
            .canonicalize()
            .unwrap()
            .display()
    );
    let old = [&["module", "install"][..], &OLD_DEFAULTS[..]].concat();
    run(home, repo, &old);
    run(home, repo, &["module", "install", &own]);
    let mine = record_of(home, OWN);

    let errors = run(home, repo, &["module", "ensure-defaults"]);
    assert!(!errors.contains("QM032"), "{errors}");
    let manifest = MarketplaceManifest::from_yaml(DEFAULT_MODULES).unwrap();
    for entry in manifest.enabled_entries() {
        let record = record_of(home, entry.name.as_str());
        assert_eq!(
            record["ref"].as_str(),
            entry.source.requested_ref(),
            "{}",
            entry.name
        );
    }
    assert_eq!(
        records(home).len(),
        manifest.enabled_entries().count() + 1,
        "a module of the old set is left"
    );
    assert_eq!(record_of(home, OWN), mine);
    run(home, repo, &["module", "doctor"]);
    run(home, repo, &record_arguments(&results));
    let audit = quoin(home, repo, &["evidence", "audit", "--repo", "."]);
    assert!(!stderr(&audit).contains("QQ-1022"), "{}", stderr(&audit));

    // The state that an upgrade left before: the modules that are pinned to a
    // commit stayed at their old release, beside the new ones.
    let behind: Vec<&str> = manifest
        .enabled_entries()
        .filter(|entry| CommitSha::new(entry.source.requested_ref().unwrap()).is_ok())
        .map(|entry| {
            let place = format!("/{}//", entry.name);
            *OLD_DEFAULTS
                .iter()
                .find(|source| source.contains(&place))
                .unwrap()
        })
        .collect();
    if behind.is_empty() {
        return;
    }
    run(
        home,
        repo,
        &[&["module", "install"][..], &behind[..]].concat(),
    );
    let repair = format!(
        "run `quoin module ensure-defaults --config-root {}`",
        home.display()
    );
    let audit = ["evidence", "audit", "--repo", "."];
    for arguments in [&record_arguments(&results)[..], &audit[..]] {
        let output = quoin(home, repo, arguments);
        let errors = stderr(&output);
        assert_ne!(output.status.code(), Some(0), "{arguments:?}: {errors}");
        assert!(errors.contains("QQ-1022"), "{arguments:?}: {errors}");
        assert!(errors.contains(&repair), "{arguments:?}: {errors}");
    }
    run(home, repo, &["module", "ensure-defaults"]);
    run(home, repo, &record_arguments(&results));
}
