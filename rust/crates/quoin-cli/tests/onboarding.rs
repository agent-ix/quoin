// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! A new user's first day, taken from the README (FR-112-AC-12): the install
//! command and the "First evidence" commands run as the text states them, in an
//! empty HOME, where the only host programs are the ones the README names and
//! the basic ones of a shell.
//!
//! The walk installs from the public npm registry and downloads the default
//! modules, so it is ignored in the normal suite. `make onboarding-test` runs it
//! here and `make onboarding-test-container` in a clean container.
//!
//! - `QUOIN_ONBOARDING_BINARY`: a `quoin` to use for the first-evidence steps
//!   in place of the released one that the install step puts in HOME. Unset or
//!   empty, the released one is used.
//! - `QUOIN_ONBOARDING_README`: the README, where the source tree is absent.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]
#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use ix_trace_rs::trace;
use serde_json::Value;

/// What the README says a user has, and the shell programs its commands use.
const PROGRAMS: [&str; 6] = ["node", "npm", "git", "sh", "cat", "mkdir"];
const CRITERION: &str = "FR-001-AC-1";
/// The title of the test that the README writes.
const TITLE: &str = "a stop request leaves the machine off";
const HEALTHY: &str = "1 obligation(s) with healthy evidence; nothing to report";

/// The `sh` blocks under the `## ` heading, in order. A heading inside a fenced
/// block is text of that block.
fn blocks(readme: &str, heading: &str) -> Vec<String> {
    let (mut found, mut inside, mut fence) = (Vec::new(), false, None::<(bool, String)>);
    for line in readme.lines() {
        let marker = line.trim_start();
        match &mut fence {
            Some((keep, text)) if marker == "```" => {
                if *keep {
                    found.push(std::mem::take(text));
                }
                fence = None;
            }
            Some((_, text)) => {
                text.push_str(line);
                text.push('\n');
            }
            None if marker.starts_with("```") => {
                fence = Some((inside && marker == "```sh", String::new()));
            }
            None if line.starts_with("## ") => inside = line == heading,
            None => {}
        }
    }
    assert!(
        !found.is_empty(),
        "the README has no sh block under {heading:?}"
    );
    found
}

fn on_host_path(program: &str) -> PathBuf {
    std::env::split_paths(&std::env::var_os("PATH").unwrap())
        .map(|folder| folder.join(program))
        .find(|path| path.is_file())
        .unwrap_or_else(|| panic!("{program} is needed on PATH"))
}

/// An empty HOME, an empty project folder and the programs of a new machine.
struct Machine {
    root: tempfile::TempDir,
    path: std::ffi::OsString,
}

impl Machine {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let [home, project, tools, build] =
            ["home", "project", "tools", "build"].map(|name| root.path().join(name));
        for folder in [&home, &project, &tools, &build] {
            fs::create_dir(folder).unwrap();
        }
        for program in PROGRAMS {
            std::os::unix::fs::symlink(on_host_path(program), tools.join(program)).unwrap();
        }
        let mut path = Vec::new();
        let binary = std::env::var_os("QUOIN_ONBOARDING_BINARY");
        if let Some(binary) = binary.filter(|binary| !binary.is_empty()) {
            let binary = fs::canonicalize(binary).expect("QUOIN_ONBOARDING_BINARY");
            std::os::unix::fs::symlink(binary, build.join("quoin")).unwrap();
            path.push(build);
        }
        path.push(home.join("npm/bin"));
        path.push(tools);
        let path = std::env::join_paths(path).unwrap();
        Self { root, path }
    }

    fn project(&self) -> PathBuf {
        self.root.path().join("project")
    }

    fn command(&self, program: &str) -> Command {
        let home = self.root.path().join("home");
        let mut command = Command::new(program);
        command
            .env_clear()
            .env("HOME", &home)
            .env("PATH", &self.path)
            // A global install goes to a folder that the user can write.
            .env("npm_config_prefix", home.join("npm"))
            .current_dir(self.project());
        command
    }

    fn shell(&self, options: &str, script: &str) -> Output {
        let file = self.root.path().join("script.sh");
        fs::write(&file, script).unwrap();
        self.command("sh").arg(options).arg(file).output().unwrap()
    }

    fn quoin(&self, arguments: &str) -> Output {
        self.shell("-eu", &format!("quoin {arguments}\n"))
    }
}

fn said(output: &Output) -> String {
    format!(
        "{}\n{}{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

fn json(path: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

#[trace("FR-112-AC-12", "FR-033-AC-43", "FR-030-AC-33")]
#[test]
#[ignore = "installs from the npm registry and GitHub: make onboarding-test"]
fn the_readme_takes_a_new_user_to_one_healthy_criterion() {
    let readme = std::env::var_os("QUOIN_ONBOARDING_README").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../README.md"),
        PathBuf::from,
    );
    let readme = fs::read_to_string(readme).unwrap();
    let install = blocks(&readme, "## Install").swap_remove(0);
    let steps = blocks(&readme, "## First evidence");
    let machine = Machine::new();

    let walked = machine.shell("-eu", &format!("{install}\n{}", steps.join("\n")));
    assert!(walked.status.success(), "{}", said(&walked));
    let out = String::from_utf8_lossy(&walked.stdout);
    assert!(out.contains(HEALTHY), "{}", said(&walked));
    for installed in ["quoin", "ix-flow"] {
        let version = machine.shell("-eu", &format!("$HOME/npm/bin/{installed} --version\n"));
        assert!(version.status.success(), "{}", said(&version));
    }

    // Healthy for the right reason: one recorded run, holding the pass of the
    // test that the README wrote, bound to its criterion.
    let store = machine.project().join("spec/evidence");
    let runs: Vec<PathBuf> = fs::read_dir(store.join("runs/SUITE-001"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    assert_eq!(runs.len(), 1, "{runs:?}");
    let entries = json(&runs[0])["entries"].clone();
    assert_eq!(entries.as_array().map(Vec::len), Some(1), "{entries}");
    assert_eq!(entries[0]["outcome"], "pass");
    assert_eq!(entries[0]["symbol"], TITLE);
    let bindings = json(&store.join("bindings.json"));
    let binding = &bindings["bindings"][0];
    assert_eq!(binding["obligation"], CRITERION, "{bindings}");
    assert_eq!(binding["suite"], "SUITE-001", "{bindings}");
    assert_eq!(binding["symbols"], serde_json::json!([TITLE]), "{bindings}");

    // The same steps after the machine stops turning off are not healthy.
    let test = machine.project().join("tests/stop.test.ts");
    let source = fs::read_to_string(&test).unwrap();
    let broken = source.replace("machine.on = false;", "machine.on = true;");
    assert_ne!(broken, source);
    fs::write(&test, broken).unwrap();
    let record = steps
        .iter()
        .find(|block| block.contains("evidence record"))
        .expect("a README step records the run");
    let recorded = machine.shell("-u", record);
    assert!(recorded.status.success(), "{}", said(&recorded));
    let audit = machine.quoin("evidence audit --repo . --strict");
    assert_eq!(audit.status.code(), Some(1), "{}", said(&audit));
}

/// A user who reads the specification before installing any module is told the
/// command that installs them.
#[trace("FR-017-AC-4")]
#[test]
fn a_machine_without_modules_is_told_how_to_install_them() {
    let (repo, home) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    fs::create_dir(repo.path().join("spec")).unwrap();
    for command in [&["matrix"][..], &["evidence", "audit"]] {
        let output = Command::new(env!("CARGO_BIN_EXE_quoin"))
            .args(command)
            .args(["--repo", "."])
            .current_dir(repo.path())
            .env("HOME", home.path())
            .env("IX_HOME", home.path())
            .output()
            .unwrap();
        assert!(!output.status.success(), "{}", said(&output));
        assert!(
            said(&output).contains("`quoin module ensure-defaults`"),
            "{command:?}: {}",
            said(&output)
        );
    }
}
