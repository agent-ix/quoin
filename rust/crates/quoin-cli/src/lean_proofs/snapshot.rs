// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Materialize only the selected Git revision and lock the Lake source inputs.

use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};

use ix_trace_rs::implements;
use quoin_store::bounded_read::read_regular_file_bounded;
use quoin_store::trusted_git::{self, Content, Untracked};
use serde::Deserialize;

use quoin_evidence::lean_proofs::{LEAN_VERSION, MAX_REPORT_BYTES};

const MANIFEST: &str = "lake-manifest.json";
const TRACE_PACKAGE: &str = "ix-trace-lean";
const TRACE_ORIGIN: &str = "https://github.com/agent-ix/ix-trace-lean";

pub(super) fn head(repo: &Path) -> Option<String> {
    if !trusted_git::is_work_tree_root(repo) {
        return None;
    }
    let revision = trusted_git::read(repo, &["rev-parse", "--verify", "HEAD^{commit}"])?;
    String::from_utf8(revision)
        .ok()
        .map(|value| value.trim_end().to_owned())
}

#[implements("FR-240-AC-1", "FR-240-AC-7")]
pub(super) fn committed_configuration(repo: &Path, revision: &str, path: &str) -> Option<Vec<u8>> {
    let object = format!("{revision}:{path}");
    let size = trusted_git::read(repo, &["cat-file", "-s", &object])?;
    let size = std::str::from_utf8(&size)
        .ok()?
        .trim()
        .parse::<usize>()
        .ok()?;
    if size > MAX_REPORT_BYTES {
        return None;
    }
    trusted_git::read(repo, &["cat-file", "blob", &object])
}

pub(super) fn committed_lean_source(repo: &Path, revision: &str, path: &str) -> bool {
    let source = repo.join(path);
    if !source.is_file()
        || !source
            .canonicalize()
            .is_ok_and(|source| source.starts_with(repo))
    {
        return false;
    }
    let object = format!("{revision}:{path}");
    trusted_git::read(repo, &["cat-file", "-t", &object]).is_some_and(|kind| kind == b"blob\n")
}

pub(super) fn materialize_source(repo: &Path, revision: &str, directory: &Path) -> Option<PathBuf> {
    let root = directory.join("source");
    let args = [
        OsStr::new("clone"),
        OsStr::new("--no-local"),
        OsStr::new("--no-tags"),
        OsStr::new("--no-checkout"),
        OsStr::new("--depth=1"),
        OsStr::new("--"),
        repo.as_os_str(),
        root.as_os_str(),
    ];
    if !trusted_git::command(repo, &args)
        .output()
        .ok()?
        .status
        .success()
        || head(&root).as_deref() != Some(revision)
        || !source_tree(&root, revision)
        || trusted_git::read(&root, &["checkout", "--detach", revision]).is_none()
    {
        return None;
    }
    root.canonicalize().ok()
}

pub(super) struct Snapshot {
    directory: tempfile::TempDir,
    pub(super) root: PathBuf,
    revision: String,
    manifest: Vec<u8>,
    lock: LakeManifest,
}

impl Snapshot {
    #[implements("FR-240-AC-4", "FR-240-AC-7")]
    pub(super) fn materialize(repo: &Path, revision: &str) -> Option<Self> {
        if trusted_git::matches_head(repo, &[":/"], Untracked::MustBeIgnored, Content::Exact)
            != Some(true)
        {
            return None;
        }
        let directory = tempfile::tempdir().ok()?;
        let root = materialize_source(repo, revision, directory.path())?;
        let toolchain = read_regular_file_bounded(&root.join("lean-toolchain"), 1024).ok()?;
        let toolchain = std::str::from_utf8(&toolchain).ok()?;
        if toolchain.trim() != format!("leanprover/lean4:v{LEAN_VERSION}") {
            return None;
        }
        let manifest =
            read_regular_file_bounded(&root.join(MANIFEST), MAX_REPORT_BYTES as u64).ok()?;
        let lock: LakeManifest = serde_json::from_slice(&manifest).ok()?;
        if !relative(&lock.packages_dir)
            || !relative(&lock.lake_dir)
            || root.join(&lock.lake_dir).exists()
            || root.join(&lock.packages_dir).exists()
            || !lock.packages.iter().all(|package| match package {
                LakePackage::Git { name, rev, .. } => valid_locked_git(name, rev),
                LakePackage::Path { dir, .. } => root
                    .join(dir)
                    .canonicalize()
                    .is_ok_and(|path| path.starts_with(&root)),
            })
        {
            return None;
        }
        Some(Self {
            directory,
            root,
            revision: revision.to_owned(),
            manifest,
            lock,
        })
    }

    pub(super) fn scratch(&self) -> &Path {
        self.directory.path()
    }

    pub(super) fn matches_lock(&self) -> bool {
        read_regular_file_bounded(&self.root.join(MANIFEST), MAX_REPORT_BYTES as u64)
            .is_ok_and(|current| current == self.manifest)
    }

    pub(super) fn pins_trace_library(&self, pinned_revision: &str) -> bool {
        self.lock.pins_trace_library(pinned_revision)
    }

    #[implements("FR-240-AC-7")]
    pub(super) fn trace_library_package(&self, pinned_revision: &str) -> Option<PathBuf> {
        if !self.pins_trace_library(pinned_revision) {
            return None;
        }
        let package = self.root.join(&self.lock.packages_dir).join(TRACE_PACKAGE);
        if !self.owns(&package) || head(&package).as_deref() != Some(pinned_revision) {
            return None;
        }
        let origin = trusted_git::read(
            &package,
            &["config", "--local", "--get", "remote.origin.url"],
        )?;
        if !std::str::from_utf8(&origin).is_ok_and(|origin| trace_origin(origin.trim_end())) {
            return None;
        }
        package.canonicalize().ok()
    }

    #[implements("FR-240-AC-7")]
    pub(super) fn committed_lean_source(&self, path: &str) -> bool {
        committed_lean_source(&self.root, &self.revision, path)
    }

    #[implements("FR-240-AC-7")]
    pub(super) fn source_dependencies(&self) -> bool {
        self.matches_lock()
            && head(&self.root).as_deref() == Some(self.revision.as_str())
            && trusted_git::matches_head(&self.root, &[":/"], Untracked::Ignored, Content::Exact)
                == Some(true)
            && no_extra_lean_source(&self.root, self.lock.packages_dir.to_str())
            && self.lock.packages.iter().all(|package| match package {
                LakePackage::Git { name, rev, .. } => {
                    let path = self
                        .root
                        .join(&self.lock.packages_dir)
                        .join(locked_package_name(name));
                    self.owns(&path)
                        && head(&path).as_deref() == Some(rev.as_str())
                        && source_tree(&path, rev)
                        && trusted_git::matches_head(
                            &path,
                            &[":/"],
                            Untracked::Ignored,
                            Content::Exact,
                        ) == Some(true)
                        && no_extra_lean_source(&path, None)
                }
                LakePackage::Path { dir, .. } => self.owns(&self.root.join(dir)),
            })
    }

    pub(super) fn owns(&self, path: &Path) -> bool {
        path.canonicalize()
            .is_ok_and(|path| path.starts_with(&self.root))
    }
}

fn no_extra_lean_source(root: &Path, package_directory: Option<&str>) -> bool {
    let mut args = vec!["ls-files", "--others", "-z", "--", ":(top,glob)**/*.lean"];
    let excluded = package_directory.map(|path| format!(":(exclude,top,literal){path}"));
    args.extend(excluded.as_deref());
    trusted_git::read(root, &args).is_some_and(|listed| listed.is_empty())
}

/// Only these fields matter to the proof boundary. Lake owns the rest of its
/// locked dependency format and interprets it when loading the workspace.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LakeManifest {
    lake_dir: PathBuf,
    packages_dir: PathBuf,
    packages: Vec<LakePackage>,
}

impl LakeManifest {
    #[implements("FR-240-AC-7")]
    fn pins_trace_library(&self, revision: &str) -> bool {
        let mut named = self.packages.iter().filter(|package| match package {
            LakePackage::Git { name, .. } | LakePackage::Path { name, .. } => {
                locked_package_name(name) == TRACE_PACKAGE
            }
        });
        let exact = matches!(named.next(), Some(LakePackage::Git { url, rev, .. })
            if rev == revision && trace_origin(url));
        exact && named.next().is_none()
    }
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum LakePackage {
    Git {
        name: String,
        rev: String,
        url: String,
    },
    Path {
        name: String,
        dir: PathBuf,
    },
}

fn trace_origin(url: &str) -> bool {
    url.strip_suffix(".git").unwrap_or(url) == TRACE_ORIGIN
}

fn locked_package_name(name: &str) -> &str {
    // Lake quotes names such as «ix-trace-lean» in the manifest and uses the
    // unquoted package name for the checkout directory.
    name.strip_prefix('«')
        .and_then(|name| name.strip_suffix('»'))
        .unwrap_or(name)
}

fn relative(path: &Path) -> bool {
    !path.as_os_str().is_empty()
        && path
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
}

fn valid_locked_git(name: &str, rev: &str) -> bool {
    let name = Path::new(locked_package_name(name));
    relative(name)
        && name.components().count() == 1
        && matches!(rev.len(), 40 | 64)
        && rev
            .bytes()
            .all(|byte| byte.is_ascii_digit() || matches!(byte, b'a'..=b'f'))
}

fn source_tree(root: &Path, revision: &str) -> bool {
    trusted_git::read(root, &["ls-tree", "-rz", revision]).is_some_and(|tree| {
        tree.split(|byte| *byte == 0)
            .filter(|entry| !entry.is_empty())
            .all(|entry| {
                let Some((metadata, path)) = entry.split_at_checked(
                    entry
                        .iter()
                        .position(|byte| *byte == b'\t')
                        .unwrap_or(entry.len()),
                ) else {
                    return false;
                };
                let Some(path) = path.strip_prefix(b"\t") else {
                    return false;
                };
                // A symlink, gitlink, or committed proof artifact can bypass the
                // isolated source build. Git supplies only regular source blobs.
                (metadata.starts_with(b"100644 blob ") || metadata.starts_with(b"100755 blob "))
                    && ![
                        b".olean".as_slice(),
                        b".olean.private",
                        b".olean.server",
                        b".ilean",
                    ]
                    .iter()
                    .any(|extension| path.ends_with(extension))
            })
    })
}
