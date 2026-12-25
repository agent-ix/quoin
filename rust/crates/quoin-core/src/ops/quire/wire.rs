// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The `quire` domain's request and payload shapes, and the ceilings they are
//! read under.
//!
//! # Nothing here is a new vocabulary
//!
//! Both payloads are built out of types that already cross the boundary:
//! [`Obligation`] and [`CoverageDiagnostic`] from `quoin-quire-types`, which
//! `auditor.audit` and `auditor.advise` already read, and [`PropertyShape`]
//! from `quoin-auditor`, which `auditor.advise` already accepts. Declaring a
//! second `Obligation` here — one for the payload, one for the request — is
//! exactly the hand-written duplicate the schema-source rule forbids, and nothing would
//! compare the two.
//!
//! That reuse is what makes the wiring honest end to end: the obligation
//! `quire.coverage` emits is byte-identical, by construction, to the one
//! `auditor.audit` reads back a moment later.

use std::collections::BTreeMap;

use quoin_auditor::advise::PropertyShape;
pub use quoin_quire_types::FormalizationIdentity;
use quoin_quire_types::{
    CoverageDiagnostic, CoverageMatrixBinder, CoverageMatrixRequirement, ImplementsRecord,
    Obligation, Recognition, UnreadableSource,
};
use serde::{Deserialize, Serialize};

/// The largest `quire.coverage` or `quire.properties` request, in bytes.
///
/// A request here carries a scope, a module list and a document list — paths,
/// nothing more — so 1 MiB is far past anything a real invocation sends and
/// still refuses a stream (rust-style §11). The *reports* are unbounded and do
/// not travel inbound at all, which is the whole reason the walk happens on
/// this side of the boundary.
pub const MAX_REQUEST_BYTES: usize = 1024 * 1024;

/// The largest single path field, in bytes.
pub const MAX_SCALAR_BYTES: usize = 4096;

/// The request accepted by `quire.coverage`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct CoverageRequest {
    /// The repository root to derive obligations from.
    pub scope: String,
    /// Module roots supplying the traceability model, in the order given.
    ///
    /// Empty is not "no modules": it is ambient discovery, the resolution
    /// `quire coverage` performs with no `--module`. A closed set replaces
    /// discovery rather than adding to it (quire-rs#405).
    #[serde(default)]
    pub modules: Vec<String>,
    /// Preserve Quire's source/document/id tuples for the FR-205 consumer.
    #[serde(default)]
    pub include_formalization_identities: bool,
}

/// The request accepted by `quire.advise_inputs`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct AdviseInputsRequest {
    /// The repository root to derive obligations and selected documents from.
    pub scope: String,
    /// Module roots supplying the traceability and property models.
    #[serde(default)]
    pub modules: Vec<String>,
}

/// The request accepted by `quire.document_snapshot`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct DocumentSnapshotRequest {
    /// The repository whose canonical `spec/` document set is loaded.
    pub scope: String,
    /// A document folder to list the unread documents of.
    #[serde(default)]
    pub bundle: Option<String>,
}

/// One selected document and its single full-content read result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct DocumentSnapshotEntry {
    /// Canonical absolute path of the selected document.
    pub path: String,
    /// Verbatim document text when the read succeeded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    /// The reason the selected document could not be read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// The payload `quire.document_snapshot` returns to command-local consumers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct DocumentSnapshotPayload {
    /// Every document selected by Quire's canonical repository walker.
    pub documents: Vec<DocumentSnapshotEntry>,
    /// The documents and directories of the requested bundle that Quire does not
    /// read, with paths relative to the bundle.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unread: Vec<DocumentSnapshotEntry>,
}

/// The strict request accepted by `quire.design_matrix`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct DesignMatrixRequest {
    /// The repository root to derive obligations from.
    pub scope: String,
    /// Module roots supplying the traceability model, in the order given.
    #[serde(default)]
    pub modules: Vec<String>,
}

/// The request accepted by `quire.design_join`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct DesignJoinRequest {
    /// The repository root to join design relations for.
    pub scope: String,
    /// Module roots supplying the relation declarations, in order.
    #[serde(default)]
    pub modules: Vec<String>,
}

/// The payload `quire.coverage` writes to stdout.
///
/// The engine's obligations, diagnostics and static matrix, plus the source
/// symbol inventory used by evidence audit. Totals, rows and the status census
/// remain rendered by `quire` itself and are not carried here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct CoveragePayload {
    /// The obligations the run derived, in the engine's order.
    pub obligations: Vec<Obligation>,
    /// The run's diagnostics, in the engine's order.
    pub diagnostics: Vec<CoverageDiagnostic>,
    /// The engine's per-criterion static matrix, omitted when empty exactly
    /// as quire omits it — so a caller forwarding this field to
    /// `matrix.build` forwards the absence too.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub coverage_matrix: Vec<CoverageMatrixRequirement>,
    /// Current source symbols, including tests without trace tags.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub source_symbols: Vec<CoverageMatrixBinder>,
    /// Source files the symbol walk could not read or parse, so a test they
    /// hold is missing from `source_symbols` (FR-030-AC-49).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unreadable_sources: Vec<UnreadableSource>,
    /// Tests of projects nested below the scope (FR-030-AC-78).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub nested_tests: Vec<CoverageMatrixBinder>,
    /// Every id the specification declares, criterion or not, in byte order
    /// (FR-120). A test may carry any of them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub declared_ids: Vec<String>,
    /// The loaded modules, and the stated criteria that none of them recognizes
    /// (FR-283).
    #[serde(default)]
    pub recognition: Recognition,
    /// The ordered permitted values of each declared carried field, keyed by
    /// the carried name (quire-rs FR-090), omitted when empty as quire omits
    /// it. The class floors (FR-160) read the legal classes from here.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub carried_vocabulary: BTreeMap<String, Vec<String>>,
    /// Exact row identities, present only for the FR-205 consumer request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub formalization_identities: Option<Vec<FormalizationIdentity>>,
}

/// The combined Quire results consumed by `quoin advise` from one Spec load.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct AdviseInputsPayload {
    /// Coverage obligations and diagnostics.
    pub coverage: CoveragePayload,
    /// Property shapes classified from the same selected document snapshot.
    pub properties: PropertiesPayload,
}

/// The `quire.design_matrix` payload, retaining the engine's matrix entries
/// and errors for dropped relations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DesignMatrixPayload {
    /// The obligations the run derived, in the engine's order.
    pub obligations: Vec<Obligation>,
    /// The run's diagnostics, in the engine's order.
    pub diagnostics: Vec<CoverageDiagnostic>,
    /// The design-bearing matrix entries, exactly as the engine emitted them.
    pub coverage_matrix: Vec<serde_json::Value>,
    /// The marks on production code, in the engine's order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub implements: Vec<ImplementsRecord>,
    /// Current source symbols, including tests without trace tags.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub source_symbols: Vec<CoverageMatrixBinder>,
    /// Source files the symbol walk could not read or parse, so a test they
    /// hold is missing from `source_symbols` (FR-030-AC-49).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unreadable_sources: Vec<UnreadableSource>,
    /// The loaded modules, and the stated criteria that none of them recognizes
    /// (FR-283).
    #[serde(default)]
    pub recognition: Recognition,
    /// Required relations dropped while loading their declaring modules.
    /// Kept beside valid entries so partial engine results remain actionable.
    pub design_matrix_errors: Vec<serde_json::Value>,
    /// Parent-target groups from the engine's coverage report, including
    /// parents with no child rows.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parented_target_groups: Vec<serde_json::Value>,
    /// The ordered permitted values of each declared carried field.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub carried_vocabulary: BTreeMap<String, Vec<String>>,
}

/// The request accepted by `quire.properties`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct PropertiesRequest {
    /// The repository root documents resolve and report relative to.
    pub scope: String,
    /// Module roots supplying the archetypes and the `property_idioms`
    /// registry. Empty means ambient discovery, as in [`CoverageRequest`].
    #[serde(default)]
    pub modules: Vec<String>,
    /// Documents to classify, scope-relative.
    ///
    /// Named by the caller rather than discovered here, because a glob is a
    /// filesystem walk and this half performs none. `quoin_quire::properties::
    /// documents_under_spec` is the host's way to answer the `spec/**/*.md`
    /// the retained `quoin advise` passed; an empty list asks for exactly that.
    #[serde(default)]
    pub documents: Vec<String>,
}

/// The payload `quire.properties` writes to stdout.
///
/// The **shape map**, not the classification report. `quoin advise` was the one
/// caller, and it walked every document and every criterion to build
/// `Map<row_id, {property, archetype}>` — so the map is the answer, and
/// `PropertiesReport`, `Document`, `Criterion`, `AcShape`, `Extraction` and
/// `Span` never needed to cross at all. `shapes` is keyed by obligation id and
/// feeds `auditor.advise`'s `shapes` field unchanged.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct PropertiesPayload {
    /// Obligation id → what the classifier made of that criterion.
    pub shapes: BTreeMap<String, PropertyShape>,
    /// Documents that resolved to no archetype, scope-relative.
    ///
    /// Reported rather than raised: `quire properties` exits 1 when ANY
    /// document fails to resolve while still classifying every one that did,
    /// and the retained `propertyShapes` swallowed that exit deliberately so
    /// two untyped assets could not cost the whole shape axis. Here the
    /// partial result and the list of what was skipped are one answer, which
    /// is what an exit status could not say.
    pub unresolved: Vec<String>,
}
