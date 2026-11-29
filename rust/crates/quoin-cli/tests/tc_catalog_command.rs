// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Native command-path coverage for the retained catalog fixture.

#![allow(
    clippy::expect_used,
    reason = "test assertions deliberately panic to report a failed command contract"
)]

use ix_trace_rs::trace;
use std::fs;
use std::path::Path;
use std::process::{Command, Output};

fn copy_tree(source: &Path, destination: &Path) -> std::io::Result<()> {
    fs::create_dir_all(destination)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let destination = destination.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_tree(&entry.path(), &destination)?;
        } else {
            fs::copy(entry.path(), destination)?;
        }
    }
    Ok(())
}

fn retained_home() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/retained-catalog/ix-home")
}

/// A real, on-disk semantic contract root for `QUOIN_SEMANTIC_ROOT`, so these
/// tests exercise the override path deliberately rather than always falling
/// through to the binary's own per-`IX_HOME` auto-materialization. Built once
/// per test process from the same embedded bytes `quoin-semantic`'s `build.rs`
/// compiles in (PLAT-887 de-vendoring) -- not read from a source-tree
/// `src/semantic`, which no longer exists.
fn semantic_root() -> &'static Path {
    static ROOT: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
    ROOT.get_or_init(|| {
        let root = std::env::temp_dir().join(format!(
            "quoin-cli-tc-catalog-semantic-{}",
            std::process::id()
        ));
        quoin_semantic::materialize_embedded_contract(&root)
            .expect("the embedded semantic contract materializes");
        root
    })
}

fn invoke(home: &Path, arguments: &[&str]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_quoin"));
    command
        .args(arguments)
        .env("IX_HOME", home)
        .env("QUOIN_SEMANTIC_ROOT", semantic_root());
    command.output().expect("the native quoin binary runs")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).expect("the native shell emits UTF-8")
}

/// The frozen catalog fixture is copied before invocation because catalog access
/// reconciles defaults. The native command must retain the old shell's JSON
/// and human listing shapes without mutating migration evidence in place. This
/// fixture is copied before invocation, so its contract is the listed modules
/// with no artifact entries.
#[trace("FR-102-AC-1")]
#[test]
fn tc_1650_catalog_list_replays_the_retained_fixture_in_json_and_human_forms() {
    let scratch = tempfile::tempdir().expect("scratch directory is created");
    let home = scratch.path().join("ix-home");
    copy_tree(&retained_home(), &home).expect("retained fixture is copied");

    let json = invoke(&home, &["catalog", "list", "--json"]);
    assert!(json.status.success(), "stderr: {}", text(&json.stderr));
    assert_eq!(json.stderr.len(), 0);
    let catalog: serde_json::Value =
        serde_json::from_slice(&json.stdout).expect("catalog JSON is emitted");
    let modules = catalog
        .get("modules")
        .and_then(serde_json::Value::as_array)
        .expect("catalog JSON names its modules");
    assert_eq!(modules.len(), 10, "all complete fixture modules are listed");
    assert!(
        catalog
            .get("entries")
            .and_then(serde_json::Value::as_array)
            .is_some_and(Vec::is_empty),
        "minimal manifests declare no artifact or object entries"
    );

    let human = invoke(&home, &["catalog", "list"]);
    assert!(human.status.success(), "stderr: {}", text(&human.stderr));
    assert_eq!(human.stderr.len(), 0);
    assert!(
        text(&human.stdout).contains("engineering-assurance@unknown"),
        "human listing includes the complete fixture modules"
    );
}

/// A released Quoin default set must install into an empty home and validate
/// as one catalog with separate artifact and object namespaces.
#[trace("FR-099-AC-12")]
#[test]
fn tc_1822_clean_home_default_modules_pass_catalog_validation() {
    let scratch = tempfile::tempdir().expect("clean-home fixture is created");
    let home = scratch.path().join("home");
    fs::create_dir_all(&home).expect("clean home is created");
    let ix_home = home.join(".ix");
    let binary = env!("CARGO_BIN_EXE_quoin");

    let installed = Command::new(binary)
        .args(["module", "ensure-defaults"])
        .env("HOME", &home)
        .env("USERPROFILE", &home)
        .env("IX_HOME", &ix_home)
        .env_remove("QUOIN_MODULE_PATHS")
        .current_dir(&home)
        .output()
        .expect("the native binary installs the pinned default modules");
    assert_eq!(
        installed.status.code(),
        Some(0),
        "{}",
        text(&installed.stderr)
    );

    let validated = Command::new(binary)
        .args(["catalog", "validate", "--json", "--no-project-config"])
        .env("HOME", &home)
        .env("USERPROFILE", &home)
        .env("IX_HOME", &ix_home)
        .env_remove("QUOIN_MODULE_PATHS")
        .current_dir(&home)
        .output()
        .expect("the native binary validates the clean default catalog");
    assert_eq!(
        validated.status.code(),
        Some(0),
        "{}",
        text(&validated.stderr)
    );
    let report: serde_json::Value =
        serde_json::from_slice(&validated.stdout).expect("catalog validation emits JSON");
    assert_eq!(report.get("modules"), Some(&serde_json::json!(9)));
    assert_eq!(report.get("ok"), Some(&serde_json::json!(true)));
    assert_eq!(report.get("duplicates"), Some(&serde_json::json!([])));
}

/// Bare `quoin catalog` (and `quoin catalog --json`) defaults to `list` and
/// must not panic on the group-level `--json` flag (PLAT-1167).
#[trace("FR-099", "FR-102")]
#[test]
fn plat_1167_bare_catalog_defaults_to_list_without_panicking() {
    let scratch = tempfile::tempdir().expect("scratch directory is created");
    let home = scratch.path().join("ix-home");
    copy_tree(&retained_home(), &home).expect("retained fixture is copied");

    let human = invoke(&home, &["catalog"]);
    assert!(human.status.success(), "stderr: {}", text(&human.stderr));
    assert_eq!(human.stderr.len(), 0);

    let json = invoke(&home, &["catalog", "--json"]);
    assert!(json.status.success(), "stderr: {}", text(&json.stderr));
    let catalog: serde_json::Value =
        serde_json::from_slice(&json.stdout).expect("catalog JSON is emitted");
    assert!(catalog.get("modules").is_some());
}
