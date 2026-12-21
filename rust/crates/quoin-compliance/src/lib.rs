// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

#![forbid(unsafe_code)]

//! Assurance cases, authored arguments, and clause discharge (FR-100).

pub mod argument;
pub mod authored;
pub mod case;
pub mod discharge;
pub mod gsn;
pub mod ops;
pub mod render;
pub mod runtime;
pub mod sacm;

pub(crate) use quoin_assurance::matrix;
pub(crate) use quoin_core::{capabilities, error, protocol};

pub use argument::{
    ArgumentError, ArgumentKind, ArgumentStatus, Assumption, AssumptionStatus, AssuranceArgument,
    Challenge, ChallengeStatus, ClaimStatus, Participant, Reasoning, Relationship,
    RelationshipType, TopClaim, parse_assurance_argument,
};
pub use authored::{
    ArgumentSummary, AssumptionView, AuthoredArgumentView, BuildAuthoredArgumentRequest,
    ChallengeView, ChallengeViewStatus, CriterionView, DecisionState, EvidenceIndexEntry,
    EvidenceRefState, ReasoningView, SufficiencyDecision, TopClaimView, UnusedDecision,
    ViewSchemaVersion, ViewStatus, build_authored_argument_view, render_authored_argument,
};
pub use case::{
    AssuranceCase, CaseInput, CaseNode, FormalizationRecordView, NodeKind, NodeStatus, Unreadable,
    build_case,
};
pub use discharge::{
    ApprovalSubject, BuildDischargeRequest, CheckError, CheckFailure, CheckedReport,
    ClauseDischarge, ClauseSetPolicy, CompletenessSchemaVersion, DISCHARGE_DIR,
    DirectDischargeFact, DischargeAttestation, DischargeBinding, DischargeChecks, DischargeError,
    DischargeFact, DischargeReport, DischargeSchemaVersion, DischargeState, DischargeStoreError,
    DispositionCounts, DispositionDecision, DispositionFact, FactKind, InwardCompleteness,
    MAX_ID_BYTES, MAX_RECORD_ID_BYTES, MAX_STORED_FACT_BYTES, MAX_STORED_FACTS, OpenClause,
    PackChecks, PackIndexEntry, PackRequirementsMapping, PackRequirementsMappingSchemaVersion,
    RecordDischargeRequest, RecordedFact, RequirementsMapping, RequirementsMappingSchemaVersion,
    RmmApplicability, RmmCompliance, RmmRow, StoreRefusal, StoredDischargeFact,
    StoredFactSchemaVersion, UnusedDischargeFact, UnusedFactReason, approval_subject,
    build_checked_discharge_report, build_inward_completeness, build_pack_requirements_mapping,
    build_requirements_mapping, check_facts, check_report, discharge_report_from_store,
    read_discharge_facts, record_digest, record_discharge_facts, record_id,
    render_discharge_report, render_inward_completeness, render_pack_requirements_mapping,
    render_requirements_mapping, validate_discharge_facts,
};
pub use gsn::{
    GsnCase, GsnEdge, GsnNode, Unmapped, from_case as gsn_from_case,
    render_diagram as render_gsn_diagram, validate as validate_gsn,
};
pub use quoin_assurance::{ApprovalRefusal, ApprovalRequest, ApprovalVerdict, ApprovalVerifier};
pub use quoin_quire_types::requirement_of;
pub use render::{RenderableCase, render_case};
