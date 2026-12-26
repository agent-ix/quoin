// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Install, rollback and reconcile behaviours (quoin#381, FR-019).
//!
//! The git resolver is a seam, so these run with no network. The *decorator*
//! pattern is used rather than a stub: [`CountingResolver`] wraps a real
//! directory-backed resolution and counts calls, so "lazy reconcile performs no
//! network I/O" is measured rather than assumed.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

use ix_trace_rs::trace;
use std::cell::RefCell;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use quoin_catalog::{ModuleDocument, build as build_catalog};
use quoin_modules::git::{GitResolver, ResolvedGitSource, Revision};
use quoin_modules::install::ModuleInstaller;
use quoin_modules::manifest::{MarketplaceEntry, MarketplaceManifest};
use quoin_modules::reconcile::{ReconcileMode, ensure_defaults, reconcile};
use quoin_modules::registry::ModuleRegistry;
use quoin_modules::semantic::{Diagnostic, SemanticGate, SemanticVerdict, Severity};
use quoin_modules::{
    CommitSha, InstallPaths, IxHome, ModuleName, ModulesError, ModulesErrorCode, NoPacks,
    PermissiveGate, RollbackOutcome, Source, parse_source_arg,
};

/// A resolver that serves a fixed directory per `(url, revision)` and counts
/// how many times it was asked — the "network" for these tests.
struct CountingResolver {
    trees: Vec<(String, String, PathBuf)>,
    calls: RefCell<usize>,
}

impl CountingResolver {
    fn new() -> Self {
        Self {
            trees: Vec::new(),
            calls: RefCell::new(0),
        }
    }

    fn serving(mut self, url: &str, revision: &str, dir: impl Into<PathBuf>) -> Self {
        self.trees
            .push((url.to_owned(), revision.to_owned(), dir.into()));
        self
    }

    fn calls(&self) -> usize {
        *self.calls.borrow()
    }
}

impl GitResolver for CountingResolver {
    fn resolve(
        &self,
        url: &str,
        revision: Revision<'_>,
        _subdir: Option<&str>,
    ) -> Result<ResolvedGitSource, ModulesError> {
        *self.calls.borrow_mut() += 1;
        let wanted = revision.as_str();
        let dir = self
            .trees
            .iter()
            .find(|(u, r, _)| u == url && r == wanted)
            .map(|(_, _, d)| d.clone())
            .ok_or_else(|| ModulesError::GitRevisionNotFound {
                url: url.to_owned(),
                revision: wanted.to_owned(),
            })?;
        Ok(ResolvedGitSource {
            dir,
            sha: CommitSha::new(sha_for(wanted)).expect("fixture sha is 40 hex"),
            requested_ref: match revision {
                Revision::Ref(r) => Some(r.to_owned()),
                Revision::Head => None,
            },
        })
    }
}

/// A deterministic 40-hex fixture sha derived from a revision name.
fn sha_for(revision: &str) -> String {
    let mut out = String::new();
    for byte in revision.bytes().cycle().take(20) {
        write!(out, "{byte:02x}").expect("writing to a String cannot fail");
    }
    out
}

/// A gate that refuses named modules, so the rollback paths are reachable.
struct RefusingGate {
    refuse: Vec<String>,
}

impl SemanticGate for RefusingGate {
    fn inspect(&self, name: &ModuleName, _root: &Path) -> SemanticVerdict {
        if self.refuse.iter().any(|n| n == name.as_str()) {
            return SemanticVerdict {
                diagnostics: vec![Diagnostic {
                    severity: Severity::Error,
                    rule: "SEM-001".to_owned(),
                    message: "data_schema reference is outside the contract".to_owned(),
                }],
            };
        }
        SemanticVerdict::default()
    }
}

/// Write a module fixture directory with a `manifest.yaml` and a marker file.
fn write_module(root: &Path, name: &str, marker: &str) -> PathBuf {
    let dir = root.join(name);
    fs::create_dir_all(dir.join("artifacts")).expect("fixture dirs");
    fs::write(dir.join("manifest.yaml"), format!("name: {name}\n")).expect("manifest");
    fs::write(dir.join(".quoin-extract-complete"), "").expect("resolved git tree is complete");
    fs::write(dir.join("artifacts").join("marker.txt"), marker).expect("marker");
    dir
}

fn catalog_for_installed_module(root: &Path) -> quoin_catalog::Catalog {
    let document = ModuleDocument {
        root: root.display().to_string(),
        manifest: fs::read_to_string(root.join("manifest.yaml")).expect("module manifest"),
        template_files: Vec::new(),
    };
    build_catalog(&[document], &[]).expect("installed module builds a catalog")
}

struct Home {
    _root: tempfile::TempDir,
    paths: InstallPaths,
    fixtures: PathBuf,
}

fn home() -> Home {
    let root = tempfile::tempdir().expect("temp dir");
    let fixtures = root.path().join("fixtures");
    fs::create_dir_all(&fixtures).expect("fixtures dir");
    Home {
        paths: InstallPaths::for_home(&IxHome::new(root.path().join("ixhome"))),
        fixtures,
        _root: root,
    }
}

#[trace("FR-019-AC-1", "FR-019-AC-2", "FR-019-AC-4")]
#[test]
fn tc_381_280_install_lists_and_removes_a_path_module() {
    let h = home();
    let src = write_module(&h.fixtures, "spec-objects-business", "v1");
    let resolver = CountingResolver::new();
    let gate = PermissiveGate;
    let installer = ModuleInstaller::new(h.paths.clone(), &resolver, &gate, &NoPacks);

    let source = parse_source_arg(&format!("path:{}", src.display())).expect("path source");
    let outcome = installer.install_ad_hoc(&source).expect("install succeeds");
    assert_eq!(outcome.module.name.as_str(), "spec-objects-business");
    assert!(!outcome.replaced_previous);

    let target = h.paths.target_root.join("spec-objects-business");
    assert_eq!(
        fs::read_to_string(target.join("artifacts").join("marker.txt")).expect("copied"),
        "v1"
    );
    assert!(h.paths.registry_path.is_file());
    assert_eq!(
        installer
            .list()
            .expect("list")
            .iter()
            .map(|m| m.name.to_string())
            .collect::<Vec<_>>(),
        vec!["spec-objects-business".to_owned()]
    );

    let name = ModuleName::new("spec-objects-business").expect("legal name");
    installer
        .remove(std::slice::from_ref(&name))
        .expect("remove succeeds");
    assert_eq!(installer.list().expect("list").len(), 0);
    assert!(!target.exists());
    assert_eq!(
        installer
            .remove(std::slice::from_ref(&name))
            .expect_err("already removed")
            .code(),
        ModulesErrorCode::ModuleNotInstalled
    );
}

#[trace("FR-019-AC-2", "FR-019-AC-5")]
#[test]
fn tc_381_281_a_rejected_reinstall_restores_the_previous_version() {
    let h = home();
    let good = write_module(&h.fixtures, "mod", "good");
    let resolver = CountingResolver::new();
    let permissive = PermissiveGate;

    let source = parse_source_arg(&format!("path:{}", good.display())).expect("path source");
    ModuleInstaller::new(h.paths.clone(), &resolver, &permissive, &NoPacks)
        .install_ad_hoc(&source)
        .expect("first install");

    // Now offer a different tree under the same module name, and refuse it.
    let bad_root = h.fixtures.join("bad");
    let bad = write_module(&bad_root, "mod", "bad");
    let refusing = RefusingGate {
        refuse: vec!["mod".to_owned()],
    };
    let installer = ModuleInstaller::new(h.paths.clone(), &resolver, &refusing, &NoPacks);
    let bad_source = parse_source_arg(&format!("path:{}", bad.display())).expect("path source");
    let err = installer
        .install_ad_hoc(&bad_source)
        .expect_err("the gate refuses this module");

    match err {
        ModulesError::SemanticContractViolation { rollback, .. } => {
            assert_eq!(rollback, RollbackOutcome::NotAttempted);
        }
        other => panic!("expected a contract violation, got {other}"),
    }

    // The previous content, not the rejected content, is what is on disk.
    let target = h.paths.target_root.join("mod");
    assert_eq!(
        fs::read_to_string(target.join("artifacts").join("marker.txt")).expect("still installed"),
        "good",
        "a rejected reinstall must leave the previous version in place"
    );
    let registry = ModuleRegistry::read(&h.paths.registry_path).expect("registry");
    let entry = registry
        .find(&ModuleName::new("mod").expect("legal"))
        .expect("still registered");
    assert!(
        entry
            .resolved_path
            .contains(&good.to_string_lossy().to_string()),
        "the registry must point at the installed source, got {}",
        entry.resolved_path
    );
}

#[trace("FR-019-AC-2", "FR-019-AC-6")]
#[test]
fn tc_381_282_a_rejected_first_install_leaves_nothing_behind() {
    let h = home();
    let src = write_module(&h.fixtures, "mod", "bad");
    let resolver = CountingResolver::new();
    let refusing = RefusingGate {
        refuse: vec!["mod".to_owned()],
    };
    let installer = ModuleInstaller::new(h.paths.clone(), &resolver, &refusing, &NoPacks);
    let source = parse_source_arg(&format!("path:{}", src.display())).expect("path source");
    let err = installer
        .install_ad_hoc(&source)
        .expect_err("the gate refuses this module");
    assert!(err.to_string().contains("nothing was installed"), "{err}");
    match err {
        ModulesError::SemanticContractViolation { rollback, .. } => {
            assert_eq!(rollback, RollbackOutcome::NothingInstalled);
        }
        other => panic!("expected a contract violation, got {other}"),
    }
    let left = fs::read_dir(h.fixtures.with_file_name("ixhome"))
        .expect("the home of the lock file")
        .map(|entry| entry.expect("home entry").path())
        .collect::<Vec<_>>();
    assert_eq!(
        left,
        [h.paths.lock_path],
        "no registry file and no directory is left behind"
    );
}

/// Each path of a directory tree with its content, empty for a directory.
type Tree = Vec<(PathBuf, Vec<u8>)>;

/// The registry file and every file and directory of the modules directory.
fn installed_state(paths: &InstallPaths) -> (Option<Vec<u8>>, Tree) {
    let modules = module_store_snapshot(&paths.target_root)
        .into_iter()
        .map(|(path, content, _)| (path, content))
        .collect();
    (fs::read(&paths.registry_path).ok(), modules)
}

/// Refuse `source` over the installed version of `mod` and require that
/// nothing on disk changed, and that the message says so.
fn assert_refused_without_change(h: &Home, resolver: &CountingResolver, source: &Source) {
    let gate = RefusingGate {
        refuse: vec!["mod".to_owned()],
    };
    let before = installed_state(&h.paths);
    let error = ModuleInstaller::new(h.paths.clone(), resolver, &gate, &NoPacks)
        .install_ad_hoc(source)
        .expect_err("the gate refuses this module");
    let message = error.to_string();
    assert!(
        message.contains("the installed copy was left untouched"),
        "{message}"
    );
    match error {
        ModulesError::SemanticContractViolation { rollback, .. } => {
            assert_eq!(rollback, RollbackOutcome::NotAttempted);
        }
        other => panic!("expected a contract violation, got {other}"),
    }
    assert_eq!(installed_state(&h.paths), before);
}

#[trace("FR-019-AC-5")]
#[test]
fn tc_2546_020_a_refused_path_source_changes_nothing_when_the_previous_source_did() {
    let h = home();
    let source_dir = write_module(&h.fixtures, "mod", "good");
    let resolver = CountingResolver::new();
    let path = |dir: &Path| Source::Path {
        path: dir.to_string_lossy().into_owned(),
    };
    ModuleInstaller::new(h.paths.clone(), &resolver, &PermissiveGate, &NoPacks)
        .install_ad_hoc(&path(&source_dir))
        .expect("first install");

    // The folder that the installed version came from now holds the refused one.
    write_module(&h.fixtures, "mod", "bad");
    fs::write(source_dir.join("added.yaml"), "").expect("added file");
    assert_refused_without_change(&h, &resolver, &path(&source_dir));

    // It is gone, and the refused version comes from somewhere else.
    fs::remove_dir_all(&source_dir).expect("previous source removed");
    let other = write_module(&h.fixtures.join("other"), "mod", "bad");
    assert_refused_without_change(&h, &resolver, &path(&other));
    assert_eq!(
        fs::read_to_string(h.paths.target_root.join("mod/artifacts/marker.txt"))
            .expect("still installed"),
        "good"
    );
}

/// Refuses every module, and names a file of the copy it was given.
struct PathReportingGate;

impl SemanticGate for PathReportingGate {
    fn inspect(&self, _name: &ModuleName, root: &Path) -> SemanticVerdict {
        SemanticVerdict {
            diagnostics: vec![Diagnostic {
                severity: Severity::Error,
                rule: "SEM-001".to_owned(),
                message: format!("{} is refused", root.join("manifest.yaml").display()),
            }],
        }
    }
}

#[trace("FR-019-AC-5", "FR-019-AC-6")]
#[test]
fn tc_2546_022_a_refusal_names_the_source_and_claims_only_what_is_on_disk() {
    let h = home();
    let source_dir = write_module(&h.fixtures, "mod", "good");
    let source = Source::Path {
        path: source_dir.to_string_lossy().into_owned(),
    };
    let resolver = CountingResolver::new();
    ModuleInstaller::new(h.paths.clone(), &resolver, &PermissiveGate, &NoPacks)
        .install_ad_hoc(&source)
        .expect("first install");
    // Registered, but its folder is gone.
    fs::remove_dir_all(h.paths.target_root.join("mod")).expect("module folder removed");

    let message = ModuleInstaller::new(h.paths.clone(), &resolver, &PathReportingGate, &NoPacks)
        .install_ad_hoc(&source)
        .expect_err("the gate refuses this module")
        .to_string();
    let refused = source_dir.canonicalize().unwrap().join("manifest.yaml");
    assert!(
        message.contains(&format!("{} is refused", refused.display())),
        "{message}"
    );
    assert!(!message.contains(".quoin-install"), "{message}");
    assert!(message.contains("nothing was installed"), "{message}");
}

#[trace("FR-019-AC-5")]
#[test]
fn tc_2546_021_a_refused_git_source_does_not_fetch_the_previous_version_again() {
    const URL: &str = "https://github.com/agent-ix/fixture.git";
    let h = home();
    let good = write_module(&h.fixtures.join("v1"), "mod", "good");
    let bad = write_module(&h.fixtures.join("v2"), "mod", "bad");
    let source = |revision: &str| Source::Git {
        url: URL.to_owned(),
        r#ref: Some(revision.to_owned()),
    };
    ModuleInstaller::new(
        h.paths.clone(),
        &CountingResolver::new().serving(URL, "v1", good),
        &PermissiveGate,
        &NoPacks,
    )
    .install_ad_hoc(&source("v1"))
    .expect("first install");

    // This remote no longer has the installed revision.
    let resolver = CountingResolver::new().serving(URL, "v2", bad);
    assert_refused_without_change(&h, &resolver, &source("v2"));
    assert_eq!(resolver.calls(), 1, "only the refused revision is resolved");
}

fn git_manifest(name: &str, r#ref: &str) -> MarketplaceManifest {
    MarketplaceManifest {
        schema_version: 1,
        name: Some("test-set".to_owned()),
        entries: vec![MarketplaceEntry {
            name: ModuleName::new(name).expect("legal name"),
            source: Source::Github {
                repo: "agent-ix/fixture".to_owned(),
                r#ref: Some(r#ref.to_owned()),
            },
            default_enabled: None,
            path: None,
            follows_release: None,
        }],
    }
}

#[trace(
    "FR-019-AC-2",
    "NFR-001-M-1",
    "NFR-001-M-2",
    "FR-099-AC-4",
    "FR-099-CON-3"
)]
#[test]
fn tc_381_283_a_settled_lazy_reconcile_performs_no_network_io() {
    let h = home();
    let tree = h.fixtures.join("repo");
    fs::create_dir_all(tree.join("nested/artifacts")).expect("nested fixture dirs");
    fs::write(tree.join(".quoin-extract-complete"), "").expect("resolved git tree is complete");
    fs::write(
        tree.join("nested/manifest.yaml"),
        "name: mod\nversion: 1.0.0\nartifact_types:\n  - name: FR\n",
    )
    .expect("fixture declares a catalog artifact");
    fs::write(tree.join("nested/artifacts/marker.txt"), "v1").expect("artifact fixture");
    let resolver =
        CountingResolver::new().serving("https://github.com/agent-ix/fixture.git", "v1.0.0", tree);
    let gate = PermissiveGate;
    let installer = ModuleInstaller::new(h.paths.clone(), &resolver, &gate, &NoPacks);
    let manifest = MarketplaceManifest {
        schema_version: 1,
        name: Some("test-set".to_owned()),
        entries: vec![MarketplaceEntry {
            name: ModuleName::new("mod").expect("legal name"),
            source: Source::Git {
                url: "https://github.com/agent-ix/fixture.git".to_owned(),
                r#ref: Some("v1.0.0".to_owned()),
            },
            default_enabled: None,
            path: Some("nested".to_owned()),
            follows_release: None,
        }],
    };

    let first = ensure_defaults(&manifest, &installer).expect("first reconcile");
    assert_eq!(
        first.installed,
        vec![ModuleName::new("mod").expect("legal")]
    );
    assert_eq!(resolver.calls(), 1, "the first reconcile must fetch");
    let installed_root = h.paths.target_root.join("mod");
    let first_catalog = catalog_for_installed_module(&installed_root);
    assert_eq!(first_catalog.entries.len(), 1);
    assert_eq!(first_catalog.entries[0].name, "FR");

    let store_before_second = module_store_snapshot(&h.paths.target_root);
    let second = ensure_defaults(&manifest, &installer).expect("second reconcile");
    assert_eq!(
        second.unchanged,
        vec![ModuleName::new("mod").expect("legal")]
    );
    assert!(!second.touched_network());
    assert_eq!(
        resolver.calls(),
        1,
        "a settled lazy reconcile must not resolve anything — it runs before \
         every catalog read"
    );
    assert_eq!(
        catalog_for_installed_module(&installed_root),
        first_catalog,
        "a second reconcile preserves the non-empty catalog from the materialized module root"
    );
    assert_eq!(
        module_store_snapshot(&h.paths.target_root),
        store_before_second,
        "settled reconcile causes no module-store file, content, or timestamp mutation"
    );
}

fn module_store_snapshot(root: &Path) -> Vec<(PathBuf, Vec<u8>, std::time::SystemTime)> {
    fn collect(
        root: &Path,
        current: &Path,
        files: &mut Vec<(PathBuf, Vec<u8>, std::time::SystemTime)>,
    ) {
        let mut entries = fs::read_dir(current)
            .expect("module store directory is readable")
            .map(|entry| entry.expect("module store entry is readable").path())
            .collect::<Vec<_>>();
        entries.sort();
        for path in entries {
            let metadata = fs::metadata(&path).expect("module store metadata is readable");
            if metadata.is_dir() {
                files.push((
                    path.strip_prefix(root)
                        .expect("path is under store root")
                        .to_path_buf(),
                    Vec::new(),
                    metadata.modified().expect("modification time is available"),
                ));
                collect(root, &path, files);
            } else {
                files.push((
                    path.strip_prefix(root)
                        .expect("path is under store root")
                        .to_path_buf(),
                    fs::read(&path).expect("module-store file is readable"),
                    metadata.modified().expect("modification time is available"),
                ));
            }
        }
    }

    let mut files = Vec::new();
    collect(root, root, &mut files);
    files
}

#[trace("FR-212-AC-8")]
#[test]
fn tc_212_008_ensure_defaults_updates_an_installed_module_to_a_newer_pin() {
    let h = home();
    let older = write_module(&h.fixtures.join("older"), "mod", "older");
    let pinned = write_module(&h.fixtures.join("pinned"), "mod", "pinned");
    let resolver = CountingResolver::new()
        .serving("https://github.com/agent-ix/fixture.git", "v1.0.0", older)
        .serving("https://github.com/agent-ix/fixture.git", "v2.0.0", pinned);
    let gate = PermissiveGate;
    let installer = ModuleInstaller::new(h.paths.clone(), &resolver, &gate, &NoPacks);

    ensure_defaults(&git_manifest("mod", "v1.0.0"), &installer).expect("install old pin");
    let updated = ensure_defaults(&git_manifest("mod", "v2.0.0"), &installer)
        .expect("ensure current pin updates an older installed release");
    assert_eq!(
        updated.updated,
        vec![ModuleName::new("mod").expect("legal module name")]
    );
    assert_eq!(resolver.calls(), 2, "the new pin is resolved once");

    let registry = ModuleRegistry::read(&h.paths.registry_path).expect("registry is readable");
    let module = registry
        .find(&ModuleName::new("mod").expect("legal module name"))
        .expect("module remains installed");
    assert_eq!(module.r#ref.as_deref(), Some("v2.0.0"));
    assert_eq!(
        fs::read_to_string(h.paths.target_root.join("mod/artifacts/marker.txt"))
            .expect("pinned module artifact is present"),
        "pinned"
    );

    let second = ensure_defaults(&git_manifest("mod", "v2.0.0"), &installer)
        .expect("a module at the pin remains installed");
    assert_eq!(
        second.unchanged,
        vec![ModuleName::new("mod").expect("legal module name")]
    );
    assert_eq!(resolver.calls(), 2, "the matching pin needs no fetch");
}

#[trace("FR-212-AC-8")]
#[test]
fn ensure_defaults_leaves_a_newer_semantic_release_unchanged() {
    let h = home();
    let newer = write_module(&h.fixtures.join("newer"), "mod", "newer");
    let resolver =
        CountingResolver::new().serving("https://github.com/agent-ix/fixture.git", "v3.0.0", newer);
    let gate = PermissiveGate;
    let installer = ModuleInstaller::new(h.paths.clone(), &resolver, &gate, &NoPacks);

    ensure_defaults(&git_manifest("mod", "v3.0.0"), &installer).expect("install newer release");
    let result = ensure_defaults(&git_manifest("mod", "v2.0.0"), &installer)
        .expect("a newer semantic release remains installed");

    assert_eq!(
        result.unchanged,
        vec![ModuleName::new("mod").expect("legal module name")]
    );
    assert_eq!(resolver.calls(), 1, "a newer release is not re-resolved");
    let registry = ModuleRegistry::read(&h.paths.registry_path).expect("registry is readable");
    assert_eq!(
        registry
            .find(&ModuleName::new("mod").expect("legal module name"))
            .and_then(|module| module.r#ref.as_deref()),
        Some("v3.0.0")
    );
}

#[trace("FR-212-AC-8")]
#[test]
fn ensure_defaults_repairs_an_incomparable_installed_ref() {
    let h = home();
    let older = write_module(&h.fixtures.join("older"), "mod", "older");
    let pinned = write_module(&h.fixtures.join("pinned"), "mod", "pinned");
    let resolver = CountingResolver::new()
        .serving("https://github.com/agent-ix/fixture.git", "v1.0.0", older)
        .serving("https://github.com/agent-ix/fixture.git", "v2.0.0", pinned);
    let gate = PermissiveGate;
    let installer = ModuleInstaller::new(h.paths.clone(), &resolver, &gate, &NoPacks);

    ensure_defaults(&git_manifest("mod", "v1.0.0"), &installer).expect("install old pin");
    let mut registry = ModuleRegistry::read(&h.paths.registry_path).expect("registry is readable");
    registry.plugins[0].r#ref = Some("main".to_owned());
    registry
        .write(&h.paths.registry_path)
        .expect("write incomparable ref");

    let result = ensure_defaults(&git_manifest("mod", "v2.0.0"), &installer)
        .expect("an incomparable ref is repaired to the pin");
    assert_eq!(
        result.updated,
        vec![ModuleName::new("mod").expect("legal module name")]
    );
    assert_eq!(resolver.calls(), 2);
    let registry = ModuleRegistry::read(&h.paths.registry_path).expect("registry is readable");
    assert_eq!(
        registry
            .find(&ModuleName::new("mod").expect("legal module name"))
            .and_then(|module| module.r#ref.as_deref()),
        Some("v2.0.0")
    );
}

/// The install may be a person's choice, so only removing it moves it to the commit.
#[trace("FR-212-AC-15")]
#[test]
fn ensure_defaults_leaves_an_install_that_a_commit_pin_cannot_be_compared_with() {
    let h = home();
    let commit = "a".repeat(40);
    let release = write_module(&h.fixtures.join("release"), "mod", "release");
    let pinned = write_module(&h.fixtures.join("pinned"), "mod", "pinned");
    let resolver = CountingResolver::new()
        .serving("https://github.com/agent-ix/fixture.git", "v1.0.0", release)
        .serving("https://github.com/agent-ix/fixture.git", &commit, pinned);
    let gate = PermissiveGate;
    let installer = ModuleInstaller::new(h.paths.clone(), &resolver, &gate, &NoPacks);
    let name = ModuleName::new("mod").expect("legal module name");
    let marker = || fs::read_to_string(h.paths.target_root.join("mod/artifacts/marker.txt"));

    ensure_defaults(&git_manifest("mod", "v1.0.0"), &installer).expect("install a release");
    let kept = ensure_defaults(&git_manifest("mod", &commit), &installer)
        .expect("a commit pin leaves the release");
    assert_eq!(kept.unchanged, vec![name.clone()]);
    assert_eq!(resolver.calls(), 1, "the commit is not resolved");
    assert_eq!(marker().expect("module artifact is present"), "release");

    installer
        .remove(std::slice::from_ref(&name))
        .expect("the module is removed");
    let moved = ensure_defaults(&git_manifest("mod", &commit), &installer)
        .expect("a missing module is installed at the commit");
    assert_eq!(moved.installed, vec![name]);
    assert_eq!(marker().expect("module artifact is present"), "pinned");

    let back = ensure_defaults(&git_manifest("mod", "v1.0.0"), &installer)
        .expect("a release pin replaces the commit");
    assert!(back.touched_network());
    assert_eq!(marker().expect("module artifact is present"), "release");
}

#[trace("FR-212-AC-17")]
#[test]
fn ensure_defaults_moves_a_release_that_the_pinned_commit_contains() {
    let h = home();
    let commit = "a".repeat(40);
    let old = write_module(&h.fixtures.join("old"), "mod", "old");
    let newer = write_module(&h.fixtures.join("newer"), "mod", "newer");
    let pinned = write_module(&h.fixtures.join("pinned"), "mod", "pinned");
    let url = "https://github.com/agent-ix/fixture.git";
    let resolver = CountingResolver::new()
        .serving(url, "v1.0.0", old)
        .serving(url, "v1.2.0", newer)
        .serving(url, &commit, pinned);
    let gate = PermissiveGate;
    let installer = ModuleInstaller::new(h.paths.clone(), &resolver, &gate, &NoPacks);
    let name = ModuleName::new("mod").expect("legal module name");
    let marker = || fs::read_to_string(h.paths.target_root.join("mod/artifacts/marker.txt"));
    let mut manifest = git_manifest("mod", &commit);
    manifest.entries[0].follows_release = Some("v1.1.0".to_owned());

    ensure_defaults(&git_manifest("mod", "v1.2.0"), &installer).expect("install a newer release");
    let kept = ensure_defaults(&manifest, &installer).expect("a newer release stays");
    assert_eq!(kept.unchanged, vec![name.clone()]);
    assert_eq!(marker().expect("module artifact is present"), "newer");

    installer
        .remove(std::slice::from_ref(&name))
        .expect("the module is removed");
    ensure_defaults(&git_manifest("mod", "v1.0.0"), &installer).expect("install an old release");
    let lazy = reconcile(&manifest, &installer, ReconcileMode::Lazy).expect("lazy reconcile");
    assert_eq!(lazy.unchanged, vec![name.clone()]);
    let moved = ensure_defaults(&manifest, &installer).expect("the old release is moved");
    assert_eq!(moved.updated, vec![name.clone()]);
    assert_eq!(marker().expect("module artifact is present"), "pinned");
    let calls = resolver.calls();
    let settled = ensure_defaults(&manifest, &installer).expect("the pin is settled");
    assert_eq!(settled.unchanged, vec![name]);
    assert_eq!(resolver.calls(), calls, "the matching pin needs no fetch");
}

/// Each of these is a module that a person installed under the name of a default
/// one, at a ref that would make a default module lag.
#[trace("FR-212-AC-18")]
#[test]
fn no_reconcile_replaces_a_module_that_a_person_installed_from_another_source() {
    let local = tempfile::tempdir().expect("local tempdir");
    let own = write_module(local.path(), "mod", "own");
    let git = |url: &str, path: &str| Source::GitSubdir {
        url: url.to_owned(),
        path: path.to_owned(),
        r#ref: Some("v0.1.0".to_owned()),
    };
    let sources = [
        Source::Path {
            path: own.display().to_string(),
        },
        git("someone/fixture", "module"),
        git("agent-ix/fixture", "other"),
    ];
    let commit = "a".repeat(40);
    for source in &sources {
        for (pin, follows) in [("v2.0.0", None), (commit.as_str(), Some("v2.0.0"))] {
            let h = home();
            let default = write_module(&h.fixtures.join("default"), "mod", "default");
            let resolver = CountingResolver::new()
                .serving("https://github.com/someone/fixture.git", "v0.1.0", &own)
                .serving("https://github.com/agent-ix/fixture.git", "v0.1.0", &own)
                .serving("https://github.com/agent-ix/fixture.git", pin, default);
            let gate = PermissiveGate;
            let installer = ModuleInstaller::new(h.paths.clone(), &resolver, &gate, &NoPacks);
            installer
                .install_ad_hoc(source)
                .expect("a person installs it");
            // Installs of an early Quoin have no marker.
            let marker = h.paths.target_root.join("mod/.quoin-materialize-complete");
            if marker.is_file() {
                fs::remove_file(marker).expect("the marker is removed");
            }
            let registry = fs::read(&h.paths.registry_path).expect("registry");
            let calls = resolver.calls();

            let mut manifest = git_manifest("mod", pin);
            manifest.entries[0].source = Source::GitSubdir {
                url: "agent-ix/fixture".to_owned(),
                path: "module".to_owned(),
                r#ref: Some(pin.to_owned()),
            };
            manifest.entries[0].follows_release = follows.map(str::to_owned);
            for mode in [ReconcileMode::Lazy, ReconcileMode::Pinned] {
                let report = reconcile(&manifest, &installer, mode).expect("reconcile");
                assert_eq!(report.unchanged.len(), 1, "{source:?} {pin} {mode:?}");
            }
            assert_eq!(resolver.calls(), calls, "{source:?} {pin}");
            assert_eq!(
                fs::read(&h.paths.registry_path).expect("registry"),
                registry,
                "{source:?} {pin}"
            );
            assert_eq!(
                fs::read_to_string(h.paths.target_root.join("mod/artifacts/marker.txt"))
                    .expect("module artifact is present"),
                "own",
                "{source:?} {pin}"
            );
        }
    }
}

#[trace("FR-099-AC-11")]
#[test]
fn tc_1915_lazy_reconcile_reinstalls_a_partial_materialized_module_root() {
    let h = home();
    let tree = write_module(&h.fixtures, "mod", "v1");
    let resolver =
        CountingResolver::new().serving("https://github.com/agent-ix/fixture.git", "v1.0.0", tree);
    let gate = PermissiveGate;
    let installer = ModuleInstaller::new(h.paths.clone(), &resolver, &gate, &NoPacks);
    let manifest = MarketplaceManifest {
        schema_version: 1,
        name: Some("test-set".to_owned()),
        entries: vec![MarketplaceEntry {
            name: ModuleName::new("mod").expect("legal name"),
            source: Source::GitSubdir {
                url: "https://github.com/agent-ix/fixture.git".to_owned(),
                path: "module".to_owned(),
                r#ref: Some("v1.0.0".to_owned()),
            },
            default_enabled: None,
            path: None,
            follows_release: None,
        }],
    };

    ensure_defaults(&manifest, &installer).expect("initial reconcile installs the module");
    let installed_root = h.paths.target_root.join("mod");
    fs::remove_file(installed_root.join(".quoin-materialize-complete"))
        .expect("simulate an interrupted git-subdir root");

    let repaired = ensure_defaults(&manifest, &installer).expect("partial root is re-resolved");
    assert_eq!(
        repaired.updated,
        vec![ModuleName::new("mod").expect("legal")]
    );
    assert_eq!(
        resolver.calls(),
        2,
        "partial roots must not take the lazy fast path"
    );
    assert!(
        installed_root.join(".quoin-materialize-complete").is_file(),
        "the complete-tree marker returns after replacement"
    );
}

#[trace("FR-019-AC-2")]
#[test]
fn tc_381_284_sync_mode_re_resolves_an_installed_module() {
    let h = home();
    let v1 = write_module(&h.fixtures, "mod", "v1");
    let resolver =
        CountingResolver::new().serving("https://github.com/agent-ix/fixture.git", "v1.0.0", v1);
    let gate = PermissiveGate;
    let installer = ModuleInstaller::new(h.paths.clone(), &resolver, &gate, &NoPacks);

    ensure_defaults(&git_manifest("mod", "v1.0.0"), &installer).expect("install v1");
    assert_eq!(resolver.calls(), 1);

    let synced = reconcile(
        &git_manifest("mod", "v1.0.0"),
        &installer,
        ReconcileMode::Sync,
    )
    .expect("sync reconcile");
    assert_eq!(
        resolver.calls(),
        2,
        "sync resolves even an installed module"
    );
    assert_eq!(synced.updated, vec![ModuleName::new("mod").expect("legal")]);
}

#[trace("FR-019-AC-2")]
#[test]
fn tc_381_285_a_disabled_entry_is_skipped_and_never_resolved() {
    let h = home();
    let resolver = CountingResolver::new();
    let gate = PermissiveGate;
    let installer = ModuleInstaller::new(h.paths.clone(), &resolver, &gate, &NoPacks);
    let mut manifest = git_manifest("mod", "v1.0.0");
    manifest.entries[0].default_enabled = Some(false);

    let report = ensure_defaults(&manifest, &installer).expect("reconcile");
    assert_eq!(report.skipped, vec![ModuleName::new("mod").expect("legal")]);
    assert_eq!(resolver.calls(), 0);
}

#[trace("FR-019-AC-2")]
#[test]
fn tc_381_287_an_entry_with_no_ref_settles_by_name_and_does_no_further_io() {
    let h = home();
    let tree = write_module(&h.fixtures, "mod", "v1");
    let resolver =
        CountingResolver::new().serving("https://github.com/agent-ix/fixture.git", "HEAD", tree);
    let gate = PermissiveGate;
    let installer = ModuleInstaller::new(h.paths.clone(), &resolver, &gate, &NoPacks);
    let mut manifest = git_manifest("mod", "unused");
    if let Source::Github { r#ref, .. } = &mut manifest.entries[0].source {
        *r#ref = None;
    }

    ensure_defaults(&manifest, &installer).expect("first reconcile");
    let second = ensure_defaults(&manifest, &installer).expect("second reconcile");
    assert_eq!(
        second.unchanged,
        vec![ModuleName::new("mod").expect("legal")]
    );
    assert_eq!(resolver.calls(), 1, "the default branch is resolved once");
}
