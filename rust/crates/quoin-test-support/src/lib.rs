// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Shared helpers for publishing executable fixtures without racing their
//! execution in Quoin tests and release smoke checks.

#![forbid(unsafe_code)]

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

static PUBLISH_LOCK: Mutex<()> = Mutex::new(());
static NEXT_STAGE: AtomicU64 = AtomicU64::new(0);

struct StagingPath(PathBuf);

impl Drop for StagingPath {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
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
    publish(path, contents, None)
}

/// Atomically write an executable fixture into place.
///
/// The staging file is synced and closed before its permissions are set and
/// the rename publishes the executable path. The process-wide lock serializes
/// publishers; atomic rename keeps a reader from observing a writable target.
///
/// # Errors
///
/// Returns an I/O error if the staging file cannot be written, made
/// executable, or renamed.
pub fn write_executable(path: &Path, contents: &[u8], mode: u32) -> io::Result<()> {
    publish(path, contents, Some(mode))
}

/// Atomically copy a built executable into a fixture directory.
///
/// The fixture receives mode `0o755` on Unix. Other platforms use their native
/// executable behavior.
///
/// # Errors
///
/// Returns an I/O error if the source cannot be read or the destination cannot
/// be staged and published.
pub fn copy_executable(source: &Path, destination: &Path) -> io::Result<()> {
    let contents = fs::read(source)?;
    write_executable(destination, &contents, 0o755)
}

fn publish(path: &Path, contents: &[u8], mode: Option<u32>) -> io::Result<()> {
    let _guard = PUBLISH_LOCK
        .lock()
        .expect("executable fixture publication lock is not poisoned");
    let parent = path.parent().filter(|parent| !parent.as_os_str().is_empty());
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
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    };

    staging_file.write_all(contents)?;
    staging_file.sync_all()?;
    drop(staging_file);
    if let Some(mode) = mode {
        set_executable_mode(&staging_path.0, mode)?;
    }
    fs::rename(&staging_path.0, path)?;
    Ok(())
}

#[cfg(unix)]
fn set_executable_mode(path: &Path, mode: u32) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;

    fs::set_permissions(path, fs::Permissions::from_mode(mode))
}

#[cfg(not(unix))]
fn set_executable_mode(_path: &Path, _mode: u32) -> io::Result<()> {
    Ok(())
}
