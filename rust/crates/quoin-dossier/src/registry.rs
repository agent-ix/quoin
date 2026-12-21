// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The document registry (FR-191).
//!
//! A generator is registered once per document kind. Registry order is the
//! fixed bundle order and the order of every report, so the SRS,
//! architecture, trace-matrix and RMM generators of later tickets register in
//! that order and nothing else decides it.

use std::path::PathBuf;
use std::sync::Arc;

use serde_json::Value;

use crate::error::{DossierError, DossierErrorCode, SourceFailure};
use crate::gap::Gap;
use crate::trace_matrix_profile::TraceMatrixProfile;
use ix_trace_rs::implements;

/// What identifies one dossier document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DocumentSpec {
    /// The `--doc` selector and the `document_kind` frontmatter value.
    pub kind: &'static str,
    /// The document id, for example `DOS-SRS`; also the file stem.
    pub id: &'static str,
    /// The document title.
    pub title: &'static str,
    /// Whether the document needs `--as-of` (and records it as `as_of`).
    pub needs_as_of: bool,
}

/// One authored string field a document generator renders for context checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContextDecisionField {
    /// Exact source-record kind.
    pub record_type: &'static str,
    /// Exact string member rendered from that source record.
    pub field: &'static str,
}

/// Everything a generator may read. A run reads no wall clock: time arrives
/// only as `as_of`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inputs {
    /// The repository scope the records are read from.
    pub scope: PathBuf,
    /// Caller-declared FR-085 package identity of the selected one-member source.
    pub scope_identity: Option<String>,
    /// Module roots to resolve record types in.
    pub modules: Vec<PathBuf>,
    /// Clause-binding reports.
    pub clause_bindings: Vec<PathBuf>,
    /// Binding clauses from submission sections that select `security-controls`.
    pub security_control_clauses: Vec<String>,
    /// Asset fields explicitly required by applicable `security-controls` submission sections.
    pub security_control_asset_fields: Vec<String>,
    /// The regulatory pack, where a document needs one.
    pub pack: Option<String>,
    /// Clause binding selecting the SOUP report source.
    pub soup_binding: Option<PathBuf>,
    /// Optional SOUP record directory, passed to the source unchanged.
    pub soup_records: Option<PathBuf>,
    /// Optional public support statements, passed to the source unchanged.
    pub soup_support: Option<PathBuf>,
    /// Committed `quoin.release-snapshot/v1` source for the release record.
    pub snapshot: Option<PathBuf>,
    /// Engineering Assurance release-verify result for the release record.
    pub release_verify: Option<PathBuf>,
    /// Engineering Assurance approval-trail results, one per record (FR-250).
    pub approval_trails: Vec<PathBuf>,
    /// Record ids explicitly required by submission-profile sections (FR-250).
    pub expected_approval_records: Option<Vec<String>>,
    /// Authored decision records loaded once for a submission run.
    #[doc(hidden)]
    pub context_decision_sources: Option<Vec<ContextDecisionSource>>,
    /// The explicit evaluation instant, an RFC 3339 string.
    pub as_of: Option<String>,
    /// The document version written into every generated file.
    pub version: String,
    /// Exact `quoin --version` output for this running executable.
    pub producer_version: String,
}

/// One validated authored source record shared by DOS-DL and DOS-PKG.
#[doc(hidden)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextDecisionSource {
    /// The source directory and record type.
    pub record_type: String,
    /// The source file used for diagnostics and package gap details.
    pub path: PathBuf,
    /// The parsed and schema-validated source record.
    pub value: Value,
}

/// What a generator produces: the document body and the gaps it met.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Generated {
    /// Markdown between the frontmatter and the `Gaps` section.
    pub body: String,
    /// Optional source-derived version for documents whose version is part of
    /// the source record rather than a caller-selected report version.
    pub document_version: Option<String>,
    /// The missing inputs, in any order; the writer sorts them.
    pub gaps: Vec<Gap>,
}

/// Produces one document from the repository's records.
pub trait Generator: Send + Sync {
    /// Which document this generator writes.
    fn spec(&self) -> DocumentSpec;

    /// Authored string fields this document actually renders for context checks.
    fn context_decision_fields(&self) -> &'static [ContextDecisionField] {
        &[]
    }

    /// Whether this run needs an explicit evaluation instant. A source-backed
    /// document may have no source selected and report that absence as a gap.
    fn requires_as_of(&self, _inputs: &Inputs) -> bool {
        self.spec().needs_as_of
    }

    /// Whether a supplied evaluation instant is written into the document as
    /// `as_of`. By default only a document that needs one records it.
    fn records_as_of(&self, inputs: &Inputs) -> bool {
        self.requires_as_of(inputs)
    }

    /// Whether generation needs the caller-selected document version.
    fn requires_version(&self) -> bool {
        true
    }

    /// Whether generation reads record types from [`Inputs::modules`], so the
    /// caller resolves a module set only for a selection that needs one.
    fn reads_modules(&self) -> bool {
        false
    }

    /// Whether an unfiltered export includes the document only when
    /// `--release` is given, because the document carries no version of its
    /// own and `quire export` takes its identity from `--release` alone.
    fn exports_only_with_release(&self) -> bool {
        false
    }

    /// Compute the document in memory.
    ///
    /// # Errors
    ///
    /// Returns the failed source when a record reader fails (exit 3).
    fn generate(&self, inputs: &Inputs) -> Result<Generated, SourceFailure>;

    /// Select a trace-matrix profile for this generator when it is the matrix
    /// consumer. Other generators ignore the profile.
    fn set_trace_matrix_profile(&mut self, _profile: Arc<TraceMatrixProfile>) -> bool {
        false
    }
}

/// The registered generators, in fixed order.
#[derive(Default)]
pub struct Registry {
    generators: Vec<Box<dyn Generator>>,
}

impl Registry {
    /// An empty registry.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a generator after those already registered.
    ///
    /// # Errors
    ///
    /// Returns [`DossierErrorCode::RegistryConflict`] when a registered
    /// generator already claims the kind or the id.
    pub fn register(&mut self, generator: Box<dyn Generator>) -> Result<(), DossierError> {
        let spec = generator.spec();
        if let Some(existing) = self
            .specs()
            .find(|other| other.kind == spec.kind || other.id == spec.id)
        {
            return Err(DossierError::new(
                DossierErrorCode::RegistryConflict,
                format!(
                    "document {} ({}) conflicts with registered {} ({})",
                    spec.kind, spec.id, existing.kind, existing.id
                ),
            ));
        }
        self.generators.push(generator);
        Ok(())
    }

    /// Select a trace-matrix profile on the registered matrix generator. The
    /// run's ordinary document selection remains unchanged.
    ///
    /// # Errors
    ///
    /// Returns [`DossierErrorCode::InvalidTraceMatrixProfile`] when this
    /// registry has no trace-matrix generator.
    #[implements("FR-253-AC-6")]
    pub fn set_trace_matrix_profile(
        &mut self,
        profile: TraceMatrixProfile,
    ) -> Result<(), DossierError> {
        let profile = Arc::new(profile);
        let selected = self
            .generators
            .iter_mut()
            .any(|generator| generator.set_trace_matrix_profile(Arc::clone(&profile)));
        if selected {
            Ok(())
        } else {
            Err(DossierError::new(
                DossierErrorCode::InvalidTraceMatrixProfile,
                "trace-matrix profile selected but no trace-matrix generator is registered",
            ))
        }
    }

    /// Every registered spec, in registry order.
    pub(crate) fn specs(&self) -> impl Iterator<Item = DocumentSpec> + '_ {
        self.generators.iter().map(|generator| generator.spec())
    }

    /// Whether the named generator renders the exact source field.
    #[must_use]
    #[implements("FR-244-AC-9")]
    pub(crate) fn supports_context_decision(
        &self,
        document: &str,
        record_type: &str,
        field: &str,
    ) -> bool {
        self.generators.iter().any(|generator| {
            generator.spec().kind == document
                && generator.context_decision_fields().iter().any(|supported| {
                    supported.record_type == record_type && supported.field == field
                })
        })
    }

    /// Whether any document `kinds` selects reads modules. A selection that
    /// does not resolve reads none: `generate`, `check` and `export` report it.
    #[must_use]
    pub fn reads_modules(&self, kinds: &[String]) -> bool {
        self.select(kinds)
            .is_ok_and(|selected| selected.iter().any(|generator| generator.reads_modules()))
    }

    /// Resolve `--doc` values to generators, in registry order. An empty
    /// selection selects every registered kind. Repeats collapse.
    ///
    /// # Errors
    ///
    /// Returns [`DossierErrorCode::UnknownKind`] naming every unknown value
    /// and the kinds that exist.
    pub(crate) fn select(&self, kinds: &[String]) -> Result<Vec<&dyn Generator>, DossierError> {
        if self.generators.is_empty() {
            return Err(DossierError::new(
                DossierErrorCode::NoDocuments,
                "no dossier documents are registered in this build, so there is nothing to select; \
                 the srs, architecture, trace-matrix and rmm generators register in PLAT-1437 and PLAT-1438",
            ));
        }
        if kinds.is_empty() {
            return Ok(self.generators.iter().map(AsRef::as_ref).collect());
        }
        let unknown: Vec<&str> = kinds
            .iter()
            .map(String::as_str)
            .filter(|kind| self.specs().all(|spec| spec.kind != *kind))
            .collect();
        if !unknown.is_empty() {
            let known: Vec<&str> = self.specs().map(|spec| spec.kind).collect();
            return Err(DossierError::new(
                DossierErrorCode::UnknownKind,
                format!(
                    "unknown document kind {}; the kinds are {}",
                    unknown.join(", "),
                    known.join(", ")
                ),
            )
            .with_context("kind", unknown.join(",")));
        }
        Ok(self
            .generators
            .iter()
            .map(AsRef::as_ref)
            .filter(|generator| kinds.iter().any(|kind| kind == generator.spec().kind))
            .collect())
    }
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]
mod tests {
    use super::*;
    use crate::testing::{doc, registry};
    use ix_trace_rs::trace;

    fn three() -> Registry {
        registry(vec![
            doc("srs", "DOS-SRS", false),
            doc("architecture", "DOS-ARCH", false),
            doc("rmm", "DOS-RMM", false),
        ])
    }

    fn ids(selected: &[&dyn Generator]) -> Vec<&'static str> {
        selected
            .iter()
            .map(|generator| generator.spec().id)
            .collect()
    }

    #[trace("FR-191-AC-8")]
    #[test]
    fn no_selector_selects_every_kind_in_registry_order() {
        let registry = three();
        assert_eq!(
            ids(&registry.select(&[]).unwrap()),
            ["DOS-SRS", "DOS-ARCH", "DOS-RMM"]
        );
    }

    #[trace("FR-191-AC-8")]
    #[test]
    fn selection_is_in_registry_order_whatever_the_flag_order() {
        let registry = three();
        let kinds = ["rmm", "srs", "rmm"].map(str::to_owned);
        assert_eq!(
            ids(&registry.select(&kinds).unwrap()),
            ["DOS-SRS", "DOS-RMM"]
        );
    }

    #[trace("FR-191-AC-3")]
    #[test]
    fn an_unknown_kind_is_named_with_the_known_ones() {
        let registry = three();
        let error = registry
            .select(&["srs".to_owned(), "nope".to_owned()])
            .err()
            .unwrap();
        assert_eq!(error.code(), DossierErrorCode::UnknownKind);
        assert!(error.message().contains("nope"));
        assert!(error.message().contains("architecture"));
    }

    #[trace("FR-191")]
    #[test]
    fn a_second_generator_for_one_kind_or_id_is_refused() {
        let mut registry = three();
        let kind = registry
            .register(Box::new(doc("srs", "DOS-OTHER", false)))
            .unwrap_err();
        let id = registry
            .register(Box::new(doc("other", "DOS-SRS", false)))
            .unwrap_err();
        assert_eq!(kind.code(), DossierErrorCode::RegistryConflict);
        assert_eq!(id.code(), DossierErrorCode::RegistryConflict);
        assert_eq!(registry.specs().count(), 3);
    }

    #[trace("FR-191")]
    #[test]
    fn an_empty_registry_refuses_every_selection_with_exit_2() {
        let registry = Registry::new();
        for kinds in [&[][..], &["srs".to_owned()][..]] {
            let error = registry.select(kinds).err().unwrap();
            assert_eq!(error.code(), DossierErrorCode::NoDocuments);
            assert_eq!(error.outcome().code(), 2);
        }
    }
}
