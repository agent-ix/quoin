// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Bake the same truthful version provenance into the native CLI that the
//! retired Node entrypoint carried: a clean tag is semver, while a development
//! build identifies its distance and commit. Source archives have no Git
//! metadata, so their Cargo package version remains the deterministic fallback.

use std::collections::BTreeSet;
use std::path::Path;
use std::{fmt::Write as _, io};

mod build_git;
mod build_version;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // `.git` is a text file in a linked worktree, so watching it never fires;
    // watch the files Git itself says move HEAD, branch and tags.
    for path in build_git::watched_paths(Path::new(".")) {
        println!("cargo:rerun-if-changed={}", path.display());
    }
    let version = build_version::resolve_version(Path::new("."), env!("CARGO_PKG_VERSION"));
    println!("cargo:rustc-env=QUOIN_VERSION={version}");
    // At a release tag an edit of any file changes the answer, and no watched
    // Git file moves with it: a path that never exists reruns this script on
    // every build.
    if build_version::release_tag(Path::new(".")).is_some() {
        println!("cargo:rerun-if-changed=release-revision-is-never-cached");
    }
    // Empty when this is not a release build, or Git cannot say.
    let revision = build_version::release_revision(Path::new(".")).unwrap_or_default();
    println!("cargo:rustc-env=QUOIN_RELEASE_REVISION={revision}");
    embed_validation_inputs()?;
    embed_selftest_cases()?;
    Ok(())
}

fn embed_validation_inputs() -> io::Result<()> {
    use std::fs;

    let repository = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let out_dir = output_directory()?;
    let mut generated =
        String::from("pub(crate) static EMBEDDED_VALIDATION_INPUTS: Option<&[EmbeddedFile]> = ");
    append_embedded_files(&repository, "spec/validation", "validation", &mut generated)?;
    generated.push_str(";\npub(crate) static EMBEDDED_ANOMALIES: Option<&[EmbeddedFile]> = ");
    append_embedded_files(&repository, "spec/anomalies", "anomalies", &mut generated)?;
    generated.push_str(";\npub(crate) static EMBEDDED_EXTERNAL_TOOLS_INDEX: Option<&[u8]> = ");
    let index = repository.join("spec/validation/external-tools.v1.json");
    println!("cargo:rerun-if-changed={}", index.display());
    if index.is_file() {
        let source = index.canonicalize()?;
        let source = source.to_str().ok_or_else(|| {
            io::Error::other("external tools index path is not representable as UTF-8")
        })?;
        let _ = write!(generated, "Some(include_bytes!({source:?}))");
    } else {
        generated.push_str("None");
    }
    generated.push_str(";\n");
    fs::write(out_dir.join("embedded_validation.rs"), generated)
}

fn append_embedded_files(
    repository: &Path,
    relative_root: &str,
    label: &str,
    out: &mut String,
) -> io::Result<()> {
    let root = repository.join(relative_root);
    println!("cargo:rerun-if-changed={}", root.display());
    if let Some(parent) = root.parent() {
        println!("cargo:rerun-if-changed={}", parent.display());
    }
    if !root.is_dir() {
        out.push_str("None");
        return Ok(());
    }

    let mut paths = Vec::new();
    collect_validation_files(&root, &root, &mut paths)
        .map_err(|error| io::Error::other(format!("cannot embed {label} records: {error}")))?;
    paths.sort_by(|left, right| left.0.cmp(&right.0));
    out.push_str("Some(&[\n");
    for (relative, path) in paths {
        let source = path.canonicalize()?;
        let source = source.to_str().ok_or_else(|| {
            io::Error::other("embedded validation record path is not representable as UTF-8")
        })?;
        let _ = writeln!(
            out,
            "EmbeddedFile {{ path: {relative:?}, bytes: include_bytes!({source:?}) }},"
        );
    }
    out.push_str("])");
    Ok(())
}

fn collect_validation_files(
    root: &Path,
    directory: &Path,
    files: &mut Vec<(String, std::path::PathBuf)>,
) -> io::Result<()> {
    use std::fs;
    use std::path::Component;

    println!("cargo:rerun-if-changed={}", directory.display());
    let mut entries = fs::read_dir(directory)?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<Result<Vec<_>, _>>()?;
    entries.sort();
    for path in entries {
        println!("cargo:rerun-if-changed={}", path.display());
        let metadata = fs::symlink_metadata(&path)?;
        if metadata.file_type().is_symlink() {
            return Err(io::Error::other(format!(
                "symlink is not allowed in embedded validation records: {}",
                path.display()
            )));
        }
        if metadata.is_dir() {
            collect_validation_files(root, &path, files)?;
            continue;
        }
        if !metadata.is_file() || path.extension().is_none_or(|ext| ext != "md") {
            continue;
        }
        let relative = path.strip_prefix(root).map_err(io::Error::other)?;
        if relative
            .components()
            .any(|part| !matches!(part, Component::Normal(_)))
        {
            return Err(io::Error::other(
                "embedded validation record path is not normalized",
            ));
        }
        let relative = relative
            .to_str()
            .ok_or_else(|| io::Error::other("embedded validation path is not UTF-8"))?
            .replace(std::path::MAIN_SEPARATOR, "/");
        files.push((relative, path));
    }
    Ok(())
}

fn output_directory() -> io::Result<std::path::PathBuf> {
    std::env::var_os("OUT_DIR")
        .map(std::path::PathBuf::from)
        .ok_or_else(|| io::Error::other("Cargo did not set OUT_DIR for the build script"))
}

/// Generate the self-test case table from `selftest-tests.txt`, taking each
/// listed test's criteria from its `#[trace(...)]` attribute. A listed test
/// that does not exist, is not traced, traces something other than a criterion,
/// declares no or an unknown comparison channel, or is listed twice fails the
/// build.
fn embed_selftest_cases() -> io::Result<()> {
    let crate_root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let list = crate_root.join("selftest-tests.txt");
    println!("cargo:rerun-if-changed={}", list.display());
    let mut generated = String::from("const SELF_TEST_CASES: &[SelfTestCase] = &[\n");
    let mut names = BTreeSet::new();
    for line in std::fs::read_to_string(&list)?.lines() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let [target, name, declared] = line.split(' ').collect::<Vec<_>>()[..] else {
            return Err(io::Error::other(format!(
                "self-test line {line:?} is not `<target> <test> <channels>`"
            )));
        };
        let channels = channel_variants(declared).ok_or_else(|| {
            io::Error::other(format!(
                "self-test {name} declares channels {declared:?}, not a list of distinct \
                 exit, stdout, stderr and files"
            ))
        })?;
        let source = crate_root.join("tests").join(format!("{target}.rs"));
        println!("cargo:rerun-if-changed={}", source.display());
        let criteria = traced_criteria(&std::fs::read_to_string(&source)?, name)
            .ok_or_else(|| io::Error::other(format!("no traced test {name} in {target}")))?;
        if let Some(id) = criteria.iter().find(|id| !is_criterion_id(id)) {
            return Err(io::Error::other(format!(
                "self-test {name} traces {id}, which is not a criterion id"
            )));
        }
        if !names.insert(name.to_owned()) {
            return Err(io::Error::other(format!(
                "self-test {name} is listed twice"
            )));
        }
        let _ = writeln!(
            generated,
            "SelfTestCase {{ target: {target:?}, id: {name:?}, criteria: &{criteria:?}, channels: &[{channels}] }},"
        );
    }
    generated.push_str("];\n");
    std::fs::write(output_directory()?.join("selftest_cases.rs"), generated)
}

/// The `Channel` variants a comma-separated declaration names, as source text.
fn channel_variants(declared: &str) -> Option<String> {
    let mut seen = BTreeSet::new();
    let mut variants = Vec::new();
    for channel in declared.split(',') {
        let variant = match channel {
            "exit" => "Channel::Exit",
            "stdout" => "Channel::Stdout",
            "stderr" => "Channel::Stderr",
            "files" => "Channel::Files",
            _ => return None,
        };
        if !seen.insert(variant) {
            return None;
        }
        variants.push(variant);
    }
    Some(variants.join(", "))
}

/// The ids traced by the `#[test]` function `name`, read from the attributes
/// directly above it and from no earlier item.
fn traced_criteria(source: &str, name: &str) -> Option<Vec<String>> {
    let (before, _) = source.split_once(&format!("\nfn {name}("))?;
    // Walk up from the function while the lines can only belong to it: the
    // first line of any earlier item ends the walk.
    let mut attributes = before
        .lines()
        .rev()
        .take_while(|line| {
            line.is_empty()
                || ["#[", "//", ")]", " "]
                    .iter()
                    .any(|start| line.starts_with(start))
        })
        .filter(|line| !line.starts_with("//"))
        .collect::<Vec<_>>();
    attributes.reverse();
    let attributes = attributes.join("\n");
    if !attributes.contains("#[test]") {
        return None;
    }
    let criteria = attributes
        .split("#[trace(")
        .skip(1)
        .filter_map(|rest| rest.split_once(")]"))
        .flat_map(|(ids, _)| ids.split(','))
        .map(|id| id.trim().trim_matches('"').to_owned())
        .filter(|id| !id.is_empty())
        .collect::<Vec<_>>();
    (!criteria.is_empty()).then_some(criteria)
}

/// Whether `id` has the shape `<FR|NFR|StR>-<n>-<AC|CON|M>-<n>`.
fn is_criterion_id(id: &str) -> bool {
    let number = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    matches!(
        id.split('-').collect::<Vec<_>>().as_slice(),
        ["FR" | "NFR" | "StR", requirement, "AC" | "CON" | "M", item]
            if number(requirement) && number(item)
    )
}
