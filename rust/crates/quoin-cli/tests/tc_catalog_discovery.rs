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
    fs::create_dir_all(module.join("templates")).expect("module templates");
    fs::write(
        module.join("manifest.yaml"),
        "name: catalog-fixture\nversion: 1.0.0\nartifact_types:\n  - name: FR\n    frontmatter_schema_ref: schemas/fr.json\nobject_types:\n  - name: entity\n    data_schema: {type: object}\n",
    )
    .expect("manifest writes");
    fs::write(module.join("templates/FR.md"), "# FR\n").expect("template writes");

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
        catalog.pointer("/entries/0/templatePath"),
        Some(&serde_json::json!(
            module.join("templates/FR.md").to_string_lossy()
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

/// The manifest of a module that the catalog, the method and the completeness
/// readers all report, with `label` in each report.
fn probe_manifest(label: &str) -> String {
    format!(
        "name: probe\n\
         version: {label}\n\
         artifact_types:\n\
         \x20 - name: NFR\n\
         \x20   frontmatter_schema_ref: nfr.json\n\
         verification_catalog:\n\
         \x20 analysis:\n\
         \x20   name: Analysis {label}\n\
         \x20   class: Analysis\n\
         \x20   definition: inspect\n\
         traceability:\n\
         \x20 vocabulary_coverage:\n\
         \x20   - name: qualities-{label}\n\
         \x20     from: NFR\n\
         \x20     field: quality_attribute\n\
         \x20     check: vocabulary-coverage\n"
    )
}

fn write_probe(module: &Path, label: &str) {
    fs::create_dir_all(module).expect("module directory");
    fs::write(module.join("manifest.yaml"), probe_manifest(label)).expect("manifest");
    fs::write(
        module.join("nfr.json"),
        r#"{"properties":{"quality_attribute":{"enum":["security"]}}}"#,
    )
    .expect("schema");
}

/// A module in the staging folder of an install that did not end is not
/// installed: no reader finds it, and `module list` names the folder.
#[trace("FR-019-AC-8")]
#[test]
fn tc_2546_050_no_reader_finds_a_module_that_an_install_left_behind() {
    let scratch = tempfile::tempdir().expect("scratch directory is created");
    let home = scratch.path().join("ix-home");
    let modules = home.join("filament/modules");
    let repo = scratch.path().join("repo");
    fs::create_dir_all(repo.join("spec")).expect("bundle directory");
    install_default_modules(&home);
    write_probe(&modules.join("probe"), "installed");

    let run = |arguments: &[&str]| {
        Command::new(installed_binary::quoin_binary())
            .args(arguments)
            .current_dir(&repo)
            .env("IX_HOME", &home)
            .env_remove("QUOIN_MODULE_PATHS")
            .output()
            .expect("the native quoin binary runs")
    };
    let read = || {
        let commands: [&[&str]; 3] = [
            &["catalog", "list"],
            &["catalog", "methods", "--json"],
            &["completeness", "--json", "--repo", ".", "--bundle", "spec"],
        ];
        commands.map(|arguments| {
            let output = run(arguments);
            assert!(
                output.status.success(),
                "{arguments:?}: {}",
                text(&output.stderr)
            );
            text(&output.stdout)
        })
    };
    let installed = read();
    for report in &installed {
        assert!(report.contains("installed"), "{report}");
    }

    let current = modules.join(".quoin-install/install-1");
    // Earlier releases put the module directly into the state folder, one level
    // below the modules directory, and before `probe` in name order.
    let earlier = modules.join("module-install-AbC123");
    for (folder, state, module) in [
        (&current, "new", "probe"),
        (&current, "previous", "probe"),
        (&current, "refused", "probe"),
        (&earlier, "new", ""),
        (&earlier, "previous", ""),
        (&earlier, "refused", ""),
    ] {
        let left = folder.join(state).join(module);
        write_probe(&left, "leftover");
        assert_eq!(read(), installed, "{}", left.display());

        let listed = run(&["module", "list"]);
        assert!(listed.status.success(), "{}", text(&listed.stderr));
        let warning = text(&listed.stderr);
        for part in [
            "QM034_INSTALL_LEFTOVER",
            &format!("delete {}", folder.display()),
        ] {
            assert!(warning.contains(part), "no {part}: {warning}");
        }
        assert!(left.join("manifest.yaml").is_file(), "nothing removes it");
        fs::remove_dir_all(folder).expect("the folder is deleted by hand");
        assert!(!text(&run(&["module", "list"]).stderr).contains("QM034"));
    }

    // The readers do open a folder of the modules directory and those below it.
    write_probe(&modules.join(".quoin-install/one-level-up"), "leftover");
    for (report, before) in read().iter().zip(&installed) {
        assert_ne!(report, before);
    }
}
