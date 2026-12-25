// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! quoin's quire edge, as a Cargo dependency (quoin#379, EPIC quoin#373 Stage 1).
//!
//! This crate is the Rust successor to `src/quire/`. It covers every capability
//! that directory exposes, by calling [`quire_rs`] **directly** instead of
//! executing a `quire` binary and reading its stdout.
//!
//! ## What the boundary change removes
//!
//! `src/quire/` is 1,342 lines, and roughly half of it exists only because the
//! boundary was a subprocess with no shared types:
//!
//! | `src/quire/` | here |
//! |---|---|
//! | `exec.ts` — executable resolution, `maxBuffer`, three-way termination taxonomy | **gone.** A linked crate has no path to resolve, no pipe to overflow and no exit status. The released engine contract is in `Cargo.toml`; see [`engine`] |
//! | `contract.ts` — five vendored JSON Schemas, a `minimumCli` floor | **four of five gone.** See [`engine`] for what each of the three guarantees becomes, and [`schema`] for the one document that stayed and why |
//! | `validate.ts` — ajv compilation and `ContractViolation` | [`payload`], where the type a payload is read into is the engine's own — except `validateAssurance`, which has no premises to read an export under and so keeps a schema check ([`schema`], quoin#474) |
//! | `types.ts` / `assurance.ts` — hand-written mirrors of the payloads | re-exported engine types, plus one hand-written payload the engine deliberately does not serialize (see [`properties`]) |
//! | `index.ts` — the one import site | this module's re-exports |
//!
//! `exec.ts` is **retained** in the TypeScript tree until Stage 8 and nothing
//! here deletes it (FR-018): it is still the template `src/core/exec.ts` was
//! copied from.
//!
//! ## What the boundary change does not remove
//!
//! The resource bound. `exec.ts` carries a 64 MiB ceiling because a
//! 1,090,714-byte `coverage --json` payload killed six quoin commands
//! (agent-ix/quoin#164). A library call cannot die that way — and quoin still
//! reads stored artifacts of unbounded size, so the ceiling moves rather than
//! disappearing. See [`payload::PayloadLimit`].
//!
//! ## Capabilities
//!
//! | capability | here | replaces |
//! |---|---|---|
//! | coverage rollup | [`coverage::compute`] | `runQuire(["coverage", …])` + `parseCoverage` |
//! | criterion classification | [`properties::classify`] | `runQuireAllowFailure(["properties", …])` + `parseProperties` |
//! | document validation | [`validate::run`] | `runQuireBatch(["validate", …])` |
//! | clause-set evaluation and diff | [`clauses::evaluate`], [`clauses::diff`] | `parseClauseBinding` |
//! | restricted clause sets of a module | [`clauses::restricted_clause_sets`] | (new) |
//! | assurance export | [`assurance::build`], [`assurance::read`] | `parseAssurance` |
//! | assurance **shape** check, no premises | [`schema::validate_assurance`] | `validateAssurance` |
//! | payload ingest under a ceiling | [`payload`] | `QUIRE_MAX_BUFFER` + `validate*` |
//! | instrument identity | [`engine`] | `quireVersion`, `checkVersionPremise`, `QUIRE_CONTRACT` |

#![forbid(unsafe_code)]
#![warn(missing_docs, unreachable_pub)]
#![warn(clippy::pedantic)]

pub mod advise;
pub mod assurance;
pub mod clauses;
pub mod coverage;
pub mod design_join;
pub mod design_matrix;
pub mod engine;
pub mod error;
pub mod evidence;
pub mod flow_report;
pub mod formal_rules;
pub mod ids;
mod marks;
pub mod modules;
mod nested;
pub mod paths;
pub mod payload;
pub mod properties;
mod recognition;
pub mod records;
pub mod role_records;
pub mod schema;
pub mod systems;
mod trace_scope;
pub mod validate;

#[cfg(test)]
mod testing;

pub use error::{DroppedDeclaration, Error, ErrorCode, Result};
pub use ids::{
    ClauseSetAuthority, ClauseSetId, ClauseSetRef, ClauseSetVersion, DocumentPath, ModuleRoot,
    ScopeRoot,
};
pub use modules::{ModuleSelection, Notice, NoticeKind};
pub use payload::{ClauseBindingPayload, CoveragePayload, PayloadLimit};
pub use schema::{ValidAssuranceDocument, validate_assurance};

/// The engine types this crate hands back, re-exported so a consumer needs one
/// import site — the job `src/quire/index.ts` did.
///
/// These are **not** redeclarations. `quoin_quire::model::CoverageReport` *is*
/// `quire_rs::CoverageReport`; there is no second definition that could drift
/// from the payload the engine emits, which is the whole point of the Cargo
/// edge and the reason the vendored-schema machinery does not come across for
/// the payloads this crate computes. The one document that did come across,
/// and the one caller that needs it, are in [`schema`].
pub mod model {
    // Every type reachable from `AssuranceExport`'s public fields, not only the
    // ones a caller happened to need first: a consumer that can hold an
    // `AssuranceExport` but cannot name the enum in its `relations` has to
    // reach past this module to read it, which is the coupling this re-export
    // exists to prevent (found porting `src/graph-analysis/`, quoin#385).
    pub use quire_rs::assurance::{
        AssuranceArtifact, AssuranceFreshness, AssuranceLocator, AssuranceModulePremise,
        AssuranceObligation, AssuranceRelation, AssuranceRelationKind,
        AssuranceRelationObservation, AssuranceResolution, AssuranceSchemaPremise, AssuranceSymbol,
        RelationAvailability, RelationKindAvailability, RelationKindSource,
    };
    pub use quire_rs::corpus::{
        DesignBlock, DesignElement, DesignElementRef, DesignMatrixCriterion, DesignMatrixEntry,
        FlowDenial, FlowDenialRemediation, FlowDocumentRef, FlowFact, FlowFactEdge,
        FlowRemediationChange, FlowReport, FlowRuleSummary, FlowSubjectRef, UnreadInput,
    };
    pub use quire_rs::coverage::{
        CoverageDiagnostic, CoverageMatrixBinder, CoverageMatrixClaimReason,
        CoverageMatrixCriterion, CoverageMatrixRequirement, CoverageMatrixStatus,
        CoverageMatrixUnbackedClaim, CoverageTotals, CriteriaCounts, GroupCounts,
        GroupCounts as Group, ImplementsRecord, MintedTargetRecord, NoSymbolRow, SharedTraceId,
        StatusLie, UnbackedRow, UndeclaredStatus, UntrackedSymbol, VocabularyValueRecord,
    };
    pub use quire_rs::metric::{Metric, MetricShape};
    pub use quire_rs::obligation::{CriterionObligation, Obligation};
    pub use quire_rs::symbols::trace::{BindingCensus, UnmatchedTag};
    pub use quire_rs::traceability::{
        FlowAddRemediation, FlowCondition, FlowConditionTest, FlowRemediation,
        FlowRemoveRemediation, FlowSetRemediation, FlowStep,
    };
    pub use quire_rs::{
        AcceptedAssurancePremises, AssuranceError, AssuranceExport, ClauseBinding,
        ClauseBindingReport, ClauseForce, ClauseSet, ClauseSetDiff, ClauseSetKey, CoverageReport,
        RelationReport, RestrictedClauseSet,
    };
}

/// Quire's parser and source-change engine for contract impact reports.
pub mod contract_impact {
    pub use quire_rs::impact::{
        ChangedSymbol, FileChange, ImpactFinding, ImpactInput, ImpactReport, LineRange,
        RevisionSide, SourceSnapshot, TagRelation, analyze,
    };
    pub use quire_rs::traceability::TraceabilityModel;
    pub use quire_rs::{QuireDocument, QuireSection, parse_document, parse_tables};

    pub use crate::marks::{Mark, MarkKind, SymbolSite, TraceMarks};
    pub use crate::nested::opens_with_an_id;
    pub use crate::trace_scope::{Outside, TraceScope};

    use crate::ids::ScopeRoot;
    use crate::modules::{ModuleSelection, require_design_matrix_compatible_model};

    /// The traceability model of the selected modules, with the checks that the
    /// design matrix makes before it binds with it.
    ///
    /// # Errors
    /// A module set that does not load, one that dropped declarations, and
    /// [`crate::Error::TraceabilityModelUndeclared`] when none declares a model.
    pub fn declared_model(
        selection: &ModuleSelection,
        scope: &ScopeRoot,
    ) -> crate::Result<TraceabilityModel> {
        let registry = selection.resolve(scope, &mut Vec::new())?;
        require_design_matrix_compatible_model(&registry)?;
        registry
            .traceability()
            .cloned()
            .ok_or(crate::Error::TraceabilityModelUndeclared)
    }
}
