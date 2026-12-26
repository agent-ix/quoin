// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The Git objects of files as they are on disk (FR-296).
//!
//! No id comes from the index: every file is hashed, and the trees are built in
//! an index and an object store of their own, so the repository stays as it is.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt::Write as _;
use std::fs::Metadata;
use std::io::{ErrorKind, Seek as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Output, Stdio};
use std::time::UNIX_EPOCH;

use ix_trace_rs::implements;
use quoin_store::trusted_git;

use crate::types::{NotKnownReason, RunSource, SourceMode, SourceObject, UnstatedReason};

/// As many links as Linux follows in one path.
const MAX_LINKS: usize = 40;

/// Where each recording writes, relative to the repository given.
const STORE: &str = "spec/evidence";

/// The untracked files that no ignore rule names.
const OTHERS: [&str; 4] = ["ls-files", "-o", "--exclude-standard", "-z"];

/// Attributes with which Git stores other content than the file has.
const CONVERTING: [&str; 3] = ["filter", "ident", "working-tree-encoding"];

/// The source of a run that covered `covered`, paths relative to `repo`, with
/// results written `results_written` nanoseconds after 1970.
#[must_use]
#[implements("FR-296-AC-1", "FR-296-AC-4", "FR-296-AC-8")]
pub fn read_source(repo: &Path, covered: &BTreeSet<String>, results_written: u64) -> RunSource {
    if !trusted_git::is_in_checkout(repo) {
        let reason = NotKnownReason::NotAGitRepository;
        return RunSource::NotKnown { reason };
    }
    let stated = WorkTree::open(repo).and_then(|tree| tree.state(covered, results_written));
    stated.unwrap_or(RunSource::NotKnown {
        reason: NotKnownReason::GitFailed,
    })
}

/// A file or link that Git would store.
struct Item {
    mode: SourceMode,
    /// The path that a link names.
    target: Option<Vec<u8>>,
}

/// Where a path ends when every link on it is followed.
struct End {
    links: Vec<String>,
    /// The end, or the path that is to blame and the reason.
    at: Result<String, (String, UnstatedReason)>,
}

struct WorkTree {
    /// The repository given.
    base: PathBuf,
    /// The root of its work tree.
    root: PathBuf,
    /// `base` as seen from `root`, with a `/` at its end, or empty.
    prefix: String,
    /// Mode and object of each path that the index lists.
    tracked: BTreeMap<String, (String, String)>,
    /// What is on disk, tracked or not, without what is ignored.
    items: BTreeMap<String, Item>,
    /// Listed files that are not on disk, or are something else now.
    gone: BTreeSet<String>,
    /// Submodules and other repositories.
    nested: BTreeSet<String>,
    /// Listed names that are not UTF-8.
    odd: Vec<Vec<u8>>,
    /// Paths whose place on disk could not be read.
    unreadable: BTreeSet<String>,
    /// Untracked files that only the user's own Git configuration ignores.
    private: BTreeSet<String>,
}

/// A name that the ignore rule `rule` includes again, ending in `/` when the rule
/// names folders. `None` for a rule that includes no name.
fn included_name(rule: &str) -> Option<String> {
    let pattern = rule.strip_prefix('!')?.trim_end();
    // A rule that ends in `/` names folders, so the name is asked as a folder.
    let (pattern, is_folder) = match pattern.strip_suffix('/') {
        Some(pattern) => (pattern, true),
        None => (pattern, false),
    };
    let mut left = pattern.rsplit('/').next()?.chars();
    let mut name = String::new();
    while let Some(next) = left.next() {
        match next {
            '*' | '?' => name.push('q'),
            '\\' => name.extend(left.next()),
            // The first of a set of characters; `q` for a set of the others.
            '[' => {
                let first = left.next()?;
                name.push(if matches!(first, '!' | '^') {
                    'q'
                } else {
                    first
                });
                left.by_ref().find(|it| *it == ']');
            }
            _ => name.push(next),
        }
    }
    let is_name = !matches!(name.as_str(), "" | "." | ".." | ".git");
    if is_folder {
        name.push('/');
    }
    is_name.then_some(name)
}

fn is_at_or_below(path: &str, folder: &str) -> bool {
    let rest = path.strip_prefix(folder);
    rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// The entries of `names` at or below `path`.
fn below<'a, T>(
    names: &'a BTreeMap<String, T>,
    path: &str,
) -> impl Iterator<Item = (&'a str, &'a T)> {
    let folder = format!("{path}/");
    let inside = names.range(folder.clone()..);
    let inside = inside.take_while(move |(name, _)| name.starts_with(&folder));
    let own = names.get_key_value(path).into_iter();
    own.chain(inside).map(|(name, it)| (name.as_str(), it))
}

#[cfg(unix)]
fn changed_at(metadata: &Metadata) -> u128 {
    use std::os::unix::fs::MetadataExt as _;
    // A file that was moved here, or got back an older time, has a new status.
    let part = |seconds: i64, nanos: i64| {
        let seconds = u128::try_from(seconds).unwrap_or(0);
        seconds * 1_000_000_000 + u128::try_from(nanos).unwrap_or(0)
    };
    part(metadata.mtime(), metadata.mtime_nsec()).max(part(metadata.ctime(), metadata.ctime_nsec()))
}

#[cfg(not(unix))]
fn changed_at(metadata: &Metadata) -> u128 {
    // A time that cannot be read is later than every result.
    written_at(metadata).unwrap_or(u128::MAX)
}

fn written_at(metadata: &Metadata) -> Option<u128> {
    let written = metadata.modified().ok()?;
    let since = written.duration_since(UNIX_EPOCH).ok()?;
    Some(since.as_nanos())
}

/// Whether a folder got its place after `written`. A new entry changes both times of a
/// folder alike, and a move changes only that of its status.
#[cfg(unix)]
fn was_moved_after(metadata: &Metadata, written: u128) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    let is_one_time =
        (metadata.mtime(), metadata.mtime_nsec()) == (metadata.ctime(), metadata.ctime_nsec());
    metadata.is_dir() && !is_one_time && changed_at(metadata) > written
}

#[cfg(not(unix))]
fn was_moved_after(_: &Metadata, _: u128) -> bool {
    false
}

/// When a file was last written, in nanoseconds after 1970.
#[must_use]
#[implements("FR-296-AC-7")]
pub fn last_written(metadata: &Metadata) -> Option<u64> {
    u64::try_from(written_at(metadata)?).ok()
}

#[cfg(unix)]
fn is_executable(metadata: &Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt as _;
    metadata.permissions().mode() & 0o100 != 0
}

#[cfg(not(unix))]
fn is_executable(_: &Metadata) -> bool {
    false
}

/// One line for `git hash-object --stdin-paths`, which reads a path in quotes as
/// a C string.
fn quoted(path: &str) -> String {
    if !path.starts_with('"') && !path.contains(['\n', '\r']) {
        return path.to_owned();
    }
    let mut line = String::from("\"");
    for it in path.chars() {
        match it {
            '"' | '\\' => {
                line.push('\\');
                line.push(it);
            }
            '\n' => line.push_str("\\n"),
            '\r' => line.push_str("\\r"),
            _ => line.push(it),
        }
    }
    line.push('"');
    line
}

impl WorkTree {
    /// List what Git sees below `repo`. `None` when Git cannot say.
    fn open(repo: &Path) -> Option<Self> {
        let base = repo.canonicalize().ok()?;
        let root = trusted_git::work_tree_root(&base)?;
        let mut prefix = String::new();
        for part in base.strip_prefix(&root).ok()?.components() {
            prefix.push_str(part.as_os_str().to_str()?);
            prefix.push('/');
        }
        let mut tree = Self {
            base,
            root,
            prefix,
            tracked: BTreeMap::new(),
            items: BTreeMap::new(),
            gone: BTreeSet::new(),
            nested: BTreeSet::new(),
            odd: Vec::new(),
            unreadable: BTreeSet::new(),
            private: BTreeSet::new(),
        };
        let listed = tree.git(&["ls-files", "-s", "-z"])?;
        for line in listed.split(|byte| *byte == 0).filter(|it| !it.is_empty()) {
            let tab = line.iter().position(|byte| *byte == b'\t')?;
            let (meta, name) = (line.get(..tab)?, line.get(tab + 1..)?);
            let mut meta = std::str::from_utf8(meta).ok()?.split(' ');
            let (mode, id) = (meta.next()?.to_owned(), meta.next()?.to_owned());
            match std::str::from_utf8(name) {
                Err(_) => tree.odd.push(name.to_owned()),
                Ok(name) if mode == "160000" => {
                    tree.nested.insert(name.to_owned());
                }
                Ok(name) => {
                    tree.tracked.insert(name.to_owned(), (mode, id));
                }
            }
        }
        let others = tree.git(&OTHERS)?;
        tree.private = tree.ignored_by_user(&others)?;
        let mut names: BTreeSet<String> = tree.tracked.keys().cloned().collect();
        for name in others.split(|byte| *byte == 0).filter(|it| !it.is_empty()) {
            match std::str::from_utf8(name) {
                Err(_) => tree.odd.push(name.to_owned()),
                Ok(name) => match name.strip_suffix('/') {
                    Some(nested) => {
                        tree.nested.insert(nested.to_owned());
                    }
                    None => {
                        names.insert(name.to_owned());
                    }
                },
            }
        }
        let asked = tree.git(&[
            "config",
            "--type=bool",
            "--default=true",
            "--get",
            "core.fileMode",
        ])?;
        let has_modes = cfg!(unix) && asked.trim_ascii() == b"true";
        let mut folders = BTreeMap::new();
        for name in names {
            tree.look_at(name, has_modes, &mut folders);
        }
        Some(tree)
    }

    /// The files among `others` that the user's Git would not commit, by a rule that
    /// is not the repository's.
    #[implements("FR-296-AC-6")]
    fn ignored_by_user(&self, others: &[u8]) -> Option<BTreeSet<String>> {
        let Some(file) = trusted_git::user_excludes_file(&self.root) else {
            return Some(BTreeSet::new());
        };
        let setting = format!("core.excludesFile={}", file.to_str()?);
        let mut arguments = vec!["-c", setting.as_str()];
        arguments.extend(OTHERS);
        let kept = self.git(&arguments)?;
        let kept: BTreeSet<&[u8]> = kept.split(|byte| *byte == 0).collect();
        let ignored = others.split(|byte| *byte == 0);
        let ignored = ignored.filter(|name| !kept.contains(name));
        Some(
            ignored
                .filter_map(|name| Some(std::str::from_utf8(name).ok()?.to_owned()))
                .collect(),
        )
    }

    fn git(&self, arguments: &[&str]) -> Option<Vec<u8>> {
        trusted_git::read(&self.base, arguments)
    }

    /// Note what is on disk at a listed name.
    fn look_at(&mut self, name: String, has_modes: bool, folders: &mut BTreeMap<String, bool>) {
        // A path that goes through a link is another file.
        if !self.is_in_folders(&name, folders) {
            self.gone.insert(name);
            return;
        }
        let path = self.base.join(&name);
        let metadata = match path.symlink_metadata() {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == ErrorKind::NotFound => {
                self.gone.insert(name);
                return;
            }
            Err(_) => {
                self.unreadable.insert(name);
                return;
            }
        };
        let recorded = self.tracked.get(&name).map(|(mode, _)| mode.as_str());
        let item = if metadata.file_type().is_symlink() {
            let Ok(target) = std::fs::read_link(&path) else {
                self.unreadable.insert(name);
                return;
            };
            Item {
                mode: SourceMode::Link,
                target: Some(target.into_os_string().into_encoded_bytes()),
            }
        } else if !metadata.is_file() {
            self.gone.insert(name);
            return;
        } else if cfg!(windows) && recorded == Some("120000") {
            // Without links the checkout writes the target as the content.
            let Ok(target) = std::fs::read(&path) else {
                self.unreadable.insert(name);
                return;
            };
            Item {
                mode: SourceMode::Link,
                target: Some(target),
            }
        } else {
            let is_executable = if has_modes {
                is_executable(&metadata)
            } else {
                recorded == Some("100755")
            };
            if std::fs::File::open(&path).is_err() {
                self.unreadable.insert(name);
                return;
            }
            Item {
                mode: if is_executable {
                    SourceMode::Executable
                } else {
                    SourceMode::File
                },
                target: None,
            }
        };
        self.items.insert(name, item);
    }

    /// Whether everything above `name` is a real folder.
    fn is_in_folders(&self, name: &str, known: &mut BTreeMap<String, bool>) -> bool {
        let Some((folder, _)) = name.rsplit_once('/') else {
            return true;
        };
        if let Some(is_folder) = known.get(folder) {
            return *is_folder;
        }
        let is_folder = self.is_in_folders(folder, known)
            && self
                .base
                .join(folder)
                .symlink_metadata()
                .is_ok_and(|metadata| metadata.is_dir());
        known.insert(folder.to_owned(), is_folder);
        is_folder
    }

    /// Follow every link on `start`, a path without `..`.
    #[implements("FR-296-AC-9")]
    fn follow(&self, start: &str) -> End {
        let mut links = Vec::new();
        let at = self.walk(start, &mut links);
        End { links, at }
    }

    fn walk(
        &self,
        start: &str,
        links: &mut Vec<String>,
    ) -> Result<String, (String, UnstatedReason)> {
        let blame = |path: &str, reason| Err((path.to_owned(), reason));
        let mut rest: VecDeque<String> = start.split('/').map(str::to_owned).collect();
        let mut at: Vec<String> = Vec::new();
        // The last link, when nothing of the path was left behind it.
        let mut whole: Option<String> = None;
        while let Some(part) = rest.pop_front() {
            match part.as_str() {
                "" | "." => continue,
                ".." => {
                    if at.pop().is_none() {
                        let last = links.last().map_or(start, String::as_str);
                        return blame(last, UnstatedReason::OutsideRepository);
                    }
                    continue;
                }
                _ => at.push(part),
            }
            let path = at.join("/");
            if self.nested.contains(&path) {
                return blame(start, UnstatedReason::Submodule);
            }
            if self.unreadable.contains(&path) {
                return blame(start, UnstatedReason::Unreadable);
            }
            let Some(target) = self.items.get(&path).and_then(|item| item.target.as_ref()) else {
                let is_there = if rest.is_empty() {
                    self.is_listed(&path)
                } else {
                    let metadata = self.base.join(&path).symlink_metadata();
                    metadata.is_ok_and(|metadata| metadata.is_dir())
                };
                if !is_there {
                    let path = whole.as_deref().unwrap_or(start);
                    return blame(path, UnstatedReason::NoFile);
                }
                continue;
            };
            if links.len() == MAX_LINKS {
                return blame(&path, UnstatedReason::LinkLoop);
            }
            links.push(path.clone());
            if rest.is_empty() {
                whole = Some(path.clone());
            }
            let Ok(target) = std::str::from_utf8(target) else {
                return blame(&path, UnstatedReason::NameNotUtf8);
            };
            at.pop();
            let target = if Path::new(target).has_root() {
                let inside = Path::new(target).strip_prefix(&self.base).ok();
                let Some(inside) = inside.and_then(Path::to_str) else {
                    return blame(&path, UnstatedReason::OutsideRepository);
                };
                at.clear();
                inside
            } else {
                target
            };
            for part in target.split('/').rev() {
                rest.push_front(part.to_owned());
            }
        }
        Ok(at.join("/"))
    }

    /// Whether a commit of what is on disk would have something at `path`.
    fn is_listed(&self, path: &str) -> bool {
        let folder = format!("{path}/");
        below(&self.items, path).next().is_some()
            || self.nested.iter().any(|it| is_at_or_below(it, path))
            || self.unreadable.iter().any(|it| is_at_or_below(it, path))
            || self.odd.iter().any(|it| it.starts_with(folder.as_bytes()))
    }

    /// Why the content at `path` cannot be stated, before it is read.
    #[implements("FR-296-AC-6")]
    fn obstacle(&self, path: &str) -> Option<UnstatedReason> {
        let folder = format!("{path}/");
        if self.nested.iter().any(|it| is_at_or_below(it, path)) {
            return Some(UnstatedReason::Submodule);
        }
        if self.odd.iter().any(|it| it.starts_with(folder.as_bytes())) {
            return Some(UnstatedReason::NameNotUtf8);
        }
        if self.unreadable.iter().any(|it| is_at_or_below(it, path)) {
            return Some(UnstatedReason::Unreadable);
        }
        self.private
            .iter()
            .any(|it| is_at_or_below(it, path))
            .then_some(UnstatedReason::IgnoredByUserConfig)
    }

    /// Why what was read at `path` may not be what the run saw. It looks at the disk
    /// again, so it is asked after the content was hashed.
    #[implements("FR-296-AC-7")]
    fn changed_since(&self, path: &str, results_written: u128) -> Option<UnstatedReason> {
        let changed = Some(UnstatedReason::ChangedAfterResults);
        let is_new = |name: &str| {
            let metadata = self.base.join(name).symlink_metadata();
            // A file that is gone by now was there when it was listed.
            metadata.map_or(true, |it| changed_at(&it) > results_written)
        };
        if below(&self.items, path).any(|(name, _)| is_new(name)) {
            return changed;
        }
        // A new, moved or deleted file changes the folder that held it.
        let mut folders = match self.real_folders(path) {
            Ok(folders) => folders,
            Err(reason) => return Some(reason),
        };
        let folder = format!("{path}/");
        let gone = self.gone.range(folder.clone()..);
        let gone = gone.take_while(|name| name.starts_with(&folder));
        let names = below(&self.items, path).map(|(name, _)| name);
        for name in names.chain(gone.map(String::as_str)) {
            let mut name = name;
            while let Some((above, _)) = name.rsplit_once('/') {
                if !is_at_or_below(above, path) || !folders.insert(above.to_owned()) {
                    break;
                }
                name = above;
            }
        }
        let is_changed = folders.iter().any(|folder| {
            let metadata = self.base.join(folder).symlink_metadata();
            // A folder that is gone changed the one above it.
            metadata
                .is_ok_and(|metadata| metadata.is_dir() && changed_at(&metadata) > results_written)
        });
        if is_changed {
            return changed;
        }
        // A folder above that was moved here holds other files with their old times.
        // This goes on above `base`, up to the root of the work tree.
        let from_root = format!("{}{path}", self.prefix);
        let mut name = from_root.as_str();
        while !name.is_empty() {
            name = name.rsplit_once('/').map_or("", |(above, _)| above);
            let metadata = self.root.join(name).symlink_metadata();
            if metadata.is_ok_and(|it| was_moved_after(&it, results_written)) {
                return changed;
            }
        }
        None
    }

    /// `top` and the folders below it that no ignore rule of the repository names,
    /// when `top` is a folder. An untracked file that is deleted leaves only its
    /// folder behind to show it.
    fn real_folders(&self, top: &str) -> Result<BTreeSet<String>, UnstatedReason> {
        let mut found = BTreeSet::new();
        let metadata = self.base.join(top).symlink_metadata();
        if !metadata.is_ok_and(|it| it.is_dir()) {
            return Ok(found);
        }
        let unreadable = |_| UnstatedReason::Unreadable;
        let mut level = vec![top.to_owned()];
        while !level.is_empty() {
            let mut next = Vec::new();
            for folder in level {
                for entry in std::fs::read_dir(self.base.join(&folder)).map_err(unreadable)? {
                    let entry = entry.map_err(unreadable)?;
                    let is_folder = entry.file_type().map_err(unreadable)?.is_dir();
                    let name = entry.file_name();
                    if let Some(name) = name.to_str().filter(|it| is_folder && *it != ".git") {
                        next.push(format!("{folder}/{name}"));
                    }
                }
                found.insert(folder);
            }
            let ignored = self.ignored_folders(&next)?;
            next.retain(|folder| !ignored.contains(folder));
            level = next;
        }
        Ok(found)
    }

    /// The folders among `folders` in which the repository ignores every new file. A
    /// folder that a `!` rule includes again is not one of them, and neither is one
    /// in which a `!` rule includes some file names: an allow list ignores most names
    /// there, and not all.
    fn ignored_folders(&self, folders: &[String]) -> Result<BTreeSet<String>, UnstatedReason> {
        const PROBE: &str = "quoin-probe";
        if folders.is_empty() {
            return Ok(BTreeSet::new());
        }
        // A name that no rule includes, and one for each rule that includes names.
        let included = self.included_names(folders)?;
        let mut probes = vec![PROBE];
        probes.extend(included.iter().map(String::as_str));
        let mut input = Vec::new();
        for folder in folders {
            let asked = format!("{}{folder}", self.prefix);
            input.extend_from_slice(format!("{asked}\0").as_bytes());
            for probe in &probes {
                input.extend_from_slice(format!("{asked}/{probe}\0").as_bytes());
            }
        }
        // Without `--no-index`, Git names no rule for a folder with tracked files.
        let arguments = ["check-ignore", "--no-index", "-v", "-n", "-z", "--stdin"];
        let output = self
            .with_input(&arguments, &input)
            .filter(|output| matches!(output.status.code(), Some(0 | 1)))
            .ok_or(UnstatedReason::Unreadable)?;
        // Source, line, pattern and name of each, in the order of the input.
        let fields: Vec<&[u8]> = output.stdout.split(|byte| *byte == 0).collect();
        let patterns: Vec<&[u8]> = fields
            .as_chunks::<4>()
            .0
            .iter()
            .map(|[_, _, pattern, _]| *pattern)
            .collect();
        let per_folder = probes.len() + 1;
        if patterns.len() != folders.len() * per_folder {
            return Err(UnstatedReason::Unreadable);
        }
        let is_included = |pattern: &[u8]| pattern.starts_with(b"!");
        let is_ignored = |pattern: &&[u8]| !pattern.is_empty() && !is_included(pattern);
        Ok(folders
            .iter()
            .zip(patterns.chunks(per_folder))
            .filter(|(_, patterns)| {
                patterns
                    .split_first()
                    .is_some_and(|(own, probes)| !is_included(own) && probes.iter().all(is_ignored))
            })
            .map(|(folder, _)| folder.clone())
            .collect())
    }

    /// A file name for each `!` rule of the repository that can include a file in
    /// one of `folders`.
    fn included_names(&self, folders: &[String]) -> Result<BTreeSet<String>, UnstatedReason> {
        let exclude = self
            .git(&["rev-parse", "--git-path", "info/exclude"])
            .and_then(|path| String::from_utf8(path).ok())
            .ok_or(UnstatedReason::Unreadable)?;
        let mut files = BTreeSet::from([self.base.join(exclude.trim_end_matches('\n'))]);
        for folder in folders {
            let folder = format!("{}{folder}", self.prefix);
            let mut name = folder.as_str();
            loop {
                files.insert(self.root.join(name).join(".gitignore"));
                let Some((above, _)) = name.rsplit_once('/') else {
                    break;
                };
                name = above;
            }
        }
        files.insert(self.root.join(".gitignore"));
        let mut names = BTreeSet::new();
        for file in files {
            // Git reads no rule from anything else.
            if !file.metadata().is_ok_and(|it| it.is_file()) {
                continue;
            }
            let rules = std::fs::read(file).map_err(|_| UnstatedReason::Unreadable)?;
            let rules = String::from_utf8_lossy(&rules);
            names.extend(rules.lines().filter_map(included_name));
        }
        Ok(names)
    }

    /// The covered paths with their objects. `None` when Git fails.
    #[implements("FR-296-AC-9")]
    fn state(&self, covered: &BTreeSet<String>, results_written: u64) -> Option<RunSource> {
        let results_written = u128::from(results_written);
        let mut unstated: BTreeMap<String, UnstatedReason> = BTreeMap::new();
        let mut wanted: BTreeSet<String> = BTreeSet::new();
        let mut folders: BTreeSet<String> = BTreeSet::new();
        let mut seen: BTreeSet<String> = covered.clone();
        // The links over which each end was reached.
        let mut routes: BTreeMap<String, Vec<Vec<String>>> = BTreeMap::new();
        let mut queue: VecDeque<(String, bool, Vec<String>)> = covered
            .iter()
            .map(|path| (path.clone(), true, Vec::new()))
            .collect();
        while let Some((start, is_covered, mut route)) = queue.pop_front() {
            let is_store = |path: &str| is_at_or_below(path, STORE) || is_at_or_below(STORE, path);
            if is_covered && is_store(&start) {
                unstated.insert(start, UnstatedReason::EvidenceStore);
                continue;
            }
            let End { links, at } = self.follow(&start);
            let is_direct = is_covered && links.is_empty();
            let is_inside = |path: &str| folders.iter().any(|it| is_at_or_below(path, it));
            let new = |path: &String| (is_covered && *path == start) || !is_inside(path);
            wanted.extend(links.iter().filter(|path| new(path)).cloned());
            let end = match at {
                Ok(end) => end,
                Err((path, reason)) => {
                    unstated.insert(path, reason);
                    continue;
                }
            };
            if is_store(&end) || end.is_empty() {
                let path = if end.is_empty() { start } else { end };
                unstated.insert(path, UnstatedReason::EvidenceStore);
                continue;
            }
            if !is_direct && is_inside(&end) {
                continue;
            }
            route.extend(links);
            if !self.items.contains_key(&end) {
                folders.insert(end.clone());
                let links = below(&self.items, &end).filter(|(_, item)| item.target.is_some());
                for (link, _) in links {
                    if seen.insert(link.to_owned()) {
                        queue.push_back((link.to_owned(), false, route.clone()));
                    }
                }
            }
            routes.entry(end.clone()).or_default().push(route);
            wanted.insert(end);
        }
        wanted.retain(|path| !unstated.contains_key(path));
        wanted.retain(|path| {
            let reason = self.obstacle(path);
            unstated.extend(reason.map(|reason| (path.clone(), reason)));
            if reason == Some(UnstatedReason::IgnoredByUserConfig) {
                let files = self.private.iter().filter(|it| is_at_or_below(it, path));
                unstated
                    .extend(files.map(|file| (file.clone(), UnstatedReason::IgnoredByUserConfig)));
            }
            reason.is_none()
        });
        let names: BTreeSet<&str> = wanted
            .iter()
            .flat_map(|path| below(&self.items, path).map(|(name, _)| name))
            .collect();
        let converted = self.converted(&names)?;
        wanted.retain(|path| {
            let is_converted = below(&self.items, path).any(|(name, _)| converted.contains(name));
            if is_converted {
                unstated.insert(path.clone(), UnstatedReason::ConvertedByGit);
            }
            !is_converted
        });
        let mut objects = self.objects(&wanted)?;
        let is_new = |link: &String| self.changed_since(link, results_written).is_some();
        for path in &wanted {
            // The run went another way when every link to here was changed since.
            let is_rerouted = routes
                .get(path)
                .is_some_and(|routes| routes.iter().all(|links| links.iter().any(is_new)));
            let reason = if is_rerouted {
                Some(UnstatedReason::ChangedAfterResults)
            } else {
                self.changed_since(path, results_written)
            };
            if let Some(reason) = reason {
                objects.remove(path);
                unstated.insert(path.clone(), reason);
            }
        }
        Some(RunSource::Read {
            objects,
            unstated,
            unstated_tests: BTreeMap::new(),
        })
    }

    /// The files among `names` whose content Git converts by a program or an
    /// expansion.
    fn converted<'a>(&self, names: &BTreeSet<&'a str>) -> Option<BTreeSet<&'a str>> {
        let files = names.iter().filter(|name| {
            let item = self.items.get(**name);
            item.is_some_and(|item| item.target.is_none())
        });
        let files: Vec<&str> = files.copied().collect();
        let mut input = Vec::new();
        for name in &files {
            input.extend_from_slice(self.prefix.as_bytes());
            input.extend_from_slice(name.as_bytes());
            input.push(0);
        }
        let mut arguments = vec!["check-attr", "-z", "--stdin"];
        arguments.extend(CONVERTING);
        let output = self.feed(&arguments, &input)?;
        // Path, name and value of each attribute, in the order of the input.
        let fields: Vec<&[u8]> = output.split(|byte| *byte == 0).collect();
        let values: Vec<&[u8]> = fields
            .as_chunks::<3>()
            .0
            .iter()
            .map(|[_, _, value]| *value)
            .collect();
        if values.len() != files.len() * CONVERTING.len() {
            return None;
        }
        let per_file = values.chunks(CONVERTING.len());
        let is_set = |value: &&[u8]| !matches!(*value, b"unspecified" | b"unset");
        let found = files.iter().zip(per_file);
        let found = found.filter(|(_, values)| values.iter().any(is_set));
        Some(found.map(|(name, _)| *name).collect())
    }

    /// Run Git at the root with `input` as its standard input.
    fn with_input(&self, arguments: &[&str], input: &[u8]) -> Option<Output> {
        let mut file = tempfile::tempfile().ok()?;
        file.write_all(input).ok()?;
        file.rewind().ok()?;
        let mut command = trusted_git::command(&self.root, arguments);
        command.stdin(Stdio::from(file)).output().ok()
    }

    /// What Git prints for `input`, when it succeeds. Without input it is not run.
    fn feed(&self, arguments: &[&str], input: &[u8]) -> Option<Vec<u8>> {
        if input.is_empty() {
            return Some(Vec::new());
        }
        let output = self.with_input(arguments, input)?;
        output.status.success().then_some(output.stdout)
    }

    /// The object of each path, which is a file, a link or a folder on disk.
    #[implements("FR-296-AC-4", "FR-296-AC-13")]
    fn objects(&self, paths: &BTreeSet<String>) -> Option<BTreeMap<String, SourceObject>> {
        let names: BTreeSet<&str> = paths
            .iter()
            .flat_map(|path| below(&self.items, path).map(|(name, _)| name))
            .collect();
        let blobs = self.blobs(&names)?;
        let is_folder = |path: &&String| !self.items.contains_key(*path);
        let mut objects = BTreeMap::new();
        let own = tempfile::tempdir().ok()?;
        let store = own.path().join("objects");
        std::fs::create_dir(&store).ok()?;
        if paths.iter().any(|path| is_folder(&path)) {
            let mut entries = String::new();
            for (name, object) in &blobs {
                write!(entries, "{} {}\t{name}\0", object.mode.as_str(), object.id).ok()?;
            }
            self.in_own_index(
                own.path(),
                &["update-index", "-z", "--index-info"],
                entries.as_bytes(),
            )?;
        }
        for path in paths {
            let object = if is_folder(&path) {
                let folder = format!("--prefix={path}/");
                let id =
                    self.in_own_index(own.path(), &["write-tree", "--missing-ok", &folder], &[])?;
                SourceObject {
                    mode: SourceMode::Folder,
                    id: String::from_utf8(id).ok()?.trim_end().to_owned(),
                }
            } else {
                blobs.get(path.as_str())?.clone()
            };
            objects.insert(path.clone(), object);
        }
        Some(objects)
    }

    /// Run Git with an index and an object store in the folder `own`.
    fn in_own_index(&self, own: &Path, arguments: &[&str], input: &[u8]) -> Option<Vec<u8>> {
        // A split index would put its other half into the repository.
        let mut all = vec!["-c", "core.splitIndex=false"];
        all.extend_from_slice(arguments);
        let mut file = tempfile::tempfile().ok()?;
        file.write_all(input).ok()?;
        file.rewind().ok()?;
        let output = trusted_git::command(&self.root, &all)
            .env("GIT_INDEX_FILE", own.join("index"))
            .env("GIT_OBJECT_DIRECTORY", own.join("objects"))
            .stdin(Stdio::from(file))
            .output()
            .ok()?;
        output.status.success().then_some(output.stdout)
    }

    /// Hash files and links by content.
    fn blobs<'a>(&self, names: &BTreeSet<&'a str>) -> Option<BTreeMap<&'a str, SourceObject>> {
        let targets = tempfile::tempdir().ok()?;
        let mut raw = String::new();
        for (index, name) in names.iter().enumerate() {
            let line = if let Some(target) = &self.items.get(*name)?.target {
                let path = targets.path().join(index.to_string());
                std::fs::write(&path, target).ok()?;
                quoted(path.to_str()?)
            } else {
                quoted(&format!("{}{name}", self.prefix))
            };
            raw.push_str(&line);
            raw.push('\n');
        }
        let ids = self.hashes(
            &["hash-object", "--no-filters", "--stdin-paths"],
            &raw,
            names.len(),
        )?;
        let mut ids: BTreeMap<&str, String> = names.iter().copied().zip(ids).collect();
        // What differs from the index may differ by its line endings only. No
        // file with a filter is left here, so Git converts nothing else.
        let differing: Vec<&str> = ids
            .iter()
            .filter(|(name, id)| {
                let is_file = self.items.get(**name).is_some_and(|it| it.target.is_none());
                is_file && self.tracked.get(**name).is_none_or(|(_, was)| was != *id)
            })
            .map(|(name, _)| *name)
            .collect();
        ids.extend(self.stored_ids(&differing)?);
        let objects = ids.into_iter().map(|(name, id)| {
            let mode = self.items.get(name)?.mode;
            Some((name, SourceObject { mode, id }))
        });
        objects.collect()
    }

    /// The ids that `git add` would give to `names`. Git converts line endings by
    /// what its index holds already, so the files are added to an index of our own
    /// that has the entries of the repository's.
    #[implements("FR-296-AC-13")]
    fn stored_ids<'a>(&self, names: &[&'a str]) -> Option<Vec<(&'a str, String)>> {
        if names.is_empty() {
            return Some(Vec::new());
        }
        let own = tempfile::tempdir().ok()?;
        let store = own.path().join("objects");
        std::fs::create_dir_all(store.join("info")).ok()?;
        let asked = self.git(&["rev-parse", "--git-path", "objects"])?;
        let objects = self.base.join(std::str::from_utf8(&asked).ok()?.trim_end());
        let alternates = format!("{}\n", objects.to_str()?);
        std::fs::write(store.join("info/alternates"), alternates).ok()?;
        let (mut entries, mut paths) = (String::new(), String::new());
        for name in names {
            if let Some((mode, id)) = self.tracked.get(*name) {
                write!(entries, "{mode} {id}\t{}{name}\0", self.prefix).ok()?;
            }
            write!(paths, "{}{name}\0", self.prefix).ok()?;
        }
        let index_info = ["update-index", "-z", "--index-info"];
        self.in_own_index(own.path(), &index_info, entries.as_bytes())?;
        let settings = trusted_git::line_ending_settings(&self.root);
        let mut add: Vec<&str> = Vec::new();
        for setting in &settings {
            add.extend(["-c", setting.as_str()]);
        }
        add.extend([
            "-c",
            "core.safecrlf=false",
            "update-index",
            "--add",
            "-z",
            "--stdin",
        ]);
        self.in_own_index(own.path(), &add, paths.as_bytes())?;
        let listed = self.in_own_index(own.path(), &["ls-files", "-s", "-z"], &[])?;
        let mut ids = BTreeMap::new();
        for line in listed.split(|byte| *byte == 0).filter(|it| !it.is_empty()) {
            let (meta, name) = std::str::from_utf8(line).ok()?.split_once('\t')?;
            ids.insert(name, meta.split(' ').nth(1)?.to_owned());
        }
        let found = names.iter().map(|name| {
            let path = format!("{}{name}", self.prefix);
            Some((*name, ids.get(path.as_str())?.clone()))
        });
        found.collect()
    }

    fn hashes(&self, arguments: &[&str], lines: &str, count: usize) -> Option<Vec<String>> {
        let output = String::from_utf8(self.feed(arguments, lines.as_bytes())?).ok()?;
        let ids: Vec<String> = output.lines().map(str::to_owned).collect();
        (ids.len() == count).then_some(ids)
    }
}

#[cfg(test)]
#[allow(
    clippy::expect_used,
    clippy::unwrap_used,
    reason = "test fixtures may panic"
)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::fs;
    use std::process::Command;
    use std::time::Duration;

    use ix_trace_rs::trace;

    use super::{WorkTree, last_written};
    use crate::types::{RunSource, UnstatedReason};

    #[trace("FR-296-AC-7")]
    #[test]
    fn a_file_that_changes_between_the_listing_and_the_hash_is_not_stated() {
        let repo = tempfile::tempdir().unwrap();
        let init = Command::new("git")
            .args(["init", "--quiet"])
            .current_dir(repo.path())
            .status()
            .unwrap();
        assert!(init.success());
        fs::write(repo.path().join("a.rs"), "one\n").unwrap();
        let results = repo.path().join(".git/results");
        fs::write(&results, "{}").unwrap();
        let written = last_written(&fs::metadata(&results).unwrap()).unwrap();
        let tree = WorkTree::open(repo.path()).unwrap();
        // Longer than the step of a file system's clock.
        std::thread::sleep(Duration::from_millis(50));
        fs::write(repo.path().join("a.rs"), "two\n").unwrap();
        let covered = BTreeSet::from(["a.rs".to_owned()]);
        let source = tree.state(&covered, written).unwrap();
        let expected = RunSource::Read {
            objects: BTreeMap::new(),
            unstated: BTreeMap::from([("a.rs".to_owned(), UnstatedReason::ChangedAfterResults)]),
            unstated_tests: BTreeMap::new(),
        };
        assert_eq!(source, expected);
    }
}
