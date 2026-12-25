// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `quoin module doctor` and `quoin catalog validate` warn when an installed
//! default module is not at the CLI's pin (FR-212).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use ix_trace_rs::trace;
use std::process::{Command, Output};

const DEFAULT_MODULES: &str = include_str!("../../../../../default-modules.yaml");
const LAGGING_MODULE: &str = "spec-artifacts-iso";

/// The ref the manifest pins `LAGGING_MODULE` to.
fn pinned_ref() -> String {
    let manifest = quoin_modules::MarketplaceManifest::from_yaml(DEFAULT_MODULES).unwrap();
    manifest
        .entries
        .iter()
        .find(|entry| entry.name.as_str() == LAGGING_MODULE)
        .and_then(|entry| entry.source.requested_ref())
        .unwrap()
        .to_owned()
}

fn home_with_lagging_module_at(lagging_ref: Option<&str>) -> tempfile::TempDir {
    home_with_module_at(LAGGING_MODULE, lagging_ref)
}

/// An `IX_HOME` whose registry records every default module as installed at
/// its pin, except `lagging_module`, installed at `lagging_ref` (or with no
/// ref). Each module directory is materialized so reconcile does no network
/// work while the test checks lag reporting.
fn home_with_module_at(lagging_module: &str, lagging_ref: Option<&str>) -> tempfile::TempDir {
    let home = tempfile::tempdir().unwrap();
    let manifest = quoin_modules::MarketplaceManifest::from_yaml(DEFAULT_MODULES).unwrap();
    let modules = home.path().join("filament").join("modules");
    let mut plugins = Vec::new();
    for entry in &manifest.entries {
        let dir = modules.join(entry.name.as_str());
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("manifest.yaml"),
            format!(
                "name: {}\nversion: 1.0.0\nartifact_types:\n  - name: {}\n",
                entry.name, entry.name
            ),
        )
        .unwrap();
        if entry.source.git_url().is_some() {
            std::fs::write(dir.join(".quoin-materialize-complete"), "").unwrap();
        }
        let mut record = serde_json::Map::from_iter([
            ("name".to_owned(), serde_json::json!(entry.name)),
            ("source".to_owned(), serde_json::json!(entry.source)),
            ("resolvedPath".to_owned(), serde_json::json!(dir)),
            ("targetPath".to_owned(), serde_json::json!(dir)),
            (
                "installedAt".to_owned(),
                serde_json::json!("2026-01-01T00:00:00Z"),
            ),
        ]);
        let reference = if entry.name.as_str() == lagging_module {
            lagging_ref.map(str::to_owned)
        } else {
            entry.source.requested_ref().map(str::to_owned)
        };
        if let Some(reference) = reference {
            record.insert("ref".to_owned(), reference.into());
        }
        plugins.push(record);
    }
    let registry = serde_json::json!({ "schemaVersion": 1, "plugins": plugins });
    std::fs::write(
        home.path().join("filament").join("registry.json"),
        registry.to_string(),
    )
    .unwrap();
    home
}

fn quoin(home: &tempfile::TempDir, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_quoin"))
        .args(arguments)
        .env("IX_HOME", home.path())
        .output()
        .expect("the native quoin binary runs")
}

#[test]
#[trace("FR-212-AC-1", "FR-212-AC-5")]
fn doctor_warns_for_an_older_module_summarises_and_exits_zero() {
    let home = home_with_lagging_module_at(Some("v0.0.1"));
    let output = quoin(&home, &["module", "doctor"]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "{stderr}");
    assert!(stdout.contains("1 installed module(s) not at"), "{stdout}");
    assert!(stderr.contains(LAGGING_MODULE), "{stderr}");
    assert!(stderr.contains("v0.0.1"), "{stderr}");
    assert!(stderr.contains(&pinned_ref()), "{stderr}");
    assert!(stderr.contains("QM032_MODULE_LAGS_PIN"), "{stderr}");
    assert!(
        !stderr.contains(&format!("quoin module remove {LAGGING_MODULE}")),
        "the repair should not require removing a module first: {stderr}"
    );
    assert!(stderr.contains("quoin module ensure-defaults"), "{stderr}");
}

/// Covers each default module whose pin is a commit now.
#[test]
#[trace("FR-212-AC-15")]
fn an_install_that_a_commit_pin_left_behind_is_named_with_the_command_to_move_it() {
    let manifest = quoin_modules::MarketplaceManifest::from_yaml(DEFAULT_MODULES).unwrap();
    for entry in manifest.enabled_entries() {
        let pin = entry.source.requested_ref().unwrap();
        if quoin_modules::CommitSha::new(pin).is_err() {
            continue;
        }
        let name = entry.name.as_str();
        let home = home_with_module_at(name, Some("v999.0.0"));
        let registry = home.path().join("filament/registry.json");
        let before = std::fs::read(&registry).unwrap();
        for subcommand in ["ensure-defaults", "doctor"] {
            let output = quoin(&home, &["module", subcommand]);
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert_eq!(output.status.code(), Some(0), "{stderr}");
            assert_eq!(
                stderr.matches("QM032_MODULE_LAGS_PIN").count(),
                1,
                "{stderr}"
            );
            assert!(
                stderr.contains(&format!("{name} is at v999.0.0")),
                "{stderr}"
            );
            assert!(stderr.contains(pin), "{stderr}");
            let root = home.path().display();
            let source = entry.source.install_arg().unwrap();
            assert_eq!(
                quoin_modules::parse_source_arg(&source).unwrap(),
                entry.source
            );
            let repair = format!("`quoin module install {source} --config-root {root}`");
            assert!(stderr.contains(&repair), "{stderr}");
        }
        assert_eq!(std::fs::read(&registry).unwrap(), before);
    }
}

/// Covers each default module whose pin is a commit now.
#[test]
#[trace("FR-212-AC-17")]
fn doctor_names_ensure_defaults_for_a_release_that_a_commit_pin_contains() {
    let manifest = quoin_modules::MarketplaceManifest::from_yaml(DEFAULT_MODULES).unwrap();
    for entry in manifest.enabled_entries() {
        let Some(follows) = entry.follows_release.as_deref() else {
            continue;
        };
        for installed in ["v0.0.1", follows] {
            let home = home_with_module_at(entry.name.as_str(), Some(installed));
            let output = quoin(&home, &["module", "doctor"]);
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert_eq!(output.status.code(), Some(0), "{stderr}");
            for part in [
                &format!("{} is at {installed}, older than", entry.name),
                entry.source.requested_ref().unwrap(),
                &repair(&home, "ensure-defaults"),
            ] {
                assert!(stderr.contains(part), "{part} is not in {stderr}");
            }
        }
    }
}

/// One module whose pin is a release and one whose pin can be a commit.
#[test]
#[trace("FR-212-AC-18")]
fn a_module_from_another_source_stays_and_is_named_with_the_command_to_replace_it() {
    let manifest = quoin_modules::MarketplaceManifest::from_yaml(DEFAULT_MODULES).unwrap();
    for name in [LAGGING_MODULE, MISSING_MODULE] {
        let entry = manifest
            .entries
            .iter()
            .find(|entry| entry.name.as_str() == name)
            .unwrap();
        for (source, reference) in [
            (serde_json::json!({ "type": "path", "path": "/mine" }), None),
            (
                serde_json::json!({ "type": "github", "repo": "someone/fork", "ref": "v0.0.1" }),
                Some("v0.0.1"),
            ),
        ] {
            let home = home_with_module_at(name, reference);
            edit_registry(&home, |plugins| {
                let module = plugins.iter_mut().find(|plugin| plugin["name"] == name);
                module.unwrap()["source"] = source.clone();
            });
            let registry = home.path().join("filament/registry.json");
            let before = std::fs::read(&registry).unwrap();
            let output = quoin(&home, &["module", "ensure-defaults"]);
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert_eq!(output.status.code(), Some(0), "{stderr}");
            assert_eq!(
                stderr.matches("QM032_MODULE_LAGS_PIN").count(),
                1,
                "{stderr}"
            );
            let install = format!("install {}", entry.source.install_arg().unwrap());
            for part in ["from another source", &repair(&home, &install)] {
                assert!(stderr.contains(part), "{part} is not in {stderr}");
            }
            assert_eq!(std::fs::read(&registry).unwrap(), before);
        }
    }
}

/// A declaration of the old module names a type that no module has.
#[test]
#[trace("FR-212-AC-20")]
fn a_stop_for_dropped_declarations_names_the_module_that_is_not_at_its_pin() {
    stop_names_the_module(MISSING_MODULE, "v0.0.1", "is at v0.0.1", "ensure-defaults");
    let manifest = quoin_modules::MarketplaceManifest::from_yaml(DEFAULT_MODULES).unwrap();
    let entry = manifest
        .entries
        .iter()
        .find(|entry| entry.name.as_str() == LAGGING_MODULE)
        .unwrap();
    let install = format!("install {}", entry.source.install_arg().unwrap());
    let state = format!("is at v999.0.0, newer than the pinned {}", pinned_ref());
    stop_names_the_module(LAGGING_MODULE, "v999.0.0", &state, &install);
}

/// Record and audit with `name` installed at `reference`, with a declaration that
/// does not load. Each error says `state` of the module and names `command`.
fn stop_names_the_module(name: &str, reference: &str, state: &str, command: &str) {
    let home = home_with_module_at(name, Some(reference));
    std::fs::write(
        installed_folder(&home, name).join("manifest.yaml"),
        format!(
            "name: {name}\nversion: 1.0.0\ndescription: Fixture\nartifact_types:\n  - name: FR\n    grammar_ref: iso-spec-core\n    defaults:\n      id_pattern: FR-{{next:03d}}\ntraceability:\n  flow_rules:\n    - name: bad\n      subject: [nowhere]\n      match: [{{path: [], field: id, present: true}}]\n      check: bad-check\n      rationale: Names a type that no module has.\n  trace_targets:\n    - name: acceptance-criterion\n      archetype: FR\n      section: Acceptance Criteria\n      id_column: ID\n"
        ),
    )
    .unwrap();
    let repo = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(repo.path().join("spec")).unwrap();
    crate::suite_registry::declare_suites(repo.path(), &["SUITE-1"]);
    let results = home.path().join("results.json");
    std::fs::write(
        &results,
        r#"{"entries":[{"symbol":"a","outcome":"pass","traceIds":["FR-001-AC-1"]}]}"#,
    )
    .unwrap();
    let record = [
        "evidence",
        "record",
        "--repo",
        ".",
        "--suite",
        "SUITE-1",
        "--tool",
        "custom 1.0.0",
        "--results",
        results.to_str().unwrap(),
        "--timestamp",
        "2026-11-23T00:00:00Z",
    ];
    for arguments in [&record[..], &["evidence", "audit", "--repo", "."][..]] {
        let output = Command::new(env!("CARGO_BIN_EXE_quoin"))
            .args(arguments)
            .current_dir(repo.path())
            .env("IX_HOME", home.path())
            .env("GIT_CEILING_DIRECTORIES", repo.path().parent().unwrap())
            .env_remove("IX_FILAMENT_MODULES_PATH")
            .env_remove("IX_SCHEMA_PATH")
            .output()
            .expect("the native quoin binary runs");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(2), "{arguments:?}: {stderr}");
        for part in [
            "QQ-1022",
            &format!("installed module {name} {state}"),
            &repair(&home, command),
        ] {
            assert!(
                stderr.contains(part),
                "{arguments:?}: {part} is not in {stderr}"
            );
        }
    }
}

#[test]
#[trace("FR-212-AC-3")]
fn doctor_warns_when_the_installed_ref_is_a_branch() {
    let home = home_with_lagging_module_at(Some("main"));
    let output = quoin(&home, &["module", "doctor"]);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "{stderr}");
    assert!(stderr.contains("not at the pinned release"), "{stderr}");
    assert!(stderr.contains(LAGGING_MODULE), "{stderr}");
    assert!(stderr.contains("main"), "{stderr}");
    assert!(stderr.contains(&pinned_ref()), "{stderr}");
}

#[test]
#[trace("FR-212-AC-3")]
fn doctor_warns_when_the_installed_module_records_no_ref() {
    let home = home_with_lagging_module_at(None);
    let output = quoin(&home, &["module", "doctor"]);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "{stderr}");
    assert!(stderr.contains("no recorded ref"), "{stderr}");
    assert!(stderr.contains(LAGGING_MODULE), "{stderr}");
}

#[test]
#[trace("FR-212-AC-2")]
fn doctor_is_silent_when_every_module_is_at_its_pin() {
    let home = home_with_lagging_module_at(Some(&pinned_ref()));
    let output = quoin(&home, &["module", "doctor"]);
    assert_eq!(output.status.code(), Some(0));
    assert!(
        output.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
#[trace("FR-212-AC-6")]
fn catalog_validate_warns_and_still_exits_zero() {
    let home = home_with_lagging_module_at(Some("v0.0.1"));
    let output = quoin(&home, &["catalog", "validate"]);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "{stderr}");
    assert!(stderr.contains("QM032_MODULE_LAGS_PIN"), "{stderr}");
    assert!(stderr.contains(LAGGING_MODULE), "{stderr}");
}

const MISSING_MODULE: &str = "spec-artifacts-process";

fn installed_folder(home: &tempfile::TempDir, name: &str) -> std::path::PathBuf {
    home.path().join("filament").join("modules").join(name)
}

/// Change the records of the install registry.
fn edit_registry(home: &tempfile::TempDir, edit: impl FnOnce(&mut Vec<serde_json::Value>)) {
    let path = home.path().join("filament").join("registry.json");
    let mut registry: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let plugins = registry.get_mut("plugins").unwrap();
    edit(plugins.as_array_mut().unwrap());
    std::fs::write(path, registry.to_string()).unwrap();
}

/// A repair command as a message prints it: it names the root in use.
fn repair(home: &tempfile::TempDir, command: &str) -> String {
    format!(
        "`quoin module {command} --config-root {}`",
        home.path().display()
    )
}

/// `quoin module doctor` without the module search path of the caller.
fn doctor(home: &tempfile::TempDir, search_path: Option<&std::path::Path>) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_quoin"));
    command
        .args(["module", "doctor"])
        .env("IX_HOME", home.path())
        .env_remove("IX_FILAMENT_MODULES_PATH")
        .env_remove("IX_SCHEMA_PATH");
    if let Some(path) = search_path {
        command.env("IX_FILAMENT_MODULES_PATH", path);
    }
    command.output().expect("the native quoin binary runs")
}

#[test]
#[trace("FR-212-AC-9")]
fn doctor_fails_when_the_folder_of_a_default_module_is_gone() {
    let home = home_with_lagging_module_at(Some(&pinned_ref()));
    let folder = installed_folder(&home, MISSING_MODULE);
    std::fs::remove_dir_all(&folder).unwrap();
    let output = doctor(&home, None);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    assert!(stdout.contains("1 module(s) missing"), "{stdout}");
    assert!(!stdout.contains("are at this CLI's pins"), "{stdout}");
    for part in [
        "QM036_MODULE_MISSING",
        &format!("default module {MISSING_MODULE} is recorded as installed"),
        &folder.display().to_string(),
        &repair(&home, "ensure-defaults"),
        &repair(&home, &format!("remove {MISSING_MODULE}")),
    ] {
        assert!(stderr.contains(part), "{part} is not in {stderr}");
    }
}

#[test]
#[trace("FR-212-AC-10")]
fn doctor_fails_when_a_default_module_was_never_installed() {
    let home = home_with_lagging_module_at(Some(&pinned_ref()));
    std::fs::remove_dir_all(installed_folder(&home, MISSING_MODULE)).unwrap();
    edit_registry(&home, |plugins| {
        plugins.retain(|plugin| plugin["name"] != MISSING_MODULE);
    });
    let output = doctor(&home, None);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    assert!(
        stderr.contains(&format!(
            "default module {MISSING_MODULE} is not installed; run {}",
            repair(&home, "ensure-defaults")
        )),
        "{stderr}"
    );
    assert!(
        stderr.contains(
            "exit code 1 is expected here when you removed it on purpose, and other modules can depend on it"
        ),
        "{stderr}"
    );
    assert!(!stderr.contains("audit"), "it promises something: {stderr}");
}

#[test]
#[trace("FR-212-AC-11")]
fn doctor_fails_when_the_folder_of_another_module_is_gone() {
    let home = home_with_lagging_module_at(Some(&pinned_ref()));
    let folder = installed_folder(&home, "customer-artifacts");
    edit_registry(&home, |plugins| {
        plugins.push(serde_json::json!({
            "name": "customer-artifacts",
            "source": { "type": "path", "path": folder },
            "resolvedPath": folder, "targetPath": folder,
            "installedAt": "2026-01-01T00:00:00Z",
        }));
    });
    let output = doctor(&home, None);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    assert!(
        stderr.contains("module customer-artifacts is recorded as installed"),
        "{stderr}"
    );
    assert!(!stderr.contains("default module customer-artifacts"));
    assert!(stderr.contains(&repair(&home, "install")), "{stderr}");
}

#[test]
#[trace("FR-212-AC-12")]
fn doctor_accepts_a_module_that_the_engine_finds_in_its_search_path() {
    let home = home_with_lagging_module_at(Some(&pinned_ref()));
    std::fs::remove_dir_all(installed_folder(&home, MISSING_MODULE)).unwrap();
    let search_path = tempfile::tempdir().unwrap();
    let module = search_path.path().join(MISSING_MODULE);
    std::fs::create_dir_all(&module).unwrap();
    std::fs::write(
        module.join("manifest.yaml"),
        format!(
            "name: {MISSING_MODULE}\nversion: 1.0.0\ndescription: Fixture\nartifact_types:\n  - name: PLAN\n    grammar_ref: iso-spec-core\n    defaults:\n      id_pattern: PLAN-{{next:03d}}\n"
        ),
    )
    .unwrap();
    let output = doctor(&home, Some(search_path.path()));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "{stderr}");
    assert!(!stderr.contains("QM036_MODULE_MISSING"), "{stderr}");
}

/// The registry of the caller's `IX_HOME` is not the one in use, and a command that
/// left the root out would repair the wrong modules.
#[test]
#[trace("FR-212-AC-14")]
fn the_repair_of_a_lagging_module_names_the_config_root() {
    let home = home_with_lagging_module_at(Some("v0.0.1"));
    let other = tempfile::tempdir().unwrap();
    let root = home.path().to_str().unwrap();
    let output = quoin(&other, &["module", "doctor", "--config-root", root]);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "{stderr}");
    assert!(stderr.contains("QM032_MODULE_LAGS_PIN"), "{stderr}");
    assert!(
        stderr.contains(&repair(&home, "ensure-defaults")),
        "{stderr}"
    );
}
