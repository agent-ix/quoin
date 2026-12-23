// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! Module-supplied clause sets (quoin#379; quire-rs FR-067).
//!
//! Replaces `parseClauseBinding` in `src/commands/discharge.ts`, which read a
//! `quire clauses evaluate --format json` payload **off disk** — the one
//! consumption path in `src/quire/` that never shelled out at all. Both halves
//! are here: evaluating a set in process, and reading a payload somebody else
//! produced (see [`crate::payload::ClauseBindingPayload`]).
//!
//! The engine owns the model, validation, applicability semantics and diff.
//! This module owns exact-version resolution and the context premise.

use std::collections::BTreeMap;

use ix_trace_rs::implements;
use quoin_quire_types::{ClausePolicy, OutputPolicy, SetPolicy};

use crate::error::{Error, Result};
use crate::ids::{ClauseSetAuthority, ClauseSetId, ClauseSetRef, ClauseSetVersion, ModuleRoot};
use crate::modules::{Notice, NoticeKind};

/// The declared context a clause set is evaluated against.
///
/// A validated map rather than a `Vec<String>` of `KEY=VALUE`: a duplicate
/// dimension is a premise failure, and the only place to notice it is where
/// the entry is accepted.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Context(BTreeMap<String, String>);

impl Context {
    /// An empty context.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Add one dimension.
    ///
    /// # Errors
    /// [`Error::ContextEntryMalformed`] for an empty key or value, and
    /// [`Error::ContextKeyDuplicated`] when the dimension is already declared.
    pub fn insert(&mut self, key: impl Into<String>, value: impl Into<String>) -> Result<()> {
        let key = key.into();
        let value = value.into();
        if key.trim().is_empty() || value.trim().is_empty() {
            return Err(Error::ContextEntryMalformed {
                entry: format!("{key}={value}"),
            });
        }
        let (key, value) = (key.trim().to_string(), value.trim().to_string());
        // Checked before the insert, not after: `BTreeMap::insert` reports the
        // displaced value *and has already displaced it*, so a refusal built
        // on its return value leaves the second value in the map — a refused
        // call that half-applied.
        if self.0.contains_key(&key) {
            return Err(Error::ContextKeyDuplicated { key });
        }
        self.0.insert(key, value);
        Ok(())
    }

    /// Parse `KEY=VALUE` entries, as the CLI flag accepts them.
    ///
    /// # Errors
    /// As [`Self::insert`].
    pub fn from_entries<S: AsRef<str>>(entries: &[S]) -> Result<Self> {
        let mut context = Self::new();
        for entry in entries {
            let entry = entry.as_ref();
            let Some((key, value)) = entry.split_once('=') else {
                return Err(Error::ContextEntryMalformed {
                    entry: entry.to_string(),
                });
            };
            context.insert(key, value)?;
        }
        Ok(context)
    }

    /// The dimensions, as the engine takes them.
    #[must_use]
    pub fn as_map(&self) -> &BTreeMap<String, String> {
        &self.0
    }
}

/// Evaluate one exact clause-set version against a declared context.
///
/// # Errors
/// [`Error::ModuleLoad`] when the module does not load,
/// [`Error::ClauseSetRepeated`] when it declares one key more than once, and
/// [`Error::ClauseSetNotLoaded`] when the exact version is absent — with the
/// available exact sets named, because "not loaded" and "loaded at a different
/// version" are the two things a caller needs to tell apart.
pub fn evaluate(
    module: &ModuleRoot,
    set: &ClauseSetRef,
    context: &Context,
    notices: &mut Vec<Notice>,
) -> Result<quire_rs::ClauseBindingReport> {
    let registry = load_strict(module, notices)?;
    let loaded = exact(&registry, set)?;
    Ok(loaded.evaluate(context.as_map()))
}

/// Evaluate every clause set the module at `module` declares against
/// `context`, from one load of the module, in the engine's key order.
///
/// # Errors
/// [`Error::ModuleLoad`] when the module does not load strictly, and
/// [`Error::ContextEntryMalformed`] when a loaded set has an empty identity
/// field.
pub fn evaluate_all(
    module: &ModuleRoot,
    context: &Context,
    notices: &mut Vec<Notice>,
) -> Result<Vec<(ClauseSetRef, quire_rs::ClauseBindingReport)>> {
    let registry = load_strict(module, notices)?;
    registry
        .clause_sets()
        .map(|set| {
            let reference = ClauseSetRef {
                authority: ClauseSetAuthority::new(set.authority.as_str())?,
                id: ClauseSetId::new(set.id.as_str())?,
                version: ClauseSetVersion::new(set.version.as_str())?,
            };
            Ok((reference, set.evaluate(context.as_map())))
        })
        .collect()
}

/// The discharge policy of every clause, grouped by exact clause-set identity.
///
/// The loaded Quire clause set is the source of this metadata; it is kept
/// separate from `clause-binding-v1`, which does not include approval roles or
/// the output catalog.
///
/// # Errors
/// [`Error::ModuleLoad`] when the module's clause sets do not load strictly,
/// or [`Error::ContextEntryMalformed`] when a set identity is malformed.
pub fn clause_policies(module: &ModuleRoot) -> Result<BTreeMap<ClauseSetRef, SetPolicy>> {
    if !declares_clause_sets(module.as_path())? {
        return Ok(BTreeMap::new());
    }
    let registry = load_strict(module, &mut Vec::new())?;
    registry
        .clause_sets()
        .map(|set| Ok((set_ref(set)?, set_policy(set))))
        .collect()
}

fn set_ref(set: &quire_rs::clauses::ClauseSet) -> Result<ClauseSetRef> {
    Ok(ClauseSetRef {
        authority: ClauseSetAuthority::new(set.authority.as_str())?,
        id: ClauseSetId::new(set.id.as_str())?,
        version: ClauseSetVersion::new(set.version.as_str())?,
    })
}

#[implements("FR-211-AC-1")]
fn set_policy(set: &quire_rs::clauses::ClauseSet) -> SetPolicy {
    set.clauses
        .iter()
        .map(|clause| {
            let outputs = clause
                .expected_outputs
                .iter()
                .map(|name| OutputPolicy {
                    procedure: set
                        .output_catalog
                        .get(name)
                        .is_some_and(|entry| entry.kind == "procedure"),
                    producers: set
                        .output_catalog
                        .get(name)
                        .and_then(|entry| entry.producers.clone())
                        .unwrap_or_default(),
                })
                .collect();
            (
                clause.id.clone(),
                ClausePolicy {
                    approval_roles: clause.approval_roles.clone(),
                    outputs,
                },
            )
        })
        .collect()
}

/// The clause policies declared by `module`, validating its clause sets
/// against the complete installed module vocabulary.
///
/// The returned keys remain attributable to `module`; other installed modules
/// contribute vocabulary but do not contribute approval policies to this
/// result.
///
/// # Errors
/// [`Error::ModuleLoad`] when any installed module fails strict loading, or
/// when `module` is not present in `module_roots`.
pub fn clause_policies_in_module_set(
    module: &ModuleRoot,
    module_roots: &[ModuleRoot],
) -> Result<BTreeMap<ClauseSetRef, SetPolicy>> {
    let roots: Vec<&std::path::Path> = module_roots.iter().map(ModuleRoot::as_path).collect();
    let modules = load_modules(&roots)?;
    let requested = module.as_path();
    let loaded = modules
        .iter()
        .find(|loaded| loaded.root == requested)
        .ok_or_else(|| Error::ModuleLoad {
            path: requested.to_path_buf(),
            reason: "module is not present in the installed module set".to_owned(),
        })?;

    let _registry = load_profile_registry(&roots, requested)?;

    loaded
        .clause_sets
        .iter()
        .map(|set| Ok((set_ref(set)?, set_policy(set))))
        .collect()
}

/// The exact clause-set keys the module rooted at `module` declares, in the
/// engine's key order; empty for a module whose manifest lists no clause sets.
///
/// # Errors
/// [`Error::ModuleLoad`] when a module that lists clause sets does not load
/// strictly, and when the manifest cannot be read to tell.
pub fn declared_clause_sets(
    module: &ModuleRoot,
    notices: &mut Vec<Notice>,
) -> Result<Vec<ClauseSetRef>> {
    if !declares_clause_sets(module.as_path())? {
        return Ok(Vec::new());
    }
    let registry = load_strict(module, notices)?;
    registry
        .clause_sets()
        .map(|set| {
            Ok(ClauseSetRef {
                authority: ClauseSetAuthority::new(set.authority.as_str())?,
                id: ClauseSetId::new(set.id.as_str())?,
                version: ClauseSetVersion::new(set.version.as_str())?,
            })
        })
        .collect()
}

/// The clause-set keys declared by `module` when all `module_roots` are
/// installed together. Cross-module vocabularies (including edge types used
/// by object schemas) are resolved from the complete installed set, while
/// the returned keys remain attributable to the requested module.
///
/// # Errors
/// [`Error::ModuleLoad`] when any installed module cannot be loaded strictly,
/// or when the requested module is not in `module_roots`.
pub fn declared_clause_sets_in_module_set(
    module: &ModuleRoot,
    module_roots: &[ModuleRoot],
    notices: &mut Vec<Notice>,
) -> Result<Vec<ClauseSetRef>> {
    let roots: Vec<&std::path::Path> = module_roots.iter().map(ModuleRoot::as_path).collect();
    let modules = load_modules(&roots)?;
    let requested = module.as_path();
    let loaded = modules
        .iter()
        .find(|loaded| loaded.root == requested)
        .ok_or_else(|| Error::ModuleLoad {
            path: requested.to_path_buf(),
            reason: "module is not present in the installed module set".to_owned(),
        })?;

    let registry = load_profile_registry(&roots, requested)?;
    crate::modules::collect(NoticeKind::ModuleLoad, registry.diagnostics(), notices);

    loaded
        .clause_sets
        .iter()
        .map(|set| {
            Ok(ClauseSetRef {
                authority: ClauseSetAuthority::new(set.authority.as_str())?,
                id: ClauseSetId::new(set.id.as_str())?,
                version: ClauseSetVersion::new(set.version.as_str())?,
            })
        })
        .collect()
}

/// Evaluate an exact set from its unique owning module while validating it
/// against the complete installed module registry.
///
/// The caller establishes unique ownership before calling this function.
/// Keeping the owner first makes the selected module's set the registry's
/// first contribution if an unrelated module has an identical key.
///
/// # Errors
/// As [`evaluate`], when the module set cannot load strictly or the exact set
/// is absent from the resulting registry.
pub fn evaluate_in_module_set(
    owner: &ModuleRoot,
    module_roots: &[ModuleRoot],
    set: &ClauseSetRef,
    context: &Context,
    notices: &mut Vec<Notice>,
) -> Result<quire_rs::ClauseBindingReport> {
    let mut ordered_roots = Vec::with_capacity(module_roots.len());
    ordered_roots.push(owner.clone());
    ordered_roots.extend(
        module_roots
            .iter()
            .filter(|module| *module != owner)
            .cloned(),
    );
    let roots: Vec<&std::path::Path> = ordered_roots.iter().map(ModuleRoot::as_path).collect();
    load_modules(&roots)?;
    let registry = load_profile_registry(&roots, owner.as_path())?;
    crate::modules::collect(NoticeKind::ModuleLoad, registry.diagnostics(), notices);
    if let Some(failure) = registry.failures().first() {
        return Err(Error::ModuleLoad {
            path: failure.path.clone(),
            reason: failure.reason.clone(),
        });
    }
    let loaded = exact(&registry, set)?;
    Ok(loaded.evaluate(context.as_map()))
}

/// Load `roots` as one installed module set, in the order given.
///
/// Every reader of clause sets starts here or applies the same refusal, so none
/// of them answers from a module that declares one key more than once. Two
/// modules that declare one key both load: the caller owns that refusal,
/// because only the caller knows whether the key is used.
///
/// # Errors
/// [`Error::ModuleLoad`] when a manifest or a declaration does not load, and
/// [`Error::ClauseSetRepeated`] when one module declares one exact clause-set
/// version more than once.
#[implements("FR-282-AC-1", "FR-282-AC-3")]
pub fn load_modules(roots: &[&std::path::Path]) -> Result<Vec<quire_rs::loader::LoadedModule>> {
    let outcome = quire_rs::loader::load_module_set(roots);
    if let Some(failure) = outcome.manifest_errors.first() {
        return Err(Error::ModuleLoad {
            path: failure.path.clone(),
            reason: failure.message.clone(),
        });
    }
    if let Some(failure) = outcome.failures.first() {
        return Err(Error::ModuleLoad {
            path: failure.path.clone(),
            reason: failure.reason.clone(),
        });
    }
    for module in &outcome.modules {
        refuse_repeated_clause_sets(module)?;
    }
    Ok(outcome.modules)
}

/// Refuse a module that declares one exact clause-set version more than once,
/// whatever the declarations hold.
///
/// Quire keeps the first declaration, and reports only one that differs and not
/// its file. `module` must have loaded without a failure: its clause sets then
/// follow the manifest's `clause_sets` list one for one.
#[implements("FR-282-AC-1", "FR-282-AC-2")]
fn refuse_repeated_clause_sets(module: &quire_rs::loader::LoadedModule) -> Result<()> {
    let mut declared: BTreeMap<quire_rs::ClauseSetKey, Vec<usize>> = BTreeMap::new();
    for (position, set) in module.clause_sets.iter().enumerate() {
        declared.entry(set.key()).or_default().push(position);
    }
    let Some((key, positions)) = declared
        .into_iter()
        .find(|(_, positions)| positions.len() > 1)
    else {
        return Ok(());
    };
    let listed = quire_rs::loader::manifest::load_manifest(&module.root)
        .map_err(|reason| Error::ModuleLoad {
            path: module.root.clone(),
            reason,
        })?
        .clause_sets;
    Err(Error::ClauseSetRepeated {
        module: module.name.clone(),
        root: module.root.clone(),
        authority: key.authority,
        id: key.id,
        version: key.version,
        files: positions
            .into_iter()
            .filter_map(|position| listed.get(position).cloned())
            .collect(),
    })
}

/// Load the complete module set under Quire's strict vocabulary rules while
/// leaving a key that two modules declare to the caller, which can report both
/// module names as the profile contract requires. The caller has already loaded
/// the same roots with [`load_modules`].
fn load_profile_registry(
    roots: &[&std::path::Path],
    error_path: &std::path::Path,
) -> Result<quire_rs::Registry> {
    let registry =
        quire_rs::Registry::load_module_set(roots).map_err(|error| Error::ModuleLoad {
            path: error_path.to_path_buf(),
            reason: error.to_string(),
        })?;
    if let Some(diagnostic) = registry.diagnostics().iter().find(|diagnostic| {
        matches!(
            diagnostic,
            quire_rs::Diagnostic::DuplicateModuleName { .. }
                | quire_rs::Diagnostic::DuplicateArchetype { .. }
                | quire_rs::Diagnostic::DuplicateEdgeType { .. }
                | quire_rs::Diagnostic::DuplicateRole { .. }
                | quire_rs::Diagnostic::DuplicateLexiconTerm { .. }
                | quire_rs::Diagnostic::DuplicateInverseEdge { .. }
                | quire_rs::Diagnostic::UnknownEdgeType { .. }
                | quire_rs::Diagnostic::UnknownRole { .. }
        )
    }) {
        return Err(Error::ModuleLoad {
            path: error_path.to_path_buf(),
            reason: diagnostic.to_string(),
        });
    }
    if let Some(failure) = registry.failures().first() {
        return Err(Error::ModuleLoad {
            path: failure.path.clone(),
            reason: failure.reason.clone(),
        });
    }
    Ok(registry)
}

/// The licence-restricted clause sets of the module rooted at `module`, as the
/// engine's `check_publishable` reports them; empty means no restricted set.
///
/// Quoin restates no rights rule: the verdict is the engine's alone. A module
/// that declares clause sets and does not load is an error here and never an
/// empty answer, because a module whose clause sets could not be read must not
/// be taken for one without licensed text. A module that fails to load for any
/// other reason and declares no `clause_sets` has none to restrict, so the
/// engine's other load verdicts (semantic-contract problems that `module
/// inspect` reports) do not decide pack status.
///
/// # Errors
/// [`Error::ModuleLoad`] when a module that declares clause sets does not load,
/// naming the failing file where the engine names one, and when the manifest
/// cannot be read to tell.
pub fn restricted_clause_sets(module: &ModuleRoot) -> Result<Vec<quire_rs::RestrictedClauseSet>> {
    let root = module.as_path();
    let load_error = |path: &std::path::Path, reason: String| Error::ModuleLoad {
        path: path.to_path_buf(),
        reason,
    };
    let outcome = quire_rs::loader::load_single_module(root);
    let failure = outcome
        .manifest_errors
        .first()
        .map(|failure| (failure.path.clone(), failure.message.clone()))
        .or_else(|| {
            outcome
                .failures
                .first()
                .map(|failure| (failure.path.clone(), failure.reason.clone()))
        });
    if let Some((path, reason)) = failure {
        return if declares_clause_sets(root)? {
            Err(load_error(&path, reason))
        } else {
            Ok(Vec::new())
        };
    }
    let mut modules = outcome.modules.iter();
    match (modules.next(), modules.next()) {
        (Some(loaded), None) => {
            refuse_repeated_clause_sets(loaded)?;
            Ok(quire_rs::check_publishable(loaded))
        }
        _ => Err(load_error(
            root,
            "expected exactly one module at this root".to_owned(),
        )),
    }
}

/// The licence-restricted clause sets declared by `module`, resolving its
/// relationships against the complete installed module set.
///
/// # Errors
/// [`Error::ModuleLoad`] when an installed module cannot be loaded or the
/// requested module is absent from `module_roots`.
pub fn restricted_clause_sets_in_module_set(
    module: &ModuleRoot,
    module_roots: &[ModuleRoot],
) -> Result<Vec<quire_rs::RestrictedClauseSet>> {
    let roots: Vec<&std::path::Path> = module_roots.iter().map(ModuleRoot::as_path).collect();
    let modules = load_modules(&roots)?;
    let loaded = modules
        .iter()
        .find(|loaded| loaded.root == module.as_path())
        .ok_or_else(|| Error::ModuleLoad {
            path: module.as_path().to_path_buf(),
            reason: "module is not present in the installed module set".to_owned(),
        })?;
    Ok(quire_rs::check_publishable(loaded))
}

/// Whether the module's `manifest.yaml` lists any `clause_sets` entry.
fn declares_clause_sets(root: &std::path::Path) -> Result<bool> {
    let manifest = root.join("manifest.yaml");
    let unreadable = |reason: String| Error::ModuleLoad {
        path: manifest.clone(),
        reason,
    };
    let bytes = std::fs::read_to_string(&manifest).map_err(|e| unreadable(e.to_string()))?;
    let value = quoin_yaml::from_str(&bytes).map_err(|e| unreadable(e.to_string()))?;
    Ok(value
        .get("clause_sets")
        .is_some_and(|sets| !sets.is_null() && sets.as_array().is_none_or(|list| !list.is_empty())))
}

/// Compare two exact versions of the same clause set.
///
/// # Errors
/// As [`evaluate`], plus [`Error::ClauseSetNotComparable`] when the engine
/// refuses the comparison.
pub fn diff(
    module: &ModuleRoot,
    before: &ClauseSetRef,
    after: &ClauseSetRef,
    notices: &mut Vec<Notice>,
) -> Result<quire_rs::ClauseSetDiff> {
    let registry = load_strict(module, notices)?;
    let before = exact(&registry, before)?;
    let after = exact(&registry, after)?;
    quire_rs::diff_clause_sets(before, after).map_err(|error| Error::ClauseSetNotComparable {
        reason: error.to_string(),
    })
}

/// Clause sets load **strictly**: a second declaration of one
/// authority/id/version key is a refusal, not a first-wins warning.
/// A rights-bearing clause set resolved by luck of load order is not a
/// contract anybody can rely on.
fn load_strict(module: &ModuleRoot, notices: &mut Vec<Notice>) -> Result<quire_rs::Registry> {
    load_modules(&[module.as_path()])?;
    let registry = quire_rs::Registry::load_module_strict(module.as_path()).map_err(|error| {
        Error::ModuleLoad {
            path: module.as_path().to_path_buf(),
            reason: error.to_string(),
        }
    })?;
    crate::modules::collect(NoticeKind::ModuleLoad, registry.diagnostics(), notices);
    if let Some(failure) = registry.failures().first() {
        return Err(Error::ModuleLoad {
            path: failure.path.clone(),
            reason: failure.reason.clone(),
        });
    }
    Ok(registry)
}

fn exact<'a>(
    registry: &'a quire_rs::Registry,
    wanted: &ClauseSetRef,
) -> Result<&'a quire_rs::ClauseSet> {
    registry
        .clause_set(
            wanted.authority.as_str(),
            wanted.id.as_str(),
            wanted.version.as_str(),
        )
        .ok_or_else(|| {
            let available: Vec<String> = registry
                .clause_sets()
                .map(|set| format!("{}/{}/{}", set.authority, set.id, set.version))
                .collect();
            Error::ClauseSetNotLoaded {
                authority: wanted.authority.to_string(),
                id: wanted.id.to_string(),
                version: wanted.version.to_string(),
                available: if available.is_empty() {
                    "none".to_string()
                } else {
                    available.join(", ")
                },
            }
        })
}

#[cfg(test)]
#[allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]
mod tests {
    use super::*;
    use ix_trace_rs::trace;

    use std::fmt::Write as _;

    use crate::testing::Scratch;

    fn clause_set(id: &str, text_rights: &str) -> String {
        let text = if text_rights == "none" {
            ""
        } else {
            "    text: sentinel-text\n"
        };
        format!(
            "schemaVersion: clause-set-v1\nauthority: example.invalid\nid: {id}\n\
             title: Synthetic {id}\nversion: \"2\"\nrights:\n  structure: original\n  \
             text: {text_rights}\nclauses:\n  - id: C-1\n    force: mandatory\n{text}"
        )
    }

    fn write_module(scratch: &Scratch, sets: &[(&str, &str)]) -> ModuleRoot {
        let mut manifest = String::from("name: synthetic-pack\nversion: 0.1.0\nclause_sets:\n");
        for (id, rights) in sets {
            writeln!(manifest, "  - {id}.yaml").expect("write to a String");
            std::fs::write(
                scratch.path().join(format!("{id}.yaml")),
                clause_set(id, rights),
            )
            .expect("clause set written");
        }
        std::fs::write(scratch.path().join("manifest.yaml"), manifest).expect("manifest written");
        ModuleRoot::open(scratch.path()).expect("module root")
    }

    #[trace("FR-208-AC-1", "FR-208-AC-3")]
    #[test]
    fn tc_208_001_approval_roles_are_read_from_the_exact_clause_set() {
        let scratch = Scratch::new("approval-required-clauses");
        let module = write_module(
            &scratch,
            &[("with-roles", "none"), ("without-roles", "none")],
        );
        let path = scratch.path().join("with-roles.yaml");
        let yaml = std::fs::read_to_string(&path)
            .expect("the declared clause set is readable")
            .replace(
                "  - id: C-1\n    force: mandatory",
                "  - id: C-1\n    force: mandatory\n    approvalRoles: [risk-approver]",
            );
        std::fs::write(path, yaml).expect("approval role is written");

        let policies =
            clause_policies(&module).expect("approval roles are read from loaded module data");
        assert_eq!(policies.len(), 2);
        let policy = |id: &str| {
            policies
                .iter()
                .find(|(key, _)| key.id.as_str() == id)
                .map(|(_, set)| set.get("C-1").expect("the clause is present"))
                .expect("the set is present")
        };
        assert_eq!(
            policy("with-roles").approval_roles,
            ["risk-approver".to_owned()]
        );
        assert!(!policy("without-roles").approval_class());
    }

    #[trace("FR-137-AC-12")]
    #[test]
    fn tc_1492_001_restricted_sets_are_exactly_what_check_publishable_reports() {
        let scratch = Scratch::new("tc-1492-001");
        let root = write_module(
            &scratch,
            &[
                ("zeta", "licensed"),
                ("alpha", "licensed"),
                ("open", "none"),
            ],
        );
        let reported = restricted_clause_sets(&root).expect("loads");

        let outcome = quire_rs::loader::load_single_module(root.as_path());
        let expected = quire_rs::check_publishable(&outcome.modules[0]);
        assert_eq!(reported, expected);
        let ids: Vec<&str> = reported.iter().map(|set| set.id.as_str()).collect();
        assert_eq!(ids, ["alpha", "zeta"]);
    }

    #[trace("FR-137-AC-3")]
    #[test]
    fn tc_1492_002_a_module_without_licensed_text_has_no_restricted_set() {
        let scratch = Scratch::new("tc-1492-002");
        let root = write_module(&scratch, &[("a", "none"), ("b", "original")]);
        assert_eq!(
            restricted_clause_sets(&root).expect("loads"),
            [] as [quire_rs::RestrictedClauseSet; 0]
        );
    }

    #[trace("FR-137-AC-8")]
    #[test]
    fn tc_1492_003_a_clause_set_without_rights_is_a_load_error_naming_the_file() {
        let scratch = Scratch::new("tc-1492-003");
        std::fs::write(
            scratch.path().join("manifest.yaml"),
            "name: synthetic-pack\nversion: 0.1.0\nclause_sets:\n  - bare.yaml\n",
        )
        .expect("manifest");
        std::fs::write(
            scratch.path().join("bare.yaml"),
            "schemaVersion: clause-set-v1\nauthority: example.invalid\nid: bare\n\
             title: Bare\nversion: \"1\"\nclauses: []\n",
        )
        .expect("clause set");
        let root = ModuleRoot::open(scratch.path()).expect("root");
        let error =
            restricted_clause_sets(&root).expect_err("a missing rights object is no verdict");
        assert_eq!(error.code(), crate::ErrorCode::ModuleLoad);
        assert!(error.to_string().contains("bare.yaml"), "{error}");
    }

    #[trace("FR-137-AC-8")]
    #[test]
    fn tc_1492_004_a_module_that_fails_to_load_without_clause_sets_has_none_to_restrict() {
        let scratch = Scratch::new("tc-1492-004");
        std::fs::write(
            scratch.path().join("manifest.yaml"),
            "name: synthetic-plain\nversion: 0.1.0\nretired_field_that_fails_load: true\n",
        )
        .expect("manifest");
        let root = ModuleRoot::open(scratch.path()).expect("root");
        assert_eq!(
            restricted_clause_sets(&root).expect("no clause sets declared"),
            [] as [quire_rs::RestrictedClauseSet; 0]
        );
    }

    /// The set `alpha@2` with one clause, whose title and text are sentinels.
    fn alpha(clause: &str) -> String {
        clause_set("alpha", "original").replace("C-1", clause)
    }

    /// A module whose manifest lists `files` in this order.
    fn module_of(scratch: &Scratch, name: &str, files: &[(&str, String)]) -> ModuleRoot {
        let root = scratch.path().join(name);
        std::fs::create_dir_all(&root).expect("module directory");
        let mut manifest = format!("name: {name}\nversion: 0.1.0\nclause_sets:\n");
        for (file, body) in files {
            writeln!(manifest, "  - {file}").expect("write to a String");
            std::fs::write(root.join(file), body).expect("clause set written");
        }
        std::fs::write(root.join("manifest.yaml"), manifest).expect("manifest written");
        ModuleRoot::open(&root).expect("module root")
    }

    fn alpha_ref() -> ClauseSetRef {
        ClauseSetRef {
            authority: ClauseSetAuthority::new("example.invalid").expect("authority"),
            id: ClauseSetId::new("alpha").expect("id"),
            version: ClauseSetVersion::new("2").expect("version"),
        }
    }

    /// The error of every function that reads the clause sets of `module`.
    fn refusals(module: &ModuleRoot, installed: &[ModuleRoot]) -> Vec<(&'static str, Error)> {
        let (key, context) = (alpha_ref(), Context::new());
        let notices = &mut Vec::new();
        let outcomes = [
            ("evaluate", evaluate(module, &key, &context, notices).err()),
            (
                "evaluate_all",
                evaluate_all(module, &context, notices).err(),
            ),
            ("clause_policies", clause_policies(module).err()),
            ("declared", declared_clause_sets(module, notices).err()),
            ("diff", diff(module, &key, &key, notices).err()),
            ("restricted", restricted_clause_sets(module).err()),
        ];
        outcomes
            .into_iter()
            .map(|(name, error)| (name, error.unwrap_or_else(|| panic!("{name} answered"))))
            .chain(installed_refusals(module, installed))
            .collect()
    }

    /// The same for the functions over a complete installed module set.
    fn installed_refusals(
        module: &ModuleRoot,
        installed: &[ModuleRoot],
    ) -> Vec<(&'static str, Error)> {
        let (key, context) = (alpha_ref(), Context::new());
        let notices = &mut Vec::new();
        [
            (
                "evaluate_in_module_set",
                evaluate_in_module_set(module, installed, &key, &context, notices).err(),
            ),
            (
                "clause_policies_in_module_set",
                clause_policies_in_module_set(module, installed).err(),
            ),
            (
                "declared_clause_sets_in_module_set",
                declared_clause_sets_in_module_set(module, installed, notices).err(),
            ),
            (
                "restricted_clause_sets_in_module_set",
                restricted_clause_sets_in_module_set(module, installed).err(),
            ),
        ]
        .into_iter()
        .map(|(name, error)| (name, error.unwrap_or_else(|| panic!("{name} answered"))))
        .collect()
    }

    fn repeated(module: &ModuleRoot, name: &str, files: &[&str]) -> Error {
        Error::ClauseSetRepeated {
            module: name.to_owned(),
            root: module.as_path().to_path_buf(),
            authority: "example.invalid".to_owned(),
            id: "alpha".to_owned(),
            version: "2".to_owned(),
            files: files.iter().map(|file| (*file).to_owned()).collect(),
        }
    }

    #[trace("FR-282-AC-1", "FR-282-AC-2")]
    #[test]
    fn tc_2546_001_every_reader_refuses_a_key_that_one_module_declares_twice() {
        let scratch = Scratch::new("tc-2546-001");
        let (one, two) = (("a.yaml", alpha("C-1")), ("b.yaml", alpha("C-2")));
        let same = ("b.yaml", alpha("C-1"));
        for (name, files) in [
            ("first-order", [one.clone(), two.clone()]),
            ("second-order", [two, one.clone()]),
            ("equal-content", [one.clone(), same]),
            ("one-file-twice", [one.clone(), one]),
        ] {
            let module = module_of(&scratch, name, &files);
            let listed: Vec<&str> = files.iter().map(|(file, _)| *file).collect();
            let expected = repeated(&module, name, &listed);
            for (reader, error) in refusals(&module, std::slice::from_ref(&module)) {
                assert_eq!(error, expected, "{name}, {reader}");
            }
            assert_eq!(expected.code().as_str(), "QQ-1044");
            let message = expected.to_string();
            for part in [name, "example.invalid/alpha@2", listed[0], listed[1]] {
                assert!(message.contains(part), "no {part}: {message}");
            }
            for hidden in ["sentinel-text", "Synthetic alpha"] {
                assert!(!message.contains(hidden), "{message}");
            }
        }
    }

    #[trace("FR-282-AC-3")]
    #[test]
    fn tc_2546_002_a_repeated_key_refuses_the_set_and_a_shared_key_does_not() {
        let scratch = Scratch::new("tc-2546-002");
        let asked = module_of(&scratch, "asked", &[("own.yaml", alpha("C-1"))]);
        let shared = module_of(&scratch, "shared", &[("own.yaml", alpha("C-2"))]);
        let both = [asked.clone(), shared];
        let keys = declared_clause_sets_in_module_set(&asked, &both, &mut Vec::new());
        assert_eq!(keys.expect("two modules may share a key"), [alpha_ref()]);

        let broken = module_of(
            &scratch,
            "broken",
            &[("a.yaml", alpha("C-1")), ("b.yaml", alpha("C-2"))],
        );
        let expected = repeated(&broken, "broken", &["a.yaml", "b.yaml"]);
        for (reader, error) in installed_refusals(&asked, &[asked.clone(), broken]) {
            assert_eq!(error, expected, "{reader}");
        }
    }

    #[trace("FR-096")]
    #[test]
    fn tc_379_080_a_duplicate_context_dimension_is_refused_not_overwritten() {
        let mut context = Context::new();
        context
            .insert("jurisdiction", "eu")
            .expect("first wins nothing");
        let error = context
            .insert("jurisdiction", "us")
            .expect_err("a second value for one dimension is a premise failure");
        assert_eq!(error.code(), crate::ErrorCode::ContextKeyDuplicated);
        // The first value is still the only one: a refused insert must not
        // have half-applied.
        assert_eq!(
            context.as_map().get("jurisdiction").map(String::as_str),
            Some("eu")
        );
    }

    #[trace("FR-096")]
    #[test]
    fn tc_379_081_context_entries_must_be_key_equals_value() {
        assert_eq!(
            Context::from_entries(&["jurisdiction"])
                .expect_err("no separator")
                .code(),
            crate::ErrorCode::ContextEntryMalformed
        );
        assert_eq!(
            Context::from_entries(&["jurisdiction="])
                .expect_err("empty value")
                .code(),
            crate::ErrorCode::ContextEntryMalformed
        );
        let parsed = Context::from_entries(&["jurisdiction = eu ", "tier=1"]).expect("parses");
        assert_eq!(
            parsed.as_map().get("jurisdiction").map(String::as_str),
            Some("eu")
        );
        assert_eq!(parsed.as_map().len(), 2);
    }
}
