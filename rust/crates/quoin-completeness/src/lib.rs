// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Declared-vocabulary completeness and its verdict policy (FR-037).
//!
//! Rust port of `src/completeness/` (issue #378, EPIC #373 Stage 3).
//!
//! The split ADR-0011 names: **quire-rs computes coverage over the spec corpus,
//! quoin decides what a gap is worth and whether an excuse was earned.** This
//! crate is the second half. It reads the same `traceability.vocabulary_coverage`
//! declaration the engine reads, so the two cannot disagree about how many
//! values a vocabulary has, and it applies the policy the engine deliberately
//! does not: an exclusion is a claim about the product and must carry a written
//! reason.
//!
//! # Parity with the TypeScript it replaces
//!
//! The TypeScript was the oracle; it and its capture script were deleted at
//! the quoin#452 cutover, and the recorded goldens with the replay tests that
//! read them. Nothing here invokes Node or reads a recorded answer.
//!
//! This crate compiles no JSON Schema, so the ajv/`jsonschema` divergence
//! recorded in `../quoin-semantic/DIVERGENCE.md` does not reach it. The one
//! divergence that does is YAML: see §6 there.

#![forbid(unsafe_code)]

pub mod assess;
pub mod bundle;
pub mod declarations;
pub mod error;
pub mod ids;
pub mod ratings;
pub mod run;

pub use assess::{
    Assessment, CompletenessFinding, CompletenessReport, DocumentClaims, FindingKind, Severity,
    Verdict, VocabularyRollup, assess_vocabulary, verdict_for, written_reason_for,
};
pub use bundle::{
    BundleDocument, BundleRead, DocumentSource, FrontmatterRead, UnreadableDocument, claims_for,
    frontmatter_from_sources, read_bundle_claims, read_bundle_frontmatter,
};
pub use declarations::{
    ModuleSource, SchemaSource, UnreadableModule, UnresolvedDeclaration, VocabularyDeclaration,
    VocabularyDeclarations, declarations_from_sources, load_vocabulary_coverage,
    locate_module_root, schema_refs_of,
};
pub use error::{CompletenessError, CompletenessErrorCode};
pub use ids::{ArtifactTypeName, FrontmatterField, VocabularyName, VocabularyValue};
pub use ratings::{
    FeatureRatingCoverage, FeatureRatingCoverageReport, FeatureRatingState, FeatureRatingValue,
    RatingStatus, assess_feature_ratings,
};
pub use run::{AssessInput, AssessOptions, BundleAssessment, assess_bundle, assess_sources};
