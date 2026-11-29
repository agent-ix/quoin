// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The git reads behind an evidence trust decision (FR-093, FR-116).
//!
//! Local state must not change the answer. [`command`] runs git without the
//! user's or system's configuration and overrides the repository settings that
//! rewrite what a read returns. [`matches_head`] and [`head_changes`] compare
//! the bytes on disk with the committed blobs, so no stat cache, clean filter
//! or index flag stands in for a file's content.

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::io::{Seek, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use ix_trace_rs::implements;

/// Inherited variables that point git at other objects, files or settings.
const INHERITED: [&str; 12] = [
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_COMMON_DIR",
    "GIT_CONFIG",
    "GIT_CONFIG_COUNT",
    "GIT_CONFIG_PARAMETERS",
    "GIT_DIR",
    "GIT_INDEX_FILE",
    "GIT_NAMESPACE",
    "GIT_OBJECT_DIRECTORY",
    "GIT_REPLACE_REF_BASE",
    "GIT_SHALLOW_FILE",
    "GIT_WORK_TREE",
];

/// Settings a repository's own configuration must not decide.
const SETTINGS: [&str; 14] = [
    "core.attributesFile=/dev/null",
    "core.commitGraph=false",
    "core.excludesFile=/dev/null",
    "core.fsmonitor=false",
    "core.hooksPath=/dev/null",
    "core.untrackedCache=false",
    "diff.ignoreSubmodules=none",
    "diff.relative=false",
    "gpg.program=false",
    "gpg.ssh.program=false",
    "gpg.x509.program=false",
    "log.follow=false",
    "log.showRoot=true",
    "log.showSignature=false",
];

/// Git in `repo`, reading the objects as they are stored: no user or system
/// configuration, replacement refs, grafts or signature programs.
#[implements("FR-116-AC-22")]
pub fn command(repo: impl AsRef<OsStr>, arguments: &[impl AsRef<OsStr>]) -> Command {
    let mut command = Command::new("git");
    for name in INHERITED {
        command.env_remove(name);
    }
    command
        .env("GIT_ATTR_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_GRAFT_FILE", "/nonexistent/grafts")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_NO_REPLACE_OBJECTS", "1")
        .arg("-C")
        .arg(repo);
    for setting in SETTINGS {
        command.args(["-c", setting]);
    }
    // The subcommand follows the caller's own `-c` pairs.
    let mut rest = arguments.iter().map(AsRef::as_ref);
    while let Some(argument) = rest.next() {
        command.arg(argument);
        if argument == "-c" {
            command.args(rest.next());
            continue;
        }
        if argument == "log" {
            command.arg("--no-show-signature");
        }
        break;
    }
    command.args(rest);
    command
}

/// The standard output of a command that succeeded.
#[must_use]
pub fn read(repo: &Path, arguments: &[&str]) -> Option<Vec<u8>> {
    let output = command(repo, arguments).output().ok()?;
    output.status.success().then_some(output.stdout)
}

fn entries(output: &[u8]) -> impl Iterator<Item = &[u8]> {
    output
        .split(|byte| *byte == 0)
        .filter(|entry| !entry.is_empty())
}

/// The root of the work tree holding `directory`: the nearest ancestor with a
/// `.git`, when git names the same one. `None` outside a work tree and when
/// `core.worktree` moves it elsewhere.
#[must_use]
#[implements("FR-116-AC-22")]
pub fn work_tree_root(directory: &Path) -> Option<PathBuf> {
    let directory = directory.canonicalize().ok()?;
    let marked = directory
        .ancestors()
        .find(|ancestor| ancestor.join(".git").symlink_metadata().is_ok())?;
    let reported = read(&directory, &["rev-parse", "--show-toplevel"])?;
    let reported = std::str::from_utf8(&reported).ok()?;
    let reported = Path::new(reported.strip_suffix('\n')?)
        .canonicalize()
        .ok()?;
    (reported == marked).then_some(reported)
}

/// Whether `repo` is itself the root of its work tree.
#[must_use]
pub fn is_work_tree_root(repo: &Path) -> bool {
    repo.canonicalize()
        .is_ok_and(|repo| work_tree_root(&repo) == Some(repo))
}

/// Whether the index hides no work-tree file: an assume-unchanged (lower-case
/// tag) or skip-worktree (`S`) entry is never compared.
#[implements("FR-116-AC-22")]
fn index_is_compared(repo: &Path) -> Option<bool> {
    let listed = read(repo, &["ls-files", "-v", "-z", "--", ":/"])?;
    Some(!entries(&listed).any(|entry| {
        entry
            .first()
            .is_some_and(|tag| *tag == b'S' || tag.is_ascii_lowercase())
    }))
}

/// One path as `ls-tree` or `ls-files -s` records it.
struct Entry<'a> {
    mode: &'a str,
    object: &'a str,
    path: &'a str,
}

fn parse(listing: &[u8]) -> Option<Vec<Entry<'_>>> {
    entries(listing)
        .map(|line| {
            let (meta, path) = std::str::from_utf8(line).ok()?.split_once('\t')?;
            let mut fields = meta.split(' ');
            let mode = fields.next()?;
            let object = fields.find(|field| matches!(field.len(), 40 | 64))?;
            Some(Entry { mode, object, path })
        })
        .collect()
}

/// How a path on disk differs from its committed entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    /// Nothing is at the path.
    Missing,
    /// The content, type or executable bit is another.
    Different,
}

/// The object ids of the bytes git reads from `input`, one per line.
fn hashed(root: &Path, how: &str, input: &[u8]) -> Option<String> {
    let mut file = tempfile::tempfile().ok()?;
    file.write_all(input).ok()?;
    file.rewind().ok()?;
    let output = command(root, &["hash-object", "--no-filters", how])
        .stdin(Stdio::from(file))
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8(output.stdout).ok())?
}

#[cfg(unix)]
fn executable_as_recorded(metadata: &std::fs::Metadata, mode: &str) -> bool {
    use std::os::unix::fs::PermissionsExt as _;
    (metadata.permissions().mode() & 0o100 != 0) == (mode == "100755")
}

#[cfg(not(unix))]
fn executable_as_recorded(_: &std::fs::Metadata, _: &str) -> bool {
    true
}

/// A submodule is unchanged when it is not checked out at all, or is checked
/// out at the recorded commit with nothing changed in it.
fn submodule_matches(directory: &Path, commit: &str) -> Option<bool> {
    if directory.join(".git").symlink_metadata().is_err() {
        return Some(std::fs::read_dir(directory).ok()?.next().is_none());
    }
    let head = read(directory, &["rev-parse", "--verify", "HEAD"])?;
    if std::str::from_utf8(&head).ok()?.trim_end() != commit {
        return Some(false);
    }
    matches_head(directory, &[":/"], Untracked::Ignored)
}

/// The entries whose path on disk is not what they record. The bytes are
/// hashed as they are: no filter, line-ending conversion or stat cache.
#[implements("FR-116-AC-22")]
fn differing<'a>(root: &Path, recorded: &[Entry<'a>]) -> Option<Vec<(&'a str, Change)>> {
    let mut changes = Vec::new();
    let mut files = Vec::new();
    for entry in recorded {
        let path = root.join(entry.path);
        let metadata = match path.symlink_metadata() {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                changes.push((entry.path, Change::Missing));
                continue;
            }
            Err(_) => return None,
        };
        let same = match entry.mode {
            "100644" | "100755" => {
                if metadata.is_file() && executable_as_recorded(&metadata, entry.mode) {
                    // `--stdin-paths` takes one unquoted path per line.
                    if entry.path.contains('\n') || entry.path.starts_with('"') {
                        return None;
                    }
                    files.push(entry);
                    continue;
                }
                false
            }
            "120000" => {
                metadata.file_type().is_symlink() && {
                    let target = std::fs::read_link(&path).ok()?;
                    let target = target.as_os_str().as_encoded_bytes();
                    hashed(root, "--stdin", target)?.trim_end() == entry.object
                }
            }
            "160000" => metadata.is_dir() && submodule_matches(&path, entry.object)?,
            _ => return None,
        };
        if !same {
            changes.push((entry.path, Change::Different));
        }
    }
    if !files.is_empty() {
        let paths = files.iter().fold(String::new(), |mut paths, entry| {
            paths.push_str(entry.path);
            paths.push('\n');
            paths
        });
        let objects = hashed(root, "--stdin-paths", paths.as_bytes())?;
        let objects = objects.lines().collect::<Vec<_>>();
        if objects.len() != files.len() {
            return None;
        }
        changes.extend(
            files
                .iter()
                .zip(objects)
                .filter(|(entry, object)| entry.object != *object)
                .map(|(entry, _)| (entry.path, Change::Different)),
        );
    }
    Some(changes)
}

/// The files HEAD holds under `path` that are missing or changed on disk,
/// whatever the index says. `None` when `root` is not a work tree root or git
/// cannot answer.
#[must_use]
#[implements("FR-116-AC-22")]
pub fn head_changes(root: &Path, path: &str) -> Option<Vec<(String, Change)>> {
    if !is_work_tree_root(root) {
        return None;
    }
    let listing = read(root, &["ls-tree", "-r", "-z", "HEAD", "--", path])?;
    let changes = differing(root, &parse(&listing)?)?;
    Some(
        changes
            .into_iter()
            .map(|(path, change)| (path.to_owned(), change))
            .collect(),
    )
}

/// What [`matches_head`] makes of untracked files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Untracked {
    /// They are not part of the question.
    Ignored,
    /// Each must be ignored by a committed, unedited `.gitignore`.
    MustBeIgnored,
}

/// Whether the index and the work tree hold exactly what HEAD holds under
/// `pathspecs`. `None` when that cannot be established: `root` is not a work
/// tree root, or an index entry is assume-unchanged or skip-worktree.
#[must_use]
#[implements("FR-116-AC-22")]
pub fn matches_head(root: &Path, pathspecs: &[&str], untracked: Untracked) -> Option<bool> {
    if !is_work_tree_root(root) || !index_is_compared(root)? {
        return None;
    }
    let mut staged = vec![
        "diff-index",
        "--cached",
        "--quiet",
        "--ignore-submodules=none",
        "HEAD",
        "--",
    ];
    staged.extend_from_slice(pathspecs);
    match command(root, &staged).output().ok()?.status.code() {
        Some(0) => {}
        Some(1) => return Some(false),
        _ => return None,
    }
    let mut tracked = vec!["ls-files", "-s", "-z", "--"];
    tracked.extend_from_slice(pathspecs);
    let listing = read(root, &tracked)?;
    if !differing(root, &parse(&listing)?)?.is_empty() {
        return Some(false);
    }
    match untracked {
        Untracked::Ignored => Some(true),
        Untracked::MustBeIgnored => untracked_are_ignored(root, pathspecs),
    }
}

/// Whether every untracked entry under `pathspecs` is ignored by a committed
/// `.gitignore` that is unedited on disk. A rule from `.git/info/exclude`, an
/// excludes file or an uncommitted `.gitignore` hides nothing.
#[implements("FR-116-AC-22")]
fn untracked_are_ignored(root: &Path, pathspecs: &[&str]) -> Option<bool> {
    // `--directory` names a wholly untracked directory once instead of walking
    // a build tree. Such a directory counts as ignored only when a rule matches
    // the directory itself: one whose files are each ignored (`*.log`) is not,
    // which errs toward not current.
    let mut listing = vec![
        "ls-files",
        "-z",
        "--others",
        "--directory",
        "--no-empty-directory",
        "--",
    ];
    listing.extend_from_slice(pathspecs);
    let untracked = read(root, &listing)?;
    let count = entries(&untracked).count();
    if count == 0 {
        return Some(true);
    }
    let tree = read(root, &["ls-tree", "-r", "-z", "--full-tree", "HEAD"])?;
    let mut rules = parse(&tree)?;
    rules.retain(|entry| Path::new(entry.path).file_name() == Some(OsStr::new(".gitignore")));
    let edited = differing(root, &rules)?
        .into_iter()
        .map(|(path, _)| path)
        .collect::<BTreeSet<_>>();
    let committed = rules
        .iter()
        .map(|entry| entry.path.as_bytes())
        .filter(|path| !edited.iter().any(|edited| edited.as_bytes() == *path))
        .collect::<BTreeSet<_>>();
    let mut input = tempfile::tempfile().ok()?;
    input.write_all(&untracked).ok()?;
    input.rewind().ok()?;
    let matched = command(root, &["check-ignore", "-v", "-z", "--stdin"])
        .stdin(Stdio::from(input))
        .output()
        .ok()?;
    if !matches!(matched.status.code(), Some(0 | 1)) {
        return None;
    }
    // Four fields per matched path: source, line, pattern and path.
    let fields = matched.stdout.split(|byte| *byte == 0).collect::<Vec<_>>();
    let ignored = fields
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|[source, _, pattern, _]| committed.contains(source) && !pattern.starts_with(b"!"))
        .count();
    Some(ignored == count)
}
