// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Finding modules whose files are not there (FR-212).
//!
//! The install registry says what was installed, and the folder says what is.
//! `quoin module remove` drops both, so a record without files is an install that
//! broke, and not a module that a person removed.

use std::path::Path;

use ix_trace_rs::implements;

use crate::ids::ModuleName;
use crate::manifest::MarketplaceManifest;
use crate::registry::{InstalledModule, ModuleRegistry};

/// One module whose files are not there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissingModule {
    /// The module's name.
    pub name: ModuleName,
    /// The folder that the registry records, or `None` when the module was not
    /// installed.
    pub recorded_folder: Option<String>,
    /// Whether the module is an enabled entry of the default set.
    pub is_default: bool,
}

/// Whether the recorded folder of a module holds a manifest.
fn has_files(module: &InstalledModule) -> bool {
    Path::new(&module.target_path)
        .join("manifest.yaml")
        .is_file()
}

/// Every recorded module whose folder holds no `manifest.yaml`, in registry order.
#[must_use]
#[implements("FR-212-AC-9", "FR-212-AC-11", "FR-283-AC-1")]
pub fn gone_modules(
    manifest: &MarketplaceManifest,
    registry: &ModuleRegistry,
) -> Vec<MissingModule> {
    let gone = registry.plugins.iter().filter(|module| !has_files(module));
    gone.map(|module| MissingModule {
        name: module.name.clone(),
        recorded_folder: Some(module.target_path.clone()),
        is_default: manifest
            .enabled_entries()
            .any(|entry| entry.name == module.name),
    })
    .collect()
}

/// Every enabled default module that the registry does not record, in manifest
/// order.
#[must_use]
#[implements("FR-212-AC-10")]
pub fn uninstalled_defaults(
    manifest: &MarketplaceManifest,
    registry: &ModuleRegistry,
) -> Vec<MissingModule> {
    let unrecorded = manifest
        .enabled_entries()
        .filter(|entry| registry.find(&entry.name).is_none());
    unrecorded
        .map(|entry| MissingModule {
            name: entry.name.clone(),
            recorded_folder: None,
            is_default: true,
        })
        .collect()
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    reason = "in a test, a panic IS the failure report"
)]
mod tests {
    use ix_trace_rs::trace;

    use super::{MissingModule, gone_modules, uninstalled_defaults};
    use crate::ids::ModuleName;
    use crate::manifest::MarketplaceManifest;
    use crate::registry::ModuleRegistry;

    fn manifest() -> MarketplaceManifest {
        MarketplaceManifest::from_yaml(
            "schemaVersion: 1\nentries:\n  - name: iso\n    source: { type: path, path: /iso }\n  - name: process\n    source: { type: path, path: /process }\n  - name: off\n    defaultEnabled: false\n    source: { type: path, path: /off }\n",
        )
        .unwrap()
    }

    fn missing(name: &str, folder: Option<&str>, is_default: bool) -> MissingModule {
        MissingModule {
            name: ModuleName::new(name).unwrap(),
            recorded_folder: folder.map(str::to_owned),
            is_default,
        }
    }

    #[trace("FR-212-AC-9", "FR-212-AC-10", "FR-212-AC-11")]
    #[test]
    fn a_record_without_files_is_gone_and_a_default_without_a_record_is_uninstalled() {
        let home = tempfile::tempdir().unwrap();
        let folder = |name: &str| home.path().join(name).to_str().unwrap().to_owned();
        std::fs::create_dir_all(folder("kept")).unwrap();
        std::fs::write(home.path().join("kept/manifest.yaml"), "name: kept\n").unwrap();
        // A folder without a manifest holds no module.
        std::fs::create_dir_all(folder("own")).unwrap();
        let record = |name: &str| {
            serde_json::json!({
                "name": name, "source": { "type": "path", "path": "/source" },
                "resolvedPath": "/source", "targetPath": folder(name),
                "installedAt": "2026-01-01T00:00:00Z",
            })
        };
        let registry: ModuleRegistry = serde_json::from_value(serde_json::json!({
            "schemaVersion": 1, "plugins": [record("process"), record("kept"), record("own")],
        }))
        .unwrap();

        assert_eq!(
            gone_modules(&manifest(), &registry),
            [
                missing("process", Some(&folder("process")), true),
                missing("own", Some(&folder("own")), false),
            ]
        );
        assert_eq!(
            uninstalled_defaults(&manifest(), &registry),
            [missing("iso", None, true)]
        );
    }
}
