// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `quoin selftest` in a container with no network (FR-235-AC-16): a build of
//! this source must pass every shipped test there, and the same run must fail
//! when one fault is seeded in the program.
//!
//! It verifies a source build, not a release.

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use ix_trace_rs::implements;
use serde_json::Value;

use crate::{Result, require};

/// The seeded fault: the audit's line for requirements with no class.
const NEEDLE: &str = "obligation(s) unclassified";
const REPLACEMENT: &str = "obligation(s) unclassifieD";
/// The shipped test that must notice it.
const NOTICED_BY: &str =
    "tc_160_301_the_audit_applies_the_stated_class_and_reports_the_unclassified";
const LIST: &str = include_str!("../../quoin-cli/selftest-tests.txt");

/// Build, stage, and run the rehearsal.
#[implements("FR-235-AC-16")]
pub(crate) fn run() -> Result<()> {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let tests = LIST
        .lines()
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| line.split_once(' '))
        .collect::<Vec<_>>();
    let targets = tests
        .iter()
        .map(|(target, _)| *target)
        .collect::<BTreeSet<_>>();

    let built = cargo(
        &workspace,
        &["build", "--release", "-p", "quoin-cli", "--bin", "quoin"],
    )?;
    let program = executable(&built, "bin", "quoin")?;
    // The stage sits beside the build output, which the caller owns.
    let stage = program
        .parent()
        .and_then(Path::parent)
        .ok_or("the built program has no target folder")?
        .join("verify-selftest-container");
    if stage.exists() {
        fs::remove_dir_all(&stage).map_err(io("clear", &stage))?;
    }
    fs::create_dir_all(&stage).map_err(io("create", &stage))?;
    let installed = stage.join("quoin");
    fs::copy(&program, &installed).map_err(io("copy", &program))?;

    let stated = output(Command::new(&installed).arg("--version"))?;
    let version = stated.trim();
    let cache = stage.join(format!(
        "cache/quoin/selftest/v{version}/{}-unknown-linux-gnu",
        std::env::consts::ARCH
    ));
    fs::create_dir_all(&cache).map_err(io("create", &cache))?;
    let mut arguments = vec!["test", "--release", "--no-run", "-p", "quoin-cli"];
    for target in &targets {
        arguments.extend(["--test", target]);
    }
    let messages = cargo(&workspace, &arguments)?;
    for target in &targets {
        let runner = executable(&messages, "test", target)?;
        fs::copy(&runner, cache.join(target)).map_err(io("copy", &runner))?;
    }

    let faulted = stage.join("quoin-faulted");
    let mut bytes = fs::read(&installed).map_err(io("read", &installed))?;
    let seeded = seed(&mut bytes, NEEDLE, REPLACEMENT)?;
    // A copy first, so that the faulted file is executable too.
    fs::copy(&installed, &faulted).map_err(io("copy", &installed))?;
    fs::write(&faulted, bytes).map_err(io("write", &faulted))?;

    let image = format!("quoin-selftest-rehearsal:{}", std::process::id());
    let dockerfile = Path::new(env!("CARGO_MANIFEST_DIR")).join("selftest.Dockerfile");
    status(
        Command::new("docker")
            .args(["build", "--tag", &image, "--file"])
            .arg(dockerfile)
            .arg(&stage),
    )?;
    let expected = tests.iter().map(|(_, name)| *name).collect::<Vec<_>>();
    let verdict = rehearse(&image, &stage, &faulted, version, &expected);
    let removed = status(Command::new("docker").args(["image", "rm", &image]));
    verdict?;
    removed?;
    println!("seeded fault: {NEEDLE:?} -> {REPLACEMENT:?}, {seeded} place(s)");
    Ok(())
}

fn rehearse(
    image: &str,
    stage: &Path,
    faulted: &Path,
    version: &str,
    expected: &[&str],
) -> Result<()> {
    let (clean, record) = selftest(image, &stage.join("clean"), None)?;
    let failed = failed_tests(&record, version, expected)?;
    require(
        clean && failed.is_empty(),
        format!("the self-test of the unaltered program did not pass: {failed:?}"),
    )?;
    println!(
        "self-test of quoin {version}: {} of {} passed",
        expected.len(),
        expected.len()
    );

    let (passed, record) = selftest(image, &stage.join("faulted"), Some(faulted))?;
    let failed = failed_tests(&record, version, expected)?;
    require(!passed, "the self-test of the faulted program passed")?;
    require_noticed(&record, NOTICED_BY, REPLACEMENT)?;
    println!("self-test of the faulted program failed: {failed:?}");
    Ok(())
}

/// Require that `test` ran, failed and reported the `seeded` text. A timeout or
/// a runner that did not start shows nothing about the fault.
#[implements("FR-235-AC-16")]
fn require_noticed(record: &Value, test: &str, seeded: &str) -> Result<()> {
    let result = record["results"]
        .as_array()
        .and_then(|results| results.iter().find(|result| result["id"] == test))
        .ok_or_else(|| format!("the record has no result for {test}"))?;
    require(
        result["status"] == "fail",
        format!(
            "{test} did not fail on the seeded fault: its status is {}",
            result["status"]
        ),
    )?;
    require(
        ["detail", "stderr"].iter().any(|field| {
            result[*field]
                .as_str()
                .is_some_and(|text| text.contains(seeded))
        }),
        format!("{test} failed without stating {seeded:?}"),
    )
}

/// Run `selftest --run` with no network. Returns whether it exited 0, and the
/// run record copied out to `into`.
fn selftest(image: &str, into: &Path, replace: Option<&Path>) -> Result<(bool, Value)> {
    let name = format!("quoin-selftest-rehearsal-{}", std::process::id());
    let mut command = Command::new("docker");
    command.args(["run", "--network", "none", "--name", &name]);
    if let Some(program) = replace {
        let mut mount = program.as_os_str().to_owned();
        mount.push(":/usr/local/bin/quoin:ro");
        command.args([OsStr::new("--volume"), &mount]);
    }
    command.args([
        image,
        "quoin",
        "selftest",
        "--run",
        "--out",
        "/tmp/record.json",
        "--kit",
        "/tmp/kit.md",
    ]);
    let ran = command
        .stdout(Stdio::null())
        .status()
        .map_err(|error| format!("start docker: {error}"))?;
    fs::create_dir_all(into).map_err(io("create", into))?;
    let copied = ["record.json", "kit.md"].iter().try_for_each(|file| {
        status(
            Command::new("docker")
                .args(["cp", &format!("{name}:/tmp/{file}")])
                .arg(into.join(file)),
        )
    });
    status(
        Command::new("docker")
            .args(["rm", &name])
            .stdout(Stdio::null()),
    )?;
    copied?;
    let path = into.join("record.json");
    let bytes = fs::read(&path).map_err(io("read", &path))?;
    let record = serde_json::from_slice(&bytes)
        .map_err(|error| format!("parse {}: {error}", path.display()))?;
    Ok((ran.success(), record))
}

/// The tests a record does not report as passed. A record of another version,
/// or without exactly one result for each shipped test, is refused.
#[implements("FR-235-AC-16")]
fn failed_tests(record: &Value, version: &str, expected: &[&str]) -> Result<Vec<String>> {
    require(
        record["toolVersion"].as_str().map(str::trim) == Some(version),
        format!("the record names version {}", record["toolVersion"]),
    )?;
    let results = record["results"]
        .as_array()
        .ok_or("the record has no results")?;
    let named = results
        .iter()
        .filter_map(|result| result["id"].as_str())
        .collect::<BTreeSet<_>>();
    require(
        results.len() == expected.len() && named == expected.iter().copied().collect(),
        "the record does not hold one result for each shipped test",
    )?;
    Ok(results
        .iter()
        .filter(|result| result["status"] != "pass")
        .filter_map(|result| result["id"].as_str().map(str::to_owned))
        .collect())
}

/// Overwrite every `needle` in `bytes` with a `replacement` of the same length.
/// Returns the number of places; none is refused, so a fault is never assumed.
#[implements("FR-235-AC-16")]
fn seed(bytes: &mut [u8], needle: &str, replacement: &str) -> Result<usize> {
    require(
        needle.len() == replacement.len() && !needle.is_empty() && needle != replacement,
        "a fault replaces text with other text of the same length",
    )?;
    let mut places = 0;
    let mut at = 0;
    while let Some(window) = bytes.get_mut(at..at + needle.len()) {
        if window == needle.as_bytes() {
            window.copy_from_slice(replacement.as_bytes());
            places += 1;
            at += needle.len();
        } else {
            at += 1;
        }
    }
    require(places > 0, format!("the program does not hold {needle:?}"))?;
    Ok(places)
}

fn cargo(workspace: &Path, arguments: &[&str]) -> Result<String> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    output(
        Command::new(cargo)
            .current_dir(workspace)
            .args(arguments)
            .args(["--locked", "-j", "4", "--message-format=json"]),
    )
}

/// The executable Cargo reported for the target `name` of kind `kind`.
fn executable(messages: &str, kind: &str, name: &str) -> Result<PathBuf> {
    messages
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(|message| {
            message.pointer("/reason").and_then(Value::as_str) == Some("compiler-artifact")
                && message.pointer("/target/name").and_then(Value::as_str) == Some(name)
                && message.pointer("/target/kind/0").and_then(Value::as_str) == Some(kind)
        })
        .find_map(|message| message.pointer("/executable")?.as_str().map(PathBuf::from))
        .ok_or_else(|| format!("Cargo reported no {kind} executable {name}"))
}

/// Standard output of a command that must succeed.
fn output(command: &mut Command) -> Result<String> {
    let Output { status, stdout, .. } = command
        .stderr(Stdio::inherit())
        .output()
        .map_err(|error| format!("start {command:?}: {error}"))?;
    require(status.success(), format!("{command:?} ended with {status}"))?;
    String::from_utf8(stdout).map_err(|error| format!("{command:?}: {error}"))
}

fn status(command: &mut Command) -> Result<()> {
    let status = command
        .status()
        .map_err(|error| format!("start {command:?}: {error}"))?;
    require(status.success(), format!("{command:?} ended with {status}"))
}

fn io<'a>(action: &'a str, path: &'a Path) -> impl Fn(std::io::Error) -> String + 'a {
    move |error| format!("{action} {}: {error}", path.display())
}

#[cfg(test)]
mod tests {
    use ix_trace_rs::trace;
    use serde_json::json;

    use super::*;

    #[trace("FR-235-AC-16")]
    #[test]
    fn a_fault_is_seeded_only_where_the_program_holds_the_text() {
        let mut bytes = *b"xx abc abc";
        assert_eq!(seed(&mut bytes, "abc", "abd"), Ok(2));
        assert_eq!(&bytes, b"xx abd abd");
        assert!(seed(&mut bytes, "abc", "abd").is_err());
        assert!(seed(&mut bytes, "abd", "ab").is_err());
    }

    #[trace("FR-235-AC-16")]
    #[test]
    fn a_record_that_leaves_out_a_test_is_refused() {
        let record = json!({"toolVersion": "1.2.3\n", "results": [
            {"id": "a", "status": "pass"}, {"id": "b", "status": "fail"}]});
        assert_eq!(
            failed_tests(&record, "1.2.3", &["a", "b"]),
            Ok(vec!["b".to_owned()])
        );
        assert!(failed_tests(&record, "1.2.3", &["a", "b", "c"]).is_err());
        assert!(failed_tests(&record, "1.2.4", &["a", "b"]).is_err());
    }

    #[trace("FR-235-AC-16")]
    #[test]
    fn only_a_failed_test_that_states_the_seeded_text_has_noticed() {
        let record = |status: &str, detail: &str, stderr: &str| {
            json!({"results": [
                {"id": "a", "status": status, "detail": detail, "stderr": stderr}]})
        };
        assert_eq!(
            require_noticed(&record("fail", "abd", ""), "a", "abd"),
            Ok(())
        );
        assert_eq!(
            require_noticed(&record("fail", "", "abd"), "a", "abd"),
            Ok(())
        );
        for status in ["error", "not-executed", "pass"] {
            assert!(require_noticed(&record(status, "abd", "abd"), "a", "abd").is_err());
        }
        assert!(require_noticed(&record("fail", "abc", "abc"), "a", "abd").is_err());
        assert!(require_noticed(&record("fail", "abd", ""), "b", "abd").is_err());
    }
}
