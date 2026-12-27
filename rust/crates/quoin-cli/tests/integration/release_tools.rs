// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Run the external cases in this same integration binary. Keep an outcome
//! even when a tool is absent. Never turn an empty libtest filter into a pass.

#![allow(
    clippy::expect_used,
    reason = "a release probe must identify missing inputs"
)]

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use ix_trace_rs::trace;
use serde_json::json;

fn program(key: &str) -> Result<PathBuf, String> {
    env::var_os(key)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .ok_or_else(|| format!("set {key} to an absolute path"))
}

fn check(path: &Path, expected: &str) -> Result<(), String> {
    let output = Command::new(path)
        .arg("--version")
        .output()
        .map_err(|error| format!("{}: {error}", path.display()))?;
    let version = String::from_utf8_lossy(&output.stdout);
    if !output.status.success()
        || !version
            .split_whitespace()
            .any(|part| part.trim_end_matches(',') == expected)
    {
        return Err(format!(
            "{} needs {expected}, found {version}",
            path.display()
        ));
    }
    Ok(())
}

fn lean_tools(root: &Path) -> Result<(), String> {
    let tool = |name: &str| {
        root.join("bin")
            .join(format!("{name}{}", env::consts::EXE_SUFFIX))
    };
    let checker = tool("leanchecker");
    if !checker.is_file() {
        return Err(format!("missing {}", checker.display()));
    }
    check(&tool("lean"), "4.36.0")?;
    check(&tool("lake"), "4.36.0)")
}

#[trace("FR-240-AC-5")]
#[test]
fn incomplete_lean_installation_names_the_missing_companion() {
    let home = tempfile::tempdir().expect("empty toolchain");
    assert!(lean_tools(home.path()).is_err_and(|error| error.contains("leanchecker")));
}

fn prepare(set: &str, command: &mut Command, home: &Path) -> Result<(&'static str, usize), String> {
    match set {
        "lean" => {
            lean_tools(&program("QUOIN_LEAN_4_36_DIR")?)?;
            Ok(("lean_proof_observation::", 4))
        }
        "filament" => {
            check(&program("FILAMENT_ANALYZE_BIN")?, "6177be3")?;
            check(&program("QUOIN_TEST_ENGINEERING_ASSURANCE")?, "0.20.0")?;
            Ok((
                "tc_ver80_differential_report_command::a_real_run_package_report_is_recorded_and_reaches_the_qualified_record_consumer",
                1,
            ))
        }
        "policy" => {
            check(&program("QUOIN_TEST_ENGINEERING_ASSURANCE")?, "0.20.0")?;
            check(&program("QUOIN_TEST_CEDAR")?, "4.14.1")?;
            check(&program("QUOIN_TEST_CVC5")?, "1.3.1")?;
            Ok(("policy_analysis::real_runner::", 1))
        }
        "reqif" => {
            check(Path::new("quire"), "0.58.0")?;
            // The published CLI predates the 'require' flow rule in Quoin's
            // defaults. Pin its compatible ISO provider closure independently.
            let modules = home.join("filament/modules");
            for (name, revision) in [
                (
                    "spec-artifacts-process",
                    "caa02e57eefd3b8e86de77ca4ff35962a4c1f3c2",
                ),
                (
                    "spec-objects-architecture",
                    "df01e2430759452fdea23ef95cd7e251976719c3",
                ),
                (
                    "spec-artifacts-iso",
                    "0542b718e8cd0ac3de40c31ed56c7bfc06547f82",
                ),
                // Security imports all three providers above.
                (
                    "spec-objects-security",
                    "0d6cfb2cd9bd4c7adb4e4bfb7d6aed217d5ee96b",
                ),
            ] {
                let directory = name.replace('-', "_");
                let source = format!("github:agent-ix/{name}//{directory}@{revision}");
                let install = Command::new(env!("CARGO_BIN_EXE_quoin"))
                    .args(["module", "install", &source, "--no-project-config"])
                    .env("IX_HOME", home)
                    .env_remove("IX_CONFIG_ROOT")
                    .current_dir(home)
                    .output()
                    .map_err(|error| error.to_string())?;
                if !install.status.success() || !modules.join(name).join("manifest.yaml").is_file()
                {
                    return Err(format!(
                        "{source}: {}",
                        String::from_utf8_lossy(&install.stderr)
                    ));
                }
            }
            command
                .env(
                    "IX_SPEC_ARTIFACTS_ISO_MODULE",
                    modules.join("spec-artifacts-iso"),
                )
                .env("IX_FILAMENT_MODULES_PATH", modules);
            Ok((
                "tc_plat2435_reqif_matrix::reqif_imported_criterion_traces_through_matrix_after_reimport",
                1,
            ))
        }
        "network" => Ok((
            "tc_authoring_catalog::the_first_catalog_access_installs_the_default_modules_and_loads_their_types",
            1,
        )),
        _ => Err(format!("unknown tool set {set}")),
    }
}

#[test]
#[ignore = "release harness, select a tool set with make release-<set>-test"]
fn run_selected_tools() {
    let set = env::var("QUOIN_RELEASE_TOOL_SET").expect("tool set");
    let root = program("QUOIN_RELEASE_REPORTS").expect("report directory");
    fs::create_dir_all(&root).expect("create report directory");
    let report = root.join(format!("{set}.json"));
    // A local caller may still have the revision of a signed replay in
    // the environment. Always identify the checkout that ran these tests.
    let head = Command::new("git")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args(["rev-parse", "HEAD"])
        .output()
        .expect("read the tested revision");
    assert!(head.status.success(), "cannot identify the tested checkout");
    let revision = String::from_utf8(head.stdout).expect("git commit id");
    let home = tempfile::tempdir().expect("module store");
    let mut command = Command::new(env::current_exe().expect("integration binary"));
    let (status, detail) = match prepare(&set, &mut command, home.path()) {
        Err(reason) => ("not run", reason),
        Ok((filter, count)) => {
            let output = command
                .args([
                    filter,
                    "--skip",
                    "lean_proof_observation::missing_compiler",
                    "--test-threads=4",
                    "--nocapture",
                ])
                .output()
                .expect("execute external tests");
            let stdout = String::from_utf8_lossy(&output.stdout);
            let passed = output.status.success()
                && stdout.lines().any(|line| {
                    line.starts_with(&format!(
                        "test result: ok. {count} passed; 0 failed; 0 ignored;"
                    ))
                });
            (
                if passed { "passed" } else { "failed" },
                format!("{stdout}{}", String::from_utf8_lossy(&output.stderr)),
            )
        }
    };
    fs::write(
        report,
        json!({"set": set, "status":status, "detail":detail,
        "revision": revision.trim()})
        .to_string(),
    )
    .expect("write release report");
    assert_eq!(status, "passed", "{set}: {status}: {detail}");
}
