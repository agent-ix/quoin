// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! One process at a time changes the installed modules and their registry.

use std::fs::{self, File, TryLockError};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ix_trace_rs::implements;

use super::support::{STAGING_DIR, STATES};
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

/// Whether `folder` of the modules directory is the staging folder of an
/// install that did not end, in the layout of releases before v0.54.0:
/// `module-install-<random>/<state>`, with the module directly in the state.
///
/// A reader of installed modules looks for a manifest one level below such a
/// folder, so it has to ask this first. A module can have a name with the same
/// start; it holds its own manifest and not only these states. A hidden file,
/// such as one that a file manager writes into every folder, decides nothing.
#[must_use]
#[implements("FR-019-AC-8")]
pub fn is_install_leftover(folder: &Path) -> bool {
    folder
        .file_name()
        .is_some_and(|name| name.to_string_lossy().starts_with("module-install-"))
        && fs::read_dir(folder).is_ok_and(|mut entries| {
            entries.all(|entry| {
                entry.is_ok_and(|entry| {
                    let name = entry.file_name();
                    let name = name.to_string_lossy();
                    name.starts_with('.') || STATES.contains(&name.as_ref())
                })
            })
        })
}

fn folder_entries(folder: &Path) -> Result<Vec<PathBuf>, ModulesError> {
    fs::read_dir(folder)
        .and_then(|entries| {
            entries
                .map(|entry| entry.map(|entry| entry.path()))
                .collect()
        })
        .map_err(|source| ModulesError::MaterializeFailed {
            target: folder.to_path_buf(),
            source,
        })
}

/// The staging folders of installs that did not end, in name order.
///
/// The folders in [`STAGING_DIR`] are left out while another process holds the
/// lock: the one it uses is not a leftover, and nothing tells the two apart.
#[implements("FR-019-AC-8")]
pub(super) fn leftovers(paths: &InstallPaths) -> Result<Vec<PathBuf>, ModulesError> {
    if !paths.target_root.is_dir() {
        return Ok(Vec::new());
    }
    let mut found = folder_entries(&paths.target_root)?;
    found.retain(|folder| is_install_leftover(folder));
    found.extend(unlocked_staging(paths)?);
    found.sort_unstable();
    Ok(found)
}

fn unlocked_staging(paths: &InstallPaths) -> Result<Vec<PathBuf>, ModulesError> {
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
    let found = folder_entries(&staging);
    drop(lock);
    found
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

    #[trace("FR-019-AC-8")]
    #[test]
    fn tc_2546_015_a_folder_of_an_earlier_release_is_a_leftover_and_a_module_is_not() {
        let scratch = tempfile::tempdir().expect("scratch directory");
        let paths = InstallPaths::for_home(&IxHome::new(scratch.path()));
        let folder = |name: &str| paths.target_root.join(name);
        let module = |dir: PathBuf| {
            fs::create_dir_all(&dir).expect("module directory");
            fs::write(dir.join("manifest.yaml"), "name: mod\n").expect("manifest");
        };
        // Two installs of an earlier release: one ended during its copy.
        module(folder("module-install-AbC123").join("previous"));
        module(folder("module-install-AbC123").join("new"));
        fs::create_dir_all(folder("module-install-Zz9999")).expect("staging folder");
        for name in ["module-install-AbC123", "module-install-Zz9999"] {
            fs::write(folder(name).join(".DS_Store"), "").expect("file of a file manager");
        }
        // Modules with such a name, with the manifest at the root and nested.
        module(folder("module-install-tools"));
        fs::create_dir_all(folder("module-install-tools").join("new")).expect("own folder");
        module(folder("module-install-nested").join("module-install-nested"));
        module(folder("spec-objects"));

        assert_eq!(
            leftovers(&paths).unwrap(),
            [
                folder("module-install-AbC123"),
                folder("module-install-Zz9999")
            ]
        );
    }
}
