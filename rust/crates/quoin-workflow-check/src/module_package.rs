// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Package one native Quoin with the reviewed release writer (FR-307).

use std::{fs, fs::File, io::Read, path::Path, process::Command};

use ix_trace_rs::implements;
use object::{Architecture, Object, ObjectKind};

use crate::{Result, require};

/// Only the runner for a supported target may invoke its executable.
#[implements("FR-307-AC-7")]
pub(super) fn platform(bytes: &[u8]) -> Result<&'static str> {
    #[cfg(unix)]
    let host = rustix::system::uname();
    #[cfg(unix)]
    let machine = host.machine().to_str().map_err(|error| error.to_string())?;
    #[cfg(not(unix))]
    let machine = "";
    let file =
        object::File::parse(bytes).map_err(|error| format!("invalid native Quoin: {error}"))?;
    require(file.is_little_endian(), "unsupported Quoin byte order")?;
    let target = match (
        std::env::consts::OS,
        std::env::consts::ARCH,
        machine,
        &file,
        file.architecture(),
    ) {
        ("linux", "x86_64", "x86_64", object::File::Elf64(_), Architecture::X86_64) => {
            "linux/x86_64"
        }
        ("linux", "aarch64", "aarch64", object::File::Elf64(_), Architecture::Aarch64) => {
            "linux/aarch64"
        }
        ("macos", "aarch64", "arm64", object::File::MachO64(_), Architecture::Aarch64) => {
            "macos/aarch64"
        }
        _ => return Err("Quoin must match the native module runner".into()),
    };
    // ELF position-independent executables have the shared-object type.
    require(
        file.kind() == ObjectKind::Executable
            || (matches!(file, object::File::Elf64(_))
                && file.kind() == ObjectKind::Dynamic
                && file.entry() != 0),
        "expected a Quoin executable",
    )?;
    Ok(target)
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

/// The release writer serializes the three default route lists even when the
/// source omits them. Keep every nonempty value and every other field intact.
#[implements("FR-307-AC-7")]
fn manifest_table(text: &str) -> Result<toml::Table> {
    let mut document: toml::Table = toml::from_str(text).map_err(|error| error.to_string())?;
    let commands = document
        .get_mut("commands")
        .and_then(toml::Value::as_array_mut)
        .ok_or("missing Quoin module commands")?;
    for command in commands {
        let routes = command
            .get_mut("routes")
            .and_then(toml::Value::as_array_mut)
            .ok_or("missing Quoin module routes")?;
        for route in routes {
            let fields = route.as_table_mut().ok_or("invalid Quoin module route")?;
            for key in ["arguments", "requires_config", "requires_secrets"] {
                if fields
                    .get(key)
                    .and_then(toml::Value::as_array)
                    .is_some_and(Vec::is_empty)
                {
                    fields.remove(key);
                }
            }
        }
    }
    Ok(document)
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
            let document = manifest_table(&text)?;
            let source = manifest_table(include_str!("../../../../module/ix-module.toml"))?;
            require(
                document.get("id").and_then(toml::Value::as_str) == Some("agent-ix/quoin")
                    && document.get("commands") == source.get("commands"),
                "module identity or command dispatch differs from Quoin",
            )?;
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
    let target = platform(&bytes)?;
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
