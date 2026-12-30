// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Installing one module (quoin#381, FR-019).
//!
//! The load-bearing property is not the install but the **refusal**: a module
//! that is refused must leave the installed version and the registry as they
//! were. So a module is copied to a staging folder, and that copy is judged.
//! Only an accepted copy replaces the installed module, by a rename.

use std::path::{Path, PathBuf};

use ix_trace_rs::implements;

use crate::error::{ModulesError, RollbackOutcome};

mod lock;
mod named_files;
mod npm;
mod references;
mod support;

use crate::git::{GitResolver, Revision};
use crate::ids::ModuleName;
use crate::manifest::MarketplaceEntry;
use crate::module_name::{locate_manifest, read_manifest, read_module_name};
use crate::pack::{PackProbe, RestrictedSet, enclosing_work_tree};
use crate::paths::InstallPaths;
use crate::registry::{InstalledModule, ModuleRegistry};
use crate::semantic::SemanticGate;
use crate::source::Source;

/// Marker published only after a module root has been copied into its target.
pub(crate) const MATERIALIZED_MARKER: &str = ".quoin-materialize-complete";
pub use lock::is_install_leftover;
use lock::{LOCK_WAIT, StoreLock};
pub use references::{ModuleReference, referenced_modules};
#[cfg(test)]
use support::civil_from_days;
use support::{
    ResolvedSource, StagedModule, install_all, join_checked, remove_all, render_sets, rfc3339_now,
};

/// What an install did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallOutcome {
    /// The registry record that was written.
    pub module: InstalledModule,
    /// Whether a previous version of the same module was replaced.
    pub replaced_previous: bool,
}

/// Installs modules into one home.
///
/// Every collaborator is a constructor argument rather than a default: a
/// resolver so the network is a seam the tests can stand in for, a gate
/// because [`PermissiveGate`](crate::semantic::PermissiveGate) accepting
/// everything must be a choice a caller made, not one it inherited, and a pack
/// probe because [`NoPacks`](crate::pack::NoPacks) waving a licensed module
/// through must be a choice as well.
pub struct ModuleInstaller<'a> {
    paths: InstallPaths,
    resolver: &'a dyn GitResolver,
    npm_transport: &'a dyn npm::NpmTransport,
    npm_registries: npm::NpmRegistries,
    gate: &'a dyn SemanticGate,
    packs: &'a dyn PackProbe,
}

/// One module that an install was asked for.
struct Request<'a> {
    source: &'a Source,
    declared_name: Option<&'a ModuleName>,
    entry_subpath: Option<&'a str>,
}

/// A requested module whose source is resolved and may be copied from here.
struct Candidate<'a> {
    source: &'a Source,
    resolved: ResolvedSource,
    content_root: PathBuf,
    name: ModuleName,
    manifest: PathBuf,
}

/// The copies of one install.
///
/// They are dropped last first: the first one made the folders that have to be
/// empty before they can be removed.
struct Staged(Vec<StagedModule>);

impl Drop for Staged {
    fn drop(&mut self) {
        while self.0.pop().is_some() {}
    }
}

/// Which door an install came through.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Origin {
    /// An entry of the default module set.
    Default,
    /// A source the caller named.
    AdHoc,
}

impl<'a> ModuleInstaller<'a> {
    /// Build an installer.
    #[must_use]
    pub fn new(
        paths: InstallPaths,
        resolver: &'a dyn GitResolver,
        gate: &'a dyn SemanticGate,
        packs: &'a dyn PackProbe,
    ) -> Self {
        Self::with_npm_transport(paths, resolver, &npm::HTTP_NPM_TRANSPORT, gate, packs)
    }

    /// Use the registries that the user set for their own npm scopes. Without
    /// this call every npm package comes from public npm.
    #[must_use]
    pub fn with_npm_registries(mut self, registries: npm::NpmRegistries) -> Self {
        self.npm_registries = registries;
        self
    }

    fn with_npm_transport(
        paths: InstallPaths,
        resolver: &'a dyn GitResolver,
        npm_transport: &'a dyn npm::NpmTransport,
        gate: &'a dyn SemanticGate,
        packs: &'a dyn PackProbe,
    ) -> Self {
        Self {
            paths,
            resolver,
            npm_transport,
            npm_registries: npm::NpmRegistries::default(),
            gate,
            packs,
        }
    }

    /// The paths this installer writes to.
    #[must_use]
    pub fn paths(&self) -> &InstallPaths {
        &self.paths
    }

    /// Every installed module, in registry order.
    ///
    /// # Errors
    /// [`ModulesError::RegistryUnreadable`].
    pub fn list(&self) -> Result<Vec<InstalledModule>, ModulesError> {
        Ok(ModuleRegistry::read(&self.paths.registry_path)?.plugins)
    }

    /// The staging folders that installs left behind when their process ended.
    ///
    /// No reader of installed modules opens them, and nothing removes them: one
    /// can hold the previous version of a module.
    ///
    /// # Errors
    /// [`ModulesError::MaterializeFailed`] when the folder is unreadable.
    pub fn leftovers(&self) -> Result<Vec<PathBuf>, ModulesError> {
        lock::leftovers(&self.paths)
    }

    /// The references of installed modules into other modules whose file is
    /// missing.
    ///
    /// # Errors
    /// [`ModulesError::RegistryUnreadable`].
    #[implements("FR-019-AC-15")]
    pub fn missing_references(&self) -> Result<Vec<ModuleReference>, ModulesError> {
        Ok(self
            .list()?
            .iter()
            .flat_map(|module| references::of_module(module, &self.paths.target_root))
            .filter(|reference| !reference.file.is_file())
            .collect())
    }

    /// Remove installed modules and their materialized directories.
    ///
    /// # Errors
    /// [`ModulesError::ModuleNotInstalled`] when nothing by one of the names is
    /// installed, [`ModulesError::ModuleReferenced`] when a module that stays
    /// refers to a file of one of them, [`ModulesError::StoreBusy`] when
    /// another process changes the modules, plus registry read/write failures.
    /// Nothing is removed on the first two, nor when a folder cannot be moved
    /// out or the registry cannot be written.
    #[implements("FR-019-AC-12")]
    pub fn remove(&self, names: &[ModuleName]) -> Result<(), ModulesError> {
        let _lock = StoreLock::acquire(&self.paths.lock_path, LOCK_WAIT)?;
        let mut registry = ModuleRegistry::read(&self.paths.registry_path)?;
        if let Some(name) = names.iter().find(|name| registry.find(name).is_none()) {
            return Err(ModulesError::ModuleNotInstalled { name: name.clone() });
        }
        let targets: Vec<PathBuf> = names
            .iter()
            .map(|name| name.dir_under(&self.paths.target_root))
            .collect();
        let referring: Vec<ModuleReference> = registry
            .plugins
            .iter()
            .filter(|module| !names.contains(&module.name))
            .flat_map(|module| references::of_module(module, &self.paths.target_root))
            .filter(|reference| {
                targets
                    .iter()
                    .any(|target| reference.file.starts_with(target))
            })
            .collect();
        if !referring.is_empty() {
            return Err(ModulesError::ModuleReferenced {
                detail: format!(
                    "nothing was removed, because installed modules refer to files of what was \
                     named: {}; remove the referring module in the same command, or first \
                     install a version of it without the reference",
                    references::render(&referring)
                ),
            });
        }
        remove_all(&self.paths.target_root, names, || {
            for name in names {
                registry.remove(name);
            }
            registry.write(&self.paths.registry_path)
        })
    }

    /// Install one entry, replacing any previous version of the same module.
    ///
    /// # Errors
    /// [`ModulesError::SemanticContractViolation`] when the gate rejects the
    /// module, [`ModulesError::StoreBusy`] when another process changes the
    /// modules, plus any resolution, materialization or registry failure. The
    /// installed version stays in place; when an I/O failure prevents that,
    /// [`ModulesError::MaterializeFailed`] states what is on disk.
    pub fn install(&self, entry: &MarketplaceEntry) -> Result<InstallOutcome, ModulesError> {
        let request = Request {
            source: &entry.source,
            declared_name: Some(&entry.name),
            entry_subpath: entry.path.as_deref(),
        };
        one(self.install_requests(&[request], Origin::Default)?)
    }

    /// Install these entries of the default set together: all of them, or none.
    ///
    /// Nothing is read or written for no entry.
    ///
    /// # Errors
    /// As [`ModuleInstaller::install_ad_hoc_all`].
    pub(crate) fn install_defaults(
        &self,
        entries: &[&MarketplaceEntry],
    ) -> Result<Vec<InstallOutcome>, ModulesError> {
        if entries.is_empty() {
            return Ok(Vec::new());
        }
        let requests: Vec<Request<'_>> = entries
            .iter()
            .map(|entry| Request {
                source: &entry.source,
                declared_name: Some(&entry.name),
                entry_subpath: entry.path.as_deref(),
            })
            .collect();
        self.install_requests(&requests, Origin::Default)
    }

    /// Install an ad-hoc source, deriving the module name from its manifest.
    ///
    /// # Errors
    /// As [`ModuleInstaller::install`].
    pub fn install_ad_hoc(&self, source: &Source) -> Result<InstallOutcome, ModulesError> {
        one(self.install_ad_hoc_all(std::slice::from_ref(source))?)
    }

    /// Install several ad-hoc sources together: all of them, or none.
    ///
    /// A reference between two of them is judged against their new versions.
    ///
    /// # Errors
    /// As [`ModuleInstaller::install`], and
    /// [`ModulesError::RepeatedModule`] when two sources hold one module name.
    pub fn install_ad_hoc_all(
        &self,
        sources: &[Source],
    ) -> Result<Vec<InstallOutcome>, ModulesError> {
        let requests: Vec<Request<'_>> = sources
            .iter()
            .map(|source| Request {
                source,
                declared_name: None,
                entry_subpath: None,
            })
            .collect();
        self.install_requests(&requests, Origin::AdHoc)
    }

    /// Resolve one request, before anything is written.
    fn candidate<'s>(
        &self,
        request: &Request<'s>,
        origin: Origin,
    ) -> Result<Candidate<'s>, ModulesError> {
        let source = request.source;
        source.validate()?;
        let resolved = self.resolve(source)?;
        let content_root = match request.entry_subpath {
            Some(sub) => join_checked(&resolved.dir, sub)?,
            None => resolved.dir.clone(),
        };
        let name = match request.declared_name {
            Some(name) => name.clone(),
            None => read_module_name(&content_root)?,
        };
        // Licensed text that may not be installed from here is not copied
        // either. Sets that do not load are reported for the copy.
        let manifest = locate_manifest(&content_root)?;
        // No other module stands beside the source, so sets that need one do not
        // load here either.
        let restricted = self.restricted_sets(&content_root, &manifest, &[]);
        refuse_unplaceable_pack(source, origin, &name, &content_root, restricted)?;
        Ok(Candidate {
            source,
            resolved,
            content_root,
            name,
            manifest,
        })
    }

    #[implements(
        "FR-019-AC-5",
        "FR-019-AC-9",
        "FR-019-AC-10",
        "FR-019-AC-11",
        "FR-019-AC-14",
        "FR-282-AC-4"
    )]
    fn install_requests(
        &self,
        requests: &[Request<'_>],
        origin: Origin,
    ) -> Result<Vec<InstallOutcome>, ModulesError> {
        let mut candidates: Vec<Candidate<'_>> = Vec::with_capacity(requests.len());
        for request in requests {
            let candidate = self.candidate(request, origin)?;
            if candidates.iter().any(|other| other.name == candidate.name) {
                return Err(ModulesError::RepeatedModule {
                    name: candidate.name,
                });
            }
            candidates.push(candidate);
        }

        let _lock = StoreLock::acquire(&self.paths.lock_path, LOCK_WAIT)?;
        let mut registry = ModuleRegistry::read(&self.paths.registry_path)?;
        let modules_dir = &self.paths.target_root;
        let mut staged = Staged(Vec::with_capacity(candidates.len()));
        for candidate in &candidates {
            let copy = StagedModule::copy(&candidate.content_root, &candidate.name, modules_dir)?;
            staged.0.push(copy);
        }
        for (candidate, copy) in candidates.iter().zip(&staged.0) {
            self.judge(candidate, copy, origin, &registry, &staged.0)?;
        }
        self.refuse_broken_references(&registry, &staged.0)?;

        let mut outcomes = Vec::with_capacity(candidates.len());
        for candidate in candidates {
            let target = candidate.name.dir_under(modules_dir);
            let replaced_previous = registry.find(&candidate.name).is_some();
            let record = InstalledModule {
                name: candidate.name,
                source: candidate.resolved.source,
                r#ref: candidate.resolved.requested_ref,
                resolved_path: candidate.content_root.to_string_lossy().into_owned(),
                target_path: target.to_string_lossy().into_owned(),
                installed_at: rfc3339_now(),
            };
            registry.upsert(record.clone());
            outcomes.push(InstallOutcome {
                module: record,
                replaced_previous,
            });
        }
        let targets = outcomes
            .iter()
            .map(|outcome| outcome.module.name.dir_under(modules_dir));
        install_all(
            std::mem::take(&mut staged.0)
                .into_iter()
                .zip(targets)
                .collect(),
            || registry.write(&self.paths.registry_path),
        )?;
        Ok(outcomes)
    }

    /// Refuse new versions that lack a file that an installed module refers to.
    #[implements("FR-019-AC-13")]
    fn refuse_broken_references(
        &self,
        registry: &ModuleRegistry,
        staged: &[StagedModule],
    ) -> Result<(), ModulesError> {
        let modules_dir = &self.paths.target_root;
        let broken: Vec<ModuleReference> = registry
            .plugins
            .iter()
            // A module of this install is judged with its new version.
            .filter(|module| staged.iter().all(|copy| copy.name() != &module.name))
            .flat_map(|module| references::of_module(module, modules_dir))
            .filter(|reference| {
                reference.file.is_file()
                    && staged
                        .iter()
                        .any(|copy| copy.keeps(&reference.file, modules_dir) == Some(false))
            })
            .collect();
        if broken.is_empty() {
            return Ok(());
        }
        Err(ModulesError::ModuleReferenced {
            detail: format!(
                "the new version does not have a file that installed modules refer to: {}; \
                 install a version of the referring module that does not need the file in the \
                 same command ({})",
                references::render(&broken),
                RollbackOutcome::NotAttempted
            ),
        })
    }

    /// Judge the copy of one module.
    fn judge(
        &self,
        candidate: &Candidate<'_>,
        staged: &StagedModule,
        origin: Origin,
        registry: &ModuleRegistry,
        together: &[StagedModule],
    ) -> Result<(), ModulesError> {
        let Candidate {
            source,
            content_root,
            name,
            manifest,
            ..
        } = candidate;
        let peers: Vec<_> = together
            .iter()
            .filter(|other| other.name() != name)
            .map(|other| other.as_peer(&self.paths.target_root))
            .collect();
        // A copy creates no module folder, so this is what was there before.
        let rollback = if name.dir_under(&self.paths.target_root).is_dir() {
            RollbackOutcome::NotAttempted
        } else {
            RollbackOutcome::NothingInstalled
        };
        refuse_unknown_version(&staged.root(), name, &rollback)?;
        let not_loaded = |detail: &str| ModulesError::PackLoadFailed {
            path: content_root.clone(),
            detail: staged.in_source_terms(detail),
            rollback: rollback.clone(),
        };
        let unloaded = match locate_manifest(&staged.root()) {
            Ok(copied) => {
                let modules_dir = &self.paths.target_root;
                let named = staged.named_files(&copied, modules_dir, registry, &peers);
                let mut beside = Vec::new();
                let problem = match named {
                    // The gate would only say that the file is absent, and its
                    // place in the source holds a link.
                    Ok(named) if named.through_link => {
                        return Err(not_loaded(&named.problems.join("\n")));
                    }
                    Ok(named) => {
                        beside = staged.copy_neighbours(&named, modules_dir, &peers)?;
                        (!named.problems.is_empty()).then(|| named.problems.join("\n"))
                    }
                    Err(error) => Some(error.to_string()),
                };
                let restricted = self.restricted_sets(content_root, &copied, &beside);
                let load_error =
                    refuse_unplaceable_pack(source, origin, name, content_root, restricted)?;
                problem.or(load_error)
            }
            Err(_) if staged.is_link(manifest) => {
                return Err(not_loaded(&format!(
                    "the manifest is not a regular file: {}",
                    manifest.display()
                )));
            }
            Err(error) => Some(error.to_string()),
        };

        // The semantic contract: a module whose `semantic` block or
        // `data_schema` references are outside the contract is rejected at
        // install, not loaded as an empty model. The gate writes into the root
        // it accepts, so it is handed the copy and never the source.
        let new_versions: Vec<_> = together
            .iter()
            .map(|copy| (copy.name().clone(), copy.root()))
            .collect();
        let verdict = self.gate.inspect_among(name, &staged.root(), &new_versions);
        if verdict.has_errors() {
            return Err(ModulesError::SemanticContractViolation {
                name: name.clone(),
                report: together
                    .iter()
                    .fold(verdict.render(), |text, copy| copy.in_source_terms(&text)),
                rollback: rollback.clone(),
            });
        }

        // A copy that lacks a file or did not load for the pack check is judged
        // by the gate first, which owns the reasons a module is unusable, and is
        // failed here when the gate let it through. It is never taken for a
        // non-pack.
        match unloaded {
            Some(load_error) => Err(not_loaded(&load_error)),
            None => Ok(()),
        }
    }

    /// What the probe answers for the module with this `manifest`, the one of the
    /// source or of its staged copy. `beside` has the copies of the modules that
    /// the copy names files of.
    fn restricted_sets(
        &self,
        content_root: &Path,
        manifest: &Path,
        beside: &[PathBuf],
    ) -> Result<Vec<RestrictedSet>, String> {
        let module_dir = manifest.parent().unwrap_or(content_root);
        self.packs.restricted_sets(module_dir, beside)
    }

    /// Resolve a source to a content directory.
    fn resolve(&self, source: &Source) -> Result<ResolvedSource, ModulesError> {
        match source {
            Source::Path { path } => {
                let dir = PathBuf::from(path);
                let dir = dir
                    .canonicalize()
                    .map_err(|_| ModulesError::PathSourceNotFound { path: dir.clone() })?;
                Ok(ResolvedSource {
                    dir,
                    requested_ref: None,
                    source: source.clone(),
                })
            }
            Source::Npm { .. } => npm::resolve_source(
                &self.paths.cache_root,
                source,
                &self.npm_registries,
                self.npm_transport,
            ),
            Source::Url { .. } => Err(ModulesError::UnsupportedSource { source_type: "url" }),
            Source::Github { .. } | Source::GitSubdir { .. } | Source::Git { .. } => {
                let url = source.git_url().ok_or(ModulesError::UnsupportedSource {
                    source_type: source.type_name(),
                })?;
                let revision = Revision::of(source.requested_ref());
                let resolved = self.resolver.resolve(&url, revision, source.subdir())?;
                Ok(ResolvedSource {
                    dir: resolved.dir,
                    requested_ref: resolved.requested_ref,
                    source: source.clone(),
                })
            }
        }
    }
}

/// Refuse a module whose manifest states a `manifest_version` that this build
/// does not know. A manifest that cannot be read is left to the checks that name
/// why.
#[implements("FR-009-AC-7")]
fn refuse_unknown_version(
    root: &std::path::Path,
    name: &ModuleName,
    rollback: &RollbackOutcome,
) -> Result<(), ModulesError> {
    let Some(manifest) = locate_manifest(root)
        .ok()
        .and_then(|path| read_manifest(&path).ok())
    else {
        return Ok(());
    };
    let Some(version) = manifest
        .get("manifest_version")
        .filter(|version| version.as_str() != Some(quoin_catalog::MANIFEST_VERSION))
    else {
        return Ok(());
    };
    let found = match version {
        serde_yaml_ng::Value::String(text) => text.clone(),
        serde_yaml_ng::Value::Number(number) => number.to_string(),
        _ => "that is not a string".to_owned(),
    };
    Err(ModulesError::ManifestVersionUnsupported {
        name: name.clone(),
        found,
        rollback: rollback.clone(),
    })
}

/// Refuse a pack that may not be installed from here (FR-137, FR-138).
///
/// A module whose clause sets or crosswalk sets do not load is never taken for a non-pack: the load
/// error is returned for the caller to fail with once the semantic gate has had its
/// say.
fn refuse_unplaceable_pack(
    source: &Source,
    origin: Origin,
    name: &ModuleName,
    content_root: &Path,
    restricted: Result<Vec<RestrictedSet>, String>,
) -> Result<Option<String>, ModulesError> {
    let restricted = match restricted {
        Ok(restricted) => restricted,
        Err(load_error) => return Ok(Some(load_error)),
    };
    if restricted.is_empty() {
        return Ok(None);
    }
    let sets = render_sets(&restricted);
    match (origin, source) {
        (Origin::Default, _) => Err(ModulesError::PackSourceRefused {
            name: name.clone(),
            origin: "the default module set",
            sets,
        }),
        (Origin::AdHoc, Source::Path { .. }) => match enclosing_work_tree(content_root) {
            Some(work_tree) => Err(ModulesError::PackInsideWorkTree {
                name: name.clone(),
                path: content_root.to_path_buf(),
                work_tree,
                sets,
            }),
            None => Ok(None),
        },
        (Origin::AdHoc, hosted) => Err(ModulesError::PackSourceRefused {
            name: name.clone(),
            origin: hosted.type_name(),
            sets,
        }),
    }
}

/// The outcome of a request for one module.
fn one(mut outcomes: Vec<InstallOutcome>) -> Result<InstallOutcome, ModulesError> {
    outcomes
        .pop()
        .ok_or_else(|| ModulesError::MaterializeFailed {
            target: PathBuf::new(),
            source: std::io::Error::other("the install of one module reported none"),
        })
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
    use std::collections::VecDeque;
    use std::fs;
    use std::io::Cursor;
    use std::sync::Mutex;

    use flate2::Compression;
    use flate2::write::GzEncoder;
    use ix_trace_rs::trace;

    use super::*;
    use crate::npm::{NpmRegistry, NpmResponse, NpmTransport};
    use crate::semantic::{Diagnostic, SemanticVerdict, Severity};

    struct FixtureNpmTransport(Mutex<VecDeque<Result<NpmResponse, ModulesError>>>);

    impl NpmTransport for FixtureNpmTransport {
        fn get(
            &self,
            _registry: &NpmRegistry,
            _url: &url::Url,
            _limit: u64,
        ) -> Result<NpmResponse, ModulesError> {
            self.0
                .lock()
                .expect("response lock")
                .pop_front()
                .ok_or_else(|| ModulesError::NpmTransport {
                    detail: "fixture exhausted".to_owned(),
                })?
        }
    }

    struct NoGit;

    impl GitResolver for NoGit {
        fn resolve(
            &self,
            _url: &str,
            _revision: Revision<'_>,
            _subdir: Option<&str>,
        ) -> Result<crate::git::ResolvedGitSource, ModulesError> {
            Err(ModulesError::UnsupportedSource {
                source_type: "git fixture",
            })
        }
    }

    struct RejectBadPackage;

    impl SemanticGate for RejectBadPackage {
        fn inspect(&self, _name: &ModuleName, root: &Path) -> SemanticVerdict {
            match fs::read_to_string(root.join("manifest.yaml")) {
                Ok(manifest) if manifest.contains("marker: bad") => SemanticVerdict {
                    diagnostics: vec![Diagnostic {
                        severity: Severity::Error,
                        rule: "TEST".to_owned(),
                        message: "fixture rejects bad package".to_owned(),
                    }],
                },
                _ => SemanticVerdict::default(),
            }
        }
    }

    fn package_archive(marker: &str) -> Vec<u8> {
        package_archive_for("demo", marker)
    }

    fn package_archive_for(module_name: &str, marker: &str) -> Vec<u8> {
        let content = format!("name: {module_name}\nmarker: {marker}\n");
        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        let mut archive = tar::Builder::new(&mut encoder);
        let mut header = tar::Header::new_gnu();
        header.set_size(u64::try_from(content.len()).expect("fixture size"));
        header.set_mode(0o644);
        header.set_cksum();
        archive
            .append_data(
                &mut header,
                "package/manifest.yaml",
                Cursor::new(content.into_bytes()),
            )
            .expect("append manifest");
        archive.finish().expect("finish tar");
        drop(archive);
        encoder.finish().expect("finish gzip")
    }

    fn npm_responses(version: &str, marker: &str) -> [NpmResponse; 2] {
        let tarball = format!("https://registry.npmjs.org/demo/-/demo-{version}.tgz");
        [
            NpmResponse {
                final_url: url::Url::parse(&format!("https://registry.npmjs.org/demo/{version}"))
                    .expect("metadata URL"),
                body: serde_json::to_vec(&serde_json::json!({
                    "version": version,
                    "dist": { "tarball": tarball }
                }))
                .expect("metadata JSON"),
            },
            NpmResponse {
                final_url: url::Url::parse(&tarball).expect("tarball URL"),
                body: package_archive(marker),
            },
        ]
    }

    struct RecordingNpmTransport {
        responses: Mutex<VecDeque<NpmResponse>>,
        requests: Mutex<Vec<url::Url>>,
    }

    impl NpmTransport for RecordingNpmTransport {
        fn get(
            &self,
            _registry: &NpmRegistry,
            url: &url::Url,
            _limit: u64,
        ) -> Result<NpmResponse, ModulesError> {
            self.requests
                .lock()
                .expect("request lock")
                .push(url.clone());
            self.responses
                .lock()
                .expect("response lock")
                .pop_front()
                .ok_or_else(|| ModulesError::NpmTransport {
                    detail: "fixture exhausted".to_owned(),
                })
        }
    }

    #[trace("FR-187-AC-1", "FR-187-AC-12", "FR-187-AC-13", "FR-019-AC-5")]
    #[test]
    fn tc_1755_001_npm_source_unsets_version_and_rejected_update_keeps_prior_install() {
        let temp = tempfile::tempdir().expect("home tempdir");
        let paths = InstallPaths::for_home(&crate::paths::IxHome::new(temp.path().join("ixhome")));
        let mut responses = VecDeque::new();
        responses.extend(npm_responses("1.0.0", "good").map(Ok));
        responses.extend(npm_responses("2.0.0", "bad").map(Ok));
        responses.push_back(Err(ModulesError::NpmTimeout));
        let transport = FixtureNpmTransport(Mutex::new(responses));
        let installer = ModuleInstaller::with_npm_transport(
            paths.clone(),
            &NoGit,
            &transport,
            &RejectBadPackage,
            &crate::pack::NoPacks,
        );
        let source = |version: &str| Source::Npm {
            package: "demo".to_owned(),
            version: Some(version.to_owned()),
            registry: None,
        };

        let first = installer
            .install_ad_hoc(&source("1.0.0"))
            .expect("first package install");
        assert_eq!(
            first.module.source,
            Source::Npm {
                package: "demo".to_owned(),
                version: None,
                registry: None,
            }
        );
        assert_eq!(
            fs::read_to_string(paths.target_root.join("demo/manifest.yaml"))
                .expect("installed package"),
            "name: demo\nmarker: good\n"
        );

        let installed_state = || {
            let module = paths.target_root.join("demo");
            let mut files = fs::read_dir(&module)
                .expect("installed module")
                .map(|entry| entry.expect("module file").path())
                .map(|path| (path.clone(), fs::read(path).expect("module file")))
                .collect::<Vec<_>>();
            files.sort();
            (fs::read(&paths.registry_path).expect("registry"), files)
        };
        let before = installed_state();

        // The package cache is not needed to keep the installed version.
        fs::remove_dir_all(&paths.cache_root).expect("the package cache is removed");
        let error = installer
            .install_ad_hoc(&source("2.0.0"))
            .expect_err("bad package must fail semantic validation");
        assert!(matches!(
            error,
            ModulesError::SemanticContractViolation {
                rollback: RollbackOutcome::NotAttempted,
                ..
            }
        ));
        assert_eq!(installed_state(), before);

        let error = installer
            .install_ad_hoc(&source("3.0.0"))
            .expect_err("timed out metadata request must fail");
        assert!(matches!(error, ModulesError::NpmTimeout));
        assert_eq!(installed_state(), before);
    }

    #[trace("FR-187-AC-3")]
    #[test]
    fn tc_1755_002_scoped_package_source_installs_with_scoped_name_and_unset_version() {
        let temp = tempfile::tempdir().expect("home tempdir");
        let paths = InstallPaths::for_home(&crate::paths::IxHome::new(temp.path().join("ixhome")));
        let metadata_url = "https://registry.npmjs.org/@scope%2Fname/1.2.3";
        let tarball_url = "https://registry.npmjs.org/@scope/name/-/name-1.2.3.tgz";
        let metadata = serde_json::to_vec(&serde_json::json!({
            "version": "1.2.3",
            "dist": { "tarball": tarball_url }
        }))
        .expect("scoped package metadata");
        let transport = RecordingNpmTransport {
            responses: Mutex::new(VecDeque::from([
                NpmResponse {
                    final_url: url::Url::parse(metadata_url).expect("metadata response URL"),
                    body: metadata,
                },
                NpmResponse {
                    final_url: url::Url::parse(tarball_url).expect("tarball response URL"),
                    body: package_archive_for("spec-objects-security", "scoped"),
                },
            ])),
            requests: Mutex::new(Vec::new()),
        };
        let installer = ModuleInstaller::with_npm_transport(
            paths.clone(),
            &NoGit,
            &transport,
            &crate::semantic::PermissiveGate,
            &crate::pack::NoPacks,
        );
        let source = Source::Npm {
            package: "@scope/name".to_owned(),
            version: Some("1.2.3".to_owned()),
            registry: None,
        };

        let result = installer
            .install_ad_hoc(&source)
            .expect("scoped package install");
        assert_eq!(
            transport
                .requests
                .lock()
                .expect("request lock")
                .as_slice()
                .iter()
                .map(url::Url::as_str)
                .collect::<Vec<_>>(),
            [metadata_url, tarball_url]
        );
        assert_eq!(
            result.module.source,
            Source::Npm {
                package: "@scope/name".to_owned(),
                version: None,
                registry: None,
            }
        );
        assert_eq!(
            installer.list().expect("installed registry")[0].source,
            result.module.source
        );
        assert_eq!(
            fs::read_to_string(
                paths
                    .target_root
                    .join("spec-objects-security/manifest.yaml")
            )
            .expect("installed manifest"),
            "name: spec-objects-security\nmarker: scoped\n"
        );
    }

    #[trace("FR-187-AC-18")]
    #[test]
    fn a_module_from_a_private_registry_records_that_registry() {
        let temp = tempfile::tempdir().expect("home tempdir");
        let paths = InstallPaths::for_home(&crate::paths::IxHome::new(temp.path().join("ixhome")));
        let base = "https://npm.example.org/acme/private/";
        let tarball = format!("{base}@acme/demo/-/demo-1.0.0.tgz");
        let transport = FixtureNpmTransport(Mutex::new(VecDeque::from([
            Ok(NpmResponse {
                final_url: url::Url::parse(&format!("{base}@acme%2Fdemo/1.0.0")).expect("URL"),
                body: serde_json::to_vec(&serde_json::json!({
                    "version": "1.0.0",
                    "dist": { "tarball": tarball }
                }))
                .expect("metadata JSON"),
            }),
            Ok(NpmResponse {
                final_url: url::Url::parse(&tarball).expect("URL"),
                body: package_archive("good"),
            }),
        ])));
        let installer = ModuleInstaller::with_npm_transport(
            paths,
            &NoGit,
            &transport,
            &crate::semantic::PermissiveGate,
            &crate::pack::NoPacks,
        )
        .with_npm_registries(npm::NpmRegistries::parse_for_test(&format!(
            "@acme:registry={base}"
        )));
        let outcome = installer
            .install_ad_hoc(&Source::Npm {
                package: "@acme/demo".to_owned(),
                version: Some("1.0.0".to_owned()),
                registry: None,
            })
            .expect("private package install");
        assert_eq!(
            outcome.module.source,
            Source::Npm {
                package: "@acme/demo".to_owned(),
                version: None,
                registry: Some(base.to_owned()),
            }
        );
    }

    #[trace("FR-019-AC-2")]
    #[test]
    fn tc_381_260_join_checked_refuses_escapes() {
        let base = Path::new("/base");
        assert_eq!(
            join_checked(base, "pkg/sub").expect("a relative subpath is fine"),
            PathBuf::from("/base/pkg/sub")
        );
        for bad in ["/etc", "../x", "a/../../x", "a//b"] {
            assert!(join_checked(base, bad).is_err(), "{bad} must be refused");
        }
    }

    #[trace("FR-019-AC-2")]
    #[test]
    fn tc_381_261_rfc3339_now_is_a_sortable_instant() {
        let stamp = rfc3339_now();
        assert!(stamp.ends_with('Z'), "{stamp}");
        // `2026-01-02T03:04:05.678Z` — the exact shape `toISOString()` emits,
        // millisecond digits included.
        assert_eq!(stamp.len(), 24, "{stamp}");
        assert_eq!(stamp.as_bytes().get(19), Some(&b'.'), "{stamp}");
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(19_000), (2022, 1, 8));
    }
}
