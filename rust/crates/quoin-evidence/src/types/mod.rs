// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The evidence store's machine-written record vocabulary (FR-030).
//!
//! One module per record family rather than one file per type: the retained
//! `src/evidence/types.ts` is a single 418-line file whose sections are already
//! the modules below, and a reader looking for the binding graph should not
//! have to scroll past the scan records to find it.
//!
//! Every optional field is `Option<T>` with `skip_serializing_if`, never a
//! `null`. The retained source spreads `...(x === undefined ? {} : {x})` at
//! every construction site, so a `null` on the wire would change bytes the
//! store already holds and break NFR-025.

mod assurance;
mod binding;
mod composed_proof;
mod coverage;
mod independence;
mod mock;
mod run;
mod scan;
mod source;
mod trust;

pub use assurance::{
    EvidenceSubject, ExperimentDesign, ExperimentRecord, ExperimentRecordInput, ExperimentResult,
    ExperimentStatus, Observation, ObservationWindow, OperationalEvidenceRecord,
    OperationalEvidenceRecordInput, OperationalOutcome, ProducerProvenance, ProvenanceArtifact,
    StoredAssuranceRecord,
};
pub use binding::{Binding, BindingsFile, EvidenceLineage, SymbolOrigin};
pub use composed_proof::{
    ComposedProofDischarge, ComposedProofEvidenceRecord, ComposedProofViewRecord,
    CompositionAdmission, CompositionCurrentness, CompositionObligationMatch,
};
pub use coverage::{Branches, Count, CoverageRecord, FileCoverage, StatedTotals};
pub use independence::{
    IndependenceAssessment, IndependenceDimension, IndependenceDimensionAssessment,
    IndependencePolicy, IndependenceRequirement, IndependenceStatus,
};
pub use mock::{
    InspectedTests, MockInjection, MockInspectionRecord, SuiteUninspected, UninspectedReason,
    UninspectedTest,
};
pub use run::{
    GoneTest, IMAGE_CONFIG_KEY, ImageDigest, MAX_SURVIVOR_CHARS, MAX_SURVIVORS_PER_ENTRY,
    MUTATION_SCORE_METRIC, Outcome, RunEntry, RunRecord, Survivor,
};
pub(crate) use scan::qualified_spec_reference;
pub use scan::{
    Acceptance, Finding, FindingRecord, FuzzCrashEvidence, FuzzMetric, PenTestFindingEvidence,
    RetestState, SecurityTestEvidence,
};
pub use source::{
    NotKnownReason, RunSource, SourceMode, SourceObject, UnstatedReason, is_source_path,
};
pub use trust::{
    ProducerContext, TrustAdapter, TrustAssessment, TrustDecision, TrustDecisionKind,
    TrustEvidenceReference, TrustStatus, TrustTrigger, TrustUse,
};

/// The store schema version written into every record envelope.
///
/// Frozen: FR-100-AC-2 states that reading and re-serializing every store in
/// the ecosystem returns byte-identical records **and** that this value is
/// unchanged. `quoin_store::STORE_SCHEMA_VERSION` is the same number for the
/// change-assurance side; they are restated rather than shared because the two
/// stores version independently and a single constant would couple them.
pub const STORE_SCHEMA_VERSION: u32 = 1;

/// The `schemaVersion` of the run of a monitoring session. A Quoin that knows
/// no sessions refuses the record instead of misreading it (FR-280-AC-28).
pub const SESSION_RUN_VERSION: u32 = 2;

/// The `schemaVersion` of a run that says which source it covered. A Quoin that
/// does not know the member refuses the record instead of dropping it
/// (FR-296-AC-11).
pub const SOURCE_RUN_VERSION: u32 = 3;

/// The `schemaVersion` of a mutation run that names the suite it measured. A
/// Quoin that does not know the member refuses the record instead of dropping
/// it (FR-030-AC-72).
pub const MEASURED_RUN_VERSION: u32 = 4;
