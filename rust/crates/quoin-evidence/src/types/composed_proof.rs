// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Retained producer-admitted QSL planner pairs (FR-030).

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// One immutable QSL planner request/result pair and its Quoin source metadata.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ComposedProofEvidenceRecord {
    /// The opaque assigned record id; the file name is this UUID.
    pub record_id: String,
    /// Producer identity supplied by the caller; this is provenance, not authentication.
    pub producer_identity: String,
    /// The exact source claim id used by the derived case join.
    pub source_claim_id: String,
    /// The unchanged QSL planner-result envelope.
    pub pair: Value,
}

/// Pair currentness relative to a complete caller-supplied current request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum CompositionCurrentness {
    /// Canonical request bytes match.
    Current,
    /// Canonical request bytes differ; the stored result is unchanged.
    Stale,
    /// The caller supplied no current request for this source claim.
    Unavailable,
}

/// Whether the configured producer verifier admitted a retained pair at report time.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum CompositionAdmission {
    /// The configured producer returned the exact matching admission receipt.
    Verified,
    /// No usable producer receipt was available for this read.
    Unavailable,
}

/// How the explicit source claim id joins to current Quire obligations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum CompositionObligationMatch {
    /// Exactly one obligation has this id.
    Matched,
    /// No obligation has this id.
    Unmatched,
    /// More than one obligation has this id.
    Ambiguous,
}

/// A retained pair prepared for a human and structured composition report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ComposedProofViewRecord {
    /// The retained identity and complete original pair.
    pub record: ComposedProofEvidenceRecord,
    /// Current producer-admission result for this view invocation.
    pub admission: CompositionAdmission,
    /// Currentness against the complete request supplied for this source claim.
    pub currentness: CompositionCurrentness,
    /// Whether the source claim id names exactly one supplied obligation.
    pub obligation_match: CompositionObligationMatch,
    /// Why admission was unavailable, when applicable.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub admission_detail: Option<String>,
}
