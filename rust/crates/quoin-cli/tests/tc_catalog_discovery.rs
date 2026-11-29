// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `quoin catalog` over modules the test writes. These tests are also part of
//! the self-test runner (FR-235), so they use no library crate and no fixture
//! from the source tree.

#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "test assertions deliberately panic to report a failed command contract"
)]

mod installed_binary;

use ix_trace_rs::trace;
use std::fs;
use std::path::Path;
use std::process::{Command, Output};

/// The registry of an `IX_HOME` that already holds the default modules.
const DEFAULTS_REGISTRY: &str =
    include_str!("fixtures/retained-catalog/ix-home/filament/registry.json");

/// Make `home` hold the default modules, so that catalog access, which
/// installs any that are missing, makes no network request.
fn install_default_modules(home: &Path) {
    let filament = home.join("filament");
    let registry: serde_json::Value =
        serde_json::from_str(DEFAULTS_REGISTRY).expect("registry JSON");
    for plugin in registry["plugins"].as_array().expect("registered modules") {
        let name = plugin["name"].as_str().expect("module name");
        let module = filament.join("modules").join(name);
        fs::create_dir_all(&module).expect("module directory");
        fs::write(module.join("manifest.yaml"), format!("name: {name}\n")).expect("manifest");
    }
    fs::write(filament.join("registry.json"), DEFAULTS_REGISTRY).expect("registry");
}

fn invoke_with_modules(home: &Path, modules: &Path, arguments: &[&str]) -> Output {
    install_default_modules(home);
    Command::new(installed_binary::quoin_binary())
        .args(arguments)
        .env("IX_HOME", home)
        .env("QUOIN_MODULE_PATHS", modules)
        .output()
        .expect("the native quoin binary runs")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// The shipped command, rather than the retired protocol executable, discovers
/// one nested module root and preserves its declared artifact projection.
#[trace("FR-099-AC-3")]
#[test]
fn tc_521_catalog_list_discovers_a_nested_module_through_the_shipped_binary() {
    let scratch = tempfile::tempdir().expect("scratch directory is created");
    let home = scratch.path().join("ix-home");
    let candidates = scratch.path().join("candidates");
    fs::create_dir_all(candidates.join("00-not-a-module")).expect("empty sibling");
    let module = candidates.join("01-catalog-fixture");
    fs::create_dir_all(module.join("skeletons")).expect("module skeletons");
    fs::write(
        module.join("manifest.yaml"),
        "name: catalog-fixture\nversion: 1.0.0\nartifact_types:\n  - name: FR\n    frontmatter_schema_ref: schemas/fr.json\nobject_types:\n  - name: entity\n    data_schema: {type: object}\n",
    )
    .expect("manifest writes");
    fs::write(module.join("skeletons/FR.md"), "# FR\n").expect("skeleton writes");

    let output = invoke_with_modules(&home, &candidates, &["catalog", "list", "--json"]);
    assert!(output.status.success(), "stderr: {}", text(&output.stderr));
    let catalog: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("catalog JSON is emitted");
    assert_eq!(
        catalog.pointer("/modules/0/name"),
        Some(&serde_json::json!("catalog-fixture"))
    );
    assert_eq!(
        catalog.pointer("/entries/0/name"),
        Some(&serde_json::json!("FR"))
    );
    assert_eq!(
        catalog.pointer("/entries/0/skeletonPath"),
        Some(&serde_json::json!(
            module.join("skeletons/FR.md").to_string_lossy()
        ))
    );
}

/// Candidate discovery preserves the lexical symlink root the operator passed.
#[trace("FR-099", "FR-102")]
#[cfg(unix)]
#[test]
fn tc_521_catalog_list_preserves_a_symlink_candidate_path() {
    use std::os::unix::fs::symlink;

    let scratch = tempfile::tempdir().expect("scratch directory is created");
    let home = scratch.path().join("ix-home");
    let target = scratch.path().join("actual-module");
    fs::create_dir_all(&target).expect("target module directory");
    fs::write(target.join("manifest.yaml"), "name: linked\n").expect("manifest writes");
    let visible = scratch.path().join("visible-module");
    symlink(&target, &visible).expect("candidate symlink");

    let output = invoke_with_modules(&home, &visible, &["catalog", "list", "--json"]);
    assert!(output.status.success(), "stderr: {}", text(&output.stderr));
    let catalog: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("catalog JSON is emitted");
    assert_eq!(
        catalog.pointer("/modules/0/root"),
        Some(&serde_json::json!(visible.to_string_lossy()))
    );
}

/// `catalog methods` merges the declared methods first-wins, keeps their
/// applicability rules, reports the colliding id and treats a module without a
/// catalog as declaring nothing.
#[trace("FR-031-AC-1")]
#[test]
fn tc_521_catalog_methods_preserves_first_wins_data() {
    let scratch = tempfile::tempdir().expect("scratch directory is created");
    let home = scratch.path().join("ix-home");
    let manifests = [
        (
            "first",
            "name: first\nverification_catalog:\n  analysis:\n    name: First analysis\n    class: Analysis\n    definition: inspect\n    applicability:\n      object_type: [risk]\n",
        ),
        (
            "second",
            "name: second\nverification_catalog:\n  analysis:\n    name: Second analysis\n    class: Test\n    definition: execute\n",
        ),
        ("silent", "name: silent\n"),
    ];
    let modules = manifests.map(|(name, manifest)| {
        let module = scratch.path().join(name);
        fs::create_dir_all(&module).expect("module directory");
        fs::write(module.join("manifest.yaml"), manifest).expect("manifest writes");
        module
    });
    let paths = std::env::join_paths(modules).expect("module paths");

    let output = invoke_with_modules(&home, Path::new(&paths), &["catalog", "methods", "--json"]);
    assert!(output.status.success(), "stderr: {}", text(&output.stderr));
    let catalog: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("method JSON is emitted");
    assert_eq!(
        catalog,
        serde_json::json!({
            "methods": [{
                "id": "analysis",
                "moduleName": "first",
                "name": "First analysis",
                "class": "Analysis",
                "definition": "inspect",
                "applicability": {"object_type": ["risk"]},
                "tooling": [],
            }],
            "duplicates": [{"id": "analysis", "modules": ["first", "second"]}],
            "unreadable": [],
        })
    );
}
