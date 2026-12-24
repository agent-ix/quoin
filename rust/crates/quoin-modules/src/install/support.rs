// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Filesystem and registry helpers shared by module installation.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use ix_trace_rs::implements;
use tempfile::{Builder, TempDir};

use crate::error::ModulesError;
use crate::ids::ModuleName;
use crate::install::MATERIALIZED_MARKER;
use crate::install::named_files::{NamedFiles, Peer, Place};
use crate::pack::RestrictedSet;
use crate::registry::ModuleRegistry;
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

/// The folder of the modules directory that holds modules on their way in or
/// out, as `<install>/<state>/<module>`.
///
/// It is on the disk of the installed modules, so that a rename works. A reader
/// of installed modules opens `<modules>/X` and `<modules>/X/Y` only, so none
/// finds a manifest here.
pub(super) const STAGING_DIR: &str = ".quoin-install";

/// The states of a module in the folder of one install.
pub(super) const STATES: [&str; 3] = ["new", "previous", "refused"];

/// The directories that an install created on the way to the modules directory.
///
/// Dropping it removes those that are still empty, so an install that puts no
/// module in place leaves no directory behind either.
#[derive(Debug)]
struct CreatedDirs(Vec<PathBuf>);

impl CreatedDirs {
    /// Create the staging directory in `modules_dir` and every missing parent.
    ///
    /// The staging directory counts as created when it was already there: an
    /// empty one is of no use to anybody.
    fn staging_in(modules_dir: &Path) -> std::io::Result<(Self, PathBuf)> {
        let staging = modules_dir.join(STAGING_DIR);
        let missing = modules_dir
            .ancestors()
            .take_while(|ancestor| !ancestor.exists())
            .map(Path::to_path_buf);
        let created = Self(std::iter::once(staging.clone()).chain(missing).collect());
        fs::create_dir_all(&staging)?;
        Ok((created, staging.canonicalize()?))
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
/// It lives in a temporary folder of the [staging directory](STAGING_DIR), so
/// putting it in place is a rename. Dropping it removes the copy.
#[derive(Debug)]
pub(super) struct StagedModule {
    // Declared before `_created`: the staging directory has to be gone before
    // the modules directory can be empty.
    staging: TempDir,
    _created: CreatedDirs,
    name: ModuleName,
    source: PathBuf,
    /// The symbolic links of the source, which the copy does not have.
    links: Vec<PathBuf>,
}

impl StagedModule {
    /// Copy the module `name` from `content_root`, to be installed in
    /// `modules_dir`.
    #[implements("FR-019-AC-6", "FR-019-AC-8", "FR-099-AC-11")]
    pub(super) fn copy(
        content_root: &Path,
        name: &ModuleName,
        modules_dir: &Path,
    ) -> Result<Self, ModulesError> {
        let target = name.dir_under(modules_dir);
        let staged = || -> std::io::Result<Self> {
            let (created, staging_dir) = CreatedDirs::staging_in(modules_dir)?;
            let mut staged = Self {
                staging: Builder::new().prefix("install-").tempdir_in(staging_dir)?,
                _created: created,
                name: name.clone(),
                source: content_root.to_path_buf(),
                links: Vec::new(),
            };
            for state in STATES {
                fs::create_dir(staged.staging.path().join(state))?;
            }
            let root = staged.root();
            copy_dir(content_root, &root, &mut staged.links)?;
            staged.links.sort_unstable();
            fs::write(root.join(MATERIALIZED_MARKER), b"")?;
            Ok(staged)
        };
        staged().map_err(|source| failed(&target, source))
    }

    /// The place of this module in one state of the install. The last component
    /// is the module's own folder name, which a nested manifest depends on.
    fn place(&self, state: &str) -> PathBuf {
        self.name.dir_under(&self.staging.path().join(state))
    }

    /// The root of the copy.
    pub(super) fn root(&self) -> PathBuf {
        self.place("new")
    }

    /// This module as the others of the same install see it.
    pub(super) fn as_peer(&self, modules_dir: &Path) -> Peer {
        Peer {
            target: self.name.dir_under(modules_dir),
            copy: self.root(),
            source: self.source.clone(),
            links: self.own_links().map(Path::to_path_buf).collect(),
        }
    }

    /// The links of the source, relative to it.
    fn own_links(&self) -> impl Iterator<Item = &Path> {
        self.links
            .iter()
            .filter_map(|link| link.strip_prefix(&self.source).ok())
    }

    /// The name of the module.
    pub(super) fn name(&self) -> &ModuleName {
        &self.name
    }

    /// Whether the copy has a regular file where `file` stands once it is
    /// installed, or `None` when `file` is not one of this module.
    pub(super) fn keeps(&self, file: &Path, modules_dir: &Path) -> Option<bool> {
        let own = file.strip_prefix(self.name.dir_under(modules_dir)).ok()?;
        Some(self.root().join(own).is_file())
    }

    /// Judge the files that the copied `manifest` names, for a module that will
    /// stand in `modules_dir`, beside those of `registry` and `peers`.
    pub(super) fn named_files(
        &self,
        manifest: &Path,
        modules_dir: &Path,
        registry: &ModuleRegistry,
        peers: &[Peer],
    ) -> Result<NamedFiles, ModulesError> {
        let root = self.root();
        let target = &self.name.dir_under(modules_dir);
        let place = Place {
            copy: &root,
            links: self.own_links().collect(),
            target,
            modules: modules_dir,
            peers,
            installed: registry
                .plugins
                .iter()
                .map(|module| module.name.dir_under(modules_dir))
                .collect(),
        };
        place.judge(manifest)
    }

    /// Copy the modules that have the files `named` to the same place beside this
    /// copy, so the copy loads as the module will, and return their folders.
    ///
    /// The whole module is copied: a file of it can refer to another one. Its
    /// symbolic links are left out, as those of every copy.
    #[implements("FR-019-AC-11", "FR-019-AC-17")]
    pub(super) fn copy_neighbours(
        &self,
        named: &NamedFiles,
        modules_dir: &Path,
        peers: &[Peer],
    ) -> Result<Vec<PathBuf>, ModulesError> {
        let folders: BTreeSet<&Path> = named
            .neighbours
            .iter()
            .filter_map(|file| {
                let own = file.strip_prefix(modules_dir).ok()?;
                Some(Path::new(own.components().next()?.as_os_str()))
            })
            .collect();
        folders
            .into_iter()
            .map(|folder| {
                let installed = modules_dir.join(folder);
                // A module of the same install is read as its new version.
                let peer = peers.iter().find(|peer| peer.target == installed);
                let beside = self.staging.path().join("new").join(folder);
                copy_dir(
                    peer.map_or(&installed, |peer| &peer.copy),
                    &beside,
                    &mut Vec::new(),
                )
                .map_err(|source| failed(&self.name.dir_under(modules_dir), source))?;
                Ok(beside)
            })
            .collect()
    }

    /// Whether `file` of the source is a symbolic link or is below one.
    pub(super) fn is_link(&self, file: &Path) -> bool {
        self.links.iter().any(|link| file.starts_with(link))
    }

    /// `text` about the copy, told about the source.
    ///
    /// The copy is gone when a user reads the text. A file that the text names
    /// and that is a symbolic link in the source is reported as such.
    #[implements("FR-019-AC-10")]
    pub(super) fn in_source_terms(&self, text: &str) -> String {
        let told = text.replace(
            &self.root().display().to_string(),
            &self.source.display().to_string(),
        );
        let named = self
            .links
            .iter()
            .map(|link| link.display().to_string())
            .filter(|link| told.contains(link))
            .map(|link| {
                format!("\n{link} is a symbolic link; an install does not copy symbolic links")
            })
            .collect::<Vec<_>>();
        told + &named.concat()
    }

    /// [`install_all`] of this one copy.
    #[cfg(test)]
    fn install(
        self,
        target: &Path,
        record: impl FnOnce() -> Result<(), ModulesError>,
    ) -> Result<(), ModulesError> {
        install_all(vec![(self, target.to_path_buf())], record)
    }

    /// Give the previous module back after `failure`, and return the error to
    /// report.
    ///
    /// Only a copy that this install `placed` is moved away: any other module at
    /// `target` came from a program that does not take part in the lock.
    fn undo(
        self,
        target: &Path,
        placed: bool,
        had_previous: bool,
        failure: ModulesError,
    ) -> ModulesError {
        let previous = self.place("previous");
        let moved_away = if placed {
            move_if_present(target, &self.place("refused")).map(|_| ())
        } else {
            Ok(())
        };
        let (error, state) = match moved_away {
            Err(error) => (error, "holds the new version, which is not recorded"),
            Ok(()) if !had_previous => return failure,
            Ok(()) => match fs::rename(&previous, target) {
                Ok(()) => return failure,
                Err(error) if target.exists() => {
                    (error, "holds a module that this install did not put there")
                }
                Err(error) => (error, "holds no module"),
            },
        };
        // Keeps the staging folder, and with it the previous version.
        let _ = self.staging.keep();
        let place = if previous.is_dir() {
            format!("; the previous version is kept at {}", previous.display())
        } else {
            String::new()
        };
        failed(
            target,
            std::io::Error::new(
                error.kind(),
                format!(
                    "{failure}; undoing the install also failed ({error}): {} now {state}{place}",
                    target.display()
                ),
            ),
        )
    }
}

/// Put each copy at its target, then run `record`. When one of these fails, the
/// modules that were at the targets are moved back.
///
/// The renames are not one step: a process that is killed between them leaves a
/// previous module in the staging directory.
#[implements("FR-019-AC-7", "FR-019-AC-14")]
pub(super) fn install_all(
    modules: Vec<(StagedModule, PathBuf)>,
    record: impl FnOnce() -> Result<(), ModulesError>,
) -> Result<(), ModulesError> {
    // Each entry: the copy, its target, whether the copy is there, and whether
    // a previous module was moved aside.
    let mut moved = Vec::with_capacity(modules.len());
    let mut failure = None;
    for (staged, target) in modules {
        let had_previous = match move_if_present(&target, &staged.place("previous")) {
            Ok(had_previous) => had_previous,
            Err(source) => {
                failure = Some(failed(&target, source));
                break;
            }
        };
        let placed = fs::rename(staged.root(), &target);
        if let Err(source) = &placed {
            let source = std::io::Error::new(source.kind(), source.to_string());
            failure = Some(failed(&target, source));
        }
        moved.push((staged, target, placed.is_ok(), had_previous));
        if failure.is_some() {
            break;
        }
    }
    let failure = match failure {
        Some(failure) => failure,
        None => match record() {
            Ok(()) => return Ok(()),
            Err(failure) => failure,
        },
    };
    Err(moved.into_iter().rev().fold(
        failure,
        |failure, (staged, target, placed, had_previous)| {
            staged.undo(&target, placed, had_previous, failure)
        },
    ))
}

/// Move the folders of `names` out of `modules_dir`, then run `record`. When one
/// of these fails, the folders are moved back. The folders are deleted only
/// after `record`.
#[implements("FR-019-AC-16")]
pub(super) fn remove_all(
    modules_dir: &Path,
    names: &[ModuleName],
    record: impl FnOnce() -> Result<(), ModulesError>,
) -> Result<(), ModulesError> {
    // Declared before `staging`, so that the staging folder goes first.
    let (_created, staging_dir) =
        CreatedDirs::staging_in(modules_dir).map_err(|source| failed(modules_dir, source))?;
    let staging = Builder::new()
        .prefix("remove-")
        .tempdir_in(staging_dir)
        .map_err(|source| failed(modules_dir, source))?;
    let previous = staging.path().join("previous");
    fs::create_dir(&previous).map_err(|source| failed(modules_dir, source))?;
    let mut moved = Vec::with_capacity(names.len());
    let moved_out = names.iter().try_for_each(|name| {
        let target = name.dir_under(modules_dir);
        let aside = name.dir_under(&previous);
        if move_if_present(&target, &aside).map_err(|source| failed(&target, source))? {
            moved.push((target, aside));
        }
        Ok(())
    });
    let Err(failure) = moved_out.and_then(|()| record()) else {
        return Ok(());
    };
    let stuck: Vec<String> = moved
        .iter()
        .rev()
        .filter_map(|(target, aside)| {
            let error = fs::rename(aside, target).err()?;
            Some(format!(
                "{} could not be moved back ({error}) and is kept at {}",
                target.display(),
                aside.display()
            ))
        })
        .collect();
    if stuck.is_empty() {
        return Err(failure);
    }
    // Keeps the staging folder, and with it the modules.
    let _ = staging.keep();
    Err(failed(
        modules_dir,
        std::io::Error::other(format!("{failure}; {}", stuck.join("; "))),
    ))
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

/// Recursively copy a directory, collecting the symlinks in `links` instead of
/// copying them.
///
/// A symlink in a source tree can point outside the module, so it is not
/// followed and not recreated — the same rule the git tree extraction applies.
/// An error names the file or directory of the source.
fn copy_dir(from: &Path, to: &Path, links: &mut Vec<PathBuf>) -> std::io::Result<()> {
    let copying = |path: &Path, error: std::io::Error| {
        std::io::Error::new(error.kind(), format!("copying {}: {error}", path.display()))
    };
    fs::create_dir_all(to).map_err(|e| copying(from, e))?;
    for entry in fs::read_dir(from).map_err(|e| copying(from, e))? {
        let entry = entry.map_err(|e| copying(from, e))?;
        let path = entry.path();
        let file_type = entry.file_type().map_err(|e| copying(&path, e))?;
        let target = to.join(entry.file_name());
        if file_type.is_symlink() {
            links.push(path);
        } else if file_type.is_dir() {
            copy_dir(&path, &target, links)?;
        } else {
            fs::copy(&path, &target).map_err(|e| copying(&path, e))?;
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

    /// The staging folder of the one install in progress in `modules`.
    fn staging_in(modules: &Path) -> PathBuf {
        let staging = modules
            .join(STAGING_DIR)
            .canonicalize()
            .expect("staging directory");
        let installs = names(&staging);
        assert_eq!(installs.len(), 1, "one install is in progress");
        staging.join(installs.concat())
    }

    fn copied(source: &Path, modules: &Path) -> StagedModule {
        let name = ModuleName::new("mod").expect("legal name");
        StagedModule::copy(source, &name, modules).expect("copied")
    }

    #[trace("FR-099-AC-11", "FR-019-AC-6")]
    #[test]
    fn tc_1915_failed_materialization_does_not_publish_completion_marker() {
        let scratch = tempdir().expect("scratch directory");
        let missing_source = scratch.path().join("missing-source");
        let modules = scratch.path().join("filament/modules");

        let name = ModuleName::new("mod").expect("legal name");
        let error = StagedModule::copy(&missing_source, &name, &modules)
            .expect_err("an unreadable source tree cannot be copied");
        assert!(matches!(error, ModulesError::MaterializeFailed { .. }));
        let message = error.to_string();
        assert!(
            message.contains(&missing_source.display().to_string()),
            "{message}"
        );
        assert!(!message.contains(STAGING_DIR), "{message}");
        assert_eq!(names(scratch.path()), [] as [String; 0]);
    }

    #[trace("FR-019-AC-7")]
    #[test]
    fn tc_2546_010_a_module_that_cannot_be_recorded_gives_the_previous_one_back() {
        let scratch = tempdir().expect("scratch directory");
        let (source, modules) = (scratch.path().join("src"), scratch.path().join("modules"));
        let target = modules.join("mod");
        module(&source, "new");

        let staged = copied(&source, &modules);
        let error = staged
            .install(&target, || {
                assert_eq!(content(&target).as_deref(), Some("new"));
                Err(unrecorded())
            })
            .expect_err("the record fails");
        assert!(matches!(error, ModulesError::RegistryUnwritable { .. }));
        assert!(!modules.exists(), "a failed first install leaves nothing");

        module(&target, "old");
        let staged = copied(&source, &modules);
        let error = staged
            .install(&target, || Err(unrecorded()))
            .expect_err("the record fails");
        assert!(matches!(error, ModulesError::RegistryUnwritable { .. }));
        assert_eq!(content(&target).as_deref(), Some("old"));
        assert_eq!(names(&modules), ["mod"]);
    }

    #[trace("FR-019-AC-7")]
    #[test]
    fn tc_2546_014_a_failed_install_moves_away_only_its_own_module() {
        let scratch = tempdir().expect("scratch directory");
        let (source, modules) = (scratch.path().join("src"), scratch.path().join("modules"));
        let target = modules.join("mod");
        module(&source, "new");
        module(&target, "old");

        // The copy is gone, so it cannot be put in place.
        let staged = copied(&source, &modules);
        fs::remove_dir_all(staged.root()).expect("copy removed");
        let error = staged
            .install(&target, || unreachable!("nothing was put in place"))
            .expect_err("there is no copy");
        assert!(matches!(error, ModulesError::MaterializeFailed { .. }));
        assert_eq!(content(&target).as_deref(), Some("old"));
        assert_eq!(names(&modules), ["mod"]);

        // Another program put its module at the target after the previous one
        // was moved aside.
        let staged = copied(&source, &modules);
        let previous = staged.place("previous");
        fs::rename(&target, &previous).expect("previous moved aside");
        module(&target, "foreign");
        let message = staged.undo(&target, false, true, unrecorded()).to_string();
        assert_eq!(content(&target).as_deref(), Some("foreign"));
        assert_eq!(content(&previous).as_deref(), Some("old"));
        for part in [
            "disk full",
            "holds a module that this install did not put there",
            &previous.display().to_string(),
        ] {
            assert!(message.contains(part), "no {part}: {message}");
        }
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

        let staged = copied(&source, &modules);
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
        let previous = staging_in(&modules).join("previous/mod");
        let place = format!("the previous version is kept at {}", previous.display());
        assert_eq!(message.contains(&place), kept, "{message}");
        assert_eq!(content(&previous).as_deref(), kept.then_some("old"));
    }

    #[trace("FR-019-AC-7")]
    #[test]
    fn tc_2546_011_a_failed_undo_states_what_is_installed_now() {
        let block_refused = |staging: &Path| module(&staging.join("refused/mod"), "in the way");
        let lose_previous =
            |staging: &Path| fs::remove_dir_all(staging.join("previous/mod")).unwrap();
        let block_and_lose = |staging: &Path| {
            block_refused(staging);
            lose_previous(staging);
        };
        assert_failed_undo(block_refused, Some("new"), true);
        assert_failed_undo(lose_previous, None, false);
        assert_failed_undo(block_and_lose, Some("new"), false);
    }
}
