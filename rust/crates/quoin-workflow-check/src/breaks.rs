// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Break the rules that decide "healthy" one at a time and require that the
//! named tests notice each one (`make break-run`).
//!
//! A break replaces one piece of source text, runs only the tests named for it,
//! and puts the file back. A break that no named test notices is a survivor.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs};

use crate::Result;

mod table;

use table::BREAKS;

/// One `cargo test` selection.
struct Tests {
    package: &'static str,
    target: &'static [&'static str],
    filters: &'static [&'static str],
}

/// One deliberate defect.
struct Break {
    name: &'static str,
    /// The requirement criterion the replaced text carries out.
    rule: &'static str,
    /// Path below `rust/crates`.
    file: &'static str,
    old: &'static str,
    new: &'static str,
    tests: &'static [Tests],
}

#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    Caught(Vec<String>),
    Survived,
    DidNotRun(String),
}

/// The source file with the break applied, restored when dropped.
struct Applied {
    path: PathBuf,
    original: String,
}

impl Drop for Applied {
    fn drop(&mut self) {
        if let Err(error) = fs::write(&self.path, &self.original) {
            eprintln!(
                "could not restore {}: {error}; restore it with git",
                self.path.display()
            );
        }
    }
}

/// `breaks <repo> --check` verifies that every break still matches the source;
/// `breaks <repo> [name...]` runs the named breaks, or all of them.
pub(crate) fn run(repo: &str, names: &[String]) -> Result<()> {
    let rust = Path::new(repo).join("rust");
    let crates = rust.join("crates");
    let stale = stale_anchors(&crates, BREAKS)?;
    super::require(
        stale.is_empty(),
        format!("these breaks no longer match the source exactly once: {stale:?}"),
    )?;
    if names.iter().any(|name| name == "--check") {
        println!("{} breaks match the source", BREAKS.len());
        return Ok(());
    }
    let selected = select(names)?;
    for chosen in &selected {
        require_committed(&crates, chosen.file)?;
    }
    // A test that already fails would read as a caught break.
    let mut passed: Vec<String> = Vec::new();
    for tests in selected.iter().flat_map(|chosen| chosen.tests) {
        let command = arguments(tests).join(" ");
        if passed.contains(&command) {
            continue;
        }
        let outcome = execute(&rust, tests)?;
        super::require(
            outcome == Outcome::Survived,
            format!("without a break, `cargo {command}` does not pass: {outcome:?}"),
        )?;
        println!("baseline passed: cargo {command}");
        passed.push(command);
    }
    let mut unnoticed = Vec::new();
    for chosen in selected {
        let outcome = apply_and_test(&rust, &crates, chosen)?;
        match &outcome {
            Outcome::Caught(failed) => println!(
                "caught    {} ({}): {} failed, first {:?}",
                chosen.name,
                chosen.rule,
                failed.len(),
                failed.first()
            ),
            Outcome::Survived => println!("SURVIVED  {} ({})", chosen.name, chosen.rule),
            Outcome::DidNotRun(why) => {
                println!("NOT RUN   {} ({}): {why}", chosen.name, chosen.rule);
            }
        }
        if !matches!(outcome, Outcome::Caught(_)) {
            unnoticed.push(chosen.name);
        }
    }
    super::require(
        unnoticed.is_empty(),
        format!("breaks no named test noticed: {unnoticed:?}"),
    )
}

fn select(names: &[String]) -> Result<Vec<&'static Break>> {
    if names.is_empty() {
        return Ok(BREAKS.iter().collect());
    }
    names
        .iter()
        .map(|name| {
            BREAKS
                .iter()
                .find(|candidate| candidate.name == name)
                .ok_or_else(|| format!("no break is named {name}"))
        })
        .collect()
}

fn read(path: &Path) -> Result<String> {
    fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))
}

fn stale_anchors(crates: &Path, breaks: &[Break]) -> Result<Vec<&'static str>> {
    let mut stale = Vec::new();
    for candidate in breaks {
        let source = read(&crates.join(candidate.file))?;
        if source.matches(candidate.old).count() != 1 {
            stale.push(candidate.name);
        }
    }
    Ok(stale)
}

/// Refuse to edit a file whose uncommitted work an interrupted run would lose.
fn require_committed(crates: &Path, file: &str) -> Result<()> {
    let status = Command::new("git")
        .args(["status", "--porcelain", "--", file])
        .current_dir(crates)
        .output()
        .map_err(|error| error.to_string())?;
    super::require(
        status.status.success() && status.stdout.is_empty(),
        format!("commit {file} before breaking it"),
    )
}

fn apply_and_test(rust: &Path, crates: &Path, chosen: &Break) -> Result<Outcome> {
    let path = crates.join(chosen.file);
    let original = read(&path)?;
    let broken = original.replacen(chosen.old, chosen.new, 1);
    let _applied = Applied {
        path: path.clone(),
        original,
    };
    fs::write(&path, broken).map_err(|error| error.to_string())?;
    let mut failed = Vec::new();
    for tests in chosen.tests {
        match execute(rust, tests)? {
            Outcome::Caught(names) => failed.extend(names),
            Outcome::Survived => {}
            did_not_run @ Outcome::DidNotRun(_) => return Ok(did_not_run),
        }
    }
    Ok(if failed.is_empty() {
        Outcome::Survived
    } else {
        Outcome::Caught(failed)
    })
}

fn arguments(tests: &Tests) -> Vec<&'static str> {
    let mut arguments = vec!["test", "--locked", "-j", "4", "-p", tests.package];
    arguments.extend_from_slice(tests.target);
    arguments.extend(["--no-fail-fast", "--", "--test-threads=4"]);
    arguments.extend_from_slice(tests.filters);
    arguments
}

fn execute(rust: &Path, tests: &Tests) -> Result<Outcome> {
    let cargo = env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let output = Command::new(cargo)
        .args(arguments(tests))
        .current_dir(rust)
        // A property that fails on a break must not be recorded as a regression.
        .env("PROPTEST_DISABLE_FAILURE_PERSISTENCE", "1")
        .output()
        .map_err(|error| error.to_string())?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    Ok(judge(output.status.success(), &stdout, &stderr))
}

/// Read one `cargo test` run. A run that selected no test proves nothing.
fn judge(success: bool, stdout: &str, stderr: &str) -> Outcome {
    let failed: Vec<String> = stdout
        .lines()
        .filter_map(|line| line.strip_prefix("test ")?.strip_suffix(" ... FAILED"))
        .map(str::to_owned)
        .collect();
    if !failed.is_empty() {
        return Outcome::Caught(failed);
    }
    if !success {
        let first = stderr
            .lines()
            .find(|line| line.starts_with("error"))
            .unwrap_or("cargo test failed without a failing test");
        return Outcome::DidNotRun(first.to_owned());
    }
    let ran = stdout
        .lines()
        .any(|line| line.starts_with("test ") && line.ends_with(" ... ok"));
    if ran {
        Outcome::Survived
    } else {
        Outcome::DidNotRun("the named filters selected no test".to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_break_matches_the_source_exactly_once() -> Result<()> {
        let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        assert_eq!(stale_anchors(&crates, BREAKS)?, Vec::<&str>::new());
        Ok(())
    }

    #[test]
    fn a_run_is_read_as_caught_survived_or_not_run() {
        assert_eq!(
            judge(false, "test a::b ... FAILED\ntest a::c ... ok\n", ""),
            Outcome::Caught(vec!["a::b".to_owned()])
        );
        assert_eq!(judge(true, "test a::c ... ok\n", ""), Outcome::Survived);
        assert!(matches!(
            judge(true, "running 0 tests\n", ""),
            Outcome::DidNotRun(_)
        ));
        assert_eq!(
            judge(false, "", "error[E0308]: mismatched types\n"),
            Outcome::DidNotRun("error[E0308]: mismatched types".to_owned())
        );
    }
}
