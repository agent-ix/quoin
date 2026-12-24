// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The repair commands that `quoin module doctor` prints run against a damaged
//! install, and repair it (FR-017, FR-212).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use std::path::Path;
use std::process::{Command, Output};

use ix_trace_rs::trace;
use serde_json::Value;

const FIRST: &str = "spec-objects-safety";
const SECOND: &str = "spec-objects-product-strategy";

fn quoin(home: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_quoin"))
        .args(arguments)
        .env("IX_HOME", home)
        .env_remove("IX_CONFIG_ROOT")
        .env_remove("IX_FILAMENT_MODULES_PATH")
        .env_remove("IX_SCHEMA_PATH")
        .output()
        .expect("the native quoin binary runs")
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn run(home: &Path, arguments: &[&str]) {
    let output = quoin(home, arguments);
    assert_eq!(
        output.status.code(),
        Some(0),
        "quoin {arguments:?}: {}",
        stderr(&output)
    );
}

fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), &target).unwrap();
        }
    }
}

/// A copy of `installed` whose registry records the folders of the copy.
fn copy_of(installed: &Path) -> tempfile::TempDir {
    let home = tempfile::tempdir().unwrap();
    copy_tree(&installed.join("filament"), &home.path().join("filament"));
    let registry = home.path().join("filament/registry.json");
    let text = std::fs::read_to_string(&registry).unwrap().replace(
        &installed.join("filament").display().to_string(),
        &home.path().join("filament").display().to_string(),
    );
    std::fs::write(registry, text).unwrap();
    home
}

fn records(home: &Path) -> Vec<Value> {
    let text = std::fs::read_to_string(home.join("filament/registry.json")).unwrap();
    serde_json::from_str::<Value>(&text).unwrap()["plugins"]
        .as_array()
        .unwrap()
        .clone()
}

fn manifest_of(home: &Path, name: &str) -> std::path::PathBuf {
    home.join("filament/modules")
        .join(name)
        .join("manifest.yaml")
}

fn lose(home: &Path, names: &[&str]) {
    for name in names {
        std::fs::remove_dir_all(home.join("filament/modules").join(name)).unwrap();
    }
}

/// Record `name` as installed at an older release.
fn make_stale(home: &Path, name: &str) {
    let mut plugins = records(home);
    let record = plugins
        .iter_mut()
        .find(|record| record["name"] == name)
        .unwrap();
    record["ref"] = "v0.0.1".into();
    let registry = serde_json::json!({ "schemaVersion": 1, "plugins": plugins });
    std::fs::write(home.join("filament/registry.json"), registry.to_string()).unwrap();
}

/// Each different `quoin module` command that the doctor prints, in order.
fn printed_commands(home: &Path) -> Vec<Vec<String>> {
    let text = stderr(&quoin(home, &["module", "doctor"]));
    let mut commands: Vec<Vec<String>> = Vec::new();
    for quoted in text.split('`').skip(1).step_by(2) {
        let Some(arguments) = quoted.strip_prefix("quoin ") else {
            continue;
        };
        let arguments: Vec<String> = arguments
            .split_whitespace()
            .map(|word| word.trim_matches('\'').to_owned())
            .collect();
        if !commands.contains(&arguments) {
            commands.push(arguments);
        }
    }
    commands
}

fn words(arguments: &[String]) -> Vec<&str> {
    arguments.iter().map(String::as_str).collect()
}

/// Run the printed repairs in order; a removal is the other choice, not a repair.
fn repair(home: &Path, shape: &str) {
    let before = records(home).len();
    let commands = printed_commands(home);
    assert!(!commands.is_empty(), "{shape}: no command is printed");
    for command in commands.iter().filter(|command| command[1] != "remove") {
        let output = quoin(home, &words(command));
        assert_eq!(
            output.status.code(),
            Some(0),
            "{shape}: quoin {command:?}: {}",
            stderr(&output)
        );
    }
    assert_eq!(records(home).len(), before, "{shape}");
    for record in records(home) {
        let name = record["name"].as_str().unwrap();
        assert!(manifest_of(home, name).is_file(), "{shape}: {name}");
    }
    let doctor = quoin(home, &["module", "doctor"]);
    let errors = stderr(&doctor);
    assert_eq!(doctor.status.code(), Some(0), "{shape}: {errors}");
    assert!(!errors.contains("QM03"), "{shape}: {errors}");
}

/// Run each printed removal on its own copy of the damaged home.
fn remove_each(damaged: &Path, shape: &str) {
    let removals: Vec<Vec<String>> = printed_commands(damaged)
        .into_iter()
        .filter(|command| command[1] == "remove")
        .collect();
    assert!(!removals.is_empty(), "{shape}: no removal is printed");
    for command in removals {
        let home = copy_of(damaged);
        let mut arguments = words(&command);
        let root = home.path().display().to_string();
        *arguments.last_mut().unwrap() = &root;
        run(home.path(), &arguments);
        assert!(
            records(home.path())
                .iter()
                .all(|record| record["name"] != command[2].as_str()),
            "{shape}: {command:?}"
        );
    }
}

#[trace("FR-017-AC-4", "FR-212-AC-16")]
#[test]
fn the_printed_repairs_bring_back_the_modules_that_are_gone() {
    let installed = tempfile::tempdir().unwrap();
    run(installed.path(), &["module", "ensure-defaults"]);

    let two = copy_of(installed.path());
    lose(two.path(), &[FIRST, SECOND]);
    remove_each(two.path(), "two gone");
    repair(two.path(), "two gone");

    let one = copy_of(installed.path());
    lose(one.path(), &[FIRST]);
    remove_each(one.path(), "one gone");
    repair(one.path(), "one gone");

    let stale = copy_of(installed.path());
    lose(stale.path(), &[FIRST]);
    // One whose pin is a release and one whose pin is a commit.
    make_stale(stale.path(), "spec-artifacts-iso");
    make_stale(stale.path(), "spec-artifacts-process");
    repair(stale.path(), "one gone beside stale ones");

    let own = copy_of(installed.path());
    let source = tempfile::tempdir().unwrap();
    copy_tree(&quire_fixtures::module_ok_dir(), source.path());
    let argument = format!("path:{}", source.path().canonicalize().unwrap().display());
    run(own.path(), &["module", "install", &argument]);
    lose(own.path(), &[FIRST, "spec-objects-fixture"]);
    repair(own.path(), "a default one and another one gone");
}
