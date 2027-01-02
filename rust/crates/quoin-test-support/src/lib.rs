// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Shared helpers for publishing safe fixtures in Quoin tests and release
//! smoke checks.

#![forbid(unsafe_code)]

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

#[cfg(feature = "signet")]
pub mod signet;

static PUBLISH_LOCK: Mutex<()> = Mutex::new(());
static NEXT_STAGE: AtomicU64 = AtomicU64::new(0);

struct StagingPath(PathBuf);

impl Drop for StagingPath {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// The module directory a `*_DIR` variable names: `configured` itself when it
/// holds `manifest.yaml`, else its `package` directory (a repository checkout).
#[must_use]
pub fn module_dir(configured: impl Into<PathBuf>, package: &str) -> PathBuf {
    let configured = configured.into();
    if configured.join("manifest.yaml").is_file() {
        configured
    } else {
        configured.join(package)
    }
}

/// Atomically write a non-executable fixture into place.
///
/// The contents are synced and the writable file handle is closed before the
/// rename publishes the target path.
///
/// # Errors
///
/// Returns an I/O error if the staging file cannot be written or renamed.
pub fn write_file(path: &Path, contents: &[u8]) -> io::Result<()> {
    publish(path, contents)
}

/// Publish a shell script through an immutable shared interpreter runner.
///
/// The script itself is a non-executable sidecar. The runner invokes it with
/// `/bin/sh`, so tests never write an executable file and then launch it. The
/// runner is hard-linked or copied by a short-lived child into the requested
/// path, preserving that path as `$0` for the sidecar lookup.
///
/// # Errors
///
/// Returns an I/O error if the sidecar cannot be written or the shared runner
/// cannot be published into place.
#[cfg(unix)]
pub fn write_script(path: &Path, contents: &[u8]) -> io::Result<()> {
    publish(&script_path(path), contents)?;
    copy_executable(script_runner_path(), path)
}

/// Replace a script fixture's non-executable sidecar.
///
/// # Errors
///
/// Returns an I/O error if the sidecar cannot be written.
#[cfg(unix)]
pub fn replace_script(path: &Path, contents: &[u8]) -> io::Result<()> {
    publish(&script_path(path), contents)
}

/// Publish an executable fixture from a completed hard link or child-process
/// copy, then atomically rename it into place.
///
/// Hard links never open the executable for writing. The fallback child has
/// exited and closed the copied file before the caller can execute it. The
/// destination is never written in-process, including when replacing a prior
/// fixture.
///
/// # Errors
///
/// Returns an I/O error if the source cannot be read or the destination cannot
/// be linked or copied.
pub fn copy_executable(source: &Path, destination: &Path) -> io::Result<()> {
    publish_executable(destination, |staging| {
        fs::hard_link(source, staging).or_else(|_| copy_to_path(source, staging))
    })
}

/// [`copy_executable`] without the hard link, for a program that refuses an
/// executable with more than one link. The copy has mode `0o755`, and the
/// source keeps its own.
///
/// # Errors
///
/// As [`copy_executable`], and when the mode cannot be set.
#[cfg(unix)]
pub fn copy_unlinked_executable(source: &Path, destination: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;

    publish_executable(destination, |staging| {
        copy_to_path(source, staging)?;
        fs::set_permissions(staging, fs::Permissions::from_mode(0o755))
    })
}

/// Let `fill` make the executable beside `destination`, then rename it there.
fn publish_executable(
    destination: &Path,
    fill: impl FnOnce(&Path) -> io::Result<()>,
) -> io::Result<()> {
    if let Some(parent) = destination
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        fs::create_dir_all(parent)?;
    }
    let sequence = NEXT_STAGE.fetch_add(1, Ordering::Relaxed);
    let file_name = destination
        .file_name()
        .unwrap_or_default()
        .to_string_lossy();
    let staging_path = destination
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(format!(
            ".{file_name}.{}.{}.executable-stage",
            std::process::id(),
            sequence
        ));
    let staging = StagingPath(staging_path);
    fill(&staging.0)?;
    #[cfg(windows)]
    if destination.exists() {
        fs::remove_file(destination)?;
    }
    fs::rename(&staging.0, destination)?;
    Ok(())
}

fn copy_to_path(source: &Path, destination: &Path) -> io::Result<()> {
    #[cfg(unix)]
    let status = Command::new("cp")
        .arg("--")
        .arg(source)
        .arg(destination)
        .status()?;
    #[cfg(windows)]
    let status = Command::new("cmd")
        .args(["/C", "copy", "/B", "/Y"])
        .arg(source)
        .arg(destination)
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!("cp exited with {status}")))
    }
}

#[cfg(unix)]
fn script_path(path: &Path) -> PathBuf {
    let mut sidecar = path.as_os_str().to_owned();
    sidecar.push(".body");
    PathBuf::from(sidecar)
}

#[cfg(unix)]
fn script_runner_path() -> &'static Path {
    Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/fixtures/script-runner"
    ))
}

fn publish(path: &Path, contents: &[u8]) -> io::Result<()> {
    // The lock guards no data, so a poisoned lock is still usable.
    let _guard = PUBLISH_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    publish_locked(path, contents)
}

fn publish_locked(path: &Path, contents: &[u8]) -> io::Result<()> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty());
    let parent = parent.unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;

    let (staging_path, mut staging_file) = loop {
        let sequence = NEXT_STAGE.fetch_add(1, Ordering::Relaxed);
        let file_name = path.file_name().unwrap_or_default().to_string_lossy();
        let staging_path = parent.join(format!(
            ".{file_name}.{}.{sequence}.stage",
            std::process::id()
        ));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&staging_path)
        {
            Ok(file) => break (StagingPath(staging_path), file),
            // The name is taken: loop and try the next sequence number.
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    };

    staging_file.write_all(contents)?;
    staging_file.sync_all()?;
    drop(staging_file);
    fs::rename(&staging_path.0, path)?;
    Ok(())
}
