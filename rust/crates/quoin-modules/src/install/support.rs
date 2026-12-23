// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Filesystem and registry helpers shared by module installation.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use ix_trace_rs::implements;
use tempfile::{Builder, TempDir};

use crate::error::ModulesError;
use crate::install::MATERIALIZED_MARKER;
use crate::pack::RestrictedSet;
use crate::source::Source;

/// The sets as `authority/id@version`, comma separated.
pub(super) fn render_sets(sets: &[RestrictedSet]) -> String {
    sets.iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}

/// A source resolved to a directory, whatever its type.
pub(super) struct ResolvedSource {
    pub(super) dir: PathBuf,
    pub(super) requested_ref: Option<String>,
    pub(super) source: Source,
}

/// Join `sub` onto `base`, refusing anything that escapes it.
pub(super) fn join_checked(base: &Path, sub: &str) -> Result<PathBuf, ModulesError> {
    if sub.starts_with('/') || sub.split(['/', '\\']).any(|s| s == ".." || s.is_empty()) {
        return Err(ModulesError::UnsafeTreePath {
            entry: sub.to_owned(),
        });
    }
    Ok(base.join(sub))
}

/// The directories that an install created on the way to the modules directory.
///
/// Dropping it removes those that are still empty, so an install that puts no
/// module in place leaves no directory behind either.
#[derive(Debug)]
struct CreatedDirs(Vec<PathBuf>);

impl CreatedDirs {
    /// Create `dir` and every missing parent.
    fn up_to(dir: &Path) -> Result<Self, ModulesError> {
        let missing = Self(
            dir.ancestors()
                .take_while(|ancestor| !ancestor.exists())
                .map(Path::to_path_buf)
                .collect(),
        );
        fs::create_dir_all(dir).map_err(|source| failed(dir, source))?;
        Ok(missing)
    }
}

impl Drop for CreatedDirs {
    fn drop(&mut self) {
        for dir in &self.0 {
            // Fails on a directory with content, which has to stay.
            let _ = fs::remove_dir(dir);
        }
    }
}

/// A complete copy of a module that is not installed yet.
///
/// It lives in a temporary directory beside the installed modules, so putting
/// it in place is a rename. Dropping it removes the copy.
#[derive(Debug)]
pub(super) struct StagedModule {
    // Declared before `_created`: the staging directory has to be gone before
    // the modules directory can be empty.
    staging: TempDir,
    _created: CreatedDirs,
}

impl StagedModule {
    /// Copy `content_root` beside the modules in `modules_dir`.
    #[implements("FR-019-AC-6", "FR-099-AC-11")]
    pub(super) fn copy(content_root: &Path, modules_dir: &Path) -> Result<Self, ModulesError> {
        let created = CreatedDirs::up_to(modules_dir)?;
        let staging = Builder::new()
            .prefix("module-install-")
            .tempdir_in(modules_dir)
            .map_err(|source| failed(modules_dir, source))?;
        let staged = Self {
            staging,
            _created: created,
        };
        let root = staged.root();
        copy_dir(content_root, &root)?;
        let marker = root.join(MATERIALIZED_MARKER);
        fs::write(&marker, b"").map_err(|source| failed(&marker, source))?;
        Ok(staged)
    }

    /// The root of the copy.
    pub(super) fn root(&self) -> PathBuf {
        self.staging.path().join("new")
    }

    /// Put the copy at `target`, then run `record`. When either fails, whatever
    /// was at `target` is moved back.
    ///
    /// The two renames are not one step: a process that is killed between them
    /// leaves the previous module in the staging directory.
    #[implements("FR-019-AC-7")]
    pub(super) fn install(
        self,
        target: &Path,
        record: impl FnOnce() -> Result<(), ModulesError>,
    ) -> Result<(), ModulesError> {
        let previous = self.staging.path().join("previous");
        let had_previous =
            move_if_present(target, &previous).map_err(|source| failed(target, source))?;
        let placed = fs::rename(self.root(), target).map_err(|source| failed(target, source));
        let Err(failure) = placed.and_then(|()| record()) else {
            return Ok(());
        };

        let refused = self.staging.path().join("refused");
        let (error, state) = match move_if_present(target, &refused) {
            Err(error) => (error, "holds the new version, which is not recorded"),
            Ok(_) if !had_previous => return Err(failure),
            Ok(_) => match fs::rename(&previous, target) {
                Ok(()) => return Err(failure),
                Err(error) => (error, "holds no module"),
            },
        };
        let kept = self.staging.keep().join("previous");
        let place = if kept.is_dir() {
            format!("; the previous version is kept at {}", kept.display())
        } else {
            String::new()
        };
        Err(failed(
            target,
            std::io::Error::new(
                error.kind(),
                format!(
                    "{failure}; undoing the install also failed ({error}): {} now {state}{place}",
                    target.display()
                ),
            ),
        ))
    }
}

fn failed(target: &Path, source: std::io::Error) -> ModulesError {
    ModulesError::MaterializeFailed {
        target: target.to_path_buf(),
        source,
    }
}

/// Rename `from`, reporting whether it was there.
fn move_if_present(from: &Path, to: &Path) -> std::io::Result<bool> {
    match fs::rename(from, to) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

pub(super) fn remove_dir_if_present(path: &Path) -> Result<(), ModulesError> {
    match fs::remove_dir_all(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(source) => Err(ModulesError::MaterializeFailed {
            target: path.to_path_buf(),
            source,
        }),
    }
}

/// Recursively copy a directory, skipping symlinks.
///
/// A symlink in a source tree can point outside the module, so it is not
/// followed and not recreated — the same rule the git tree extraction applies.
pub(super) fn copy_dir(from: &Path, to: &Path) -> Result<(), ModulesError> {
    fs::create_dir_all(to).map_err(|e| failed(to, e))?;
    let entries = fs::read_dir(from).map_err(|e| failed(from, e))?;
    for entry in entries {
        let entry = entry.map_err(|e| failed(from, e))?;
        let file_type = entry.file_type().map_err(|e| failed(from, e))?;
        let target = to.join(entry.file_name());
        if file_type.is_symlink() {
            continue;
        }
        if file_type.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), &target).map_err(|e| failed(&target, e))?;
        }
    }
    Ok(())
}

/// An RFC 3339 timestamp for the install record.
///
/// Hand-rolled rather than pulling in a date crate: the registry only needs a
/// sortable instant, and the civil-date arithmetic is the whole of it.
///
/// Millisecond precision is not cosmetic. The TypeScript `writeRegistry` writes
/// `Date.prototype.toISOString()`, which always carries exactly three fractional
/// digits, and both implementations write this same registry file during
/// coexistence. A second-precision stamp here is a different string shape in a
/// field the oracle's goldens pin.
pub(super) fn rfc3339_now() -> String {
    let millis = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    let secs = u64::try_from(millis / 1000).unwrap_or(0);
    let milli = u64::try_from(millis % 1000).unwrap_or(0);
    let (days, rem) = (secs / 86_400, secs % 86_400);
    let (hour, minute, second) = (rem / 3600, (rem % 3600) / 60, rem % 60);
    let (year, month, day) = civil_from_days(i64::try_from(days).unwrap_or(0));
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{milli:03}Z")
}

/// Howard Hinnant's `civil_from_days`, for days since 1970-01-01.
pub(super) fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (
        if m <= 2 { y + 1 } else { y },
        u32::try_from(m).unwrap_or(1),
        u32::try_from(d).unwrap_or(1),
    )
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        reason = "in a test, a panic IS the failure report; the production lints stand"
    )]
    use ix_trace_rs::trace;
    use tempfile::tempdir;

    use super::*;

    /// A module directory whose one file holds `content`.
    fn module(dir: &Path, content: &str) {
        fs::create_dir_all(dir).expect("module directory");
        fs::write(dir.join("rules.yaml"), content).expect("module file");
    }

    fn content(dir: &Path) -> Option<String> {
        fs::read_to_string(dir.join("rules.yaml")).ok()
    }

    /// The names in `dir`, sorted.
    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .expect("directory is readable")
            .map(|entry| entry.expect("entry").file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    fn unrecorded() -> ModulesError {
        ModulesError::RegistryUnwritable {
            path: PathBuf::from("registry.json"),
            source: std::io::Error::other("disk full"),
        }
    }

    /// The staging directory of the one install in progress in `modules`.
    fn staging_in(modules: &Path) -> PathBuf {
        fs::read_dir(modules)
            .expect("directory is readable")
            .map(|entry| entry.expect("entry").path())
            .find(|path| {
                path.file_name()
                    .is_some_and(|name| name.to_string_lossy().starts_with("module-install-"))
            })
            .expect("an install is in progress")
    }

    #[trace("FR-099-AC-11", "FR-019-AC-6")]
    #[test]
    fn tc_1915_failed_materialization_does_not_publish_completion_marker() {
        let scratch = tempdir().expect("scratch directory");
        let missing_source = scratch.path().join("missing-source");
        let modules = scratch.path().join("filament/modules");

        let error = StagedModule::copy(&missing_source, &modules)
            .expect_err("an unreadable source tree cannot be copied");
        assert!(matches!(error, ModulesError::MaterializeFailed { .. }));
        assert_eq!(names(scratch.path()), [] as [String; 0]);
    }

    #[trace("FR-019-AC-7")]
    #[test]
    fn tc_2546_010_a_module_that_cannot_be_recorded_gives_the_previous_one_back() {
        let scratch = tempdir().expect("scratch directory");
        let (source, modules) = (scratch.path().join("src"), scratch.path().join("modules"));
        let target = modules.join("mod");
        module(&source, "new");

        let staged = StagedModule::copy(&source, &modules).expect("copied");
        let error = staged
            .install(&target, || {
                assert_eq!(content(&target).as_deref(), Some("new"));
                Err(unrecorded())
            })
            .expect_err("the record fails");
        assert!(matches!(error, ModulesError::RegistryUnwritable { .. }));
        assert!(!modules.exists(), "a failed first install leaves nothing");

        module(&target, "old");
        let staged = StagedModule::copy(&source, &modules).expect("copied");
        let error = staged
            .install(&target, || Err(unrecorded()))
            .expect_err("the record fails");
        assert!(matches!(error, ModulesError::RegistryUnwritable { .. }));
        assert_eq!(content(&target).as_deref(), Some("old"));
        assert_eq!(names(&modules), ["mod"]);
    }

    /// Replace `old` by `new` in an install that cannot be recorded, with
    /// `sabotage` applied to its staging directory before the undo.
    ///
    /// The message has to state what is on disk: `installed` at the target, and
    /// the place of the previous version only when it is `kept`.
    fn assert_failed_undo(sabotage: impl Fn(&Path), installed: Option<&str>, kept: bool) {
        let scratch = tempdir().expect("scratch directory");
        let (source, modules) = (scratch.path().join("src"), scratch.path().join("modules"));
        let target = modules.join("mod");
        module(&source, "new");
        module(&target, "old");

        let staged = StagedModule::copy(&source, &modules).expect("copied");
        let error = staged
            .install(&target, || {
                sabotage(&staging_in(&modules));
                Err(unrecorded())
            })
            .expect_err("the record fails");

        let message = error.to_string();
        let state = match installed {
            Some(_) => "now holds the new version",
            None => "now holds no module",
        };
        for part in ["disk full", state] {
            assert!(message.contains(part), "no {part}: {message}");
        }
        assert!(!message.contains("restored"), "{message}");
        assert_eq!(content(&target).as_deref(), installed, "{message}");
        let previous = staging_in(&modules).join("previous");
        let place = format!("the previous version is kept at {}", previous.display());
        assert_eq!(message.contains(&place), kept, "{message}");
        assert_eq!(content(&previous).as_deref(), kept.then_some("old"));
    }

    #[trace("FR-019-AC-7")]
    #[test]
    fn tc_2546_011_a_failed_undo_states_what_is_installed_now() {
        let block_refused = |staging: &Path| module(&staging.join("refused"), "in the way");
        let lose_previous = |staging: &Path| fs::remove_dir_all(staging.join("previous")).unwrap();
        let block_and_lose = |staging: &Path| {
            block_refused(staging);
            lose_previous(staging);
        };
        assert_failed_undo(block_refused, Some("new"), true);
        assert_failed_undo(lose_previous, None, false);
        assert_failed_undo(block_and_lose, Some("new"), false);
    }
}
