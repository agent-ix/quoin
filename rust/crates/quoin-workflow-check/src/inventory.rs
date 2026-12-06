// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Keep default integration tests in a single executable per crate.

use std::{fs, path::Path, process::Command};

use crate::Result;

pub(crate) fn run(repo: &str) -> Result<()> {
    let root = Path::new(repo);
    let output = Command::new("cargo")
        .args(["metadata", "--no-deps", "--locked", "--format-version", "1"])
        .current_dir(root.join("rust"))
        .output()
        .map_err(|error| error.to_string())?;
    super::require(
        output.status.success(),
        String::from_utf8_lossy(&output.stderr),
    )?;
    let metadata: serde_json::Value =
        serde_json::from_slice(&output.stdout).map_err(|error| error.to_string())?;
    let packages = metadata
        .get("packages")
        .and_then(serde_json::Value::as_array)
        .ok_or("Cargo metadata has no package inventory")?;
    let configured = fs::read_to_string(root.join("rust/crates/quoin-cli/selftest-tests.txt"))
        .map_err(|error| error.to_string())?;
    let runner_targets: Vec<_> = configured
        .lines()
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| line.split_whitespace().next())
        .collect();
    for package in packages {
        let name = package
            .get("name")
            .and_then(serde_json::Value::as_str)
            .ok_or("package name missing")?;
        let targets = package
            .get("targets")
            .and_then(serde_json::Value::as_array)
            .ok_or("package targets missing")?;
        for target in targets {
            if !target
                .get("kind")
                .and_then(serde_json::Value::as_array)
                .is_some_and(|kinds| kinds.iter().any(|kind| kind == "test"))
            {
                continue;
            }
            let target_name = target
                .get("name")
                .and_then(serde_json::Value::as_str)
                .ok_or("target name missing")?;
            let path = target
                .get("src_path")
                .and_then(serde_json::Value::as_str)
                .ok_or("target source missing")?;
            let feature_gated = target
                .get("required-features")
                .and_then(serde_json::Value::as_array)
                .is_some_and(|features| !features.is_empty());
            let allowed = (target_name == "integration"
                && Path::new(path).ends_with("tests/integration/main.rs"))
                || feature_gated
                || (name == "quoin-cli" && runner_targets.contains(&target_name));
            super::require(
                allowed,
                format!(
                    "{name}::{target_name}: put default tests under tests/integration/main.rs; only feature-gated or packaged self-test targets may remain separate"
                ),
            )?;
        }
    }
    Ok(())
}
