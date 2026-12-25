// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The files that an installed module reads from another module.

use std::collections::BTreeSet;
use std::fmt;
use std::path::{Component, Path, PathBuf};

use ix_trace_rs::implements;

use super::named_files::read_files;
use crate::ids::ModuleName;
use crate::module_name::{locate_manifest, read_manifest};
use crate::registry::InstalledModule;

/// A file that an installed module reads from outside its own folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModuleReference {
    /// The module that has the reference.
    pub module: ModuleName,
    /// The reference as its manifest writes it.
    pub reference: String,
    /// The file that it names, below the modules directory.
    pub file: PathBuf,
}

impl fmt::Display for ModuleReference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "module `{}` refers to `{}`", self.module, self.reference)
    }
}

/// The references of `record` into other folders of `modules_dir`.
///
/// A module whose manifest cannot be read has none: no reader opens a file
/// through it.
pub(super) fn of_module(record: &InstalledModule, modules_dir: &Path) -> Vec<ModuleReference> {
    let own = record.name.dir_under(modules_dir);
    let Ok(manifest) = locate_manifest(&own) else {
        return Vec::new();
    };
    let Ok(document) = read_manifest(&manifest) else {
        return Vec::new();
    };
    let start = manifest.parent().unwrap_or(&own);
    read_files(&document)
        .into_iter()
        .map(|(text, _)| text)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .filter_map(|text| {
            let file = resolve(start, text, modules_dir)?;
            (!file.starts_with(&own)).then(|| ModuleReference {
                module: record.name.clone(),
                reference: text.to_owned(),
                file,
            })
        })
        .collect()
}

/// The modules of `installed` that `module` names files of, directly or through
/// one of them.
#[must_use]
#[implements("FR-137-AC-13")]
pub fn referenced_modules<'a>(
    module: &'a InstalledModule,
    installed: &'a [InstalledModule],
) -> Vec<&'a InstalledModule> {
    let mut found: Vec<&InstalledModule> = Vec::new();
    let mut pending = vec![module];
    while let Some(from) = pending.pop() {
        let Some(modules_dir) = Path::new(&from.target_path).parent() else {
            continue;
        };
        for reference in of_module(from, modules_dir) {
            let owner = installed
                .iter()
                .find(|other| reference.file.starts_with(&other.target_path));
            if let Some(owner) = owner
                && owner.name != module.name
                && found.iter().all(|other| other.name != owner.name)
            {
                found.push(owner);
                pending.push(owner);
            }
        }
    }
    found
}

/// Where `text` leads from `start`, when it stays below `modules_dir`.
fn resolve(start: &Path, text: &str, modules_dir: &Path) -> Option<PathBuf> {
    let mut at = start.to_path_buf();
    for component in Path::new(text).components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                at.pop();
            }
            Component::Normal(name) => at.push(name),
            Component::RootDir | Component::Prefix(_) => return None,
        }
        if !at.starts_with(modules_dir) {
            return None;
        }
    }
    (at != modules_dir).then_some(at)
}

/// The references one per line.
pub(super) fn render(references: &[ModuleReference]) -> String {
    references
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("; ")
}
