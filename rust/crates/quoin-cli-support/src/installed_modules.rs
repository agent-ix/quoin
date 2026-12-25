// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The default module set, the install registry, and the modules whose files are
//! not there (FR-212, FR-283).

use std::collections::BTreeMap;
use std::path::Path;

use ix_trace_rs::implements;
use quoin_core::protocol::{Diagnostic, Response};
use quoin_modules::{
    InstalledModule, LagKind, MarketplaceEntry, MarketplaceManifest, MissingModule, ModuleLag,
    ModuleName, ModuleRegistry, ModulesErrorCode, Source, gone_modules, lagging_modules,
    modules_past_pin, uninstalled_defaults,
};
use quoin_quire::{ModuleRoot, ModuleSelection, ScopeRoot};

use crate::core_runtime::{config_root, invoke, settings};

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

    /// One diagnostic for each recorded module that is not among the `loaded` ones,
    /// because its files are gone or because they are not readable as a module.
    #[must_use]
    #[implements(
        "FR-212-AC-9",
        "FR-212-AC-11",
        "FR-212-AC-13",
        "FR-283-AC-1",
        "FR-283-AC-8",
        "FR-283-AC-14"
    )]
    pub fn not_there(&self, loaded: &[String]) -> Vec<Diagnostic> {
        let recorded = self.registry.plugins.iter();
        let unread: Vec<&InstalledModule> = recorded
            .filter(|module| {
                !loaded.iter().any(|name| name == module.name.as_str())
                    && is_unreadable(Path::new(&module.target_path))
            })
            .collect();
        let (repair, imported) = if unread.is_empty() {
            (String::new(), String::new())
        } else {
            (self.repair_command(), self.absent_imports())
        };
        // These come first: their command also installs each module whose files
        // are gone, and another command for such a module can fail before it.
        let mut found: Vec<Diagnostic> = unread
            .into_iter()
            .map(|module| {
                let is_default = self.pinned(module).is_some();
                let (name, folder) = (module.name.as_str(), &module.target_path);
                module_missing(
                    name,
                    Some(folder),
                    format!(
                        "{}module {name} is recorded as installed, but {folder} cannot be read as a module, so nothing that it defines is checked; run {repair} to replace the damaged files{imported}",
                        kind(is_default),
                    ),
                )
            })
            .collect();
        let gone = gone_modules(&self.manifest, &self.registry);
        // Two or more, one of them not a default: no other command replaces
        // them all, and one left out stops an install.
        let together = (gone.len() > 1 && gone.iter().any(|module| !module.is_default))
            .then(|| self.repair_command());
        found.extend(missing(gone, loaded, together.as_deref()));
        found
    }

    /// The enabled default entry of the name of `module`.
    fn pinned(&self, module: &InstalledModule) -> Option<&MarketplaceEntry> {
        self.manifest
            .enabled_entries()
            .find(|entry| entry.name == module.name)
    }

    /// The one install that replaces every recorded module whose files are gone
    /// or cannot be read. An install judges its modules against each recorded
    /// one that it does not replace, so one of these left out can stop it.
    fn repair_command(&self) -> String {
        let (mut arguments, mut without) = (Vec::new(), Vec::new());
        for module in &self.registry.plugins {
            let folder = Path::new(&module.target_path);
            if folder.join("manifest.yaml").is_file() && !is_unreadable(folder) {
                continue;
            }
            let argument = self.pinned(module).map_or_else(
                || recorded_argument(module),
                |entry| entry.source.install_arg(),
            );
            match argument {
                Some(argument) => arguments.push(shell_word(&argument)),
                None => without.push(module.name.as_str()),
            }
        }
        let without = without.join(" and ");
        if arguments.is_empty() {
            return format!("{} with the source of {without}", module_command("install"));
        }
        let command = module_command(&format!("install {}", arguments.join(" ")));
        if without.is_empty() {
            command
        } else {
            format!("{command} with the source of {without} added to it")
        }
    }

    /// What to add to the repair when a damaged module imports one that is not
    /// recorded. The damaged files do not say which one that is.
    fn absent_imports(&self) -> String {
        let advice = "; add to that command the source of each module that is not installed and that a damaged one imports";
        let defaults: Vec<String> = self
            .manifest
            .enabled_entries()
            .filter(|entry| self.registry.find(&entry.name).is_none())
            .filter_map(|entry| entry.source.install_arg())
            .map(|argument| shell_word(&argument))
            .collect();
        if defaults.is_empty() {
            return advice.to_owned();
        }
        format!(
            "{advice}; the default modules that are not installed have these sources: {}",
            defaults.join(" ")
        )
    }

    /// One diagnostic for each enabled default module that is not installed and not
    /// among the `loaded` ones.
    #[must_use]
    #[implements("FR-212-AC-10", "FR-212-AC-12")]
    pub fn uninstalled(&self, loaded: &[String]) -> Vec<Diagnostic> {
        missing(
            uninstalled_defaults(&self.manifest, &self.registry),
            loaded,
            None,
        )
    }

    /// One warning for each default module that is installed at another place than
    /// its pin, with the command that moves it.
    #[must_use]
    #[implements(
        "FR-212-AC-1",
        "FR-212-AC-14",
        "FR-212-AC-15",
        "FR-212-AC-17",
        "FR-212-AC-18"
    )]
    pub fn lagging(&self) -> Vec<Diagnostic> {
        lagging_modules(&self.manifest, &self.registry)
            .into_iter()
            .map(|lag| self.off_pin_warning(lag))
            .collect()
    }

    /// The same for each default module off its pin that [`Self::lagging`] leaves
    /// out, for an error that such a module can be the cause of.
    #[implements("FR-212-AC-20")]
    fn past_pin(&self) -> Vec<Diagnostic> {
        modules_past_pin(&self.manifest, &self.registry)
            .into_iter()
            .map(|lag| self.off_pin_warning(lag))
            .collect()
    }

    fn off_pin_warning(&self, lag: ModuleLag) -> Diagnostic {
        let installed = lag
            .installed_ref
            .as_deref()
            .map_or_else(|| "no recorded ref".to_owned(), str::to_owned);
        let pinned = &lag.pinned_ref;
        let state = match lag.kind {
            LagKind::Older => format!("is at {installed}, older than the pinned {pinned}"),
            LagKind::Incomparable => {
                format!("is at {installed}, not at the pinned release {pinned}")
            }
            LagKind::CommitPin => format!(
                "is at {installed}, and this CLI's default is the unreleased commit {pinned}"
            ),
            LagKind::OtherSource => format!(
                "is at {installed} from another source than this CLI's default, which is at {pinned}"
            ),
            LagKind::Newer => format!("is at {installed}, newer than the pinned {pinned}"),
        };
        let repair = match lag.kind {
            LagKind::Older | LagKind::Incomparable => format!(
                "run {} to install the pinned version",
                module_command("ensure-defaults")
            ),
            LagKind::CommitPin => format!(
                "Quoin cannot tell whether you chose this install, so it stays; run {} to move it to the default",
                self.move_to_pin(&lag.name)
            ),
            LagKind::OtherSource => format!(
                "Quoin did not install it, so it stays; run {} to replace it by the default",
                self.move_to_pin(&lag.name)
            ),
            LagKind::Newer => format!(
                "Quoin does not replace a newer release, so it stays; run {} to go back to the default",
                self.move_to_pin(&lag.name)
            ),
        };
        Diagnostic {
            code: ModulesErrorCode::ModuleLagsPin.as_str().to_owned(),
            message: format!("installed module {} {state}; {repair}", lag.name),
            context: BTreeMap::from([
                ("module".to_owned(), lag.name.to_string()),
                ("installed".to_owned(), installed),
                ("pinned".to_owned(), lag.pinned_ref),
            ]),
        }
    }

    /// The command that replaces the installed module `name` by the pinned one.
    ///
    /// An install over it, because a removal is refused when another module refers
    /// to a file of it. A source that no install argument expresses is removed first.
    fn move_to_pin(&self, name: &ModuleName) -> String {
        let argument = self
            .manifest
            .enabled_entries()
            .find(|entry| &entry.name == name)
            .and_then(|entry| entry.source.install_arg());
        argument.map_or_else(
            || {
                format!(
                    "`{} && {}`",
                    module_command(&format!("remove {name}")).trim_matches('`'),
                    module_command("ensure-defaults").trim_matches('`')
                )
            },
            |argument| module_command(&format!("install {argument}")),
        )
    }
}

/// The enabled default modules that are not among the `loaded` ones.
///
/// # Errors
///
/// Returns an error if the default manifest cannot be read.
pub fn defaults_not_loaded(loaded: &[String]) -> Result<Vec<String>, String> {
    let manifest =
        MarketplaceManifest::from_yaml(DEFAULT_MODULES).map_err(|error| error.to_string())?;
    let names = manifest
        .enabled_entries()
        .map(|entry| entry.name.to_string());
    Ok(names.filter(|name| !loaded.contains(name)).collect())
}

/// The names of the modules that the engine finds by itself.
///
/// # Errors
///
/// Returns the engine's message if it cannot load them.
#[implements("FR-212-AC-14")]
pub fn engine_modules() -> Result<Vec<String>, String> {
    let registry = ScopeRoot::open(".")
        .and_then(|scope| {
            ModuleSelection::Ambient(settings().ix_home).resolve(&scope, &mut Vec::new())
        })
        .map_err(|error| error.to_string())?;
    Ok(registry.module_names().map(str::to_owned).collect())
}

/// A `quoin module` command as a message prints it. It names the config root that this
/// invocation or `IX_HOME` chose, so it acts on the modules that the message is about.
#[must_use]
#[implements("FR-212-AC-14", "FR-283-AC-13")]
pub fn module_command(arguments: &str) -> String {
    let Some(root) = config_root() else {
        return format!("`quoin module {arguments}`");
    };
    let root = shell_word(&root.display().to_string());
    format!("`quoin module {arguments} --config-root {root}`")
}

/// `word` as one argument of a shell command line.
fn shell_word(word: &str) -> String {
    let is_plain = |c: char| c.is_alphanumeric() || "/._-+:@%=,".contains(c);
    if !word.is_empty() && word.chars().all(is_plain) {
        word.to_owned()
    } else {
        format!("'{}'", word.replace('\'', r"'\''"))
    }
}

/// What is wrong with the installed modules, for a command that stops because the
/// loaded ones do not fit together: a module can need another one. `None` when
/// nothing is missing or the install cannot be checked. With `off_pin` it also names
/// the default modules that are not at their pins, newer ones included.
#[implements("FR-212-AC-20", "FR-283-AC-12", "FR-283-AC-14")]
pub(crate) fn describe_problems(off_pin: bool) -> Option<String> {
    let installed = InstalledModules::read(invoke).ok()?;
    let loaded = engine_modules().unwrap_or_default();
    let not_there = installed.not_there(&loaded);
    let off_pin = if off_pin {
        [installed.lagging(), installed.past_pin()].concat()
    } else {
        Vec::new()
    };
    let mut lines: Vec<String> = not_there
        .iter()
        .chain(&off_pin)
        .map(|found| format!("{}: {}", found.code, found.message))
        .collect();
    let absent = uninstalled_defaults(&installed.manifest, &installed.registry);
    let absent: Vec<&str> = absent
        .iter()
        .map(|module| module.name.as_str())
        .filter(|name| !loaded.iter().any(|loaded| loaded == name))
        .collect();
    if !absent.is_empty() {
        lines.push(format!(
            "these default modules are not installed, and a loaded module can depend on them: {}; run {} to install them",
            absent.join(", "),
            install_command(true)
        ));
    }
    (!lines.is_empty()).then(|| lines.join("\n"))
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

/// Whether a folder has a manifest that the engine cannot load.
fn is_unreadable(folder: &Path) -> bool {
    folder.join("manifest.yaml").is_file()
        && ModuleRoot::open(folder)
            .and_then(|root| {
                let scope = ScopeRoot::open(folder)?;
                ModuleSelection::Closed(vec![root]).resolve(&scope, &mut Vec::new())
            })
            .is_err()
}

/// The install argument for the recorded source of a module, if one works from
/// any folder. A path source is recorded as it was typed, so a relative one
/// gives way to the folder that it named. A folder that is gone gives none.
fn recorded_argument(module: &InstalledModule) -> Option<String> {
    let Source::Path { path } = &module.source else {
        return module.source.install_arg();
    };
    let path = [&module.resolved_path, path]
        .into_iter()
        .map(Path::new)
        .find(|folder| folder.is_absolute() && folder.is_dir())?;
    let path = path.to_str()?.to_owned();
    Source::Path { path }.install_arg()
}

const fn kind(is_default: bool) -> &'static str {
    if is_default { "default " } else { "" }
}

fn install_command(is_default: bool) -> String {
    if is_default {
        module_command("ensure-defaults")
    } else {
        format!("{} with its source", module_command("install"))
    }
}

fn module_missing(name: &str, folder: Option<&str>, message: String) -> Diagnostic {
    let mut context = BTreeMap::from([("module".to_owned(), name.to_owned())]);
    if let Some(folder) = folder {
        context.insert("folder".to_owned(), folder.to_owned());
    }
    Diagnostic {
        code: ModulesErrorCode::ModuleMissing.as_str().to_owned(),
        message,
        context,
    }
}

fn missing(
    modules: Vec<MissingModule>,
    loaded: &[String],
    together: Option<&str>,
) -> Vec<Diagnostic> {
    modules
        .into_iter()
        .filter(|module| !loaded.iter().any(|name| name == module.name.as_str()))
        .map(|module| {
            let (name, folder) = (module.name.as_str(), module.recorded_folder.as_deref());
            let kind = kind(module.is_default);
            let install = together.map_or_else(|| install_command(module.is_default), str::to_owned);
            let message = match folder {
                Some(folder) => format!(
                    "{kind}module {name} is recorded as installed, but {folder} holds no manifest.yaml, so nothing that it defines is checked; run {install} to install it again, or {} if you do not want it",
                    module_command(&format!("remove {name}"))
                ),
                None => format!(
                    "{kind}module {name} is not installed; run {install} to install it; exit code 1 is expected here when you removed it on purpose, and other modules can depend on it"
                ),
            };
            module_missing(name, folder, message)
        })
        .collect()
}

#[cfg(test)]
#[allow(
    clippy::expect_used,
    reason = "in a test, a panic IS the failure report"
)]
mod tests {
    use clap::{Arg, Command};
    use ix_trace_rs::trace;

    use super::module_command;
    use crate::invocation::{Invocation, with_current};

    #[trace("FR-212-AC-14")]
    #[test]
    fn a_printed_command_works_in_a_shell_whatever_the_config_root_is() {
        for (root, argument) in [
            ("/srv/ix-1.0", "/srv/ix-1.0"),
            ("/srv/my ix", "'/srv/my ix'"),
            ("/srv/it's", r"'/srv/it'\''s'"),
            ("/srv/$HOME", "'/srv/$HOME'"),
        ] {
            let matches = Command::new("quoin")
                .arg(Arg::new("config_root").long("config-root"))
                .try_get_matches_from(["quoin", "--config-root", root])
                .expect("the global grammar parses");
            with_current(Invocation::from_matches(&matches), || {
                assert_eq!(
                    module_command("doctor"),
                    format!("`quoin module doctor --config-root {argument}`")
                );
            });
        }
    }
}
