// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Retained QSL planner pairs and their native assurance projection (FR-030).

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// One immutable QSL-owned planner request/result pair and its Quoin source metadata.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ComposedProofEvidenceRecord {
    /// The opaque assigned record id; the file name is this UUID.
    pub record_id: String,
    /// The producer identity supplied at intake; this is provenance, not authentication.
    pub producer_identity: String,
    /// The explicit source claim identity Quoin joins to an obligation.
    pub source_claim_id: String,
    /// The unchanged three-member `quire.planner-result/v1` envelope.
    pub pair: Value,
}

/// Whether a retained pair matches a producer-supplied current request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum CompositionCurrentness {
    /// The complete request values have equal RFC 8785 canonical bytes.
    Current,
    /// The complete request values differ; the original result is unchanged.
    Stale,
    /// No current request was supplied for this source claim.
    Unavailable,
}

/// Native proof facts prepared for the single derived `AssuranceCase`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct NativeCompositionEvidence {
    /// The immutable retained record.
    pub record: ComposedProofEvidenceRecord,
    /// Currentness relative to the current request supplied by the caller.
    pub currentness: CompositionCurrentness,
}
