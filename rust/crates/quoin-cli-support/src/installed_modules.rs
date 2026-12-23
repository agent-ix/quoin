// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The default module set, the install registry, and the modules whose files are
//! not there (FR-212, FR-283).

use std::collections::BTreeMap;

use ix_trace_rs::implements;
use quoin_core::protocol::{Diagnostic, Response};
use quoin_modules::{
    MarketplaceManifest, MissingModule, ModuleRegistry, ModulesErrorCode, gone_modules,
    uninstalled_defaults,
};
use quoin_quire::{ModuleSelection, ScopeRoot};

/// The manifest of the default modules that this build pins.
pub const DEFAULT_MODULES: &str = include_str!("../../../../default-modules.yaml");

/// What this build pins beside what the machine has installed.
#[derive(Debug, Clone)]
pub struct InstalledModules {
    /// The default modules that this build pins.
    pub manifest: MarketplaceManifest,
    /// The install registry.
    pub registry: ModuleRegistry,
}

impl InstalledModules {
    /// Read the registry through `modules.list`.
    ///
    /// # Errors
    ///
    /// Returns an error if the registry or the default manifest cannot be read.
    pub fn read(
        operation: impl FnOnce(&str, &serde_json::Value) -> Result<Response, String>,
    ) -> Result<Self, String> {
        let listed = operation("modules.list", &serde_json::json!({}))?;
        if !listed.outcome.carries_payload() {
            return Err("modules.list failed while checking the installed modules".to_owned());
        }
        let plugins = listed
            .payload
            .get("modules")
            .cloned()
            .ok_or_else(|| "modules.list did not return modules".to_owned())?;
        Ok(Self {
            registry: ModuleRegistry {
                schema_version: 1,
                plugins: serde_json::from_value(plugins).map_err(|error| error.to_string())?,
            },
            manifest: MarketplaceManifest::from_yaml(DEFAULT_MODULES)
                .map_err(|error| error.to_string())?,
        })
    }

    /// One diagnostic for each recorded module whose files are gone and that is not
    /// among the `loaded` ones.
    #[must_use]
    #[implements("FR-212-AC-9", "FR-212-AC-11", "FR-283-AC-1", "FR-283-AC-8")]
    pub fn gone(&self, loaded: &[String]) -> Vec<Diagnostic> {
        missing(gone_modules(&self.manifest, &self.registry), loaded)
    }

    /// One diagnostic for each enabled default module that is not installed and not
    /// among the `loaded` ones.
    #[must_use]
    #[implements("FR-212-AC-10", "FR-212-AC-12")]
    pub fn uninstalled(&self, loaded: &[String]) -> Vec<Diagnostic> {
        missing(uninstalled_defaults(&self.manifest, &self.registry), loaded)
    }

    /// The enabled default modules that are not among the `loaded` ones.
    #[must_use]
    pub fn defaults_not_loaded(&self, loaded: &[String]) -> Vec<String> {
        self.manifest
            .enabled_entries()
            .map(|entry| entry.name.to_string())
            .filter(|name| !loaded.contains(name))
            .collect()
    }
}

/// The names of the modules that the engine finds by itself, or none when it cannot
/// load them.
#[must_use]
pub fn engine_modules() -> Vec<String> {
    let registry = ScopeRoot::open(".")
        .and_then(|scope| ModuleSelection::Ambient.resolve(&scope, &mut Vec::new()));
    registry.map_or_else(
        |_| Vec::new(),
        |registry| registry.module_names().map(str::to_owned).collect(),
    )
}

/// A failed check of the installed modules, for a command that does not fail on
/// its account.
#[must_use]
pub fn unchecked(detail: &str) -> Diagnostic {
    Diagnostic {
        code: ModulesErrorCode::RegistryUnreadable.as_str().to_owned(),
        message: format!("could not check the installed modules: {detail}"),
        context: BTreeMap::new(),
    }
}

fn missing(modules: Vec<MissingModule>, loaded: &[String]) -> Vec<Diagnostic> {
    modules
        .into_iter()
        .filter(|module| !loaded.iter().any(|name| name == module.name.as_str()))
        .map(|module| {
            let MissingModule {
                name,
                recorded_folder,
                is_default,
            } = module;
            let kind = if is_default { "default " } else { "" };
            let install = if is_default {
                "`quoin module ensure-defaults`"
            } else {
                "`quoin module install` with its source"
            };
            let mut context = BTreeMap::from([("module".to_owned(), name.to_string())]);
            let message = match recorded_folder {
                Some(folder) => {
                    let message = format!(
                        "{kind}module {name} is recorded as installed, but {folder} holds no manifest.yaml, so nothing that it defines is checked; run {install} to install it again, or `quoin module remove {name}` if you do not want it"
                    );
                    context.insert("folder".to_owned(), folder);
                    message
                }
                None => format!(
                    "{kind}module {name} is not installed; run {install} to install it. If you removed it on purpose, exit code 1 is expected here; `quoin evidence audit --strict` does not fail because of it, unless no other module recognizes the criteria of your project"
                ),
            };
            Diagnostic {
                code: ModulesErrorCode::ModuleMissing.as_str().to_owned(),
                message,
                context,
            }
        })
        .collect()
}
