// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Reconciling the default module set (quoin#381, FR-019).
//!
//! Ports `reconcile` from `@agent-ix/ts-plugin-kit` plus `ensureDefaultModules`
//! from `src/modules.ts`. The lazy path skips installed modules; the pinned
//! path also updates installed modules whose refs lag the current CLI pins.

use crate::error::ModulesError;
use crate::ids::ModuleName;
use crate::install::{MATERIALIZED_MARKER, ModuleInstaller};
use crate::lag::lagging_modules;
use crate::manifest::MarketplaceManifest;
use crate::registry::ModuleRegistry;
use ix_trace_rs::implements;

/// How hard reconcile should look.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ReconcileMode {
    /// Install only what is missing; zero git when settled.
    #[default]
    Lazy,
    /// Re-resolve every entry, so the default branch picks up new commits.
    Sync,
    /// Re-resolve installed entries older than or incomparable with the releases
    /// that pin them.
    Pinned,
}

/// What one reconcile did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReconcileReport {
    /// Entries installed for the first time.
    pub installed: Vec<ModuleName>,
    /// Entries already installed; no network was used.
    pub unchanged: Vec<ModuleName>,
    /// Entries re-installed by a sync or because their installed refs lagged.
    pub updated: Vec<ModuleName>,
    /// Entries skipped because `defaultEnabled` is `false`.
    pub skipped: Vec<ModuleName>,
}

impl ReconcileReport {
    /// Whether any entry required a fetch.
    #[must_use]
    pub fn touched_network(&self) -> bool {
        !self.installed.is_empty() || !self.updated.is_empty()
    }
}

/// Reconcile `manifest` into the installer's home.
///
/// # Errors
/// The entries to install or update are installed together. The first failure
/// is returned, and then none of them is installed.
#[implements("FR-017-AC-4")]
#[implements("FR-099-AC-11")]
#[implements("FR-212-AC-8")]
#[implements("FR-212-AC-15")]
#[implements("FR-212-AC-17", "FR-212-AC-18")]
#[implements("NFR-001-M-2")]
pub fn reconcile(
    manifest: &MarketplaceManifest,
    installer: &ModuleInstaller<'_>,
    mode: ReconcileMode,
) -> Result<ReconcileReport, ModulesError> {
    manifest.validate()?;
    let mut report = ReconcileReport::default();
    let registry = ModuleRegistry::read(&installer.paths().registry_path)?;
    let lagging: std::collections::HashSet<_> = if mode == ReconcileMode::Pinned {
        lagging_modules(manifest, &registry)
            .into_iter()
            .filter(|lag| lag.kind.is_replaced())
            .map(|lag| lag.name)
            .collect()
    } else {
        std::collections::HashSet::new()
    };

    // One install for all of them: the gate judges each beside the recorded
    // modules that the install does not replace, and refuses one without files.
    let mut wanted = Vec::new();
    for entry in &manifest.entries {
        if !entry.is_enabled() {
            report.skipped.push(entry.name.clone());
            continue;
        }
        let existing = registry.find(&entry.name);
        let target = entry.name.dir_under(&installer.paths().target_root);
        let materialized = existing.is_some_and(|installed| {
            // A person installed a module from another source, so it is not
            // replaced by the default one for want of the marker.
            let source_complete = installed.source.git_url().is_none()
                || target.join(MATERIALIZED_MARKER).is_file()
                || !installed.source.is_same_place(&entry.source);
            target.is_dir()
                && target.join("manifest.yaml").is_file()
                && source_complete
                && !installed.target_path.is_empty()
        });

        if materialized
            && (mode == ReconcileMode::Lazy
                || (mode == ReconcileMode::Pinned && !lagging.contains(&entry.name)))
        {
            report.unchanged.push(entry.name.clone());
            continue;
        }

        wanted.push(entry);
    }
    for outcome in installer.install_defaults(&wanted)? {
        if outcome.replaced_previous {
            report.updated.push(outcome.module.name);
        } else {
            report.installed.push(outcome.module.name);
        }
    }
    Ok(report)
}

/// Reconcile the committed default module set against its pinned releases.
///
/// Idempotent and, once installed at the pins, does no git. Installed modules
/// whose refs are older than or incomparable with their semantic-version pins
/// are updated, and so are releases that a commit pin contains. A module at another
/// ref than its commit pin, or from another source, stays as it is.
///
/// # Errors
/// As [`reconcile`].
#[implements("FR-212-AC-8", "FR-212-AC-17")]
pub fn ensure_defaults(
    manifest: &MarketplaceManifest,
    installer: &ModuleInstaller<'_>,
) -> Result<ReconcileReport, ModulesError> {
    reconcile(manifest, installer, ReconcileMode::Pinned)
}
