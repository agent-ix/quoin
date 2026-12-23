// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! One process at a time changes the installed modules and their registry.

use std::fs::{self, File, TryLockError};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ix_trace_rs::implements;

use super::support::STAGING_DIR;
use crate::error::ModulesError;
use crate::paths::InstallPaths;

/// How long an install or a removal waits for another one to end.
pub(super) const LOCK_WAIT: Duration = Duration::from_secs(10);

const RETRY_INTERVAL: Duration = Duration::from_millis(50);

/// The exclusive right to change one module store, released on drop.
///
/// It is a lock of the operating system on an open file and not the presence of
/// a file, so it also ends with a process that is killed.
#[derive(Debug)]
pub(super) struct StoreLock {
    _file: File,
}

impl StoreLock {
    /// Take the lock on the file at `path`, waiting for at most `wait`.
    #[implements("FR-019-AC-9")]
    pub(super) fn acquire(path: &Path, wait: Duration) -> Result<Self, ModulesError> {
        let unavailable = |source| ModulesError::StoreLockUnavailable {
            path: path.to_path_buf(),
            source,
        };
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(unavailable)?;
        }
        let file = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(path)
            .map_err(unavailable)?;
        let deadline = Instant::now() + wait;
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(Self { _file: file }),
                Err(TryLockError::WouldBlock) if Instant::now() < deadline => {
                    std::thread::sleep(RETRY_INTERVAL);
                }
                Err(TryLockError::WouldBlock) => {
                    return Err(ModulesError::StoreBusy {
                        path: path.to_path_buf(),
                        waited: wait,
                    });
                }
                Err(TryLockError::Error(source)) => return Err(unavailable(source)),
            }
        }
    }
}

/// The staging folders of installs that did not end, in name order.
///
/// Empty while another process holds the lock: the folder it uses is not a
/// leftover, and nothing tells the two apart.
#[implements("FR-019-AC-8")]
pub(super) fn leftovers(paths: &InstallPaths) -> Result<Vec<PathBuf>, ModulesError> {
    let staging = paths.target_root.join(STAGING_DIR);
    if !staging.is_dir() {
        return Ok(Vec::new());
    }
    // Held until the folders are read, so that no install starts meanwhile.
    let lock = File::open(&paths.lock_path).ok();
    if lock
        .as_ref()
        .is_some_and(|file| matches!(file.try_lock_shared(), Err(TryLockError::WouldBlock)))
    {
        return Ok(Vec::new());
    }
    let mut found = fs::read_dir(&staging)
        .and_then(|entries| {
            entries
                .map(|entry| entry.map(|entry| entry.path()))
                .collect::<std::io::Result<Vec<_>>>()
        })
        .map_err(|source| ModulesError::MaterializeFailed {
            target: staging,
            source,
        })?;
    found.sort_unstable();
    drop(lock);
    Ok(found)
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        reason = "in a test, a panic IS the failure report; the production lints stand"
    )]
    use ix_trace_rs::trace;

    use super::*;
    use crate::error::ModulesErrorCode;
    use crate::paths::IxHome;

    #[trace("FR-019-AC-9")]
    #[test]
    fn tc_2546_012_a_held_lock_is_waited_for_and_then_refused() {
        let scratch = tempfile::tempdir().expect("scratch directory");
        let path = scratch.path().join("home/lock");
        let held = StoreLock::acquire(&path, Duration::ZERO).expect("a free lock");

        let wait = Duration::from_millis(120);
        let started = Instant::now();
        let error = StoreLock::acquire(&path, wait).expect_err("the lock is held");
        assert!(started.elapsed() >= wait);
        assert_eq!(error.code(), ModulesErrorCode::StoreBusy);

        drop(held);
        StoreLock::acquire(&path, Duration::ZERO).expect("the lock is free again");
    }

    #[trace("FR-019-AC-8")]
    #[test]
    fn tc_2546_013_the_folder_of_a_running_install_is_not_a_leftover() {
        let scratch = tempfile::tempdir().expect("scratch directory");
        let paths = InstallPaths::for_home(&IxHome::new(scratch.path()));
        assert_eq!(leftovers(&paths).unwrap(), [] as [PathBuf; 0]);

        let folder = paths.target_root.join(STAGING_DIR).join("install-1");
        fs::create_dir_all(&folder).expect("staging folder");
        let running = StoreLock::acquire(&paths.lock_path, Duration::ZERO).expect("a free lock");
        assert_eq!(leftovers(&paths).unwrap(), [] as [PathBuf; 0]);

        drop(running);
        assert_eq!(leftovers(&paths).unwrap(), [folder]);
    }
}
