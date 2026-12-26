// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Keep private data below the resolved config root. Never follow an
//! overlay directory or file link, even when opening a previous overlay.

use std::fs::File;
use std::io::{ErrorKind, Result, Write};
use std::path::Path;

use ix_trace_rs::implements;
use quoin_modules::pack::enclosing_work_tree;

#[implements("FR-242-AC-1", "FR-242-AC-2")]
pub(super) fn create(home: &Path, authority: &str, file: &str, template: &str) -> Result<()> {
    let root = home.canonicalize()?;
    let relative = Path::new("clause-text").join(authority).join(file);
    if enclosing_work_tree(&root.join(&relative)).is_some()
        || enclosing_work_tree(&home.join(relative)).is_some()
    {
        return Err(ErrorKind::PermissionDenied.into());
    }
    #[cfg(unix)]
    let mut output = open_overlay(&root, authority, file, true)?;
    #[cfg(not(unix))]
    let mut output = File::create_new(checked_path(&root, authority, file, true)?)?;
    output.write_all(template.as_bytes())
}

#[implements("FR-242-AC-3", "FR-242-AC-4")]
pub(super) fn read(home: &Path, authority: &str, file: &str) -> Result<Vec<u8>> {
    const LIMIT: u64 = 16 * 1024 * 1024;
    #[cfg(not(unix))]
    {
        let path = checked_path(&home.canonicalize()?, authority, file, false)?;
        quoin_store::read_regular_file_bounded(&path, LIMIT)
            .map_err(|_| ErrorKind::InvalidData.into())
    }
    #[cfg(unix)]
    {
        use std::io::Read;
        let input = open_overlay(&home.canonicalize()?, authority, file, false)?;
        if !input.metadata()?.is_file() {
            return Err(ErrorKind::InvalidInput.into());
        }
        let mut bytes = Vec::new();
        input.take(LIMIT + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > LIMIT {
            return Err(ErrorKind::InvalidData.into());
        }
        Ok(bytes)
    }
}

#[cfg(unix)]
#[implements("FR-242-AC-1", "FR-242-AC-2", "FR-242-AC-3", "FR-242-AC-4")]
fn open_overlay(root: &Path, authority: &str, file: &str, create: bool) -> Result<File> {
    use rustix::fs::{Mode, OFlags, mkdirat, open, openat};
    use rustix::io::Errno;

    let flags = OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let directory = flags | OFlags::DIRECTORY | OFlags::RDONLY;
    let mut parent = open(root, directory, Mode::empty())?;
    for name in ["clause-text", authority] {
        if create {
            match mkdirat(&parent, name, Mode::from_raw_mode(0o700)) {
                Ok(()) | Err(Errno::EXIST) => {}
                Err(error) => return Err(error.into()),
            }
        }
        parent = openat(&parent, name, directory, Mode::empty())?;
    }
    let access = if create {
        OFlags::CREATE | OFlags::EXCL | OFlags::WRONLY
    } else {
        OFlags::RDONLY | OFlags::NONBLOCK
    };
    Ok(openat(&parent, file, flags | access, Mode::from_raw_mode(0o600))?.into())
}

#[cfg(not(unix))]
#[implements("FR-242-AC-1", "FR-242-AC-2", "FR-242-AC-3", "FR-242-AC-4")]
fn checked_path(
    root: &Path,
    authority: &str,
    file: &str,
    create: bool,
) -> Result<std::path::PathBuf> {
    use std::fs;
    let mut path = root.to_owned();
    for name in ["clause-text", authority] {
        path.push(name);
        if create && !path.try_exists()? {
            fs::create_dir(&path)?;
        }
        if !fs::symlink_metadata(&path)?.is_dir() || path.canonicalize()? != path {
            return Err(ErrorKind::PermissionDenied.into());
        }
    }
    Ok(path.join(file))
}
