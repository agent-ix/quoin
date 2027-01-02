// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Production host-capability construction for the native Quoin runtime.
//!
//! This module is deliberately the sole I/O-bearing portion of quoin-core's
//! library surface. The domain engine remains capability-only; the binary and
//! the native CLI both call dispatch with one explicit runtime setting set.

use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use ix_trace_rs::implements;
use quoin_assurance::{ApprovalRefusal, ApprovalRequest, ApprovalVerdict, ApprovalVerifier};
use quoin_auditor::catalog::load_method_catalog_from;
use quoin_auditor::{
    DiskModuleCatalogSource, ModuleCatalogSource, ModuleRoot as AuditorModuleRoot,
};
use quoin_catalog::{ModuleDocument, TEMPLATE_FOLDERS};
use quoin_change_assurance::{EvidenceStore, intake::disk::DiskEvidenceStore};
use quoin_evidence::types::RunSource;
use quoin_evidence::{DiskEvidence, EvidenceSource};
use quoin_graph_analysis::OsGraphInputReader;
use quoin_modules::{
    ContractGate, GixResolver, InstallOutcome, InstallPaths, InstalledModule, IxHome,
    MarketplaceManifest, ModuleInstaller, ModuleName, ModuleReference, ModulesError, NpmRegistries,
    PackProbe, ReconcileMode, ReconcileReport, RestrictedSet, Source, is_install_leftover,
    referenced_modules,
};
use quoin_quire::{ModuleRoot, ModuleSelection, ScopeRoot};
use quoin_semantic::{
    CorpusRoot, SemanticError, SemanticReadResult, SweepIdentity, SweepReport,
    manifest::SemanticValidators,
};

use crate::capabilities::{
    ApprovalHost, ApprovalSetup, Capabilities, CatalogHost, ChangeAssuranceHost,
    ComposedProofVerifier, EvidenceHost, ModuleHost, QuireHost, SemanticHost,
};
use crate::dispatch::{
    OperationExtension, dispatch as dispatch_request,
    dispatch_with_extension as dispatch_with_extension_request,
};
use crate::error::CoreError;
use crate::protocol::Response;

pub mod assurance_depth;
/// Native enrollment and protected M02 owner integration.
pub mod design_approval;
/// Production composition of the M02 and M70 protected service owners.
pub mod production;
mod verifier_process;

/// Explicit host settings for one in-process command invocation.
#[derive(Clone, Debug, Default)]
pub struct RuntimeSettings {
    /// Overrides the IX home discovered from the environment.
    pub ix_home: Option<PathBuf>,
    /// Overrides the vendored semantic-contract root discovered from the environment.
    pub semantic_root: Option<PathBuf>,
    /// Explicit trusted producer executable used to admit composed proofs.
    ///
    /// `None` makes composed-proof intake unavailable; request data cannot
    /// select this executable.
    pub composed_proof_verifier: Option<PathBuf>,
}

/// Dispatch one parsed protocol request with production filesystem capabilities.
///
/// The settings object is data, not a process-global mutation, so an embedded
/// caller cannot leak one command's config-root into another.
///
/// # Errors
///
/// Returns the operation's typed refusal or internal error without altering
/// its protocol taxonomy.
pub fn dispatch(
    operation: &str,
    request: &serde_json::Value,
    settings: &RuntimeSettings,
) -> Result<Response, CoreError> {
    dispatch_impl(operation, request, settings, None, None, None)
}

/// Dispatch one request with a caller-supplied operation extension.
///
/// # Errors
///
/// Returns the operation's typed refusal or internal error, as [`dispatch`]
/// does.
#[implements("FR-100-AC-13")]
pub fn dispatch_with(
    operation: &str,
    request: &serde_json::Value,
    settings: &RuntimeSettings,
    extension: &dyn OperationExtension,
) -> Result<Response, CoreError> {
    dispatch_impl(operation, request, settings, Some(extension), None, None)
}

fn dispatch_impl(
    operation: &str,
    request: &serde_json::Value,
    settings: &RuntimeSettings,
    extension: Option<&dyn OperationExtension>,
    design_approval_override: Option<&dyn crate::capabilities::DesignApprovalHost>,
    assessment: Option<&dyn crate::ops::assurance_depth::AssessmentHost>,
) -> Result<Response, CoreError> {
    let modules = HostModules::new(settings);
    let catalog = HostCatalog::new(settings);
    let semantic = HostSemantic::new(settings);
    let change_assurance = HostChangeAssurance;
    let evidence = HostEvidence;
    let composed_proof_verifier = settings
        .composed_proof_verifier
        .as_deref()
        .map(HostComposedProofVerifier);
    let graph = OsGraphInputReader;
    let quire = HostQuire {
        ix_home: settings.ix_home.clone(),
    };
    let approval = HostApproval;
    let design_approval = design_approval::Host::native();
    let mut capabilities = Capabilities::with_hosts(
        &modules,
        &catalog,
        &semantic,
        &change_assurance,
        &evidence,
        composed_proof_verifier
            .as_ref()
            .map(|verifier| verifier as &dyn ComposedProofVerifier),
        &graph,
        &quire,
        &approval,
    );
    capabilities.design_approval = Some(design_approval_override.unwrap_or(&design_approval));
    capabilities.assurance_depth = assessment;
    match extension {
        Some(extension) => {
            dispatch_with_extension_request(operation, request, &capabilities, extension)
        }
        None => dispatch_request(operation, request, &capabilities),
    }
}

/// The producer verifier granted for this runtime invocation.
struct HostComposedProofVerifier<'a>(&'a Path);

impl ComposedProofVerifier for HostComposedProofVerifier<'_> {
    fn verify(&self, pair: &serde_json::Value) -> Result<serde_json::Value, String> {
        composed_proof_verifier_call(self.0, pair)
    }
}

/// The production [`CatalogHost`]: explicit or default candidate discovery and
/// the bounded filesystem reads the pure `quoin-catalog` projection needs.
///
/// Discovery reproduces `src/module-roots.ts`: `$QUOIN_MODULE_PATHS` leads the
/// candidate sequence, installed `$IX_HOME/filament/modules/*` follows, a
/// candidate may be a module root or a directory containing roots, and missing
/// candidates are ignored. The projection itself does not see `std::fs`.
struct HostCatalog {
    /// `$IX_HOME`, or `<home>/.ix`, resolved once for default discovery.
    default_home: IxHome,
    /// Explicit module candidates supplied by the process environment.
    env_roots: Vec<PathBuf>,
    /// Original module search path for the method-catalog source. The source
    /// owns this compatibility grammar; the artifact catalog owns its own.
    module_paths: Option<String>,
}

impl HostCatalog {
    fn new(settings: &RuntimeSettings) -> Self {
        let default_home = settings.ix_home.clone().map_or_else(
            || {
                IxHome::resolve(
                    std::env::var("IX_HOME").ok().as_deref(),
                    std::env::home_dir().as_deref(),
                )
            },
            IxHome::new,
        );
        let module_paths = std::env::var("QUOIN_MODULE_PATHS")
            .ok()
            .filter(|value| !value.is_empty());
        let env_roots = std::env::var_os("QUOIN_MODULE_PATHS").map_or_default(|value| {
            std::env::split_paths(&value)
                .filter(|path| !path.as_os_str().is_empty())
                .collect()
        });
        Self {
            default_home,
            env_roots,
            module_paths,
        }
    }

    #[implements("FR-007-AC-4", "FR-019-AC-8")]
    fn default_candidates(&self) -> std::io::Result<Vec<PathBuf>> {
        let mut candidates = self.env_roots.clone();
        let installed = self.default_home.as_path().join("filament").join("modules");
        if installed.exists() {
            candidates.extend(
                sorted_entries(&installed)?
                    .into_iter()
                    .filter(|candidate| !is_install_leftover(candidate)),
            );
        }
        Ok(candidates)
    }

    #[implements("FR-006-AC-5")]
    fn locate(candidate: &Path) -> std::io::Result<Option<PathBuf>> {
        let candidate = lexical_absolute(candidate)?;
        if !candidate.exists() {
            return Ok(None);
        }
        if candidate.join("manifest.yaml").exists() {
            return Ok(Some(candidate));
        }
        if !candidate.is_dir() {
            return Ok(None);
        }
        Ok(sorted_entries(&candidate)?
            .into_iter()
            .find(|child| child.join("manifest.yaml").exists()))
    }
}

/// The entries of `directory` in path order: `read_dir` order is filesystem
/// order, which differs between machines.
fn sorted_entries(directory: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut entries = std::fs::read_dir(directory)?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<std::io::Result<Vec<_>>>()?;
    entries.sort_unstable();
    Ok(entries)
}

/// Make a candidate absolute while retaining its lexical identity for the
/// catalog's visible paths. In particular, do not canonicalize symlinks: the
/// TypeScript compatibility surface exposed the supplied spelling.
fn lexical_absolute(candidate: &Path) -> std::io::Result<PathBuf> {
    let candidate = if candidate.is_absolute() {
        candidate.to_path_buf()
    } else {
        std::env::current_dir()?.join(candidate)
    };
    let mut normalized = PathBuf::new();
    for component in candidate.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                let _ = normalized.pop();
            }
            Component::Normal(part) => normalized.push(part),
            Component::RootDir | Component::Prefix(_) => normalized.push(component.as_os_str()),
        }
    }
    Ok(normalized)
}

impl CatalogHost for HostCatalog {
    fn read_modules(&self, roots: Option<&[PathBuf]>) -> std::io::Result<Vec<ModuleDocument>> {
        let candidates =
            roots.map_or_else(|| self.default_candidates(), |roots| Ok(roots.to_vec()))?;
        let mut documents = Vec::new();
        for candidate in candidates {
            let Some(root) = Self::locate(&candidate)? else {
                continue;
            };
            let manifest_path = root.join("manifest.yaml");
            let manifest = std::fs::read_to_string(&manifest_path).map_err(|error| {
                std::io::Error::new(
                    error.kind(),
                    format!("{}: {error}", manifest_path.display()),
                )
            })?;
            let template_files = TEMPLATE_FOLDERS
                .iter()
                .flat_map(|folder| {
                    std::fs::read_dir(root.join(folder))
                        .into_iter()
                        .flatten()
                        .filter_map(Result::ok)
                        .filter_map(|entry| entry.file_name().into_string().ok())
                        .map(move |name| format!("{folder}/{name}"))
                })
                .collect();
            documents.push(ModuleDocument {
                root: root.to_string_lossy().into_owned(),
                manifest,
                template_files,
            });
        }
        Ok(documents)
    }

    fn load_method_catalog(&self, roots: Option<&[PathBuf]>) -> quoin_auditor::MethodCatalog {
        let source =
            DiskModuleCatalogSource::new(self.default_home.as_path(), self.module_paths.clone());
        let candidates: Vec<AuditorModuleRoot> = match roots {
            Some(roots) => roots
                .iter()
                .map(|root| AuditorModuleRoot::candidate(root.to_string_lossy()))
                .collect(),
            None => source
                .default_roots()
                .into_iter()
                .filter(|root| !is_install_leftover(root.as_path()))
                .collect(),
        };
        load_method_catalog_from(&source, &candidates)
    }
}

/// The production [`ModuleHost`]: a `gix` resolver, the semantic gate and the
/// `~/.ix` home, all resolved from the process environment.
///
/// `ops::modules` is handed this and never constructs one. The in-memory host
/// its unit tests use implements the same trait, which is how the refusal,
/// mapping and validation paths are exercised with no disk and no network.
struct HostModules {
    /// `$IX_HOME`, or `<home>/.ix`, resolved once.
    default_home: IxHome,
    /// `$QUOIN_SEMANTIC_ROOT`: the vendored schema tree inside the npm package.
    ///
    /// Supplied by the caller because only the caller knows where its own
    /// package was installed. Absent means the gate cannot judge, and an
    /// install is REFUSED rather than accepted unjudged — see [`ContractGate`].
    semantic_root: Option<PathBuf>,
}

impl HostModules {
    fn new(settings: &RuntimeSettings) -> Self {
        Self {
            default_home: settings.ix_home.clone().map_or_else(
                || {
                    IxHome::resolve(
                        std::env::var("IX_HOME").ok().as_deref(),
                        std::env::home_dir().as_deref(),
                    )
                },
                IxHome::new,
            ),
            semantic_root: settings
                .semantic_root
                .clone()
                .or_else(|| std::env::var_os("QUOIN_SEMANTIC_ROOT").map(PathBuf::from)),
        }
    }

    /// The home a request named, or the one this process resolved.
    fn home(&self, home: Option<&Path>) -> IxHome {
        home.map_or_else(|| self.default_home.clone(), IxHome::new)
    }

    /// Run `work` against an installer for `home`.
    ///
    /// The installer borrows its resolver and gate, so both must outlive it; a
    /// closure is how they get a scope without either becoming a global.
    fn with_installer<T>(
        &self,
        home: Option<&Path>,
        work: impl FnOnce(&ModuleInstaller<'_>) -> Result<T, ModulesError>,
    ) -> Result<T, ModulesError> {
        let home = self.home(home);
        let paths = InstallPaths::for_home(&home);
        let resolver = GixResolver::new(paths.cache_root.clone());
        let gate = self.gate(&home)?;
        let installer = ModuleInstaller::new(paths, &resolver, &gate, &QuirePacks)
            .with_npm_registries(NpmRegistries::from_user_config());
        work(&installer)
    }

    /// The production semantic gate for `home`.
    ///
    /// The rules it enforces are `quoin_modules::ContractGate`'s and are unit
    /// tested there. This file only says WHERE the vendored contract is, which
    /// is the one part of it that is host state.
    fn gate(&self, home: &IxHome) -> Result<ContractGate, ModulesError> {
        let semantic_root = self.semantic_root.clone().map_or_else(
            || {
                let root = home.as_path().join("cache/quoin-semantic/v2");
                quoin_semantic::materialize_embedded_contract(&root).map_err(|error| {
                    ModulesError::SemanticContractUnavailable {
                        detail: format!(
                            "the embedded semantic contract could not be prepared: {error}"
                        ),
                    }
                })?;
                Ok(root)
            },
            Ok,
        )?;
        Ok(ContractGate::for_home(home, Some(semantic_root)))
    }
}

/// The production [`PackProbe`]: the engine's `check_publishable`, through
/// `quoin-quire`. Quoin restates no rights rule here.
struct QuirePacks;

fn module_root(module: &InstalledModule) -> Result<ModuleRoot, String> {
    root_in(Path::new(&module.target_path))
}

/// The root of the module in `folder`, the folder it is installed or copied to.
fn root_in(folder: &Path) -> Result<ModuleRoot, String> {
    let manifest =
        quoin_modules::module_name::locate_manifest(folder).map_err(|error| error.to_string())?;
    ModuleRoot::open(manifest.parent().unwrap_or(folder)).map_err(|error| error.to_string())
}

/// The roots of the installed modules that `module` names files of.
///
/// One that has no manifest is left out: the engine then refuses the reference
/// into it, and that error names the reference.
#[implements("FR-137-AC-13")]
fn roots_beside(module: &InstalledModule, installed: &[InstalledModule]) -> Vec<ModuleRoot> {
    referenced_modules(module, installed)
        .into_iter()
        .filter_map(|other| module_root(other).ok())
        .collect()
}

fn installed_module_roots(modules: &[InstalledModule]) -> Result<Vec<ModuleRoot>, String> {
    modules.iter().map(module_root).collect()
}

impl PackProbe for QuirePacks {
    #[implements("FR-019-AC-17", "FR-137-AC-13")]
    fn restricted_sets(
        &self,
        module_dir: &Path,
        beside: &[PathBuf],
    ) -> Result<Vec<RestrictedSet>, String> {
        let root = ModuleRoot::open(module_dir).map_err(|e| e.to_string())?;
        // As in `roots_beside`.
        let beside: Vec<ModuleRoot> = beside.iter().filter_map(|it| root_in(it).ok()).collect();
        let restricted = quoin_quire::clauses::restricted_clause_sets(&root, &beside)
            .map_err(|e| e.to_string())?;
        Ok(restricted
            .into_iter()
            .map(|set| RestrictedSet {
                authority: set.authority,
                id: set.id,
                version: set.version,
            })
            .collect())
    }
}

impl ModuleHost for HostModules {
    #[implements("FR-137-AC-13")]
    fn is_pack(
        &self,
        module: &InstalledModule,
        installed_modules: &[InstalledModule],
    ) -> Result<bool, String> {
        let root = module_root(module)?;
        let beside = roots_beside(module, installed_modules);
        quoin_quire::clauses::restricted_clause_sets(&root, &beside)
            .map(|sets| !sets.is_empty())
            .map_err(|e| e.to_string())
    }

    fn evaluate_clause_sets(
        &self,
        module: &InstalledModule,
        installed_modules: &[InstalledModule],
        context: &quoin_quire::clauses::Context,
    ) -> Result<Vec<quoin_quire_types::ClauseBindingReport>, String> {
        let root = module_root(module)?;
        let beside = roots_beside(module, installed_modules);
        let sets = quoin_quire::clauses::evaluate_all(&root, &beside, context, &mut Vec::new())
            .map_err(|e| e.to_string())?;
        sets.into_iter()
            .map(|(set, report)| {
                let value = serde_json::to_value(&report).map_err(|e| e.to_string())?;
                serde_json::from_value(value).map_err(|e| {
                    format!(
                        "{}/{}@{}: the binding report is not clause-binding-v1: {e}",
                        set.authority, set.id, set.version
                    )
                })
            })
            .collect()
    }

    fn clause_policies(
        &self,
        module: &InstalledModule,
        installed_modules: &[InstalledModule],
    ) -> Result<
        std::collections::BTreeMap<quoin_quire::ClauseSetRef, quoin_quire_types::SetPolicy>,
        String,
    > {
        let root = module_root(module)?;
        let roots = installed_module_roots(installed_modules)?;
        quoin_quire::clauses::clause_policies_in_module_set(&root, &roots)
            .map_err(|error| error.to_string())
    }

    fn list(&self, home: Option<&Path>) -> Result<Vec<InstalledModule>, ModulesError> {
        // The closure is NOT redundant, and clippy's suggested method path does
        // not compile: `with_installer` binds its installer to a lifetime local
        // to itself, so `work` is a higher-ranked bound, and a method path is
        // only ever instantiated at one specific lifetime ("implementation of
        // FnOnce is not general enough"). The allow is one line, for one lint,
        // on one call, because the lint is wrong here — not a widening.
        #[allow(
            clippy::redundant_closure_for_method_calls,
            reason = "the suggested method path fails the higher-ranked bound"
        )]
        self.with_installer(home, |installer| installer.list())
    }

    fn install_leftovers(&self, home: Option<&Path>) -> Result<Vec<PathBuf>, ModulesError> {
        // As in `list`.
        #[allow(
            clippy::redundant_closure_for_method_calls,
            reason = "the suggested method path fails the higher-ranked bound"
        )]
        self.with_installer(home, |installer| installer.leftovers())
    }

    fn missing_references(
        &self,
        home: Option<&Path>,
    ) -> Result<Vec<ModuleReference>, ModulesError> {
        // As in `list`.
        #[allow(
            clippy::redundant_closure_for_method_calls,
            reason = "the suggested method path fails the higher-ranked bound"
        )]
        self.with_installer(home, |installer| installer.missing_references())
    }

    fn install(
        &self,
        home: Option<&Path>,
        sources: &[Source],
    ) -> Result<Vec<InstallOutcome>, ModulesError> {
        self.with_installer(home, |installer| installer.install_ad_hoc_all(sources))
    }

    fn remove(&self, home: Option<&Path>, names: &[ModuleName]) -> Result<(), ModulesError> {
        self.with_installer(home, |installer| installer.remove(names))
    }

    fn ensure_defaults(
        &self,
        home: Option<&Path>,
        manifest: &MarketplaceManifest,
        mode: ReconcileMode,
    ) -> Result<ReconcileReport, ModulesError> {
        self.with_installer(home, |installer| {
            quoin_modules::reconcile::reconcile(manifest, installer, mode)
        })
    }

    fn validate_installed(&self, home: Option<&Path>) -> Result<(), ModulesError> {
        self.gate(&self.home(home))?.validate_installed()
    }
}

/// The production [`SemanticHost`]: the vendored contract tree, resolved from
/// the process environment (quoin#452).
///
/// `ops::semantic` is handed this and never constructs one. The in-memory host
/// its unit tests use implements the same trait, which is how the refusal,
/// mapping and payload paths are exercised with no disk at all.
///
/// The validators are compiled **per invocation and at most once**: compiling
/// the two vendored schemas is the expensive half, `read_blocks` asks about
/// every installed module in one call, and a process answers one operation and
/// exits. `OnceCell` rather than eager construction so that
/// `semantic.migration_example` — which needs no contract at all — does not pay
/// for one, and so a missing `QUOIN_SEMANTIC_ROOT` is reported by the
/// operation that needed it rather than at start-up.
struct HostSemantic {
    /// `$QUOIN_SEMANTIC_ROOT`: the vendored schema tree inside the npm package.
    ///
    /// Supplied by the caller because only the caller knows where its own
    /// package was installed. Absent falls back to the embedded contract:
    /// [`Self::validators`] materialises `quoin-semantic`'s embedded contract
    /// (designed in quoin#527) under `default_home`'s cache directory (wired
    /// into this boundary in quoin#539) — a release executable owns its own
    /// contract and must not depend on this variable being set.
    semantic_root: Option<PathBuf>,
    /// `$IX_HOME`, used for the self-contained native contract cache.
    default_home: IxHome,
    /// The compiled validators, built on first use.
    validators: std::cell::OnceCell<SemanticValidators>,
}

impl HostSemantic {
    fn new(settings: &RuntimeSettings) -> Self {
        Self {
            default_home: settings.ix_home.clone().map_or_else(
                || {
                    IxHome::resolve(
                        std::env::var("IX_HOME").ok().as_deref(),
                        std::env::home_dir().as_deref(),
                    )
                },
                IxHome::new,
            ),
            semantic_root: settings
                .semantic_root
                .clone()
                .or_else(|| std::env::var_os("QUOIN_SEMANTIC_ROOT").map(PathBuf::from)),
            validators: std::cell::OnceCell::new(),
        }
    }

    /// The compiled validators, or the refusal of having no contract.
    ///
    /// `get_or_init` cannot carry a failure, so the fallible load is written
    /// out: a failed compile is NOT cached as a success, and a second call
    /// re-reports the same condition rather than reporting a poisoned cell.
    fn validators(&self) -> Result<&SemanticValidators, SemanticError> {
        if let Some(ready) = self.validators.get() {
            return Ok(ready);
        }
        let root = self.semantic_root.clone().map_or_else(
            || {
                let root = self.default_home.as_path().join("cache/quoin-semantic/v2");
                quoin_semantic::materialize_embedded_contract(&root)?;
                Ok(root)
            },
            Ok,
        )?;
        let loaded = SemanticValidators::load(&root)?;
        Ok(self.validators.get_or_init(|| loaded))
    }
}

impl SemanticHost for HostSemantic {
    fn read_module(&self, module_root: &Path) -> Result<SemanticReadResult, SemanticError> {
        quoin_semantic::read_module_semantic(module_root, self.validators()?)
    }

    fn sweep(
        &self,
        roots: &[CorpusRoot],
        identity: &SweepIdentity,
        generated_at: &str,
    ) -> Result<SweepReport, SemanticError> {
        // No validator is needed to CLASSIFY: the sweep reads Markdown as text
        // and never validates it against a schema. Asking for one here would
        // make `quoin semantic sweep` require a vendored contract it does not
        // consult.
        quoin_semantic::sweep_corpus(roots, identity, generated_at)
    }
}

/// The production [`ChangeAssuranceHost`]: the evidence store on disk
/// (quoin#457).
///
/// It holds no state at all. The repository root is a REQUEST field — `--repo`
/// on every `quoin change-assurance` command — so there is nothing to resolve
/// from the environment and nothing to cache between operations; a process
/// answers one operation and exits. The whole host is the one line that says
/// which implementation of `EvidenceStore` production uses.
struct HostChangeAssurance;

impl ChangeAssuranceHost for HostChangeAssurance {
    fn store<'a>(&'a self, repo: &Path) -> Box<dyn EvidenceStore + 'a> {
        Box::new(DiskEvidenceStore::new(repo))
    }
}

/// The production [`EvidenceHost`]: the evidence store on disk, rooted at
/// `<repo>/spec/evidence` (quoin#458).
///
/// Stateless, because there is nothing to resolve from the environment: the
/// repository root arrives in the request, and the store's own location under
/// it is `quoin_store`'s to decide. `ops::evidence` is handed this and never
/// constructs one; its unit tests substitute a `MemoryEvidence`-backed host and
/// touch no disk at all.
///
/// The store is opened for the length of ONE action and dropped. A handle that
/// outlived the operation would be a second way to reach the filesystem, and
/// the seam exists precisely so there is only the one.
struct HostEvidence;

impl EvidenceHost for HostEvidence {
    fn with_store(
        &self,
        repo: &Path,
        action: &mut dyn FnMut(&mut dyn EvidenceSource) -> Result<serde_json::Value, CoreError>,
    ) -> Result<serde_json::Value, CoreError> {
        let mut store = DiskEvidence::new(repo);
        action(&mut store)
    }

    fn store_root(&self, repo: &Path) -> PathBuf {
        DiskEvidence::new(repo).root().to_path_buf()
    }

    fn read_source(
        &self,
        repo: &Path,
        covered: &BTreeSet<String>,
        results_written: u64,
    ) -> RunSource {
        quoin_evidence::work_tree::read_source(repo, covered, results_written)
    }

    fn read_file(&self, repo: &Path, path: &str) -> Option<Vec<u8>> {
        std::fs::read(repo.join(path)).ok()
    }
}

/// The production [`ApprovalHost`]: one `engineering-assurance approval-verify`
/// process per verification, request on stdin, result on stdout.
struct HostApproval;

impl ApprovalHost for HostApproval {
    fn verifier<'a>(&'a self, setup: &'a ApprovalSetup) -> Box<dyn ApprovalVerifier + 'a> {
        Box::new(ProcessApprovalVerifier { setup })
    }
}

/// Bounds on one `engineering-assurance` call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VerifierLimits {
    /// Longest the whole call may take.
    pub timeout: Duration,
    /// Most bytes accepted from each of stdout and stderr.
    pub max_stream_bytes: usize,
}

impl Default for VerifierLimits {
    fn default() -> Self {
        Self {
            timeout: Duration::from_secs(120),
            max_stream_bytes: 16 * 1024 * 1024,
        }
    }
}

/// Run one `engineering-assurance` subcommand with `request` on stdin and
/// return its finished output, whatever its exit status.
///
/// # Errors
/// The process could not be started, fed or awaited, or it exceeded one of the
/// default [`VerifierLimits`]; a refusal carries none of the output.
pub fn engineering_assurance_call(
    executable: &Path,
    subcommand: &str,
    request: &serde_json::Value,
) -> Result<std::process::Output, String> {
    call_engineering_assurance(
        &mut std::process::Command::new(executable),
        subcommand,
        request,
        VerifierLimits::default(),
    )
}

/// Run one Engineering Assurance operation with Git transports disabled.
///
/// # Errors
/// As [`engineering_assurance_call`].
pub fn engineering_assurance_call_offline(
    executable: &Path,
    subcommand: &str,
    request: &serde_json::Value,
) -> Result<std::process::Output, String> {
    engineering_assurance_call_offline_within(
        executable,
        subcommand,
        request,
        VerifierLimits::default(),
    )
}

/// [`engineering_assurance_call_offline`] under the caller's own limits.
///
/// # Errors
/// As [`engineering_assurance_call`], against `limits`.
pub fn engineering_assurance_call_offline_within(
    executable: &Path,
    subcommand: &str,
    request: &serde_json::Value,
    limits: VerifierLimits,
) -> Result<std::process::Output, String> {
    let mut command = std::process::Command::new(executable);
    command
        .env("GIT_ALLOW_PROTOCOL", "")
        .env("GIT_NO_LAZY_FETCH", "1");
    call_engineering_assurance(&mut command, subcommand, request, limits)
}

fn call_engineering_assurance(
    command: &mut std::process::Command,
    subcommand: &str,
    request: &serde_json::Value,
    limits: VerifierLimits,
) -> Result<std::process::Output, String> {
    command.args([subcommand, "--request", "-"]);
    run_verifier(
        command,
        request.to_string().into_bytes(),
        limits,
        "engineering-assurance",
    )
}

/// Run `engineering-assurance --version` under the default [`VerifierLimits`].
///
/// # Errors
/// As [`engineering_assurance_call`].
pub fn engineering_assurance_version(executable: &Path) -> Result<std::process::Output, String> {
    engineering_assurance_version_within(executable, VerifierLimits::default())
}

/// [`engineering_assurance_version`] under the caller's own limits.
///
/// # Errors
/// As [`engineering_assurance_call`], against `limits`.
#[implements("NFR-046-AC-6")]
pub fn engineering_assurance_version_within(
    executable: &Path,
    limits: VerifierLimits,
) -> Result<std::process::Output, String> {
    let mut command = std::process::Command::new(executable);
    command.arg("--version");
    run_verifier(&mut command, Vec::new(), limits, "engineering-assurance")
}

/// Run the configured producer's non-settling `--verify` operation.
///
/// # Errors
/// The process refuses, exceeds the stream/time limits, or returns malformed
/// JSON. The caller remains responsible for validating the receipt contents.
#[implements("FR-030-AC-84")]
pub fn composed_proof_verifier_call(
    executable: &Path,
    pair: &serde_json::Value,
) -> Result<serde_json::Value, String> {
    let request = crate::protocol::canonical_json(pair)
        .map_err(|error| format!("could not encode composed-proof input: {error}"))?;
    let mut command = std::process::Command::new(executable);
    command.arg("--verify");
    let limits = VerifierLimits {
        timeout: Duration::from_secs(120),
        max_stream_bytes: 32 * 1024 * 1024,
    };
    let output = run_verifier(
        &mut command,
        request.into_bytes(),
        limits,
        "composed-proof producer",
    )?;
    if !output.status.success() {
        return Err(format!(
            "configured composed-proof producer exited with {}",
            output.status
        ));
    }
    serde_json::from_slice(&output.stdout).map_err(|error| {
        format!("configured composed-proof producer returned malformed JSON: {error}")
    })
}

/// The one place a verifier is spawned: `input` on stdin, both streams and
/// the run time bounded by `limits`.
#[implements("FR-188-AC-20", "NFR-046-AC-5", "NFR-046-AC-7")]
fn run_verifier(
    command: &mut std::process::Command,
    input: Vec<u8>,
    limits: VerifierLimits,
    name: &str,
) -> Result<std::process::Output, String> {
    use std::process::Stdio;

    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // Its own group, so that a refusal or a signal also ends what the verifier
    // started. `_running` lasts until the child has been reaped.
    let (mut child, _running) = verifier_process::spawn(command)
        .map_err(|error| format!("{name} is unavailable: {error}"))?;
    let result = exchange(&mut child, input, limits, name);
    if result.is_err() {
        verifier_process::stop(&mut child);
    }
    result
}

/// One of the three pipes to a verifier.
#[derive(Clone, Copy)]
enum VerifierPipe {
    Stdin,
    Stdout,
    Stderr,
}

/// What one pipe's thread sends back: the bytes read, none for stdin.
type PipeResult = (VerifierPipe, std::io::Result<Vec<u8>>);

/// Feed the request and collect both streams and the exit status, all within
/// `limits`. The child is left unreaped on every error.
#[implements("NFR-046-AC-1", "NFR-046-AC-2", "NFR-046-AC-3", "NFR-046-AC-4")]
fn exchange(
    child: &mut std::process::Child,
    request: Vec<u8>,
    limits: VerifierLimits,
    verifier_name: &str,
) -> Result<std::process::Output, String> {
    use std::io::Write as _;

    let started = Instant::now();
    let too_long = || {
        format!(
            "{verifier_name} exceeded the time limit of {} ms",
            limits.timeout.as_millis()
        )
    };
    let missing = || format!("{verifier_name} pipes are unavailable");
    let mut stdin = child.stdin.take().ok_or_else(missing)?;
    let stdout = child.stdout.take().ok_or_else(missing)?;
    let stderr = child.stderr.take().ok_or_else(missing)?;

    // Each pipe has its own thread so that none can block the deadline. A
    // thread whose pipe never closes is abandoned.
    let (sender, receiver) = mpsc::channel::<PipeResult>();
    spawn_pipe(&sender, VerifierPipe::Stdin, move || {
        match stdin.write_all(&request) {
            Err(error) if error.kind() != std::io::ErrorKind::BrokenPipe => Err(error),
            _ => Ok(Vec::new()),
        }
    })?;
    let max = limits.max_stream_bytes;
    spawn_pipe(&sender, VerifierPipe::Stdout, move || {
        read_capped(stdout, max)
    })?;
    spawn_pipe(&sender, VerifierPipe::Stderr, move || {
        read_capped(stderr, max)
    })?;

    let mut output = [Vec::new(), Vec::new()];
    for _ in 0..3 {
        let (pipe, result) = receiver
            .recv_timeout(limits.timeout.saturating_sub(started.elapsed()))
            .map_err(|_| too_long())?;
        let bytes = result.map_err(|error| error.to_string())?;
        let (slot, stream_name) = match pipe {
            VerifierPipe::Stdin => continue,
            VerifierPipe::Stdout => (&mut output[0], "stdout"),
            VerifierPipe::Stderr => (&mut output[1], "stderr"),
        };
        if bytes.len() > max {
            return Err(format!(
                "{verifier_name} {stream_name} exceeded the output limit of {max} bytes"
            ));
        }
        *slot = bytes;
    }
    loop {
        if let Some(status) = child.try_wait().map_err(|error| error.to_string())? {
            let [stdout, stderr] = output;
            return Ok(std::process::Output {
                status,
                stdout,
                stderr,
            });
        }
        if started.elapsed() >= limits.timeout {
            return Err(too_long());
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn spawn_pipe(
    sender: &mpsc::Sender<PipeResult>,
    pipe: VerifierPipe,
    work: impl FnOnce() -> std::io::Result<Vec<u8>> + Send + 'static,
) -> Result<(), String> {
    let sender = sender.clone();
    std::thread::Builder::new()
        .spawn(move || {
            // No receiver means the call was already refused.
            let _ = sender.send((pipe, work()));
        })
        .map(drop)
        .map_err(|error| error.to_string())
}

/// Read to end of file, or to one byte past `max`.
fn read_capped(stream: impl std::io::Read, max: usize) -> std::io::Result<Vec<u8>> {
    use std::io::Read as _;

    let mut bytes = Vec::new();
    stream
        .take(u64::try_from(max).map_or(u64::MAX, |max| max.saturating_add(1)))
        .read_to_end(&mut bytes)?;
    Ok(bytes)
}

struct ProcessApprovalVerifier<'a> {
    setup: &'a ApprovalSetup,
}

impl ProcessApprovalVerifier<'_> {
    fn request(&self, request: &ApprovalRequest<'_>) -> serde_json::Value {
        let mut document = serde_json::json!({
            "protocol": "engineering-assurance.approval-verify-request/v1",
            "repository": self.setup.repository,
            "tag": request.tag,
            "record_id": request.record_id,
            "record_digest": request.record_digest,
            "allowed_signers": self.setup.allowed_signers,
        });
        if let (Some([identity, issuer, principal]), Some(object)) =
            (&self.setup.gitsign, document.as_object_mut())
        {
            object.insert(
                "gitsign".to_owned(),
                serde_json::json!({
                    "certificate_identity": identity,
                    "certificate_oidc_issuer": issuer,
                    "principal": principal,
                }),
            );
        }
        document
    }
}

impl ApprovalVerifier for ProcessApprovalVerifier<'_> {
    fn verify(&self, request: &ApprovalRequest<'_>) -> Result<ApprovalVerdict, ApprovalRefusal> {
        let unavailable = |detail: String| ApprovalRefusal::Unavailable(detail);
        let output = engineering_assurance_call(
            &self.setup.engineering_assurance,
            "approval-verify",
            &self.request(request),
        )
        .map_err(unavailable)?;
        let result: serde_json::Value =
            serde_json::from_slice(&output.stdout).unwrap_or(serde_json::Value::Null);
        if !output.status.success() {
            let text = |member: &str| {
                result
                    .get(member)
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("")
            };
            let code = text("code");
            let detail = format!(
                "{code}: {}; {}",
                text("message"),
                String::from_utf8_lossy(&output.stderr).trim()
            );
            return Err(if code == "approval_verify_allowed_signers_invalid" {
                ApprovalRefusal::AllowedSignersInvalid(detail)
            } else {
                unavailable(detail)
            });
        }
        if result.get("protocol").and_then(serde_json::Value::as_str)
            != Some("engineering-assurance.approval-verify-result/v1")
        {
            return Err(unavailable(
                "engineering-assurance returned an unsupported approval result".to_owned(),
            ));
        }
        let status = result
            .get("status")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| unavailable("the approval result carries no status".to_owned()))?
            .to_owned();
        let meaning = match result.get("meaning").and_then(serde_json::Value::as_array) {
            None => Vec::new(),
            Some(values) => values
                .iter()
                .map(|value| value.as_str().map(str::to_owned))
                .collect::<Option<Vec<_>>>()
                .ok_or_else(|| {
                    unavailable("the approval result's meaning holds a non-string value".to_owned())
                })?,
        };
        let approver = result
            .get("approver")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned);
        Ok(ApprovalVerdict {
            status,
            meaning,
            approver,
        })
    }
}

/// The production [`QuireHost`]: the linked engine, walking the real
/// repository (quoin#502).
///
/// Everything a run needs — the scope, the module roots, the documents — arrives in
/// the request, except the config root that the invocation chose, below which the
/// engine looks for the installed modules (FR-004-AC-5). What this host adds is
/// the three filesystem acts `ops::quire` may not perform: canonicalizing the
/// scope, canonicalizing each module root, and — when the caller named no
/// documents — the `spec/**/*.md` walk that `quoin advise` used to pass as a
/// glob for `quire` to expand.
struct HostQuire {
    ix_home: Option<PathBuf>,
}

impl HostQuire {
    /// The module set a request's roots name.
    ///
    /// An empty list is **not** an empty set: it is `ScopeOrAmbient`, the
    /// resolution `quire coverage` performs with no `--module`, which is what
    /// all seven retained commands relied on. `Closed` replaces ambient
    /// discovery rather than adding to it (quire-rs#405).
    fn selection(&self, modules: &[PathBuf]) -> Result<ModuleSelection, quoin_quire::Error> {
        if modules.is_empty() {
            return Ok(ModuleSelection::ScopeOrAmbient(self.ix_home.clone()));
        }
        modules
            .iter()
            .map(ModuleRoot::open)
            .collect::<Result<Vec<_>, _>>()
            .map(ModuleSelection::Closed)
    }
}

impl QuireHost for HostQuire {
    #[implements("NFR-011-M-2")]
    fn document_snapshot(
        &self,
        scope: &Path,
    ) -> Result<Vec<quoin_quire::coverage::DocumentRead>, quoin_quire::Error> {
        if !scope.is_dir() || !scope.join("spec").is_dir() {
            return Ok(Vec::new());
        }
        quoin_quire::coverage::document_snapshot(&ScopeRoot::open(scope)?)
    }

    #[implements("FR-037-AC-16")]
    fn unread_documents(&self, root: &Path) -> Vec<quoin_quire::coverage::DocumentRead> {
        if !root.is_dir() {
            return Vec::new();
        }
        quoin_quire::coverage::unread_documents(root)
    }

    fn coverage(
        &self,
        scope: &Path,
        modules: &[PathBuf],
    ) -> Result<quoin_quire::coverage::Outcome, quoin_quire::Error> {
        quoin_quire::coverage::compute(&quoin_quire::coverage::Request {
            scope: ScopeRoot::open(scope)?,
            modules: self.selection(modules)?,
        })
    }

    #[implements("NFR-011-M-2")]
    fn advise_inputs(
        &self,
        scope: &Path,
        modules: &[PathBuf],
    ) -> Result<quoin_quire::advise::Inputs, quoin_quire::Error> {
        quoin_quire::advise::compute(&quoin_quire::coverage::Request {
            scope: ScopeRoot::open(scope)?,
            modules: self.selection(modules)?,
        })
    }

    fn design_matrix(
        &self,
        scope: &Path,
        modules: &[PathBuf],
    ) -> Result<quoin_quire::design_matrix::Outcome, quoin_quire::Error> {
        quoin_quire::design_matrix::compute(&quoin_quire::coverage::Request {
            scope: ScopeRoot::open(scope)?,
            modules: self.selection(modules)?,
        })
    }

    fn design_join(
        &self,
        scope: &Path,
        modules: &[PathBuf],
    ) -> Result<quoin_quire::model::RelationReport, quoin_quire::Error> {
        quoin_quire::design_join::compute(&quoin_quire::coverage::Request {
            scope: ScopeRoot::open(scope)?,
            modules: self.selection(modules)?,
        })
    }

    fn properties(
        &self,
        scope: &Path,
        modules: &[PathBuf],
        documents: &[String],
    ) -> Result<quoin_quire::properties::Outcome, quoin_quire::Error> {
        let scope = ScopeRoot::open(scope)?;
        // The engine classifies a NAMED list; `spec/**/*.md` was a glob the
        // shell expanded for the subprocess. An empty list asks for the same
        // set that glob named, and the walk that answers it is a filesystem
        // act, which is why it is here and not in `ops::quire`.
        let named = if documents.is_empty() {
            quoin_quire::properties::documents_under_spec(&scope)?
        } else {
            documents.iter().map(PathBuf::from).collect()
        };
        quoin_quire::properties::classify(&quoin_quire::properties::Request {
            scope,
            modules: self.selection(modules)?,
            documents: named,
            // Never overridden: the retained `propertyShapes` passed no
            // `--archetype`, and reading frontmatter `type` is what makes an
            // untyped asset an `Unresolved` rather than a hard failure.
            archetype: None,
        })
    }
}

#[cfg(test)]
#[allow(
    clippy::expect_used,
    reason = "in a test, a panic IS the failure report"
)]
mod tests {
    use ix_trace_rs::trace;
    use quoin_modules::IxHome;

    use super::HostCatalog;
    use crate::capabilities::CatalogHost;

    /// The home has no `filament/modules` directory, as before any install.
    #[trace("FR-007-AC-3")]
    #[test]
    fn with_no_installed_modules_only_env_roots_are_contributed() {
        let scratch = tempfile::tempdir().expect("scratch directory");
        let module = scratch.path().join("env-module");
        std::fs::create_dir_all(&module).expect("module root");
        std::fs::write(module.join("manifest.yaml"), "name: env-module\n").expect("manifest");
        let catalog = HostCatalog {
            default_home: IxHome::new(scratch.path().join("no-such-home")),
            env_roots: vec![module.clone()],
            module_paths: None,
        };

        let documents = catalog.read_modules(None).expect("discovery succeeds");

        let roots = documents
            .iter()
            .map(|document| document.root.as_str())
            .collect::<Vec<_>>();
        assert_eq!(roots, [module.to_str().expect("UTF-8 path")]);
    }

    /// Children are created in ascending name order, so a newest-first listing
    /// (tmpfs) yields the last name first; eight candidates make a hashed
    /// listing (ext4) very unlikely to yield the first name every time.
    #[trace("FR-006-AC-5")]
    #[test]
    fn the_first_child_by_name_with_a_manifest_is_the_module_root() {
        let scratch = tempfile::tempdir().expect("scratch directory");
        for candidate in 0..8 {
            let candidate = scratch.path().join(format!("candidate-{candidate}"));
            for index in 0..20 {
                let child = candidate.join(format!("module-{index:02}"));
                std::fs::create_dir_all(&child).expect("module root");
                std::fs::write(child.join("manifest.yaml"), "name: child\n").expect("manifest");
            }

            let root = HostCatalog::locate(&candidate).expect("the candidate is readable");

            assert_eq!(root, Some(candidate.join("module-00")));
        }
    }
}
