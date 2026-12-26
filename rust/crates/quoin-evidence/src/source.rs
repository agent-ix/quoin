// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Where the store gets its bytes, and the only place this crate names a
//! filesystem.
//!
//! # Why one trait
//!
//! The store analysis — which run is latest, what `gc` retains, which binding a
//! discharge updates — is the same whether the records are files under
//! `<repo>/spec/evidence` or a map the caller assembled. Only the source of the
//! bytes differs, so only the source of the bytes is abstracted, exactly as
//! `quoin_validators`' `RepoSource` / `DiskRepo` / `MemoryRepo` does.
//!
//! The alternative is two copies of the analysis, and a port that duplicates
//! the thing it ported has not ported it. [`DiskEvidence`] is what the shipped
//! command runs on, so the golden corpus exercises the same code the boundary
//! runs; [`MemoryEvidence`] is what a library caller with no filesystem uses
//! and is what makes this crate's tests independent of a temporary directory.
//!
//! # Two path spaces, said out loud
//!
//! Store paths ([`EvidenceSource::read`] and friends) are **store-root
//! relative**, `/`-separated: `runs/SUITE-1/<record-name>.json`. The root is
//! `quoin-store`'s ([`quoin_store::store::store_root`]) and never appears here.
//!
//! Repository paths ([`EvidenceSource::source_files`],
//! [`EvidenceSource::source_text`]) are **repository relative** and exist for
//! one caller: the mock-injection source inspection, which reads the code under
//! test rather than the store. They are on the same trait because they are the
//! same host capability, and splitting them would let one implementation supply
//! a filesystem while the other pretended not to.
//!
//! # Writes go through `quoin-store`
//!
//! [`DiskEvidence`] writes with [`quoin_store::store::publish`] with [`StorePath::Named`](quoin_store::store::StorePath::Named) for a
//! mutable named record and [`quoin_store::store::publish`] with [`StorePath::ContentAddressed`](quoin_store::store::StorePath::ContentAddressed) for
//! a retained one (the #394 durability decision). Neither this module nor any
//! other in this crate opens a record for writing itself.
//! [`DiskEvidence::prepare_directory`] writes a file that is no record, and removes it.

use std::collections::BTreeMap;
use std::fs::TryLockError;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ix_trace_rs::implements;

use crate::error::EvidenceError;

/// Where the evidence store reads and writes.
///
/// Every method takes a store-root-relative, `/`-separated path except the
/// `source_*` members and `has_file`, which take repository-relative ones.
pub trait EvidenceSource {
    /// The text at a store path, or `None` when nothing is there.
    ///
    /// Absence is not an error: an unrecorded suite, an unwritten baseline and
    /// a store that has never been used all read as `None`, and the retained
    /// `readJson` returns `null` for each.
    ///
    /// # Errors
    ///
    /// [`EvidenceError::StoreIo`] when the path cannot be read, or
    /// [`EvidenceError::StoreRead`] when its bytes are not valid UTF-8.
    fn read(&self, path: &str) -> Result<Option<String>, EvidenceError>;

    /// The `.json` file names directly inside a store directory, sorted.
    ///
    /// An absent directory lists as empty, which is what every retained
    /// `existsSync(dir) ? … : []` guard produces.
    ///
    /// # Errors
    ///
    /// [`EvidenceError::StoreIo`] when the directory exists and cannot be
    /// listed.
    fn list_files(&self, directory: &str) -> Result<Vec<String>, EvidenceError>;

    /// The sub-directory names directly inside a store directory, sorted.
    ///
    /// # Errors
    ///
    /// As [`EvidenceSource::list_files`].
    fn list_directories(&self, directory: &str) -> Result<Vec<String>, EvidenceError>;

    /// Replace a mutable named record, atomically.
    ///
    /// # Errors
    ///
    /// [`EvidenceError::StoreIo`] when the write cannot be completed.
    fn write(&mut self, path: &str, bytes: &[u8]) -> Result<(), EvidenceError>;

    /// Publish an append-only record, refusing a differing body.
    ///
    /// Returns `true` when the record was newly written and `false` when the
    /// identical bytes were already there — the append-only publish of FR-048.
    ///
    /// # Errors
    ///
    /// [`EvidenceError::RecordIntegrity`] when the path already holds different
    /// bytes, and [`EvidenceError::StoreIo`] on any other failure.
    fn publish(&mut self, path: &str, bytes: &[u8]) -> Result<bool, EvidenceError>;

    /// Remove one store file. Removing an absent file is not an error.
    ///
    /// # Errors
    ///
    /// [`EvidenceError::StoreIo`] when the file exists and cannot be removed.
    fn remove(&mut self, path: &str) -> Result<(), EvidenceError>;

    /// Make the removals from a store directory last over a loss of power. A source
    /// without directories has nothing to do.
    ///
    /// # Errors
    ///
    /// [`EvidenceError::StoreIo`] when the directory cannot be synced.
    fn sync_directory(&mut self, _directory: &str) -> Result<(), EvidenceError> {
        Ok(())
    }

    /// Take the store's writer lock, held until the returned guard drops.
    ///
    /// A read-modify-write of a shared file (`bindings.json`) must hold it from
    /// the read to the write, or two recorders that both read before either
    /// wrote leave only the last writer's entries (PLAT-1791). The lock is
    /// advisory and process-wide on disk, so it also serialises recorders in
    /// different processes.
    ///
    /// # Errors
    ///
    /// [`EvidenceError::StoreIo`] when the lock cannot be taken.
    fn lock_store(&mut self) -> Result<StoreLock, EvidenceError>;

    /// Every source file in the repository, repository-relative and sorted, in
    /// the languages the inspection reads and in those it does not.
    ///
    /// # Errors
    ///
    /// [`EvidenceError::StoreIo`] when the walk cannot complete.
    fn source_files(&self) -> Result<Vec<String>, EvidenceError>;

    /// The text of one repository source file.
    ///
    /// # Errors
    ///
    /// [`EvidenceError::StoreIo`] when the file cannot be read.
    fn source_text(&self, path: &str) -> Result<String, EvidenceError>;

    /// The text of one repository source file, with each byte sequence that is
    /// not UTF-8 replaced: enough to look a name up in a file that nothing
    /// parses, whatever its encoding.
    ///
    /// # Errors
    ///
    /// [`EvidenceError::StoreIo`] when the file cannot be read.
    fn source_text_lossy(&self, path: &str) -> Result<String, EvidenceError> {
        self.source_text(path)
    }

    /// Whether the repository holds a file of this name, letter for letter, in
    /// any folder.
    fn has_file(&self, _path: &str) -> bool {
        false
    }

    /// Every folder that holds a package manifest, folders that
    /// [`EvidenceSource::source_files`] leaves out included, but never those of
    /// installed packages or build output.
    ///
    /// # Errors
    ///
    /// [`EvidenceError::StoreIo`] when the walk cannot complete.
    fn package_folders(&self) -> Result<Vec<String>, EvidenceError> {
        Ok(Vec::new())
    }

    /// The repository path of an absolute path, or `None` outside of it.
    fn path_in_repository(&self, _absolute: &str) -> Option<String> {
        None
    }
}

/// The writer lock of a store; released when dropped.
#[derive(Debug)]
pub struct StoreLock(
    #[allow(dead_code, reason = "held only so its Drop releases the lock")] Option<std::fs::File>,
);

impl StoreLock {
    /// A guard that holds nothing, for a source with no concurrent writers.
    #[must_use]
    pub const fn none() -> Self {
        Self(None)
    }
}

/// A store on disk, rooted at `<repo>/spec/evidence`.
#[derive(Debug, Clone)]
pub struct DiskEvidence {
    repo: PathBuf,
    root: PathBuf,
    /// How long to wait for the writer lock. `None` waits as long as it takes.
    lock_wait: Option<Duration>,
}

/// How long to sleep between two tries to take the writer lock.
const LOCK_LOOK: Duration = Duration::from_millis(20);

/// Whether a store file name is one of the store's JSON records.
///
/// Extension-cased exactly: the store writes `.json` and only `.json`, and a
/// case-insensitive match would pick up a `.JSON` file no quoin ever wrote.
fn is_json(name: &str) -> bool {
    std::path::Path::new(name)
        .extension()
        .is_some_and(|extension| extension == "json")
}

/// Whether a listed file is a record: a `.json` file that is not the temporary file
/// of a write that was cut short, which ends in the name of its record.
#[implements("FR-030-AC-76")]
fn is_record(name: &str) -> bool {
    is_json(name) && !name.starts_with(".tmp-")
}

/// Source extensions the mock inspection walks. It reads test functions in the
/// first two lines; in the others it looks up the name of a result whose tool
/// and file say nothing. For such a result, a test in a language that is missing
/// here can be taken for a test of the same name in a file that is read. Shell
/// scripts run tests and define none.
const SOURCE_EXTENSIONS: &[&str] = &[
    "rs", "py", //
    "ts", "tsx", "mts", "cts", "js", "jsx", "mjs", "cjs", //
    "c", "h", "cu", "pyx", "c++", "h++", "cc", "cpp", "cxx", "hh", "hpp", "hxx", "inl", "ipp",
    "ino", "m", "mm", //
    "go", "java", "kt", "kts", "scala", "groovy", "cs", "fs", "vb", "swift", "dart", "zig", //
    "rb", "php", "pl", "t", "lua", "r", "jl", "ex", "exs", "erl", "hs", "ml", "clj",
    "lean", //
    "bats", "adb", "ads", "f90", "pas", "robot", "feature", "sv", "v", "vhd", //
    "vue", "svelte", "cmake",
];

/// Build files, which hold the names of the tests that a build system runs.
const BUILD_FILES: &[&str] = &["CMakeLists.txt", "meson.build"];

/// Files that make a folder a package, and so one a test runner starts in.
const PACKAGE_MANIFESTS: &[&str] = &[
    "Cargo.toml",
    "package.json",
    "pyproject.toml",
    "setup.py",
    "setup.cfg",
    "pytest.ini",
    "tox.ini",
];

/// Whether a path is source in a language the mock inspection walks.
pub(crate) fn is_source(path: &str) -> bool {
    let name = path.rsplit_once('/').map_or(path, |(_, name)| name);
    let extension = name.rsplit_once('.').map(|(_, extension)| extension);
    // `press_test.C` is C++; case only decides whether a file is read.
    let extension = extension.map(str::to_ascii_lowercase);
    BUILD_FILES.contains(&name)
        || extension.is_some_and(|extension| SOURCE_EXTENSIONS.contains(&extension.as_str()))
}

fn is_manifest(name: &str) -> bool {
    PACKAGE_MANIFESTS.contains(&name)
}

/// Whether a folder holds installed packages or build output.
fn is_generated(folder: &str) -> bool {
    EXCLUDED_DIRECTORIES.contains(&folder) && !matches!(folder, "spec" | "vendor")
}

/// The folders on a path, outermost first.
fn folders_of(path: &str) -> impl Iterator<Item = &str> {
    path.rsplit_once('/')
        .into_iter()
        .flat_map(|(folders, _)| folders.split('/'))
}

/// Directories the mock-injection walk never descends into.
const EXCLUDED_DIRECTORIES: &[&str] = &[
    ".git",
    "dist",
    "node_modules",
    "site-packages",
    "spec",
    "target",
    "vendor",
];

impl DiskEvidence {
    /// Open the store of a repository.
    #[must_use]
    pub fn new(repo: impl Into<PathBuf>) -> Self {
        let repo = repo.into();
        let root = quoin_store::store::store_root(&repo);
        Self {
            repo,
            root,
            lock_wait: None,
        }
    }

    /// The same store, whose lock is refused when another holder keeps it longer than
    /// this.
    #[must_use]
    pub const fn waiting_at_most(mut self, wait: Duration) -> Self {
        self.lock_wait = Some(wait);
        self
    }

    /// Make a store directory in which files can be written, and try it. Every directory
    /// that is new is synced into the one that holds it. No reader sees the file of the
    /// trial, also when a crash leaves it behind.
    ///
    /// # Errors
    ///
    /// [`EvidenceError::StoreIo`] when nothing can be written there.
    #[implements("FR-280-AC-63")]
    pub fn prepare_directory(&mut self, directory: &str) -> Result<(), EvidenceError> {
        let resolved = self.resolve_inside("create", directory)?;
        let missing: Vec<&Path> = resolved
            .ancestors()
            .take_while(|ancestor| !ancestor.exists())
            .collect();
        for new in missing.into_iter().rev() {
            match std::fs::create_dir(new) {
                Err(error) if error.kind() != std::io::ErrorKind::AlreadyExists => {
                    return Err(io("create", directory)(error));
                }
                _ => {}
            }
            if let Some(parent) = new.parent() {
                sync(directory, parent)?;
            }
        }
        let trial = resolved.join(format!(".trial-{}", std::process::id()));
        let written = std::fs::write(&trial, b"trial");
        // A full disk can leave an empty file.
        let removed = std::fs::remove_file(&trial);
        written
            .and(removed)
            .map_err(io("write a file in", directory))?;
        sync(directory, &resolved)
    }

    /// Open an evidence store at an explicitly selected directory.
    #[must_use]
    pub fn at_path(root: impl Into<PathBuf>) -> Self {
        let root = root.into();
        let repo = root
            .parent()
            .and_then(Path::parent)
            .unwrap_or_else(|| Path::new("."))
            .to_path_buf();
        Self {
            repo,
            root,
            lock_wait: None,
        }
    }

    /// The repository this store belongs to.
    #[must_use]
    pub fn repo(&self) -> &Path {
        &self.repo
    }

    /// The store root, `<repo>/spec/evidence`.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Read exact bytes for a consumer that authenticates retained content.
    ///
    /// # Errors
    ///
    /// [`EvidenceError::StoreIo`] when a present path cannot be read.
    pub fn read_bytes(&self, path: &str) -> Result<Option<Vec<u8>>, EvidenceError> {
        match std::fs::read(self.resolve(path)) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(source) if source.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(source) => Err(io("read", path)(source)),
        }
    }

    fn resolve(&self, path: &str) -> PathBuf {
        let mut resolved = self.root.clone();
        for segment in path.split('/').filter(|segment| !segment.is_empty()) {
            resolved.push(segment);
        }
        resolved
    }

    /// [`Self::resolve`] for a path about to be changed: refuses any path that
    /// is not strictly inside the store root. A `..` segment would let a
    /// removal reach the repository (PLAT-1791, FR-030-AC-24).
    fn resolve_inside(
        &self,
        operation: &'static str,
        path: &str,
    ) -> Result<PathBuf, EvidenceError> {
        let escapes = path.split('/').any(|segment| segment == "..")
            || Path::new(path).has_root()
            || path.contains('\\');
        if escapes {
            return Err(EvidenceError::StoreIo {
                operation,
                path: path.to_owned(),
                detail: "the path leaves the store root".to_owned(),
            });
        }
        Ok(self.resolve(path))
    }

    fn entries(&self, directory: &str, want_directory: bool) -> Result<Vec<String>, EvidenceError> {
        let resolved = self.resolve(directory);
        let read = match std::fs::read_dir(&resolved) {
            Ok(read) => read,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(io("list", directory)(error)),
        };
        let mut names = Vec::new();
        for entry in read {
            let entry = entry.map_err(io("list", directory))?;
            let is_directory = entry.file_type().map_err(io("list", directory))?.is_dir();
            if is_directory != want_directory {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if want_directory || is_record(&name) {
                names.push(name);
            }
        }
        names.sort();
        Ok(names)
    }

    fn source_path(&self, path: &str) -> PathBuf {
        let mut resolved = self.repo.clone();
        for segment in path.split('/').filter(|segment| !segment.is_empty()) {
            resolved.push(segment);
        }
        resolved
    }

    fn source_bytes(&self, path: &str) -> Result<Vec<u8>, EvidenceError> {
        std::fs::read(self.source_path(path)).map_err(io("read", path))
    }

    fn walk_packages(&self, directory: &Path, out: &mut Vec<String>) -> Result<(), EvidenceError> {
        let Ok(read) = std::fs::read_dir(directory) else {
            return Ok(());
        };
        let mut is_package = false;
        for entry in read {
            let entry = entry.map_err(io("list", &directory.to_string_lossy()))?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let is_folder = entry.file_type().is_ok_and(|kind| kind.is_dir());
            let path = entry.path();
            if is_folder && !is_generated(&name) && path != self.root {
                self.walk_packages(&path, out)?;
            }
            is_package |= !is_folder && is_manifest(&name);
        }
        if is_package && let Ok(relative) = directory.strip_prefix(&self.repo) {
            out.push(relative.to_string_lossy().replace('\\', "/"));
        }
        Ok(())
    }

    fn walk_sources(&self, directory: &Path, out: &mut Vec<String>) -> Result<(), EvidenceError> {
        let Ok(read) = std::fs::read_dir(directory) else {
            return Ok(());
        };
        for entry in read {
            let entry = entry.map_err(io("list", &directory.to_string_lossy()))?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let file_type = entry
                .file_type()
                .map_err(io("list", &directory.to_string_lossy()))?;
            let path = entry.path();
            if file_type.is_dir() {
                if EXCLUDED_DIRECTORIES.contains(&name.as_str()) {
                    continue;
                }
                self.walk_sources(&path, out)?;
            } else if file_type.is_file()
                && is_source(&name)
                && let Ok(relative) = path.strip_prefix(&self.repo)
            {
                out.push(relative.to_string_lossy().replace('\\', "/"));
            }
        }
        Ok(())
    }
}

fn io<'a>(
    operation: &'static str,
    path: &'a str,
) -> impl Fn(std::io::Error) -> EvidenceError + use<'a> {
    move |source| EvidenceError::StoreIo {
        operation,
        path: path.to_owned(),
        detail: source.to_string(),
    }
}

fn store_io<'a>(
    operation: &'static str,
    path: &'a str,
) -> impl Fn(quoin_store::StoreError) -> EvidenceError + use<'a> {
    move |source| EvidenceError::StoreIo {
        operation,
        path: path.to_owned(),
        detail: source.to_string(),
    }
}

/// Sync `directory`, which an error names as `path`.
fn sync(path: &str, directory: &Path) -> Result<(), EvidenceError> {
    quoin_store::store::fsync_directory(directory).map_err(store_io("sync", path))
}

impl EvidenceSource for DiskEvidence {
    fn read(&self, path: &str) -> Result<Option<String>, EvidenceError> {
        self.read_bytes(path)?
            .map(|bytes| {
                String::from_utf8(bytes).map_err(|error| EvidenceError::StoreRead {
                    path: path.to_owned(),
                    detail: format!("content is not valid UTF-8: {error}"),
                })
            })
            .transpose()
    }

    fn list_files(&self, directory: &str) -> Result<Vec<String>, EvidenceError> {
        self.entries(directory, false)
    }

    fn list_directories(&self, directory: &str) -> Result<Vec<String>, EvidenceError> {
        self.entries(directory, true)
    }

    fn write(&mut self, path: &str, bytes: &[u8]) -> Result<(), EvidenceError> {
        std::str::from_utf8(bytes).map_err(|error| EvidenceError::StoreIo {
            operation: "write",
            path: path.to_owned(),
            detail: format!("content is not valid UTF-8: {error}"),
        })?;
        let destination = quoin_store::store::StorePath::Named(self.resolve_inside("write", path)?);
        quoin_store::store::publish(&destination, quoin_store::store::Content::Artifact(bytes))
            .map(|_| ())
            .map_err(store_io("write", path))
    }

    fn publish(&mut self, path: &str, bytes: &[u8]) -> Result<bool, EvidenceError> {
        std::str::from_utf8(bytes).map_err(|error| EvidenceError::StoreIo {
            operation: "write",
            path: path.to_owned(),
            detail: format!("content is not valid UTF-8: {error}"),
        })?;
        let destination =
            quoin_store::store::StorePath::ContentAddressed(self.resolve_inside("write", path)?);
        let published =
            quoin_store::store::publish(&destination, quoin_store::store::Content::Artifact(bytes));
        published
            .map(|outcome| outcome == quoin_store::store::Published::Written)
            .map_err(|source| {
                if matches!(source, quoin_store::StoreError::ContentCollision { .. }) {
                    EvidenceError::RecordIntegrity {
                        what: "conflicting or corrupt immutable record",
                        path: path.to_owned(),
                        note: "; existing bytes were not overwritten",
                    }
                } else {
                    store_io("write", path)(source)
                }
            })
    }

    fn remove(&mut self, path: &str) -> Result<(), EvidenceError> {
        match std::fs::remove_file(self.resolve_inside("remove", path)?) {
            Ok(()) => Ok(()),
            Err(source) if source.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(source) => Err(io("remove", path)(source)),
        }
    }

    fn sync_directory(&mut self, directory: &str) -> Result<(), EvidenceError> {
        let resolved = self.resolve_inside("sync", directory)?;
        if resolved.is_dir() {
            sync(directory, &resolved)
        } else {
            Ok(())
        }
    }

    fn lock_store(&mut self) -> Result<StoreLock, EvidenceError> {
        // Unix locks the store directory itself, so nothing is created in a
        // consumer's tree for git to report as untracked. Elsewhere a directory
        // cannot be opened, so a `.lock` file stands in. Never `bindings.json`:
        // it is replaced by rename, which would orphan a lock on its inode.
        std::fs::create_dir_all(&self.root).map_err(io("create", "."))?;
        #[cfg(unix)]
        let file = std::fs::File::open(&self.root).map_err(io("open", "."))?;
        #[cfg(not(unix))]
        let file = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.root.join(".lock"))
            .map_err(io("open", ".lock"))?;
        let Some(wait) = self.lock_wait else {
            file.lock().map_err(io("lock", "store"))?;
            return Ok(StoreLock(Some(file)));
        };
        let begun = Instant::now();
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(StoreLock(Some(file))),
                Err(TryLockError::Error(error)) => return Err(io("lock", "store")(error)),
                Err(TryLockError::WouldBlock) if begun.elapsed() >= wait => {
                    let error = "another command writes in the store";
                    return Err(io("lock", "store")(std::io::Error::other(error)));
                }
                Err(TryLockError::WouldBlock) => std::thread::sleep(LOCK_LOOK),
            }
        }
    }

    fn source_files(&self) -> Result<Vec<String>, EvidenceError> {
        let mut out = Vec::new();
        let repo = self.repo.clone();
        self.walk_sources(&repo, &mut out)?;
        out.sort();
        Ok(out)
    }

    fn has_file(&self, path: &str) -> bool {
        let resolved = self.source_path(path);
        // Some file systems find `a.PY` under `a.py`.
        let named = std::fs::canonicalize(&resolved).ok();
        let is_named = named.is_some_and(|named| named.file_name() == resolved.file_name());
        resolved.is_file() && is_named
    }

    fn package_folders(&self) -> Result<Vec<String>, EvidenceError> {
        let mut out = Vec::new();
        self.walk_packages(&self.repo, &mut out)?;
        out.sort();
        Ok(out)
    }

    fn path_in_repository(&self, absolute: &str) -> Option<String> {
        path_below(roots(&self.repo).iter(), absolute)
    }

    fn source_text_lossy(&self, path: &str) -> Result<String, EvidenceError> {
        let bytes = self.source_bytes(path)?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    fn source_text(&self, path: &str) -> Result<String, EvidenceError> {
        String::from_utf8(self.source_bytes(path)?).map_err(|error| EvidenceError::StoreIo {
            operation: "read",
            path: path.to_owned(),
            detail: format!("source content is not valid UTF-8: {error}"),
        })
    }
}

/// A store the caller already holds, in memory.
///
/// Performs no I/O and names no host capability. Two maps rather than one
/// because the store half and the repository-source half are genuinely
/// different path spaces, and a single map would let a test satisfy a store
/// read with a source file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MemoryEvidence {
    store: BTreeMap<String, String>,
    sources: BTreeMap<String, String>,
}

impl MemoryEvidence {
    /// An empty store.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Seed one store file.
    #[must_use]
    pub fn with_file(mut self, path: impl Into<String>, text: impl Into<String>) -> Self {
        self.store.insert(path.into(), text.into());
        self
    }

    /// Seed one repository source file.
    #[must_use]
    pub fn with_source(mut self, path: impl Into<String>, text: impl Into<String>) -> Self {
        self.sources.insert(path.into(), text.into());
        self
    }

    /// Every store path currently held, sorted.
    #[must_use]
    pub fn paths(&self) -> Vec<&str> {
        self.store.keys().map(String::as_str).collect()
    }

    fn children(&self, directory: &str, want_directory: bool) -> Vec<String> {
        let prefix = if directory.is_empty() {
            String::new()
        } else {
            format!("{directory}/")
        };
        let mut names: Vec<String> = self
            .store
            .keys()
            .filter_map(|path| path.strip_prefix(&prefix))
            .filter_map(|rest| {
                let mut parts = rest.splitn(2, '/');
                let head = parts.next()?;
                let has_more = parts.next().is_some();
                if has_more == want_directory && (want_directory || is_json(head)) {
                    Some(head.to_owned())
                } else {
                    None
                }
            })
            .collect();
        names.sort();
        names.dedup();
        names
    }
}

impl EvidenceSource for MemoryEvidence {
    fn read(&self, path: &str) -> Result<Option<String>, EvidenceError> {
        Ok(self.store.get(path).cloned())
    }

    fn list_files(&self, directory: &str) -> Result<Vec<String>, EvidenceError> {
        Ok(self.children(directory, false))
    }

    fn list_directories(&self, directory: &str) -> Result<Vec<String>, EvidenceError> {
        Ok(self.children(directory, true))
    }

    fn write(&mut self, path: &str, bytes: &[u8]) -> Result<(), EvidenceError> {
        let text = String::from_utf8(bytes.to_vec()).map_err(|error| EvidenceError::StoreIo {
            operation: "write",
            path: path.to_owned(),
            detail: format!("content is not valid UTF-8: {error}"),
        })?;
        self.store.insert(path.to_owned(), text);
        Ok(())
    }

    fn publish(&mut self, path: &str, bytes: &[u8]) -> Result<bool, EvidenceError> {
        let incoming =
            String::from_utf8(bytes.to_vec()).map_err(|error| EvidenceError::StoreIo {
                operation: "write",
                path: path.to_owned(),
                detail: format!("content is not valid UTF-8: {error}"),
            })?;
        match self.store.get(path) {
            Some(existing) if *existing == incoming => Ok(false),
            Some(_) => Err(EvidenceError::RecordIntegrity {
                what: "conflicting or corrupt immutable record",
                path: path.to_owned(),
                note: "; existing bytes were not overwritten",
            }),
            None => {
                self.store.insert(path.to_owned(), incoming);
                Ok(true)
            }
        }
    }

    fn remove(&mut self, path: &str) -> Result<(), EvidenceError> {
        self.store.remove(path);
        Ok(())
    }

    fn lock_store(&mut self) -> Result<StoreLock, EvidenceError> {
        // `&mut self` already makes this holder the only writer.
        Ok(StoreLock::none())
    }

    fn source_files(&self) -> Result<Vec<String>, EvidenceError> {
        let files = self.sources.keys().filter(|path| {
            is_source(path) && !folders_of(path).any(|name| EXCLUDED_DIRECTORIES.contains(&name))
        });
        Ok(files.cloned().collect())
    }

    fn has_file(&self, path: &str) -> bool {
        self.sources.contains_key(path)
    }

    fn package_folders(&self) -> Result<Vec<String>, EvidenceError> {
        let folders = self.sources.keys().filter_map(|path| {
            let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
            (is_manifest(name) && !folders_of(path).any(is_generated)).then(|| folder.to_owned())
        });
        let folders: std::collections::BTreeSet<String> = folders.collect();
        Ok(folders.into_iter().collect())
    }

    fn source_text(&self, path: &str) -> Result<String, EvidenceError> {
        self.sources
            .get(path)
            .cloned()
            .ok_or_else(|| EvidenceError::StoreIo {
                operation: "read",
                path: path.to_owned(),
                detail: "the caller's snapshot does not hold this path".to_owned(),
            })
    }
}

/// The repository root as given and with its links resolved.
pub(crate) fn roots(repo: &Path) -> Vec<PathBuf> {
    let roots = [std::path::absolute(repo), repo.canonicalize()];
    roots.into_iter().flatten().collect()
}

/// The part of `absolute` below one of `roots`, or `None` when it is below none.
pub(crate) fn path_below<'a>(
    mut roots: impl Iterator<Item = &'a PathBuf>,
    absolute: &str,
) -> Option<String> {
    let inside = roots.find_map(|root| {
        let inside = Path::new(absolute).strip_prefix(root).ok()?;
        Some(inside.to_string_lossy().replace('\\', "/"))
    });
    inside.filter(|inside| !inside.is_empty())
}

/// Whether a path that a tool wrote starts at a file system root or a drive.
pub(crate) fn is_absolute(path: &str) -> bool {
    let mut characters = path.chars();
    let drive = characters.next().is_some_and(|c| c.is_ascii_alphabetic());
    path.starts_with('/') || (drive && characters.next() == Some(':'))
}

/// `path` without `.` and `..`, or `None` when it leaves the repository.
pub(crate) fn normal(path: &str) -> Option<String> {
    let mut segments: Vec<&str> = Vec::new();
    for segment in path.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                segments.pop()?;
            }
            _ => segments.push(segment),
        }
    }
    Some(segments.join("/"))
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]
mod tests {
    use super::{DiskEvidence, EvidenceSource, MemoryEvidence};

    #[test]
    fn an_absent_store_path_reads_as_none_not_as_an_error() {
        let source = MemoryEvidence::new();
        assert_eq!(source.read("bindings.json").unwrap(), None);
        assert_eq!(source.list_files("runs/SUITE-1").unwrap().len(), 0);
        assert_eq!(source.list_directories("runs").unwrap().len(), 0);
    }

    #[test]
    fn listing_separates_files_from_sub_directories() {
        let source = MemoryEvidence::new()
            .with_file("runs/SUITE-1/first.json", "{}")
            .with_file("runs/SUITE-2/second.json", "{}")
            .with_file("bindings.json", "{}")
            .with_file("runs/SUITE-1/notes.txt", "");
        assert_eq!(
            source.list_directories("runs").unwrap(),
            ["SUITE-1", "SUITE-2"]
        );
        assert_eq!(source.list_files("runs/SUITE-1").unwrap(), ["first.json"]);
        assert_eq!(source.list_files("").unwrap(), ["bindings.json"]);
    }

    #[test]
    fn publishing_identical_bytes_twice_creates_once_and_differing_bytes_refuse() {
        let mut source = MemoryEvidence::new();
        assert!(source.publish("experiments/a.json", b"{}").unwrap());
        assert!(!source.publish("experiments/a.json", b"{}").unwrap());
        assert!(source.publish("experiments/a.json", b"{ }").is_err());
    }

    #[test]
    fn the_disk_store_is_rooted_under_spec_evidence() {
        let source = DiskEvidence::new("/repo");
        assert_eq!(source.root(), std::path::Path::new("/repo/spec/evidence"));
        assert_eq!(source.repo(), std::path::Path::new("/repo"));
    }

    #[test]
    fn tc_plat_1794_invalid_utf8_store_and_source_content_is_refused_without_replacement() {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path().join("spec/evidence");
        std::fs::create_dir_all(root.join("runs/SUITE-A")).unwrap();
        std::fs::write(root.join("runs/SUITE-A/bad.json"), [b'{', 0xff, b'}']).unwrap();
        std::fs::write(temporary.path().join("source.rs"), [b'f', 0xff, b'n']).unwrap();
        let mut disk = DiskEvidence::at_path(&root);

        let read = disk.read("runs/SUITE-A/bad.json").unwrap_err().to_string();
        assert!(
            read.contains("not valid UTF-8"),
            "unexpected read error: {read}"
        );
        assert!(disk.source_text("source.rs").is_err());

        let write = disk.write("runs/SUITE-A/new.json", b"{\xff}").unwrap_err();
        assert!(write.to_string().contains("not valid UTF-8"));
        assert!(!root.join("runs/SUITE-A/new.json").exists());

        let mut memory = MemoryEvidence::new();
        assert!(memory.write("runs/SUITE-A/new.json", b"{\xff}").is_err());
        assert_eq!(memory.read("runs/SUITE-A/new.json").unwrap(), None);
    }
}
