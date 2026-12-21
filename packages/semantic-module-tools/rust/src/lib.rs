// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! Stage semantic-module payloads for npm packaging and stamp release versions.
//!
//! The package-specific launcher supplies paths and payload names; this module
//! owns clearing, copying and release-tag interpretation for every consumer.

use std::env;
use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_TRANSACTION: AtomicU64 = AtomicU64::new(0);

/// Failure while validating or applying a staging request.
#[derive(Debug)]
pub struct StageError {
    message: String,
}

impl StageError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl Display for StageError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl Error for StageError {}

/// Replace package-root entries with copies from `source_root`.
///
/// Every payload entry must be a normal relative path. Missing source entries
/// clear stale destination entries without creating a replacement. With
/// `clean` set, source entries are not read and all named destinations are
/// removed. Unlisted package-root entries are left alone.
///
/// # Errors
///
/// Returns an error for an empty or unsafe payload, a missing required source
/// root, unsupported symbolic links, or a filesystem operation that fails.
pub fn stage_payload(
    package_root: &Path,
    source_root: Option<&Path>,
    payload: &[PathBuf],
    clean: bool,
) -> Result<(), StageError> {
    if payload.is_empty() {
        return Err(StageError::new("payload must contain at least one path"));
    }
    if !clean && source_root.is_none() {
        return Err(StageError::new(
            "source root is required unless staging is clean-only",
        ));
    }
    let package_root = canonical_directory(package_root, "package root")?;
    let source_root = if clean {
        None
    } else {
        Some(canonical_directory(
            source_root.ok_or_else(|| StageError::new("source root is required"))?,
            "source root",
        )?)
    };
    let plan = build_plan(&package_root, source_root.as_deref(), payload, clean)?;
    apply_plan(&package_root, &plan)
}

/// Stamp the package version from a release tag when it matches `v?X.Y.Z`.
///
/// The `GITHUB_REF_NAME` environment variable is read when `ref_name` is
/// `None`. Returns `true` only when the package file was changed.
///
/// # Errors
///
/// Returns an error when the package file cannot be read or written, or when
/// it is not a JSON object with a top-level string `version` field.
pub fn stamp_release_version(
    package_json: &Path,
    ref_name: Option<&str>,
) -> Result<bool, StageError> {
    let Some(version) = release_version(ref_name) else {
        return Ok(false);
    };
    let original = fs::read_to_string(package_json).map_err(|error| {
        StageError::new(format!(
            "could not read {}: {error}",
            package_json.display()
        ))
    })?;
    let mut package: serde_json::Value = serde_json::from_str(&original).map_err(|error| {
        StageError::new(format!(
            "{} is not valid JSON: {error}",
            package_json.display()
        ))
    })?;
    let object = package.as_object_mut().ok_or_else(|| {
        StageError::new(format!(
            "{} must contain a JSON object",
            package_json.display()
        ))
    })?;
    let current = object
        .get("version")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| {
            StageError::new(format!(
                "{} has no top-level string version field",
                package_json.display()
            ))
        })?;
    if current == version {
        return Ok(false);
    }
    object.insert("version".to_owned(), serde_json::Value::String(version));
    let updated = serde_json::to_string_pretty(&package)
        .map_err(|error| StageError::new(format!("could not encode package JSON: {error}")))?
        + "\n";
    fs::write(package_json, updated).map_err(|error| {
        StageError::new(format!(
            "could not write {}: {error}",
            package_json.display()
        ))
    })?;
    Ok(true)
}

/// Validate a release package file before payload staging mutates any output.
pub fn validate_release_package(
    package_json: &Path,
    ref_name: Option<&str>,
) -> Result<(), StageError> {
    if release_version(ref_name).is_none() {
        return Ok(());
    }
    let original = fs::read_to_string(package_json).map_err(|error| {
        StageError::new(format!(
            "could not read {}: {error}",
            package_json.display()
        ))
    })?;
    let package: serde_json::Value = serde_json::from_str(&original).map_err(|error| {
        StageError::new(format!(
            "{} is not valid JSON: {error}",
            package_json.display()
        ))
    })?;
    if package
        .get("version")
        .and_then(serde_json::Value::as_str)
        .is_none()
    {
        return Err(StageError::new(format!(
            "{} has no top-level string version field",
            package_json.display()
        )));
    }
    Ok(())
}

/// Return a semantic version only for the package's supported release-tag form.
pub fn release_version(ref_name: Option<&str>) -> Option<String> {
    let environment_name;
    let ref_name = if let Some(ref_name) = ref_name {
        ref_name
    } else {
        environment_name = env::var("GITHUB_REF_NAME").ok()?;
        &environment_name
    };
    let version = ref_name.strip_prefix('v').unwrap_or(ref_name);
    let mut pieces = version.splitn(2, ['-', '+']);
    let core = pieces.next()?;
    let suffix = pieces.next();
    let mut numbers = core.split('.');
    if ![numbers.next()?, numbers.next()?, numbers.next()?]
        .iter()
        .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
        || numbers.next().is_some()
        || suffix.is_some_and(str::is_empty)
    {
        return None;
    }
    Some(version.to_owned())
}

#[derive(Debug)]
struct PayloadPlan {
    source: Option<PathBuf>,
    target: PathBuf,
}

fn build_plan(
    package_root: &Path,
    source_root: Option<&Path>,
    payload: &[PathBuf],
    clean: bool,
) -> Result<Vec<PayloadPlan>, StageError> {
    let mut plan = Vec::with_capacity(payload.len());
    for entry in payload {
        validate_payload_path(entry)?;
        let target = package_root.join(entry);
        validate_entry_path(package_root, entry, "package target")?;
        let source = if clean {
            None
        } else {
            let source_root =
                source_root.ok_or_else(|| StageError::new("source root is required"))?;
            validate_entry_path(source_root, entry, "source payload")?;
            let source = source_root.join(entry);
            match fs::symlink_metadata(&source) {
                Ok(_) => {
                    validate_tree(&source)?;
                    let canonical_source = fs::canonicalize(&source).map_err(|error| {
                        StageError::new(format!(
                            "could not resolve source payload {}: {error}",
                            source.display()
                        ))
                    })?;
                    if paths_overlap(&canonical_source, &target) {
                        return Err(StageError::new(format!(
                            "source and package target overlap for {}",
                            entry.display()
                        )));
                    }
                    Some(canonical_source)
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound => None,
                Err(error) => {
                    return Err(StageError::new(format!(
                        "could not inspect source payload {}: {error}",
                        source.display()
                    )));
                }
            }
        };
        if plan
            .iter()
            .any(|existing: &PayloadPlan| paths_overlap(&existing.target, &target))
        {
            return Err(StageError::new(format!(
                "payload destinations overlap at {}",
                target.display()
            )));
        }
        plan.push(PayloadPlan { source, target });
    }
    Ok(plan)
}

fn validate_payload_path(path: &Path) -> Result<(), StageError> {
    let mut components = path.components();
    if !matches!(components.next(), Some(Component::Normal(_))) || components.next().is_some() {
        return Err(StageError::new(format!(
            "payload path must be one top-level relative name: {}",
            path.display()
        )));
    }
    Ok(())
}

fn canonical_directory(path: &Path, label: &str) -> Result<PathBuf, StageError> {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        env::current_dir()
            .map_err(|error| {
                StageError::new(format!("could not resolve current directory: {error}"))
            })?
            .join(path)
    };
    let mut ancestor = PathBuf::new();
    for component in absolute.components() {
        match component {
            Component::RootDir => ancestor.push(component.as_os_str()),
            Component::CurDir => continue,
            Component::ParentDir => {
                ancestor.pop();
                continue;
            }
            Component::Normal(name) => ancestor.push(name),
            Component::Prefix(prefix) => ancestor.push(prefix.as_os_str()),
        }
        match fs::symlink_metadata(&ancestor) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                return Err(StageError::new(format!(
                    "{label} path traverses symbolic link {}",
                    ancestor.display()
                )));
            }
            Ok(_) => {}
            Err(error) => {
                return Err(StageError::new(format!(
                    "could not inspect {label} path {}: {error}",
                    ancestor.display()
                )));
            }
        }
    }
    let canonical = fs::canonicalize(path).map_err(|error| {
        StageError::new(format!(
            "could not resolve {label} {}: {error}",
            path.display()
        ))
    })?;
    if !canonical.is_dir() {
        return Err(StageError::new(format!(
            "{label} {} is not a directory",
            path.display()
        )));
    }
    Ok(canonical)
}

fn validate_entry_path(root: &Path, entry: &Path, label: &str) -> Result<(), StageError> {
    let path = root.join(entry);
    match fs::symlink_metadata(&path) {
        Ok(metadata) if metadata.file_type().is_symlink() => Err(StageError::new(format!(
            "{label} {} must not be a symbolic link",
            path.display()
        ))),
        Ok(_) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(StageError::new(format!(
            "could not inspect {label} {}: {error}",
            path.display()
        ))),
    }
}

fn validate_tree(path: &Path) -> Result<(), StageError> {
    let metadata = fs::symlink_metadata(path).map_err(|error| {
        StageError::new(format!("could not inspect {}: {error}", path.display()))
    })?;
    if metadata.file_type().is_symlink() {
        return Err(StageError::new(format!(
            "staged payload contains symbolic link {}",
            path.display()
        )));
    }
    if metadata.is_dir() {
        for child in fs::read_dir(path).map_err(|error| {
            StageError::new(format!("could not read {}: {error}", path.display()))
        })? {
            let child = child.map_err(|error| StageError::new(error.to_string()))?;
            validate_tree(&child.path())?;
        }
    } else if !metadata.is_file() {
        return Err(StageError::new(format!(
            "staged payload contains unsupported file {}",
            path.display()
        )));
    }
    Ok(())
}

fn paths_overlap(left: &Path, right: &Path) -> bool {
    left.starts_with(right) || right.starts_with(left)
}

fn apply_plan(package_root: &Path, plan: &[PayloadPlan]) -> Result<(), StageError> {
    let transaction = create_transaction_dir(package_root)?;
    let staged = transaction.join("new");
    let backups = transaction.join("old");
    let stage_result = (|| {
        for (index, item) in plan.iter().enumerate() {
            if let Some(source) = &item.source {
                let target = staged.join(index.to_string());
                copy_entry(source, &target).map_err(|error| {
                    StageError::new(format!("could not stage {}: {error}", source.display()))
                })?;
            }
        }
        Ok::<(), StageError>(())
    })();
    if let Err(error) = stage_result {
        let _ = fs::remove_dir_all(&transaction);
        return Err(error);
    }

    let mut backed_up = Vec::new();
    let mut installed = Vec::new();
    for (index, item) in plan.iter().enumerate() {
        if item.target.exists() {
            let backup = backups.join(index.to_string());
            if let Err(error) =
                fs::create_dir_all(&backups).and_then(|()| fs::rename(&item.target, &backup))
            {
                rollback(&transaction, &backed_up, &installed)?;
                return Err(StageError::new(format!(
                    "could not preserve existing destination {}: {error}",
                    item.target.display()
                )));
            }
            backed_up.push((item.target.clone(), backup));
        }
        if item.source.is_some() {
            let staged_target = staged.join(index.to_string());
            if let Err(error) = fs::rename(&staged_target, &item.target) {
                rollback(&transaction, &backed_up, &installed)?;
                return Err(StageError::new(format!(
                    "could not install staged destination {}: {error}",
                    item.target.display()
                )));
            }
            installed.push(item.target.clone());
        }
    }
    // The replacement is committed; cleanup failure can leave hidden backups,
    // but cannot make the published payload operation fail.
    let _ = fs::remove_dir_all(&transaction);
    Ok(())
}

fn create_transaction_dir(package_root: &Path) -> Result<PathBuf, StageError> {
    for _ in 0..100 {
        let serial = NEXT_TRANSACTION.fetch_add(1, Ordering::Relaxed);
        let candidate = package_root.join(format!(
            ".semantic-module-stage-{}-{serial}",
            std::process::id()
        ));
        match fs::create_dir(&candidate) {
            Ok(()) => return Ok(candidate),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => {
                return Err(StageError::new(format!(
                    "could not create staging transaction in {}: {error}",
                    package_root.display()
                )));
            }
        }
    }
    Err(StageError::new(
        "could not allocate a unique staging transaction directory",
    ))
}

fn rollback(
    transaction: &Path,
    backed_up: &[(PathBuf, PathBuf)],
    installed: &[PathBuf],
) -> Result<(), StageError> {
    let mut failures = Vec::new();
    for target in installed.iter().rev() {
        if let Err(error) = remove_entry_if_present(target) {
            failures.push(format!("could not remove {}: {error}", target.display()));
        }
    }
    for (target, backup) in backed_up.iter().rev() {
        if let Err(error) = fs::rename(backup, target) {
            failures.push(format!("could not restore {}: {error}", target.display()));
        }
    }
    let _ = fs::remove_dir_all(transaction);
    if failures.is_empty() {
        Ok(())
    } else {
        Err(StageError::new(format!(
            "staging failed and rollback was incomplete: {}",
            failures.join("; ")
        )))
    }
}

fn remove_entry_if_present(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_dir() => fs::remove_dir_all(path),
        Ok(_) => fs::remove_file(path),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

fn copy_entry(source: &Path, target: &Path) -> io::Result<()> {
    let metadata = fs::symlink_metadata(source)?;
    if metadata.file_type().is_symlink() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "symbolic links are not supported in staged payloads",
        ));
    }
    if metadata.is_dir() {
        fs::create_dir_all(target)?;
        for child in fs::read_dir(source)? {
            let child = child?;
            copy_entry(&child.path(), &target.join(child.file_name()))?;
        }
        return Ok(());
    }
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::copy(source, target)?;
    Ok(())
}

/// Stamp the release version from the process environment, skipping clean mode.
///
/// # Errors
///
/// Returns an error if release stamping selects a package file that cannot be
/// read or written, or whose top-level version field is invalid.
pub fn stamp_from_environment(package_json: &Path, clean: bool) -> Result<bool, StageError> {
    if clean {
        return Ok(false);
    }
    let ref_name = env::var("GITHUB_REF_NAME").ok();
    stamp_release_version(package_json, ref_name.as_deref())
}

/// Resolve a consumer's module directory by prefix and `manifest.yaml` marker.
///
/// # Errors
///
/// Returns an error if the package root cannot be read, or if no unique
/// matching module directory exists.
pub fn find_module_root(package_root: &Path, prefix: &str) -> Result<PathBuf, StageError> {
    let entries = fs::read_dir(package_root).map_err(|error| {
        StageError::new(format!(
            "could not read {}: {error}",
            package_root.display()
        ))
    })?;
    let mut matches = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|error| StageError::new(error.to_string()))?;
        let name = entry.file_name();
        if !name.to_string_lossy().starts_with(prefix) || !entry.path().is_dir() {
            continue;
        }
        if entry.path().join("manifest.yaml").is_file() {
            matches.push(entry.path());
        }
    }
    match matches.as_slice() {
        [root] => Ok(root.clone()),
        [] => Err(StageError::new(format!(
            "no {prefix} directory containing manifest.yaml found in {}",
            package_root.display()
        ))),
        _ => Err(StageError::new(format!(
            "multiple {prefix} directories containing manifest.yaml found in {}",
            package_root.display()
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        find_module_root, release_version, stage_payload, stamp_release_version,
        validate_release_package,
    };
    use std::fs;
    use std::io;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> io::Result<Self> {
            let serial = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "semantic-module-staging-{}-{serial}",
                std::process::id()
            ));
            fs::create_dir_all(&path)?;
            Ok(Self(path))
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn staging_replaces_old_payload_and_copies_configured_paths() -> io::Result<()> {
        let temp = TempDir::new()?;
        let root = temp.path().join("package");
        let source = root.join("spec_objects_quality");
        fs::create_dir_all(source.join("schemas"))?;
        fs::write(source.join("manifest.yaml"), "module: quality\n")?;
        fs::write(source.join("schemas/New.json"), "{}\n")?;
        fs::create_dir_all(root.join("schemas"))?;
        fs::write(root.join("schemas/Obsolete.json"), "{}\n")?;
        let payload = [PathBuf::from("manifest.yaml"), PathBuf::from("schemas")];

        stage_payload(&root, Some(&source), &payload, false)
            .map_err(|error| io::Error::other(error.to_string()))?;

        assert_eq!(
            fs::read_to_string(root.join("manifest.yaml"))?,
            "module: quality\n"
        );
        assert_eq!(fs::read_to_string(root.join("schemas/New.json"))?, "{}\n");
        assert!(!root.join("schemas/Obsolete.json").exists());
        Ok(())
    }

    #[test]
    fn clean_removes_only_named_payloads_without_a_source_root() -> io::Result<()> {
        let temp = TempDir::new()?;
        let root = temp.path();
        fs::write(root.join("manifest.yaml"), "staged\n")?;
        fs::write(root.join("README.md"), "keep\n")?;
        let payload = [PathBuf::from("manifest.yaml")];

        stage_payload(root, None, &payload, true)
            .map_err(|error| io::Error::other(error.to_string()))?;

        assert!(!root.join("manifest.yaml").exists());
        assert_eq!(fs::read_to_string(root.join("README.md"))?, "keep\n");
        Ok(())
    }

    #[test]
    fn staging_rejects_paths_outside_the_package_root() -> io::Result<()> {
        let temp = TempDir::new()?;
        let outside = temp.path().join("keep.txt");
        fs::write(&outside, "keep\n")?;
        let payload = [PathBuf::from("../keep.txt")];

        assert!(stage_payload(temp.path(), None, &payload, true).is_err());
        assert_eq!(fs::read_to_string(outside)?, "keep\n");
        Ok(())
    }

    #[test]
    fn invalid_source_and_overlapping_paths_leave_existing_payload_untouched() -> io::Result<()> {
        let temp = TempDir::new()?;
        let root = temp.path().join("package");
        let missing_source = temp.path().join("missing");
        fs::create_dir_all(&root)?;
        fs::write(root.join("manifest.yaml"), "keep\n")?;
        let payload = [PathBuf::from("manifest.yaml")];
        assert!(stage_payload(&root, Some(&missing_source), &payload, false).is_err());
        assert_eq!(fs::read_to_string(root.join("manifest.yaml"))?, "keep\n");

        assert!(stage_payload(&root, Some(&root), &payload, false).is_err());
        assert_eq!(fs::read_to_string(root.join("manifest.yaml"))?, "keep\n");
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn symlink_payload_roots_are_rejected_before_mutation() -> io::Result<()> {
        use std::os::unix::fs::symlink;

        let temp = TempDir::new()?;
        let root = temp.path().join("package");
        let source = temp.path().join("source");
        let external = temp.path().join("external");
        fs::create_dir_all(&root)?;
        fs::create_dir_all(&source)?;
        fs::create_dir_all(&external)?;
        fs::write(external.join("manifest.yaml"), "outside\n")?;
        fs::write(root.join("manifest.yaml"), "keep\n")?;
        symlink(&external, source.join("manifest.yaml"))?;
        let payload = [PathBuf::from("manifest.yaml")];
        assert!(stage_payload(&root, Some(&source), &payload, false).is_err());
        assert_eq!(fs::read_to_string(root.join("manifest.yaml"))?, "keep\n");
        let source_link = temp.path().join("source-link");
        symlink(&source, &source_link)?;
        assert!(stage_payload(&root, Some(&source_link), &payload, false).is_err());
        let package_link = temp.path().join("package-link");
        symlink(&root, &package_link)?;
        assert!(stage_payload(&package_link, Some(&source), &payload, false).is_err());
        assert_eq!(fs::read_to_string(root.join("manifest.yaml"))?, "keep\n");
        Ok(())
    }

    #[test]
    fn source_prefix_selects_one_manifest_root() -> io::Result<()> {
        let temp = TempDir::new()?;
        let module = temp.path().join("spec_objects_governance");
        fs::create_dir_all(&module)?;
        fs::write(module.join("manifest.yaml"), "module: governance\n")?;

        assert_eq!(
            find_module_root(temp.path(), "spec_")
                .map_err(|error| io::Error::other(error.to_string()))?,
            module
        );
        assert!(find_module_root(temp.path(), "missing_").is_err());
        Ok(())
    }

    #[test]
    fn release_tags_stamp_only_matching_package_versions() -> io::Result<()> {
        let temp = TempDir::new()?;
        let package = temp.path().join("package.json");
        let original = "{\n  \"name\": \"example\",\n  \"version\": \"0.0.0\"\n}\n";
        fs::write(&package, original)?;

        assert!(
            stamp_release_version(&package, Some("v1.2.3-rc.1+build"))
                .map_err(|error| io::Error::other(error.to_string()))?
        );
        assert_eq!(
            fs::read_to_string(&package)?,
            "{\n  \"name\": \"example\",\n  \"version\": \"1.2.3-rc.1+build\"\n}\n"
        );
        assert!(
            !stamp_release_version(&package, Some("release-1.2.4"))
                .map_err(|error| io::Error::other(error.to_string()))?
        );
        assert_eq!(release_version(Some("v1.2.3")), Some("1.2.3".to_owned()));
        assert_eq!(release_version(Some("1.2")), None);
        assert_eq!(release_version(Some("v1.2.3-")), None);
        Ok(())
    }

    #[test]
    fn malformed_package_json_is_rejected_before_staging() -> io::Result<()> {
        let temp = TempDir::new()?;
        let root = temp.path();
        let package = root.join("package.json");
        fs::write(&package, "{\"version\":\"0.0.0\"} trailing")?;
        fs::write(root.join("manifest.yaml"), "keep\n")?;
        assert!(validate_release_package(&package, Some("v1.2.3")).is_err());
        assert_eq!(fs::read_to_string(root.join("manifest.yaml"))?, "keep\n");
        Ok(())
    }

    #[test]
    fn release_stamping_uses_effective_top_level_json_version() -> io::Result<()> {
        let temp = TempDir::new()?;
        let package = temp.path().join("package.json");
        fs::write(&package, "{\"version\":\"0.0.0\",\"version\":\"9.9.9\"}\n")?;
        stamp_release_version(&package, Some("v1.2.3"))
            .map_err(|error| io::Error::other(error.to_string()))?;
        let parsed: serde_json::Value =
            serde_json::from_slice(&fs::read(package)?).map_err(io::Error::other)?;
        assert_eq!(parsed["version"], "1.2.3");
        Ok(())
    }
}
