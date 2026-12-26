// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Package one native Quoin with the reviewed release writer (FR-307).

use std::{fs, fs::File, io::Read, path::Path, process::Command};

use ix_trace_rs::implements;

use crate::{Result, require};

/// Only the runner for a supported target may invoke its executable.
#[implements("FR-307-AC-7")]
fn platform() -> Result<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => Ok("linux/x86_64"),
        ("linux", "aarch64") => Ok("linux/aarch64"),
        ("macos", "aarch64") => Ok("macos/aarch64"),
        _ => Err("unsupported native Quoin module runner".into()),
    }
}

#[implements("FR-307-AC-7")]
pub(super) fn reported_version(stdout: &[u8], expected: &str) -> Result<semver::Version> {
    let text = std::str::from_utf8(stdout).map_err(|error| error.to_string())?;
    let version = text.strip_suffix('\n').unwrap_or(text);
    require(
        version == expected,
        format!("quoin reported {version:?}, expected {expected:?}"),
    )?;
    semver::Version::parse(version).map_err(|error| error.to_string())
}

/// Read only the two members whose identity must agree with the native build.
#[implements("FR-307-AC-7")]
pub(super) fn verify(
    stage: &Path,
    target: &str,
    version: &semver::Version,
    binary: &[u8],
) -> Result<()> {
    let name = format!(
        "quoin-{}-{}.tar",
        version.to_string().replace('+', "_"),
        target.replace('/', "-")
    );
    let archive = File::open(stage.join(name)).map_err(|error| error.to_string())?;
    let mut package = tar::Archive::new(archive);
    let mut manifest = false;
    let mut executable = false;
    for item in package.entries().map_err(|error| error.to_string())? {
        let mut entry = item.map_err(|error| error.to_string())?;
        let path = entry.path().map_err(|error| error.to_string())?;
        if path == Path::new("ix-module.toml") {
            require(
                !manifest && entry.header().entry_type().is_file(),
                "invalid module manifest",
            )?;
            let mut text = String::new();
            require(entry.size() <= 256 * 1024, "oversized Quoin manifest")?;
            entry
                .read_to_string(&mut text)
                .map_err(|error| error.to_string())?;
            let document: toml::Table = toml::from_str(&text).map_err(|error| error.to_string())?;
            require(
                document.get("version").and_then(toml::Value::as_str)
                    == Some(version.to_string().as_str()),
                "module manifest version differs from the native program",
            )?;
            manifest = true;
        } else if path == Path::new("bin/quoin") {
            require(
                !executable && entry.header().entry_type().is_file(),
                "invalid module executable",
            )?;
            require(
                usize::try_from(entry.size()) == Ok(binary.len()),
                "package executable size differs",
            )?;
            let mut bytes = Vec::new();
            entry
                .read_to_end(&mut bytes)
                .map_err(|error| error.to_string())?;
            require(bytes == binary, "package holds a different executable")?;
            executable = true;
        }
    }
    require(manifest && executable, "incomplete Quoin package")
}

/// Run from the checkout root with the pinned ix-module-release on PATH.
#[implements("FR-307-AC-7")]
pub(crate) fn run(expected: &str, program: &str, destination: &str) -> Result<()> {
    let target = platform()?;
    let out = Path::new(destination);
    let parent = out
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    require(!out.exists(), "package destination must be new")?;
    let scratch = tempfile::tempdir_in(parent).map_err(|error| error.to_string())?;
    let native = scratch.path().join("quoin");
    fs::copy(program, &native).map_err(|error| error.to_string())?;
    let bytes = fs::read(&native).map_err(|error| error.to_string())?;
    let output = Command::new(&native)
        .arg("--version")
        .output()
        .map_err(|error| error.to_string())?;
    require(output.status.success(), "quoin --version failed")?;
    let version = reported_version(&output.stdout, expected)?;
    let stage = scratch.path().join("dist");
    let status = Command::new("ix-module-release")
        .args(["package", "--version", &version.to_string(), "--out"])
        .arg(&stage)
        .arg(format!("{target}={}", native.display()))
        .status()
        .map_err(|error| error.to_string())?;
    require(status.success(), "ix-module-release package failed")?;
    verify(&stage, target, &version, &bytes)?;
    fs::rename(stage, out).map_err(|error| error.to_string())
}
