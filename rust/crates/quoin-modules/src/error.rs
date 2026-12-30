// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The single error boundary for `quoin-modules` (quoin#381, FR-096).
//!
//! One `thiserror` enum, one stable code per condition a caller must be able to
//! distinguish. Codes are wire-visible at the subprocess boundary and are never
//! renamed or reused.

use std::path::PathBuf;

use crate::ids::ModuleName;

/// Stable, machine-readable discriminants for [`ModulesError`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum ModulesErrorCode {
    /// A source descriptor was structurally invalid.
    InvalidSource,
    /// A source type is valid but its resolution is not implemented.
    UnsupportedSource,
    /// A CLI source argument could not be parsed.
    UnparsableSourceArg,
    /// A marketplace manifest was structurally invalid.
    InvalidManifest,
    /// A module name was empty or contained a path separator.
    InvalidModuleName,
    /// A `path:` source did not exist.
    PathSourceNotFound,
    /// No `manifest.yaml` was found under a resolved module root.
    ManifestNotFound,
    /// A `manifest.yaml` declared no usable `name`.
    ManifestHasNoName,
    /// A `manifest.yaml` was unreadable or unparsable.
    ManifestUnreadable,
    /// The install registry file could not be read or parsed.
    RegistryUnreadable,
    /// The install registry file could not be written.
    RegistryUnwritable,
    /// A git remote could not be reached, or the protocol failed.
    GitTransport,
    /// A git revision (tag, branch or sha) could not be resolved.
    GitRevisionNotFound,
    /// A git object store operation failed.
    GitObjectStore,
    /// A git fetch exceeded its wall-clock budget.
    GitTimeout,
    /// The wall-clock guard for a git fetch could not be started.
    FetchDeadlineUnavailable,
    /// A resolved tree exceeded a declared resource bound.
    ResourceBoundExceeded,
    /// A tree entry named a path that escapes its destination.
    UnsafeTreePath,
    /// Materializing a module into its target directory failed.
    MaterializeFailed,
    /// A named module is not installed.
    ModuleNotInstalled,
    /// An installed module violated the semantic contract.
    SemanticContractViolation,
    /// The semantic contract itself could not be reached, so nothing could be
    /// judged against it.
    SemanticContractUnavailable,
    /// A read-only inspection found an installed module's manifest, semantic
    /// block or import lock invalid. Nothing was rejected or rolled back.
    InstalledModuleInvalid,
    /// A pack's source directory is inside a git work tree.
    PackInsideWorkTree,
    /// A pack arrived from a hosted source or in the default module set.
    PackSourceRefused,
    /// The clause sets or crosswalk sets of a module being installed did not load, or it lacks a
    /// file that its manifest names.
    PackLoadFailed,
    /// An npm registry or tarball request exceeded its deadline.
    NpmTimeout,
    /// An npm registry or tarball request failed.
    NpmTransport,
    /// Registry metadata did not contain the requested release or tarball.
    NpmMetadata,
    /// An npm package tarball was malformed or contained unsupported entries.
    NpmArchive,
    /// An npm request would leave the registry that serves the package.
    NpmRegistryUnsupported,
    /// An installed default module is older than the release the CLI pins.
    /// A warning, never a failure.
    ModuleLagsPin,
    /// Another process kept the module store locked for longer than the limit.
    StoreBusy,
    /// An install that did not end left its staging folder. A warning, never a
    /// failure.
    InstallLeftover,
    /// The file that guards the module store could not be opened or locked.
    StoreLockUnavailable,
    /// The files of an installed module are gone, or a default module is not
    /// installed. Carried on a diagnostic, never raised.
    ModuleMissing,
    /// A removal or an update would take a referenced file away.
    ModuleReferenced,
    /// The file of a reference between installed modules is missing. Carried on
    /// a diagnostic, never raised.
    ModuleReferenceMissing,
    /// One install names one module twice.
    RepeatedModule,
    /// A `manifest.yaml` states a `manifest_version` that this build does not know.
    ManifestVersionUnsupported,
}

impl ModulesErrorCode {
    /// The stable wire string for this code.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InvalidSource => "QM001_INVALID_SOURCE",
            Self::UnsupportedSource => "QM002_UNSUPPORTED_SOURCE",
            Self::UnparsableSourceArg => "QM003_UNPARSABLE_SOURCE_ARG",
            Self::InvalidManifest => "QM004_INVALID_MANIFEST",
            Self::InvalidModuleName => "QM005_INVALID_MODULE_NAME",
            Self::PathSourceNotFound => "QM006_PATH_SOURCE_NOT_FOUND",
            Self::ManifestNotFound => "QM007_MANIFEST_NOT_FOUND",
            Self::ManifestHasNoName => "QM008_MANIFEST_HAS_NO_NAME",
            Self::ManifestUnreadable => "QM009_MANIFEST_UNREADABLE",
            Self::RegistryUnreadable => "QM010_REGISTRY_UNREADABLE",
            Self::RegistryUnwritable => "QM011_REGISTRY_UNWRITABLE",
            Self::GitTransport => "QM012_GIT_TRANSPORT",
            Self::GitRevisionNotFound => "QM013_GIT_REVISION_NOT_FOUND",
            Self::GitObjectStore => "QM014_GIT_OBJECT_STORE",
            Self::GitTimeout => "QM015_GIT_TIMEOUT",
            Self::ResourceBoundExceeded => "QM016_RESOURCE_BOUND_EXCEEDED",
            Self::UnsafeTreePath => "QM017_UNSAFE_TREE_PATH",
            Self::MaterializeFailed => "QM018_MATERIALIZE_FAILED",
            Self::ModuleNotInstalled => "QM019_MODULE_NOT_INSTALLED",
            Self::SemanticContractViolation => "QM020_SEMANTIC_CONTRACT_VIOLATION",
            Self::FetchDeadlineUnavailable => "QM021_FETCH_DEADLINE_UNAVAILABLE",
            Self::SemanticContractUnavailable => "QM022_SEMANTIC_CONTRACT_UNAVAILABLE",
            Self::InstalledModuleInvalid => "QM023_INSTALLED_MODULE_INVALID",
            Self::PackInsideWorkTree => "QM024_PACK_INSIDE_WORK_TREE",
            Self::PackSourceRefused => "QM025_PACK_SOURCE_REFUSED",
            Self::PackLoadFailed => "QM026_PACK_LOAD_FAILED",
            Self::NpmTimeout => "QM027_NPM_TIMEOUT",
            Self::NpmTransport => "QM028_NPM_TRANSPORT",
            Self::NpmMetadata => "QM029_NPM_METADATA",
            Self::NpmArchive => "QM030_NPM_ARCHIVE",
            Self::NpmRegistryUnsupported => "QM031_NPM_REGISTRY_UNSUPPORTED",
            Self::ModuleLagsPin => "QM032_MODULE_LAGS_PIN",
            Self::StoreBusy => "QM033_MODULE_STORE_BUSY",
            Self::InstallLeftover => "QM034_INSTALL_LEFTOVER",
            Self::StoreLockUnavailable => "QM035_MODULE_STORE_LOCK_UNAVAILABLE",
            Self::ModuleMissing => "QM036_MODULE_MISSING",
            Self::ModuleReferenced => "QM037_MODULE_REFERENCED",
            Self::ModuleReferenceMissing => "QM038_MODULE_REFERENCE_MISSING",
            Self::RepeatedModule => "QM039_MODULE_REPEATED",
            Self::ManifestVersionUnsupported => "QM040_MANIFEST_VERSION_UNSUPPORTED",
        }
    }

    /// Every code, for catalogue round-trip tests.
    #[must_use]
    pub const fn all() -> &'static [Self] {
        &[
            Self::InvalidSource,
            Self::UnsupportedSource,
            Self::UnparsableSourceArg,
            Self::InvalidManifest,
            Self::InvalidModuleName,
            Self::PathSourceNotFound,
            Self::ManifestNotFound,
            Self::ManifestHasNoName,
            Self::ManifestUnreadable,
            Self::RegistryUnreadable,
            Self::RegistryUnwritable,
            Self::GitTransport,
            Self::GitRevisionNotFound,
            Self::GitObjectStore,
            Self::GitTimeout,
            Self::ResourceBoundExceeded,
            Self::UnsafeTreePath,
            Self::MaterializeFailed,
            Self::ModuleNotInstalled,
            Self::SemanticContractViolation,
            Self::FetchDeadlineUnavailable,
            Self::SemanticContractUnavailable,
            Self::InstalledModuleInvalid,
            Self::PackInsideWorkTree,
            Self::PackSourceRefused,
            Self::PackLoadFailed,
            Self::NpmTimeout,
            Self::NpmTransport,
            Self::NpmMetadata,
            Self::NpmArchive,
            Self::NpmRegistryUnsupported,
            Self::ModuleLagsPin,
            Self::StoreBusy,
            Self::InstallLeftover,
            Self::StoreLockUnavailable,
            Self::ModuleMissing,
            Self::ModuleReferenced,
            Self::ModuleReferenceMissing,
            Self::RepeatedModule,
            Self::ManifestVersionUnsupported,
        ]
    }

    /// Parse a wire code back to its variant.
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        Self::all().iter().copied().find(|c| c.as_str() == code)
    }
}

impl std::fmt::Display for ModulesErrorCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Which structural rule a source descriptor broke.
///
/// A separate enum rather than a message so a caller can branch on the rule
/// without parsing prose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceFieldRule {
    /// The field must be a non-empty string.
    NonEmpty,
    /// The field must not begin with `-`, which a git invocation would read as
    /// an option rather than a value.
    NotOptionLike,
}

impl std::fmt::Display for SourceFieldRule {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NonEmpty => f.write_str("must be a non-empty string"),
            Self::NotOptionLike => f.write_str("must not begin with \"-\""),
        }
    }
}

/// The error boundary for this crate.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum ModulesError {
    /// A source descriptor field broke a structural rule.
    #[error("{code}: source field {field:?} {rule}", code = ModulesErrorCode::InvalidSource)]
    InvalidSourceField {
        /// The offending field.
        field: &'static str,
        /// The rule it broke.
        rule: SourceFieldRule,
    },

    /// A source descriptor named an unknown type.
    #[error("{code}: unknown source type {found:?}", code = ModulesErrorCode::InvalidSource)]
    UnknownSourceType {
        /// The type string that was supplied.
        found: String,
    },

    /// A source type is valid but not resolvable yet.
    #[error("{code}: source type {source_type:?} is not yet supported", code = ModulesErrorCode::UnsupportedSource)]
    UnsupportedSource {
        /// The source type.
        source_type: &'static str,
    },

    /// A CLI `--source` argument could not be parsed.
    #[error("{code}: cannot parse install source {arg:?}: {detail}", code = ModulesErrorCode::UnparsableSourceArg)]
    UnparsableSourceArg {
        /// The raw argument.
        arg: String,
        /// Why.
        detail: &'static str,
    },

    /// A marketplace manifest was structurally invalid.
    #[error("{code}: {detail}", code = ModulesErrorCode::InvalidManifest)]
    InvalidManifest {
        /// What was wrong.
        detail: String,
    },

    /// A module name was not usable as a directory name.
    #[error("{code}: module name {name:?} is empty or contains a path separator", code = ModulesErrorCode::InvalidModuleName)]
    InvalidModuleName {
        /// The rejected name.
        name: String,
    },

    /// A `path:` source did not exist.
    #[error("{code}: path source not found: {path}", code = ModulesErrorCode::PathSourceNotFound, path = path.display())]
    PathSourceNotFound {
        /// The path that was looked for.
        path: PathBuf,
    },

    /// No `manifest.yaml` was found under a module root.
    #[error("{code}: no manifest.yaml found under {root}", code = ModulesErrorCode::ManifestNotFound, root = root.display())]
    ManifestNotFound {
        /// The root that was searched.
        root: PathBuf,
    },

    /// A `manifest.yaml` declared no usable `name`.
    #[error("{code}: manifest {path} has no name", code = ModulesErrorCode::ManifestHasNoName, path = path.display())]
    ManifestHasNoName {
        /// The manifest.
        path: PathBuf,
    },

    /// A `manifest.yaml` was unreadable or unparsable.
    #[error("{code}: cannot read manifest {path}: {detail}", code = ModulesErrorCode::ManifestUnreadable, path = path.display())]
    ManifestUnreadable {
        /// The manifest.
        path: PathBuf,
        /// Why.
        detail: String,
    },

    /// The install registry could not be read.
    #[error("{code}: cannot read module registry {path}: {detail}", code = ModulesErrorCode::RegistryUnreadable, path = path.display())]
    RegistryUnreadable {
        /// The registry file.
        path: PathBuf,
        /// Why.
        detail: String,
    },

    /// The install registry could not be written.
    #[error("{code}: cannot write module registry {path}: {source}", code = ModulesErrorCode::RegistryUnwritable, path = path.display())]
    RegistryUnwritable {
        /// The registry file.
        path: PathBuf,
        /// The underlying I/O failure.
        source: std::io::Error,
    },

    /// A git remote could not be reached, or the protocol failed.
    #[error("{code}: git transport failed for {url}: {detail}", code = ModulesErrorCode::GitTransport)]
    GitTransport {
        /// The remote url.
        url: String,
        /// Why.
        detail: String,
    },

    /// A git revision could not be resolved in the fetched repository.
    #[error("{code}: revision {revision:?} not found in {url}", code = ModulesErrorCode::GitRevisionNotFound)]
    GitRevisionNotFound {
        /// The remote url.
        url: String,
        /// The tag, branch or sha that was requested.
        revision: String,
    },

    /// A git object store operation failed.
    #[error("{code}: git object store failure in {path}: {detail}", code = ModulesErrorCode::GitObjectStore, path = path.display())]
    GitObjectStore {
        /// The repository directory.
        path: PathBuf,
        /// Why.
        detail: String,
    },

    /// A git fetch exceeded its wall-clock budget.
    #[error("{code}: git fetch of {url} exceeded its {budget_secs}s budget: {detail}", code = ModulesErrorCode::GitTimeout)]
    GitTimeout {
        /// The remote url.
        url: String,
        /// The budget that was exceeded, in seconds.
        budget_secs: u64,
        /// The transport failure the interrupt produced. Carried rather than
        /// discarded: the budget says why the fetch stopped, this says what the
        /// transport reported when it did.
        detail: String,
    },

    /// The wall-clock guard for a git fetch could not be started.
    ///
    /// Reported rather than ignored: with no watchdog the blocking fetch has no
    /// wall-clock bound, so continuing would silently drop the only bound this
    /// module promises.
    #[error("{code}: cannot start the {budget_secs}s fetch deadline watchdog: {source}", code = ModulesErrorCode::FetchDeadlineUnavailable)]
    FetchDeadlineUnavailable {
        /// The budget the watchdog would have enforced, in seconds.
        budget_secs: u64,
        /// Why the thread could not be spawned.
        source: std::io::Error,
    },

    /// A resolved tree exceeded a declared resource bound.
    #[error("{code}: {what} exceeded its bound ({observed} > {limit})", code = ModulesErrorCode::ResourceBoundExceeded)]
    ResourceBoundExceeded {
        /// Which bound.
        what: &'static str,
        /// What was observed.
        observed: u64,
        /// The ceiling.
        limit: u64,
    },

    /// A tree entry named a path that escapes its destination.
    #[error("{code}: refusing tree entry {entry:?}: it escapes the destination directory", code = ModulesErrorCode::UnsafeTreePath)]
    UnsafeTreePath {
        /// The offending entry path.
        entry: String,
    },

    /// Materializing a module into its target directory failed.
    #[error("{code}: cannot materialize module into {target}: {source}", code = ModulesErrorCode::MaterializeFailed, target = target.display())]
    MaterializeFailed {
        /// The target directory.
        target: PathBuf,
        /// The underlying I/O failure.
        source: std::io::Error,
    },

    /// Another process kept the module store locked for longer than the limit.
    #[error("{code}: another process is changing the installed modules and did not finish within {seconds} seconds ({path} is locked); nothing was changed; run the command again when it ends", code = ModulesErrorCode::StoreBusy, seconds = waited.as_secs(), path = path.display())]
    StoreBusy {
        /// The locked file.
        path: PathBuf,
        /// How long this process waited.
        waited: std::time::Duration,
    },

    /// The file that guards the module store could not be opened or locked.
    #[error("{code}: cannot lock {path}, so nothing was changed: {source}", code = ModulesErrorCode::StoreLockUnavailable, path = path.display())]
    StoreLockUnavailable {
        /// The file to lock.
        path: PathBuf,
        /// The underlying I/O failure.
        source: std::io::Error,
    },

    /// A named module is not installed.
    #[error("{code}: module {name} is not installed", code = ModulesErrorCode::ModuleNotInstalled)]
    ModuleNotInstalled {
        /// The module that was asked for.
        name: ModuleName,
    },

    /// The semantic contract could not be reached, so nothing could be judged.
    ///
    /// Distinct from [`ModulesError::SemanticContractViolation`] on purpose: a
    /// module that was never judged is not a module that passed, and a caller
    /// that conflated the two would report a home clean because the vendored
    /// schema tree was missing.
    #[error("{code}: the semantic contract is unavailable: {detail}", code = ModulesErrorCode::SemanticContractUnavailable)]
    SemanticContractUnavailable {
        /// Why it could not be reached.
        detail: String,
    },

    /// An installed module violated the semantic contract.
    #[error("{code}: module {name} rejected: semantic contract violations ({rollback})\n{report}", code = ModulesErrorCode::SemanticContractViolation)]
    SemanticContractViolation {
        /// The offending module.
        name: ModuleName,
        /// The gate's rendered diagnostics.
        report: String,
        /// Whether a version of the module is still installed.
        rollback: RollbackOutcome,
    },

    /// A pack was refused because its source directory is inside a git work
    /// tree.
    #[error(
        "{code}: refusing to install pack {name}: its source directory {path} is inside the git work tree {work_tree}; \
         a pack is installed from a directory outside any git work tree; restricted sets: {sets}",
        code = ModulesErrorCode::PackInsideWorkTree,
        path = path.display(),
        work_tree = work_tree.display()
    )]
    PackInsideWorkTree {
        /// The module.
        name: ModuleName,
        /// The canonical source directory.
        path: PathBuf,
        /// The enclosing work-tree root.
        work_tree: PathBuf,
        /// The restricted sets as `authority/id@version`, comma separated.
        sets: String,
    },

    /// A pack was refused because of where it came from.
    #[error(
        "{code}: refusing to install pack {name} from {origin}; a pack is installed only from a local \
         path:<dir> outside any git work tree; restricted sets: {sets}",
        code = ModulesErrorCode::PackSourceRefused
    )]
    PackSourceRefused {
        /// The module.
        name: ModuleName,
        /// The source kind, or `the default module set`.
        origin: &'static str,
        /// The restricted sets as `authority/id@version`, comma separated.
        sets: String,
    },

    /// The clause sets or crosswalk sets of a module being installed did not load, or it lacks a
    /// file that its manifest names.
    #[error("{code}: cannot install {path}: the module did not load: {detail} ({rollback})", code = ModulesErrorCode::PackLoadFailed, path = path.display())]
    PackLoadFailed {
        /// The module directory.
        path: PathBuf,
        /// The load error.
        detail: String,
        /// Whether a version of the module is still installed.
        rollback: RollbackOutcome,
    },

    /// A module states a `manifest_version` that this build does not know.
    #[error(
        "{code}: cannot install module `{name}`: manifest_version {found} is not supported; this quoin reads {supported} ({rollback})",
        code = ModulesErrorCode::ManifestVersionUnsupported,
        supported = quoin_catalog::MANIFEST_VERSION
    )]
    ManifestVersionUnsupported {
        /// The module.
        name: ModuleName,
        /// What the manifest states.
        found: String,
        /// Whether a version of the module is still installed.
        rollback: RollbackOutcome,
    },

    /// A removal or an update would take a file away that an installed module
    /// refers to.
    #[error("{code}: {detail}", code = ModulesErrorCode::ModuleReferenced)]
    ModuleReferenced {
        /// The referring modules, their references, and what stays as it was.
        detail: String,
    },

    /// Two sources of one install hold a module of the same name.
    #[error(
        "{code}: the command names the module `{name}` twice; give one source for each module",
        code = ModulesErrorCode::RepeatedModule
    )]
    RepeatedModule {
        /// The module.
        name: ModuleName,
    },

    /// An npm registry or tarball request exceeded its fixed deadline.
    #[error("{code}: npm request exceeded its 300-second deadline", code = ModulesErrorCode::NpmTimeout)]
    NpmTimeout,

    /// An npm registry or tarball request could not complete.
    #[error("{code}: npm request failed: {detail}", code = ModulesErrorCode::NpmTransport)]
    NpmTransport {
        /// Why the request failed.
        detail: String,
    },

    /// npm metadata could not identify the requested package release.
    #[error("{code}: npm package metadata is invalid: {detail}", code = ModulesErrorCode::NpmMetadata)]
    NpmMetadata {
        /// What was missing or invalid.
        detail: String,
    },

    /// An npm tarball was malformed or contained an unsupported member.
    #[error("{code}: npm package archive is invalid: {detail}", code = ModulesErrorCode::NpmArchive)]
    NpmArchive {
        /// What was invalid.
        detail: String,
    },

    /// An npm request would leave the registry that serves the package.
    #[error("{code}: npm module installs use the public https://registry.npmjs.org registry, or the https registry that your .npmrc sets for the package's scope", code = ModulesErrorCode::NpmRegistryUnsupported)]
    NpmRegistryUnsupported,
}

/// What a refused module left in the modules directory.
///
/// A module is judged before it replaces anything, so a refusal never has a
/// previous version to restore. Carried as typed data rather than appended to
/// the message, so a caller can tell "your module is unchanged" from "you have
/// no such module" without reading prose.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RollbackOutcome {
    /// A version of the module is installed, and it was not touched.
    ///
    /// Either an install of another version was refused, or re-reading the
    /// installed module itself found the violation (FR-070, NFR-017).
    NotAttempted,
    /// No version of the module is installed, and none was added.
    NothingInstalled,
}

impl std::fmt::Display for RollbackOutcome {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotAttempted => f.write_str("the installed copy was left untouched"),
            Self::NothingInstalled => f.write_str("nothing was installed"),
        }
    }
}

impl ModulesError {
    /// The stable code for this error.
    #[must_use]
    pub const fn code(&self) -> ModulesErrorCode {
        match self {
            Self::InvalidSourceField { .. } | Self::UnknownSourceType { .. } => {
                ModulesErrorCode::InvalidSource
            }
            Self::UnsupportedSource { .. } => ModulesErrorCode::UnsupportedSource,
            Self::UnparsableSourceArg { .. } => ModulesErrorCode::UnparsableSourceArg,
            Self::InvalidManifest { .. } => ModulesErrorCode::InvalidManifest,
            Self::InvalidModuleName { .. } => ModulesErrorCode::InvalidModuleName,
            Self::PathSourceNotFound { .. } => ModulesErrorCode::PathSourceNotFound,
            Self::ManifestNotFound { .. } => ModulesErrorCode::ManifestNotFound,
            Self::ManifestHasNoName { .. } => ModulesErrorCode::ManifestHasNoName,
            Self::ManifestUnreadable { .. } => ModulesErrorCode::ManifestUnreadable,
            Self::RegistryUnreadable { .. } => ModulesErrorCode::RegistryUnreadable,
            Self::RegistryUnwritable { .. } => ModulesErrorCode::RegistryUnwritable,
            Self::GitTransport { .. } => ModulesErrorCode::GitTransport,
            Self::GitRevisionNotFound { .. } => ModulesErrorCode::GitRevisionNotFound,
            Self::GitObjectStore { .. } => ModulesErrorCode::GitObjectStore,
            Self::GitTimeout { .. } => ModulesErrorCode::GitTimeout,
            Self::FetchDeadlineUnavailable { .. } => ModulesErrorCode::FetchDeadlineUnavailable,
            Self::ResourceBoundExceeded { .. } => ModulesErrorCode::ResourceBoundExceeded,
            Self::UnsafeTreePath { .. } => ModulesErrorCode::UnsafeTreePath,
            Self::MaterializeFailed { .. } => ModulesErrorCode::MaterializeFailed,
            Self::StoreBusy { .. } => ModulesErrorCode::StoreBusy,
            Self::StoreLockUnavailable { .. } => ModulesErrorCode::StoreLockUnavailable,
            Self::ModuleNotInstalled { .. } => ModulesErrorCode::ModuleNotInstalled,
            Self::SemanticContractViolation { .. } => ModulesErrorCode::SemanticContractViolation,
            Self::SemanticContractUnavailable { .. } => {
                ModulesErrorCode::SemanticContractUnavailable
            }
            Self::PackInsideWorkTree { .. } => ModulesErrorCode::PackInsideWorkTree,
            Self::PackSourceRefused { .. } => ModulesErrorCode::PackSourceRefused,
            Self::PackLoadFailed { .. } => ModulesErrorCode::PackLoadFailed,
            Self::NpmTimeout => ModulesErrorCode::NpmTimeout,
            Self::NpmTransport { .. } => ModulesErrorCode::NpmTransport,
            Self::NpmMetadata { .. } => ModulesErrorCode::NpmMetadata,
            Self::NpmArchive { .. } => ModulesErrorCode::NpmArchive,
            Self::NpmRegistryUnsupported => ModulesErrorCode::NpmRegistryUnsupported,
            Self::ModuleReferenced { .. } => ModulesErrorCode::ModuleReferenced,
            Self::RepeatedModule { .. } => ModulesErrorCode::RepeatedModule,
            Self::ManifestVersionUnsupported { .. } => ModulesErrorCode::ManifestVersionUnsupported,
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing,
        reason = "in a test, a panic IS the failure report; the production lints stand"
    )]
    use ix_trace_rs::trace;

    use super::*;

    #[trace("FR-096")]
    #[test]
    fn tc_381_202_the_error_code_catalogue_round_trips_and_is_unique() {
        let mut seen = std::collections::BTreeSet::new();
        for code in ModulesErrorCode::all() {
            assert!(
                seen.insert(code.as_str()),
                "duplicate wire string {}",
                code.as_str()
            );
            assert_eq!(ModulesErrorCode::from_code(code.as_str()), Some(*code));
        }
        assert_eq!(ModulesErrorCode::from_code("QM999_NOPE"), None);
        let doc = include_str!("../ERROR_CODES.md");
        for code in ModulesErrorCode::all() {
            assert!(
                doc.contains(code.as_str()),
                "{} is undocumented in ERROR_CODES.md",
                code.as_str()
            );
        }
    }
}
