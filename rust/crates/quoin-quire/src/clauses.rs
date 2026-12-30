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
//!
//! A module can name a schema file of another module, which the engine reads only
//! when one load has both. The functions that read one module take the modules
//! `beside` it for that: the caller knows which modules are installed, and nothing
//! here looks for them. The answers are about the one module alone.

use std::collections::BTreeMap;
use std::sync::Arc;

use ix_trace_rs::implements;
use quoin_quire_types::{ClausePolicy, OutputPolicy, SetPolicy};

use crate::error::{Error, Result};
use crate::ids::{ClauseSetAuthority, ClauseSetId, ClauseSetRef, ClauseSetVersion, ModuleRoot};
use crate::modules::{Notice, NoticeKind};

/// Local reader types. These never enter the evaluation or publishing APIs.
pub use quire_rs::clauses::{
    ClauseSet, TextOverlay, TextRights, apply_text_overlay, parse_text_overlay,
};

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
    beside: &[ModuleRoot],
    set: &ClauseSetRef,
    context: &Context,
    notices: &mut Vec<Notice>,
) -> Result<quire_rs::ClauseBindingReport> {
    let sets = load_strict(module, beside, notices)?;
    let loaded = exact(sets.iter().map(Arc::as_ref), set)?;
    Ok(loaded.evaluate(context.as_map()))
}

/// Evaluate every clause set the module at `module` declares against
/// `context`, from one load of the module, in the engine's key order.
///
/// # Errors
/// [`Error::ModuleLoad`] when the module or one `beside` it does not load
/// strictly, and [`Error::ContextEntryMalformed`] when a loaded set has an empty
/// identity field.
pub fn evaluate_all(
    module: &ModuleRoot,
    beside: &[ModuleRoot],
    context: &Context,
    notices: &mut Vec<Notice>,
) -> Result<Vec<(ClauseSetRef, quire_rs::ClauseBindingReport)>> {
    load_strict(module, beside, notices)?
        .iter()
        .map(|set| Ok((set_ref(set)?, set.evaluate(context.as_map()))))
        .collect()
}

/// The discharge policy of every clause, grouped by exact clause-set identity.
///
/// The loaded Quire clause set is the source of this metadata; it is kept
/// separate from `clause-binding-v1`, which does not include approval roles or
/// the output catalog.
///
/// # Errors
/// [`Error::ModuleLoad`] when the module or one `beside` it does not load
/// strictly, or [`Error::ContextEntryMalformed`] when a set identity is malformed.
pub fn clause_policies(
    module: &ModuleRoot,
    beside: &[ModuleRoot],
) -> Result<BTreeMap<ClauseSetRef, SetPolicy>> {
    if !declares_sets(module.as_path())? {
        return Ok(BTreeMap::new());
    }
    load_strict(module, beside, &mut Vec::new())?
        .iter()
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

#[implements("FR-211-AC-1", "FR-211-AC-64")]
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
                    needs: clause.needs.get(name).cloned().unwrap_or_default(),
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
/// [`Error::ModuleLoad`] when any installed module fails strict loading, when
/// `module` is not present in `module_roots`, or when one of its clauses needs
/// evidence that no record can show ([`refuse_unknown_facts`]).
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

    let registry = load_profile_registry(&roots, requested)?;
    refuse_unknown_facts(loaded, &registry)?;

    loaded
        .clause_sets
        .iter()
        .map(|set| Ok((set_ref(set)?, set_policy(set))))
        .collect()
}

/// Refuse `module` when one of its clauses needs a fact that its kind of evidence
/// does not have, or a kind that two installed modules declare differently: the
/// clause could then never close, or by the wrong meaning.
///
/// Only the clauses of `module` are looked at, so a fault of another module stops
/// no pack that does not need the same kind. A kind that no module declares is let
/// through, because a pack also loads without the module that owns its kinds.
#[implements("FR-070-AC-17")]
fn refuse_unknown_facts(
    module: &quire_rs::loader::LoadedModule,
    registry: &quire_rs::Registry,
) -> Result<()> {
    let declared_differently = |kind: &str| {
        registry
            .diagnostics()
            .iter()
            .find_map(|diagnostic| match diagnostic {
                quire_rs::Diagnostic::DuplicateEvidenceKind { name, modules } if name == kind => {
                    Some(modules)
                }
                _ => None,
            })
    };
    for set in &module.clause_sets {
        for clause in &set.clauses {
            for (kind, facts) in clause.needs.values().flatten() {
                let Some(declared) = registry.evidence_kinds().get(kind) else {
                    continue;
                };
                let reason = if let Some(modules) = declared_differently(kind) {
                    format!(
                        "which the modules {} declare differently",
                        modules.join(", ")
                    )
                } else if let Some(fact) = facts
                    .iter()
                    .find(|fact| !declared.facts.contains_key(*fact))
                {
                    format!("which does not have the fact '{fact}'")
                } else {
                    continue;
                };
                return Err(Error::ModuleLoad {
                    path: module.root.clone(),
                    reason: format!(
                        "clause '{}' of {} needs the evidence kind '{kind}', {reason}",
                        clause.id,
                        set.key()
                    ),
                });
            }
        }
    }
    Ok(())
}

/// The exact clause-set keys the module rooted at `module` declares, in the
/// engine's key order; empty for a module whose manifest lists no clause sets.
///
/// # Errors
/// [`Error::ModuleLoad`] when a module that lists clause sets or crosswalk sets, or
/// one `beside` it, does not load strictly, and when the manifest cannot be read to tell.
pub fn declared_clause_sets(
    module: &ModuleRoot,
    beside: &[ModuleRoot],
    notices: &mut Vec<Notice>,
) -> Result<Vec<ClauseSetRef>> {
    if !declares_sets(module.as_path())? {
        return Ok(Vec::new());
    }
    load_strict(module, beside, notices)?
        .iter()
        .map(|set| set_ref(set))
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
    let loaded = exact(registry.clause_sets(), set)?;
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
/// [`Error::ClauseSetRepeated`] when one module declares one exact clause-set or
/// crosswalk-set version more than once.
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
        refuse_repeated_sets(module)?;
    }
    Ok(outcome.modules)
}

/// Refuse a module that declares one exact clause-set or crosswalk-set version
/// more than once, whatever the declarations hold.
///
/// Quire keeps the first declaration, and reports only one that differs and not
/// its file. `module` must have loaded without a failure: its sets then follow
/// the manifest's lists one for one. The two kinds of set have keys of their own,
/// so one key in both lists is no repetition.
#[implements("FR-282-AC-1", "FR-282-AC-2", "FR-282-AC-6")]
fn refuse_repeated_sets(module: &quire_rs::loader::LoadedModule) -> Result<()> {
    let clause_sets = repeated_key(module.clause_sets.iter().map(|set| set.key()));
    let crosswalk_sets = repeated_key(module.crosswalk_sets.iter().map(|set| set.key()));
    if clause_sets.is_none() && crosswalk_sets.is_none() {
        return Ok(());
    }
    let listed = quire_rs::loader::manifest::load_manifest(&module.root).map_err(|reason| {
        Error::ModuleLoad {
            path: module.root.clone(),
            reason,
        }
    })?;
    let refuse = |kind, key: quire_rs::ClauseSetKey, at: &[usize], files: &[String]| {
        Err(Error::ClauseSetRepeated {
            module: module.name.clone(),
            root: module.root.clone(),
            kind,
            key: key.to_string(),
            files: at.iter().filter_map(|at| files.get(*at).cloned()).collect(),
        })
    };
    if let Some((key, at)) = clause_sets {
        return refuse("clause set", key, &at, &listed.clause_sets);
    }
    if let Some((key, at)) = crosswalk_sets {
        return refuse("crosswalk set", key, &at, &listed.crosswalk_sets);
    }
    Ok(())
}

/// The first key, in key order, that `keys` holds more than once, with the
/// places where it stands.
fn repeated_key(
    keys: impl Iterator<Item = quire_rs::ClauseSetKey>,
) -> Option<(quire_rs::ClauseSetKey, Vec<usize>)> {
    let mut declared: BTreeMap<quire_rs::ClauseSetKey, Vec<usize>> = BTreeMap::new();
    for (position, key) in keys.enumerate() {
        declared.entry(key).or_default().push(position);
    }
    declared
        .into_iter()
        .find(|(_, positions)| positions.len() > 1)
}

/// Load the complete module set under Quire's strict vocabulary rules while
/// leaving a key that two modules declare to the caller, which can report both
/// module names as the profile contract requires. The caller has already refused
/// a key that one of these modules declares more than once.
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

/// The licence-restricted clause sets and crosswalk sets of the module rooted at
/// `module`, as the engine's `check_publishable` reports them; empty means no
/// restricted set.
/// A fault of a module `beside` it is not one of `module`.
///
/// Quoin restates no rights rule: the verdict is the engine's alone. A module
/// that declares sets of either kind and does not load is an error here and never
/// an empty answer, because a module whose sets could not be read must not be
/// taken for one without licensed text. A module that fails to load for any
/// other reason and declares no set has none to restrict, so the
/// engine's other load verdicts (semantic-contract problems that `module
/// inspect` reports) do not decide pack status.
///
/// # Errors
/// [`Error::ModuleLoad`] when a module that declares sets does not load,
/// naming the failing file where the engine names one, and when the manifest
/// cannot be read to tell.
#[implements("FR-137-AC-13", "FR-137-AC-14", "FR-137-AC-15")]
pub fn restricted_clause_sets(
    module: &ModuleRoot,
    beside: &[ModuleRoot],
) -> Result<Vec<quire_rs::RestrictedClauseSet>> {
    match load_own(module, beside) {
        Ok(loaded) => {
            refuse_repeated_sets(&loaded)?;
            Ok(quire_rs::check_publishable(&loaded))
        }
        Err(error) if declares_sets(module.as_path())? => Err(error),
        Err(_) => Ok(Vec::new()),
    }
}

/// `module` as it loads together with the modules `beside` it.
///
/// Only the modules named here are read. A failure counts as one of `module`
/// unless its path is below the root of one `beside` alone, so none of `module` is
/// passed over.
///
/// # Errors
/// [`Error::ModuleLoad`] with the first failure of `module`.
#[implements("FR-137-AC-13", "FR-137-AC-14")]
fn load_own(module: &ModuleRoot, beside: &[ModuleRoot]) -> Result<quire_rs::loader::LoadedModule> {
    let root = module.as_path();
    let outcome = quire_rs::loader::load_module_set(&with_beside(module, beside));
    let of_another = |path: &std::path::Path| {
        !path.starts_with(root) && beside.iter().any(|other| path.starts_with(other.as_path()))
    };
    let failure = outcome
        .manifest_errors
        .iter()
        .map(|failure| (&failure.path, &failure.message))
        .chain(
            outcome
                .failures
                .iter()
                .map(|failure| (&failure.path, &failure.reason)),
        )
        .find(|(path, _)| !of_another(path));
    if let Some((path, reason)) = failure {
        return Err(Error::ModuleLoad {
            path: path.clone(),
            reason: reason.clone(),
        });
    }
    let loaded = outcome
        .modules
        .into_iter()
        .find(|loaded| loaded.root == root)
        .ok_or_else(|| Error::ModuleLoad {
            path: root.to_path_buf(),
            reason: "no module loaded at this root".to_owned(),
        })?;
    // Quire notes a `$ref` that leads nowhere on the declaration and lists no
    // failure for it.
    let unresolved = loaded.archetypes.iter().find_map(|declared| {
        let error = declared.frontmatter_schema_ref_error.as_ref()?;
        let schema = declared.frontmatter_schema_path.as_deref();
        Some(format!(
            "the frontmatter schema {} of {}: {error}",
            schema.unwrap_or_default(),
            declared.name
        ))
    });
    match unresolved {
        Some(reason) => Err(Error::ModuleLoad {
            path: root.join("manifest.yaml"),
            reason,
        }),
        None => Ok(loaded),
    }
}

fn with_beside<'a>(module: &'a ModuleRoot, beside: &'a [ModuleRoot]) -> Vec<&'a std::path::Path> {
    std::iter::once(module)
        .chain(beside)
        .map(ModuleRoot::as_path)
        .collect()
}

/// The licence-restricted sets declared by `module`, resolving its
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

/// Whether the module's `manifest.yaml` lists a `clause_sets` or
/// `crosswalk_sets` entry.
fn declares_sets(root: &std::path::Path) -> Result<bool> {
    let manifest = root.join("manifest.yaml");
    let unreadable = |reason: String| Error::ModuleLoad {
        path: manifest.clone(),
        reason,
    };
    let bytes = std::fs::read_to_string(&manifest).map_err(|e| unreadable(e.to_string()))?;
    let value = quoin_yaml::from_str(&bytes).map_err(|e| unreadable(e.to_string()))?;
    Ok(["clause_sets", "crosswalk_sets"]
        .iter()
        .filter_map(|key| value.get(*key))
        .any(|sets| !sets.is_null() && sets.as_array().is_none_or(|list| !list.is_empty())))
}

/// Compare two exact versions of the same clause set.
///
/// # Errors
/// As [`evaluate`], plus [`Error::ClauseSetNotComparable`] when the engine
/// refuses the comparison.
pub fn diff(
    module: &ModuleRoot,
    beside: &[ModuleRoot],
    before: &ClauseSetRef,
    after: &ClauseSetRef,
    notices: &mut Vec<Notice>,
) -> Result<quire_rs::ClauseSetDiff> {
    let sets = load_strict(module, beside, notices)?;
    let before = exact(sets.iter().map(Arc::as_ref), before)?;
    let after = exact(sets.iter().map(Arc::as_ref), after)?;
    quire_rs::diff_clause_sets(before, after).map_err(|error| Error::ClauseSetNotComparable {
        reason: error.to_string(),
    })
}

/// The clause sets of `module`, in the engine's key order, from a load together
/// with the modules `beside` it.
///
/// Clause sets load **strictly**: a second declaration of one
/// authority/id/version key is a refusal, not a first-wins warning.
/// A rights-bearing clause set resolved by luck of load order is not a
/// contract anybody can rely on.
#[implements("FR-137-AC-14")]
fn load_strict(
    module: &ModuleRoot,
    beside: &[ModuleRoot],
    notices: &mut Vec<Notice>,
) -> Result<Vec<Arc<quire_rs::ClauseSet>>> {
    let mut loaded = load_own(module, beside)?;
    refuse_repeated_sets(&loaded)?;
    let registry = load_profile_registry(&with_beside(module, beside), module.as_path())?;
    crate::modules::collect(NoticeKind::ModuleLoad, registry.diagnostics(), notices);
    loaded.clause_sets.sort_by_key(|set| set.key());
    Ok(loaded.clause_sets)
}

fn exact<'a>(
    sets: impl Iterator<Item = &'a quire_rs::ClauseSet>,
    wanted: &ClauseSetRef,
) -> Result<&'a quire_rs::ClauseSet> {
    let sets: Vec<&quire_rs::ClauseSet> = sets.collect();
    sets.iter()
        .copied()
        .find(|set| {
            set.authority == wanted.authority.as_str()
                && set.id == wanted.id.as_str()
                && set.version == wanted.version.as_str()
        })
        .ok_or_else(|| {
            let available: Vec<String> = sets
                .iter()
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
            clause_policies(&module, &[]).expect("approval roles are read from loaded module data");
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

    #[trace("FR-070-AC-17")]
    #[test]
    fn a_fact_that_its_kind_does_not_have_is_refused_in_the_module_set() {
        const KINDS: &str = "name: kinds\nversion: 1.0.0\nevidence_kinds:\n  approved-procedure:\n    \
             description: A procedure.\n    facts: {approval: Who approved it.}\n";
        let other_kinds = KINDS
            .replace("name: kinds", "name: other-kinds")
            .replace("Who approved it.", "When it was approved.");
        let open = |scratch: &Scratch, manifest: &str| {
            std::fs::write(scratch.path().join("manifest.yaml"), manifest).expect("a manifest");
            ModuleRoot::open(scratch.path()).expect("a module root")
        };
        let scratch = Scratch::new("needs-in-a-set");
        let pack = write_module(&scratch, &[("with-needs", "none")]);
        let path = scratch.path().join("with-needs.yaml");
        let plain = std::fs::read_to_string(&path).expect("the clause set is readable");
        let needing = |fact: &str| {
            plain.replace(
                "clauses:\n  - id: C-1\n    force: mandatory",
                &format!(
                    "outputCatalog:\n  procedure: {{kind: procedure, description: A procedure.}}\n\
                     clauses:\n  - id: C-1\n    force: mandatory\n    expectedOutputs: [procedure]\n    \
                     needs:\n      procedure:\n        approved-procedure: [{fact}]"
                ),
            )
        };
        let kinds_at = Scratch::new("needs-kinds");
        let kinds = open(&kinds_at, KINDS);
        let other_at = Scratch::new("needs-other-kinds");
        let other = open(&other_at, &other_kinds);
        let read = |beside: &[&ModuleRoot]| {
            let roots: Vec<ModuleRoot> = std::iter::once(&pack)
                .chain(beside.iter().copied())
                .cloned()
                .collect();
            clause_policies_in_module_set(&pack, &roots).map(|sets| sets.len())
        };

        std::fs::write(&path, needing("approval")).expect("the needs are written");
        assert_eq!(read(&[]).expect("without the kinds"), 1);
        assert_eq!(read(&[&kinds]).expect("with the kinds"), 1);
        let twice = read(&[&kinds, &other])
            .expect_err("two meanings")
            .to_string();
        for part in ["C-1", "approved-procedure", "kinds, other-kinds"] {
            assert!(twice.contains(part), "{part}: {twice}");
        }

        std::fs::write(&path, needing("aproval")).expect("the needs are written");
        let misspelt = read(&[&kinds]).expect_err("a misspelt fact").to_string();
        assert!(
            misspelt.contains("'aproval'") && misspelt.contains("C-1"),
            "{misspelt}"
        );

        // The fault of one pack, or a kind that only others use, stops no pack.
        let sound_at = Scratch::new("needs-nothing");
        write_module(&sound_at, &[("without-needs", "none")]);
        let sound = open(
            &sound_at,
            "name: sound-pack\nversion: 0.1.0\nclause_sets: [without-needs.yaml]\n",
        );
        let all = [pack.clone(), kinds, other, sound.clone()];
        let policies = clause_policies_in_module_set(&sound, &all).expect("another pack");
        assert_eq!(policies.len(), 1);
    }

    #[trace("FR-211-AC-64")]
    #[test]
    fn what_a_clause_needs_reaches_the_policy_of_its_output_alone() {
        let scratch = Scratch::new("clause-needs");
        let module = write_module(&scratch, &[("with-needs", "none")]);
        let path = scratch.path().join("with-needs.yaml");
        let yaml = std::fs::read_to_string(&path)
            .expect("the declared clause set is readable")
            .replace(
                "clauses:\n  - id: C-1\n    force: mandatory",
                "outputCatalog:\n  procedure: {kind: procedure, description: A procedure.}\n  \
                 run: {kind: record, description: A run., producers: [run]}\nclauses:\n  - id: C-1\n    \
                 force: mandatory\n    expectedOutputs: [run, procedure]\n    needs:\n      procedure:\n        \
                 approved-procedure: [approval, original]",
            );
        std::fs::write(path, yaml).expect("the needs are written");

        let policies = clause_policies(&module, &[]).expect("a module without the kinds loads");
        let set = policies.values().next().expect("the set is present");
        let [run, procedure] = set["C-1"].outputs.as_slice() else {
            panic!("{set:?}");
        };
        assert!(run.needs.is_empty());
        assert_eq!(run.producers, ["run"]);
        assert!(procedure.procedure && procedure.producers.is_empty());
        assert_eq!(
            procedure.needs,
            BTreeMap::from([(
                "approved-procedure".to_owned(),
                vec!["approval".to_owned(), "original".to_owned()]
            )])
        );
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
        let reported = restricted_clause_sets(&root, &[]).expect("loads");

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
            restricted_clause_sets(&root, &[]).expect("loads"),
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
            restricted_clause_sets(&root, &[]).expect_err("a missing rights object is no verdict");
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
            restricted_clause_sets(&root, &[]).expect("no clause sets declared"),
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
            (
                "evaluate",
                evaluate(module, &[], &key, &context, notices).err(),
            ),
            (
                "evaluate_all",
                evaluate_all(module, &[], &context, notices).err(),
            ),
            ("clause_policies", clause_policies(module, &[]).err()),
            ("declared", declared_clause_sets(module, &[], notices).err()),
            ("diff", diff(module, &[], &key, &key, notices).err()),
            ("restricted", restricted_clause_sets(module, &[]).err()),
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
            kind: "clause set",
            key: "example.invalid/alpha@2".to_owned(),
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

    /// The crosswalk set `alpha-to-beta@1`, whose rationale is a sentinel.
    fn crosswalk_set(text_rights: &str) -> String {
        format!(
            "schemaVersion: crosswalk-set-v1\nauthority: example.invalid\nid: alpha-to-beta\n\
             title: Synthetic mapping\nversion: \"1\"\nrights:\n  structure: original\n  \
             text: {text_rights}\nprovenance:\n  method: Written by hand\n\
             from: {{authority: example.invalid, id: alpha, version: \"2\"}}\n\
             to: {{authority: example.invalid, id: beta, version: \"2\"}}\nrows:\n  \
             - {{fromClause: C-1, toClause: C-1, relationship: intersects_with, \
             rationale: sentinel-text}}\n"
        )
    }

    /// A module with the clause set `alpha` and these crosswalk-set files.
    fn mapped(scratch: &Scratch, name: &str, files: &[(&str, String)]) -> ModuleRoot {
        let module = module_of(scratch, name, &[("alpha.yaml", alpha("C-1"))]);
        let path = module.as_path().join("manifest.yaml");
        let mut manifest = std::fs::read_to_string(&path).expect("manifest");
        manifest.push_str("crosswalk_sets:\n");
        for (file, body) in files {
            writeln!(manifest, "  - {file}").expect("write to a String");
            std::fs::write(module.as_path().join(file), body).expect("crosswalk set written");
        }
        std::fs::write(path, manifest).expect("manifest written");
        module
    }

    /// Leave the crosswalk sets as the only sets of a [`mapped`] module.
    fn only_mappings(module: &ModuleRoot) {
        let path = module.as_path().join("manifest.yaml");
        let manifest = std::fs::read_to_string(&path).expect("manifest");
        let without = manifest.replace("clause_sets:\n  - alpha.yaml\n", "");
        assert_ne!(manifest, without, "the module lists its clause set");
        std::fs::write(path, without).expect("manifest written");
    }

    #[trace("FR-282-AC-6")]
    #[test]
    fn tc_2546_026_every_reader_refuses_a_crosswalk_set_that_one_module_declares_twice() {
        let scratch = Scratch::new("tc-2546-026");
        let one = ("one.yaml", crosswalk_set("original"));
        let single = mapped(&scratch, "single", std::slice::from_ref(&one));
        let keys = declared_clause_sets(&single, &[], &mut Vec::new());
        assert_eq!(keys.expect("one set of each kind"), [alpha_ref()]);

        let twice = [one, ("two.yaml", crosswalk_set("original"))];
        let module = mapped(&scratch, "twice", &twice);
        let expected = Error::ClauseSetRepeated {
            module: "twice".to_owned(),
            root: module.as_path().to_path_buf(),
            kind: "crosswalk set",
            key: "example.invalid/alpha-to-beta@1".to_owned(),
            files: vec!["one.yaml".to_owned(), "two.yaml".to_owned()],
        };
        for (reader, error) in refusals(&module, std::slice::from_ref(&module)) {
            assert_eq!(error, expected, "{reader}");
        }
        let message = expected.to_string();
        assert!(message.contains("declares crosswalk set"), "{message}");
        // The same for a module that has no clause set.
        only_mappings(&module);
        for (reader, error) in refusals(&module, std::slice::from_ref(&module)) {
            assert_eq!(error, expected, "{reader}, no clause set");
        }
    }

    #[trace("FR-137-AC-15")]
    #[test]
    fn tc_1492_005_a_licensed_crosswalk_set_restricts_its_module() {
        let scratch = Scratch::new("tc-1492-005");
        let restricted = |name: &str, body: String| {
            let module = mapped(&scratch, name, &[("map.yaml", body)]);
            only_mappings(&module);
            restricted_clause_sets(&module, &[])
        };
        let sets = restricted("licensed", crosswalk_set("licensed")).expect("loads");
        let ids: Vec<&str> = sets.iter().map(|set| set.id.as_str()).collect();
        assert_eq!(ids, ["alpha-to-beta"]);
        let open = restricted("open", crosswalk_set("original")).expect("loads");
        assert_eq!(open, [] as [quire_rs::RestrictedClauseSet; 0]);

        let bare = crosswalk_set("licensed").replace("  text: licensed\n", "");
        let error = restricted("bare", bare).expect_err("a set without its rights is no verdict");
        assert_eq!(error.code(), crate::ErrorCode::ModuleLoad);
        assert!(error.to_string().contains("map.yaml"), "{error}");
    }

    /// The outcome of every function that reads the clause sets of `module` alone,
    /// each as the keys of the sets that it answers with.
    fn answers(
        module: &ModuleRoot,
        beside: &[ModuleRoot],
    ) -> [(&'static str, Result<Vec<ClauseSetRef>>); 6] {
        let (key, context) = (alpha_ref(), Context::new());
        let notices = &mut Vec::new();
        [
            (
                "evaluate",
                evaluate(module, beside, &key, &context, notices).map(|_| vec![key.clone()]),
            ),
            (
                "evaluate_all",
                evaluate_all(module, beside, &context, notices)
                    .map(|sets| sets.into_iter().map(|(key, _)| key).collect()),
            ),
            (
                "clause_policies",
                clause_policies(module, beside).map(|sets| sets.into_keys().collect()),
            ),
            ("declared", declared_clause_sets(module, beside, notices)),
            (
                "diff",
                diff(module, beside, &key, &key, notices).map(|_| vec![key.clone()]),
            ),
            (
                "restricted",
                restricted_clause_sets(module, beside).and_then(|sets| {
                    sets.iter()
                        .map(|set| {
                            Ok(ClauseSetRef {
                                authority: ClauseSetAuthority::new(set.authority.as_str())?,
                                id: ClauseSetId::new(set.id.as_str())?,
                                version: ClauseSetVersion::new(set.version.as_str())?,
                            })
                        })
                        .collect()
                }),
            ),
        ]
    }

    #[trace("FR-137-AC-14")]
    #[test]
    fn tc_2550_101_a_module_is_read_with_the_modules_beside_it_and_answers_for_itself() {
        let scratch = Scratch::new("tc-2550-101");
        let licensed = |id: &str| clause_set(id, "licensed");
        let asked = module_of(&scratch, "asked", &[("own.yaml", licensed("alpha"))]);
        let other = module_of(&scratch, "other", &[("own.yaml", licensed("beta"))]);
        let reference = "../other/shared.json";
        let append = |module: &ModuleRoot, types: &str| {
            let manifest = module.as_path().join("manifest.yaml");
            let own = std::fs::read_to_string(&manifest).expect("manifest");
            std::fs::write(&manifest, format!("{own}artifact_types:\n  - {types}\n"))
                .expect("manifest written");
        };
        std::fs::write(other.as_path().join("shared.json"), r#"{"type":"object"}"#)
            .expect("schema");
        append(
            &asked,
            &format!("{{name: widget, frontmatter_schema_ref: {reference}}}"),
        );

        for (reader, answer) in answers(&asked, &[]) {
            let error = answer.expect_err(reader).to_string();
            assert!(error.contains(reference), "{reader}: {error}");
        }
        for (reader, answer) in answers(&asked, std::slice::from_ref(&other)) {
            assert_eq!(answer.expect(reader), [alpha_ref()], "{reader}");
        }

        // A declaration of the other module that does not load has no part in
        // what the asked module restricts; a strict reader refuses.
        append(&other, "{name: old, template_ref: old.md}");
        for (reader, answer) in answers(&asked, std::slice::from_ref(&other)) {
            assert_eq!(answer.is_ok(), reader == "restricted", "{reader}");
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
