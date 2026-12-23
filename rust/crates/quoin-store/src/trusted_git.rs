// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The git reads behind an evidence trust decision (FR-093, FR-116).
//!
//! Local state must not change the answer. [`command`] runs git without the
//! user's or system's configuration (except its `safe.directory` entries) and
//! overrides the repository settings that rewrite what a read returns.
//! [`matches_head`] and [`head_changes`] compare the bytes on disk with the
//! committed blobs, so no stat cache, clean filter or index flag stands in for
//! a file's content.

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::io::{Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;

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

/// The `safe.directory` entries of the caller's enabled system and global
/// configuration, in order. These are the only files git itself trusts for
/// them, and without them a checkout owned by another user cannot be read.
#[implements("FR-116-AC-22")]
fn safe_directories() -> &'static [String] {
    static ENTRIES: OnceLock<Vec<String>> = OnceLock::new();
    ENTRIES.get_or_init(|| {
        let scopes = if std::env::var_os("GIT_CONFIG_NOSYSTEM").is_some_and(|value| {
            let value = value.to_string_lossy().to_ascii_lowercase();
            matches!(value.as_str(), "true" | "yes" | "on" | "t" | "y")
                || value.parse::<i64>().is_ok_and(|number| number != 0)
        }) {
            &["--global"][..]
        } else {
            &["--system", "--global"][..]
        };
        scopes
            .iter()
            .copied()
            .filter_map(|scope| {
                let output = Command::new("git")
                    .args(["config", scope, "--includes", "-z", "--get-all"])
                    .arg("safe.directory")
                    .output()
                    .ok()?;
                output
                    .status
                    .success()
                    .then(|| String::from_utf8(output.stdout).ok())?
            })
            .flat_map(|listed| {
                listed
                    .split_terminator('\0')
                    .map(str::to_owned)
                    .collect::<Vec<_>>()
            })
            .collect()
    })
}

/// Git in `repo`, reading the objects as they are stored: no user or system
/// configuration beyond `safe.directory`, and no replacement refs, grafts or
/// signature programs.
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
    for directory in safe_directories() {
        command.args(["-c", &format!("safe.directory={directory}")]);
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

/// The nearest of `directory` and its ancestors that holds a `.git`, whether
/// or not git will read it.
fn marked_root(directory: &Path) -> Option<&Path> {
    directory
        .ancestors()
        .find(|ancestor| ancestor.join(".git").symlink_metadata().is_ok())
}

/// Whether the `.git` entry of `directory` is a repository's: a directory
/// holding `HEAD`, or a `gitdir:` file. One that cannot be examined counts.
fn holds_repository(directory: &Path) -> bool {
    let entry = directory.join(".git");
    let missing = |error: &std::io::Error| error.kind() == std::io::ErrorKind::NotFound;
    match std::fs::metadata(&entry) {
        Ok(metadata) if metadata.is_dir() => entry
            .join("HEAD")
            .symlink_metadata()
            .map_or_else(|error| !missing(&error), |_| true),
        Ok(metadata) if metadata.is_file() => {
            let mut prefix = [0; 7];
            match std::fs::File::open(&entry).and_then(|mut file| file.read_exact(&mut prefix)) {
                Ok(()) => &prefix == b"gitdir:",
                Err(error) => error.kind() != std::io::ErrorKind::UnexpectedEof,
            }
        }
        Ok(_) => false,
        Err(error) => !missing(&error),
    }
}

/// Whether `directory` lies in a checkout, from the file system alone. A git
/// failure there is a failure to read, not the absence of a repository.
///
/// Any `.git` in `directory` itself counts. One further up counts only when it
/// is a repository's, so a stray empty `.git` above is not a checkout.
#[must_use]
#[implements("FR-108-AC-8")]
pub fn is_in_checkout(directory: &Path) -> bool {
    directory.canonicalize().is_ok_and(|directory| {
        directory.join(".git").symlink_metadata().is_ok()
            || directory.ancestors().skip(1).any(holds_repository)
    })
}

/// The root of the work tree holding `directory`: the nearest ancestor with a
/// `.git`, when git names the same one. `None` outside a work tree and when
/// `core.worktree` moves it elsewhere.
#[must_use]
#[implements("FR-116-AC-22")]
pub fn work_tree_root(directory: &Path) -> Option<PathBuf> {
    let directory = directory.canonicalize().ok()?;
    let marked = marked_root(&directory)?;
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

/// How the bytes of a file on disk are compared with its committed blob.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Content {
    /// They are the blob's bytes.
    Exact,
    /// They may also differ only by the line-ending conversion the checkout is
    /// set to make.
    AnyLineEnding,
}

/// Whether a checkout converts the line endings of `path`: by the attributes
/// the index records, and where those say nothing by `core.autocrlf`. Reading
/// that one setting from the whole configuration runs nothing.
#[implements("FR-116-AC-22")]
fn converts_line_endings(root: &Path, path: &str) -> bool {
    let attributes = read(
        root,
        &["check-attr", "--cached", "-z", "text", "eol", "--", path],
    )
    .unwrap_or_default();
    let fields = attributes.split(|byte| *byte == 0).collect::<Vec<_>>();
    // Three fields per attribute: path, name and value.
    let value = |name: &[u8]| {
        fields
            .as_chunks::<3>()
            .0
            .iter()
            .find(|[_, attribute, _]| *attribute == name)
            .map(|[_, _, value]| *value)
    };
    match (value(b"text"), value(b"eol")) {
        (Some(b"unset"), _) => false,
        (Some(b"set" | b"auto"), _) | (_, Some(b"lf" | b"crlf")) => true,
        _ => effective_setting(root, "core.autocrlf").is_some_and(|value| {
            matches!(
                value.to_ascii_lowercase().as_str(),
                "true" | "input" | "yes" | "on" | "1"
            )
        }),
    }
}

/// One value of the whole configuration, the user's included.
fn effective_setting(root: &Path, name: &str) -> Option<String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["config", "--get", name])
        .output()
        .ok()?;
    let value = String::from_utf8(output.stdout).ok()?;
    let value = value.trim();
    (output.status.success() && !value.is_empty()).then(|| value.to_owned())
}

/// The file of ignore rules that the user's own Git applies in `root`, when there is
/// one: `core.excludesFile`, else Git's default place for it. [`command`] leaves it out.
#[must_use]
#[implements("FR-296-AC-6")]
pub fn user_excludes_file(root: &Path) -> Option<PathBuf> {
    let set = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["config", "--type=path", "--get", "core.excludesFile"])
        .output()
        .ok()?;
    let set = String::from_utf8(set.stdout).ok()?;
    let set = set.trim_end_matches('\n');
    let file = if set.is_empty() {
        let config = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|folder| !folder.is_empty())
            .map(PathBuf::from)
            .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".config")))?;
        config.join("git/ignore")
    } else {
        root.join(set)
    };
    file.is_file().then_some(file)
}

/// The `name=value` settings with which the user's Git converts line endings.
/// [`command`] does not see them otherwise.
#[must_use]
#[implements("FR-296-AC-13")]
pub fn line_ending_settings(root: &Path) -> Vec<String> {
    ["core.autocrlf", "core.eol"]
        .into_iter()
        .filter_map(|name| Some(format!("{name}={}", effective_setting(root, name)?)))
        .collect()
}

/// The bytes of `path` on disk with each CRLF read as LF, when the file is
/// text and the checkout converts its line endings. No filter program runs.
#[implements("FR-116-AC-22")]
fn without_conversion(root: &Path, path: &str) -> Option<Vec<u8>> {
    let bytes = std::fs::read(root.join(path)).ok()?;
    if bytes.contains(&0) || !bytes.contains(&b'\r') || !converts_line_endings(root, path) {
        return None;
    }
    let mut converted = Vec::with_capacity(bytes.len());
    let mut rest = bytes.iter().peekable();
    while let Some(&byte) = rest.next() {
        if byte != b'\r' || rest.peek() != Some(&&b'\n') {
            converted.push(byte);
        }
    }
    Some(converted)
}

/// Whether `path` on disk holds `committed`, allowing the line-ending
/// conversion the checkout is set to make.
#[must_use]
#[implements("FR-116-AC-22", "FR-218-AC-7")]
pub fn holds(root: &Path, path: &str, committed: &[u8]) -> bool {
    std::fs::read(root.join(path)).is_ok_and(|bytes| bytes == committed)
        || without_conversion(root, path).is_some_and(|bytes| bytes == committed)
}

/// A submodule is unchanged when it is not checked out at all, or is checked
/// out at the recorded commit with nothing changed in it.
fn submodule_matches(directory: &Path, commit: &str, content: Content) -> Option<bool> {
    if directory.join(".git").symlink_metadata().is_err() {
        return Some(std::fs::read_dir(directory).ok()?.next().is_none());
    }
    let head = read(directory, &["rev-parse", "--verify", "HEAD"])?;
    if std::str::from_utf8(&head).ok()?.trim_end() != commit {
        return Some(false);
    }
    matches_head(directory, &[":/"], Untracked::Ignored, content)
}

/// The entries whose path on disk is not what they record. The bytes are
/// hashed as they are, with no filter or stat cache.
#[implements("FR-116-AC-22")]
fn differing<'a>(
    root: &Path,
    recorded: &[Entry<'a>],
    content: Content,
) -> Option<Vec<(&'a str, Change)>> {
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
                let target = if metadata.file_type().is_symlink() {
                    Some(
                        std::fs::read_link(&path)
                            .ok()?
                            .into_os_string()
                            .into_encoded_bytes(),
                    )
                } else if cfg!(windows) && metadata.is_file() {
                    // Without symlink support the checkout writes the target
                    // as the file's content.
                    Some(std::fs::read(&path).ok()?)
                } else {
                    None
                };
                match target {
                    Some(target) => hashed(root, "--stdin", &target)?.trim_end() == entry.object,
                    None => false,
                }
            }
            "160000" => metadata.is_dir() && submodule_matches(&path, entry.object, content)?,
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
        for (entry, object) in files.iter().zip(objects) {
            if entry.object == object {
                continue;
            }
            let converted = match content {
                Content::Exact => None,
                Content::AnyLineEnding => without_conversion(root, entry.path),
            };
            let same = match converted {
                Some(bytes) => hashed(root, "--stdin", &bytes)?.trim_end() == entry.object,
                None => false,
            };
            if !same {
                changes.push((entry.path, Change::Different));
            }
        }
    }
    Some(changes)
}

/// The files HEAD holds under `path` that are missing or changed on disk,
/// whatever the index says; line-ending conversion is no change. `None` when `root` is not a work tree root or git
/// cannot answer.
#[must_use]
#[implements("FR-116-AC-22")]
pub fn head_changes(root: &Path, path: &str) -> Option<Vec<(String, Change)>> {
    if !is_work_tree_root(root) {
        return None;
    }
    let listing = read(root, &["ls-tree", "-r", "-z", "HEAD", "--", path])?;
    let changes = differing(root, &parse(&listing)?, Content::AnyLineEnding)?;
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
pub fn matches_head(
    root: &Path,
    pathspecs: &[&str],
    untracked: Untracked,
    content: Content,
) -> Option<bool> {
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
    if !differing(root, &parse(&listing)?, content)?.is_empty() {
        return Some(false);
    }
    match untracked {
        Untracked::Ignored => Some(true),
        Untracked::MustBeIgnored => untracked_are_ignored(root, pathspecs, content),
    }
}

/// The untracked paths under `pathspecs`, as `ls-files` names them.
fn untracked_paths(root: &Path, how: &[&str], pathspecs: &[&str]) -> Option<Vec<u8>> {
    let mut listing = vec!["ls-files", "-z", "--others"];
    listing.extend_from_slice(how);
    listing.push("--");
    listing.extend_from_slice(pathspecs);
    read(root, &listing)
}

/// The paths of `listed` that no rule of the `committed` ignore files matches.
fn unignored<'a>(
    root: &Path,
    committed: &BTreeSet<&[u8]>,
    listed: &[&'a [u8]],
) -> Option<Vec<&'a [u8]>> {
    let mut input = tempfile::tempfile().ok()?;
    for path in listed {
        input.write_all(path).ok()?;
        input.write_all(&[0]).ok()?;
    }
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
        .map(|[_, _, _, path]| *path)
        .collect::<BTreeSet<_>>();
    Some(
        listed
            .iter()
            .copied()
            .filter(|path| !ignored.contains(path))
            .collect(),
    )
}

/// Whether every untracked entry under `pathspecs` is ignored by a committed
/// `.gitignore` that is unedited on disk. A rule from `.git/info/exclude`, an
/// excludes file or an uncommitted `.gitignore` hides nothing.
#[implements("FR-116-AC-22")]
fn untracked_are_ignored(root: &Path, pathspecs: &[&str], content: Content) -> Option<bool> {
    // `--directory` names a wholly untracked directory once instead of walking
    // a build tree.
    let untracked = untracked_paths(root, &["--directory", "--no-empty-directory"], pathspecs)?;
    let listed = entries(&untracked).collect::<Vec<_>>();
    if listed.is_empty() {
        return Some(true);
    }
    let tree = read(root, &["ls-tree", "-r", "-z", "--full-tree", "HEAD"])?;
    let mut rules = parse(&tree)?;
    rules.retain(|entry| Path::new(entry.path).file_name() == Some(OsStr::new(".gitignore")));
    let edited = differing(root, &rules, content)?
        .into_iter()
        .map(|(path, _)| path)
        .collect::<BTreeSet<_>>();
    let committed = rules
        .iter()
        .map(|entry| entry.path.as_bytes())
        .filter(|path| !edited.iter().any(|edited| edited.as_bytes() == *path))
        .collect::<BTreeSet<_>>();
    let unmatched = unignored(root, &committed, &listed)?;
    if unmatched.is_empty() {
        return Some(true);
    }
    // A directory no rule names may still hold only ignored files (`*.log`).
    if !unmatched.iter().all(|path| path.ends_with(b"/")) {
        return Some(false);
    }
    let every = untracked_paths(root, &[], pathspecs)?;
    let inside = entries(&every)
        .filter(|path| {
            unmatched
                .iter()
                .any(|directory| path.starts_with(directory))
        })
        .collect::<Vec<_>>();
    // A nested repository lists as the directory itself and stays unmatched.
    Some(unignored(root, &committed, &inside)?.is_empty())
}

#[cfg(test)]
#[allow(clippy::expect_used, reason = "test fixtures may panic")]
mod tests {
    use super::is_in_checkout;
    use ix_trace_rs::trace;
    use std::fs;

    #[trace("FR-108-AC-8")]
    #[test]
    fn only_a_repository_entry_above_makes_a_checkout() {
        let outer = tempfile::tempdir().expect("outer");
        let inner = outer.path().join("a/b");
        fs::create_dir_all(&inner).expect("inner");
        let entry = outer.path().join(".git");
        let nearest = outer.path().join("a/.git");

        fs::create_dir(&nearest).expect("stray directory");
        assert!(!is_in_checkout(&inner), "empty directory above");
        // The directory's own entry counts whatever it holds.
        assert!(is_in_checkout(&outer.path().join("a")));
        fs::remove_dir(&nearest).expect("remove");
        fs::write(&nearest, "").expect("stray file");
        assert!(!is_in_checkout(&inner), "empty file above");

        // A stray entry does not hide a repository further up.
        fs::create_dir(&entry).expect("repository");
        fs::write(entry.join("HEAD"), "garbage").expect("head");
        assert!(is_in_checkout(&inner), "broken repository above a stray");
        fs::remove_dir_all(&entry).expect("remove");
        fs::write(&entry, "gitdir: /nonexistent\n").expect("linked work tree");
        assert!(is_in_checkout(&inner), "gitdir file above");
    }
}
