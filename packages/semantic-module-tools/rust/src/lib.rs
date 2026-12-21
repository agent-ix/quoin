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
    for entry in payload {
        validate_payload_path(entry)?;
    }

    for entry in payload {
        let target = package_root.join(entry);
        remove_entry_if_present(&target).map_err(|error| {
            StageError::new(format!("could not clear {}: {error}", target.display()))
        })?;
        if clean {
            continue;
        }
        let Some(source_root) = source_root else {
            return Err(StageError::new("source root disappeared during staging"));
        };
        let source = source_root.join(entry);
        if source.exists() {
            copy_entry(&source, &target).map_err(|error| {
                StageError::new(format!(
                    "could not stage {} at {}: {error}",
                    source.display(),
                    target.display()
                ))
            })?;
        }
    }
    Ok(())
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
    let Some((start, end, current)) = top_level_version_range(&original)? else {
        return Err(StageError::new(format!(
            "{} has no top-level string version field",
            package_json.display()
        )));
    };
    if current == version {
        return Ok(false);
    }
    let mut updated = String::with_capacity(original.len() + version.len());
    updated.push_str(&original[..start]);
    updated.push_str(&json_string(&version));
    updated.push_str(&original[end..]);
    fs::write(package_json, updated).map_err(|error| {
        StageError::new(format!(
            "could not write {}: {error}",
            package_json.display()
        ))
    })?;
    Ok(true)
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

fn validate_payload_path(path: &Path) -> Result<(), StageError> {
    if path.as_os_str().is_empty()
        || path
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err(StageError::new(format!(
            "payload path must be relative and contain no dot segments: {}",
            path.display()
        )));
    }
    Ok(())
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

fn top_level_version_range(text: &str) -> Result<Option<(usize, usize, String)>, StageError> {
    let bytes = text.as_bytes();
    let mut index = skip_whitespace(bytes, 0);
    if bytes.get(index) != Some(&b'{') {
        return Err(StageError::new("package.json must contain a JSON object"));
    }
    index += 1;
    loop {
        index = skip_whitespace(bytes, index);
        match bytes.get(index) {
            Some(b'}') => return Ok(None),
            Some(b'"') => {}
            _ => return Err(StageError::new("package.json has an invalid object key")),
        }
        let (key, key_end) = parse_json_string(text, index)?;
        index = skip_whitespace(bytes, key_end);
        if bytes.get(index) != Some(&b':') {
            return Err(StageError::new("package.json has a key without a value"));
        }
        index = skip_whitespace(bytes, index + 1);
        if key == "version" {
            if bytes.get(index) != Some(&b'"') {
                return Err(StageError::new("package.json version must be a string"));
            }
            let (version, end) = parse_json_string(text, index)?;
            return Ok(Some((index, end, version)));
        }
        index = skip_value(bytes, index)?;
        index = skip_whitespace(bytes, index);
        match bytes.get(index) {
            Some(b',') => index += 1,
            Some(b'}') => return Ok(None),
            _ => return Err(StageError::new("package.json has an invalid object entry")),
        }
    }
}

fn skip_whitespace(bytes: &[u8], mut index: usize) -> usize {
    while bytes.get(index).is_some_and(u8::is_ascii_whitespace) {
        index += 1;
    }
    index
}

fn parse_json_string(text: &str, start: usize) -> Result<(String, usize), StageError> {
    let bytes = text.as_bytes();
    if bytes.get(start) != Some(&b'"') {
        return Err(StageError::new("package.json contains an invalid string"));
    }
    let mut index = start + 1;
    let mut output = String::new();
    while let Some(byte) = bytes.get(index).copied() {
        match byte {
            b'"' => return Ok((output, index + 1)),
            b'\\' => {
                index += 1;
                let escaped = bytes
                    .get(index)
                    .copied()
                    .ok_or_else(|| StageError::new("package.json contains an incomplete escape"))?;
                match escaped {
                    b'"' => output.push('"'),
                    b'\\' => output.push('\\'),
                    b'/' => output.push('/'),
                    b'b' => output.push('\u{0008}'),
                    b'f' => output.push('\u{000c}'),
                    b'n' => output.push('\n'),
                    b'r' => output.push('\r'),
                    b't' => output.push('\t'),
                    b'u' => {
                        let first = parse_hex_quad(bytes, index + 1)?;
                        index += 4;
                        let scalar = if (0xd800..=0xdbff).contains(&first) {
                            if bytes.get(index + 1) != Some(&b'\\')
                                || bytes.get(index + 2) != Some(&b'u')
                            {
                                return Err(StageError::new(
                                    "package.json contains an unmatched Unicode surrogate",
                                ));
                            }
                            let second = parse_hex_quad(bytes, index + 3)?;
                            if !(0xdc00..=0xdfff).contains(&second) {
                                return Err(StageError::new(
                                    "package.json contains an invalid Unicode surrogate pair",
                                ));
                            }
                            index += 6;
                            0x1_0000
                                + (u32::from(first - 0xd800) << 10)
                                + u32::from(second - 0xdc00)
                        } else if (0xdc00..=0xdfff).contains(&first) {
                            return Err(StageError::new(
                                "package.json contains an unmatched Unicode surrogate",
                            ));
                        } else {
                            u32::from(first)
                        };
                        let character = char::from_u32(scalar).ok_or_else(|| {
                            StageError::new("package.json contains an invalid Unicode scalar")
                        })?;
                        output.push(character);
                    }
                    _ => {
                        return Err(StageError::new(
                            "package.json contains an unsupported string escape",
                        ));
                    }
                }
            }
            0..=31 => return Err(StageError::new("package.json contains a control byte")),
            _ => {
                let remainder = text.get(index..).ok_or_else(|| {
                    StageError::new("package.json contains invalid UTF-8 boundaries")
                })?;
                let character = remainder
                    .chars()
                    .next()
                    .ok_or_else(|| StageError::new("package.json contains an invalid string"))?;
                output.push(character);
                index += character.len_utf8();
                continue;
            }
        }
        index += 1;
    }
    Err(StageError::new(
        "package.json contains an unterminated string",
    ))
}

fn parse_hex_quad(bytes: &[u8], start: usize) -> Result<u16, StageError> {
    let mut value = 0_u16;
    for index in start..start + 4 {
        let digit = bytes
            .get(index)
            .copied()
            .and_then(|byte| char::from(byte).to_digit(16))
            .ok_or_else(|| StageError::new("package.json contains an invalid Unicode escape"))?;
        value = value * 16
            + u16::try_from(digit).map_err(|error| StageError::new(error.to_string()))?;
    }
    Ok(value)
}

fn skip_value(bytes: &[u8], start: usize) -> Result<usize, StageError> {
    let mut index = start;
    let mut stack = Vec::new();
    let mut in_string = false;
    let mut escaped = false;
    while let Some(byte) = bytes.get(index).copied() {
        if in_string {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                in_string = false;
            }
            index += 1;
            continue;
        }
        match byte {
            b'"' => in_string = true,
            b'{' => stack.push(b'}'),
            b'[' => stack.push(b']'),
            b'}' | b']' if stack.last() == Some(&byte) => {
                stack.pop();
                if stack.is_empty() {
                    return Ok(index + 1);
                }
            }
            b',' | b'}' if stack.is_empty() => return Ok(index),
            _ => {}
        }
        index += 1;
    }
    if start < bytes.len() {
        Ok(index)
    } else {
        Err(StageError::new("package.json has an incomplete value"))
    }
}

fn json_string(value: &str) -> String {
    let mut output = String::from("\"");
    for character in value.chars() {
        match character {
            '"' => output.push_str("\\\""),
            '\\' => output.push_str("\\\\"),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            other if other <= '\u{001f}' => {
                use std::fmt::Write;
                let _ = write!(output, "\\u{:04x}", u32::from(other));
            }
            other => output.push(other),
        }
    }
    output.push('"');
    output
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
    use super::{find_module_root, release_version, stage_payload, stamp_release_version};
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
}
