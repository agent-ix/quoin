// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Adapter from the published checked-package interface to analyzer packages.

use std::collections::BTreeSet;

use filament_contract_model::{
    CheckedNodeId, CheckedNodeKind, CheckedNodeTag, CheckedPackageEvidence,
    CheckedPackageReadLimits, CheckedPackageV2, CheckedPackageV2ReadResult, ClaimForm,
    CompleteLoweringProfileV2, CompleteLoweringRecordV2, LoweringProfileRef, Stop,
};
use filament_exact::{Bounds, Cancel, StorageBudget, StorageClass, ValueLimits};
use ix_trace_rs::implements;

#[derive(Debug)]
pub(crate) enum CheckedPackageError {
    Invalid(String),
    CatalogUnavailable(String),
    Stopped(Stop),
}

/// One source interval for an admitted native analysis claim.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct CheckedAnalysisClaimSpan {
    /// Node selected for lowering into the analyzer package.
    pub node_id: CheckedNodeId,
    /// Identity of the source document.
    pub identity: String,
    /// Inclusive source byte start.
    pub start: u64,
    /// Exclusive source byte end.
    pub end: u64,
}

/// Reads checked-package claims and their exact admitted source intervals.
pub(crate) fn claim_spans(
    result: CheckedPackageV2ReadResult,
) -> Result<Vec<CheckedAnalysisClaimSpan>, CheckedPackageError> {
    let package = admit_checked_package_result(result)?;
    let mut spans = Vec::new();
    for entry in package.source_map() {
        if package.node_kind(&entry.node_id)
            != Some(CheckedNodeKind::Claim(ClaimForm::AnalysisClaim))
        {
            continue;
        }
        for region in &entry.regions {
            spans.push(CheckedAnalysisClaimSpan {
                node_id: entry.node_id.clone(),
                identity: region.source.identity.to_string(),
                start: region.start,
                end: region.end,
            });
        }
    }
    if spans.is_empty() {
        return Err(CheckedPackageError::Invalid(
            "checked package contains no source-mapped analysis claims".to_owned(),
        ));
    }
    Ok(spans)
}

/// Lowers selected claims from an admitted checked package for formal analysis.
///
/// The caller supplies explicit selected claim identifiers. Quoin supplies its
/// supported feature evidence to the published reader. A refusal is returned
/// before an analyzer report can be created. Only claims that the published
/// lowering interface fully lowers are included in the returned package bytes.
pub(crate) fn lower_selected_claims(
    selected_claims: &[CheckedNodeId],
    read_checked_package: impl FnOnce() -> CheckedPackageV2ReadResult,
) -> Result<Vec<u8>, CheckedPackageError> {
    if selected_claims.is_empty() {
        return Err(CheckedPackageError::Invalid(
            "formal-rule analysis requires at least one selected claim".to_owned(),
        ));
    }
    let mut unique = BTreeSet::new();
    for claim in selected_claims {
        if !unique.insert(claim) {
            return Err(CheckedPackageError::Invalid(
                "formal-rule claim selection contains a duplicate node".to_owned(),
            ));
        }
    }

    let package = admit_checked_package_result(read_checked_package())?;

    let profile = CompleteLoweringProfileV2 {
        reference: LoweringProfileRef {
            authority: "quoin".into(),
            identity: "formal-rule-analysis/v1".into(),
        },
        required_source_selections: Vec::new(),
        supported_tags: CheckedNodeTag::ALL.iter().copied().collect(),
        require_bounds: true,
    };
    let (bounds, storage) = lowering_budget();
    let lowered = package
        .lower(selected_claims, &profile, &bounds, &storage)
        .map_err(CheckedPackageError::Stopped)?;
    for record in &lowered.records {
        if !matches!(record, CompleteLoweringRecordV2::Lowered { .. }) {
            return Err(CheckedPackageError::Invalid(format!(
                "selected claim could not be lowered: {record:?}"
            )));
        }
    }
    lowered
        .package
        .canonical_bytes()
        .map(ToOwned::to_owned)
        .ok_or_else(|| {
            CheckedPackageError::Invalid(
                "lowered contract package exceeded its byte limit".to_owned(),
            )
        })
}

/// Value limits and live storage for one lowering call, taken from the byte,
/// edge and occurrence ceilings the checked package is read under.
pub(crate) fn lowering_budget() -> (Bounds, StorageBudget) {
    let limits = CheckedPackageReadLimits::bounded();
    let values = ValueLimits {
        integer_bits: limits.bytes.saturating_mul(4),
        decimal_digits: limits.bytes,
        scale_expansion: limits.bytes,
        text_input_bytes: limits.bytes,
        text_scalars: limits.bytes,
        normalized_scalars: limits.bytes,
        unit_edges: limits.edges,
        value_occurrences: limits.occurrences,
    };
    (
        Bounds::new(values, Cancel::new()),
        StorageBudget::new(StorageClass::Workspace, limits.bytes),
    )
}

pub(crate) fn read_checked_package(bytes: &[u8]) -> CheckedPackageV2ReadResult {
    let mut evidence = CheckedPackageEvidence::new();
    evidence.support_feature("filament.value.complete/v1");
    CheckedPackageV2::read(bytes, CheckedPackageReadLimits::bounded(), &evidence)
}

#[implements("FR-189-AC-29", "FR-189-AC-30")]
fn admit_checked_package_result(
    result: CheckedPackageV2ReadResult,
) -> Result<CheckedPackageV2, CheckedPackageError> {
    match result {
        CheckedPackageV2ReadResult::Admitted(package) => Ok(*package),
        CheckedPackageV2ReadResult::Refused(refusal) => Err(CheckedPackageError::Invalid(format!(
            "checked package was refused: {refusal}"
        ))),
        CheckedPackageV2ReadResult::Incomplete(incomplete) => Err(CheckedPackageError::Invalid(
            format!("checked package exceeded a reader limit: {incomplete:?}"),
        )),
        CheckedPackageV2ReadResult::CatalogUnavailable(error) => {
            Err(CheckedPackageError::CatalogUnavailable(format!(
                "checked-package reader is unavailable: {error}"
            )))
        }
        CheckedPackageV2ReadResult::Stopped(stop) => Err(CheckedPackageError::Stopped(stop)),
    }
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::expect_used,
        clippy::indexing_slicing,
        reason = "adapter fixtures use checked expectations and JSON indexing"
    )]

    use ix_trace_rs::trace;
    use serde_json::{Value, json};

    use super::{
        CheckedPackageError, admit_checked_package_result, claim_spans, lower_selected_claims,
        read_checked_package,
    };

    fn fixture_id(path: &str) -> filament_contract_model::CheckedNodeId {
        serde_json::from_value(json!({
            "package": "test/formal-rules",
            "path": [path],
            "ordinal": 0
        }))
        .expect("fixture node id is valid")
    }

    #[trace("FR-189-AC-26")]
    #[test]
    fn lowers_only_explicit_approved_and_draft_claims() {
        let bytes =
            include_bytes!("../tests/fixtures/formal-rules/checked-package-v2-success.json");
        let spans = claim_spans(read_checked_package(bytes)).expect("admitted claim spans");
        assert_eq!(spans.len(), 2);
        assert_eq!(
            spans
                .iter()
                .map(|span| span.identity.as_str())
                .collect::<Vec<_>>(),
            ["approved/rule.native", "draft/rule.native"]
        );
        let lowered = lower_selected_claims(
            &[fixture_id("claim/approved"), fixture_id("claim/draft")],
            || read_checked_package(bytes),
        )
        .expect("fixture lowers");
        let package: Value = serde_json::from_slice(&lowered).expect("lowered JSON");
        assert_eq!(package["contract_version"], "filament.contract-package/v1");
        let claims = package["semantic_graph"]["nodes"]
            .as_array()
            .expect("lowered nodes")
            .iter()
            .filter(|node| node["node_tag"] == "claim")
            .count();
        assert_eq!(claims, 2);
    }

    #[trace("FR-189-AC-29")]
    #[test]
    fn checked_reader_preserves_its_owning_stop() {
        use filament_contract_model::{CheckedPackageV2ReadResult, PhysicalStop, Stop};

        let stop = Stop::Physical(PhysicalStop::Allocation {
            requested_bytes: 64,
        });
        let error = admit_checked_package_result(CheckedPackageV2ReadResult::Stopped(stop.clone()))
            .expect_err("reader stopped");
        assert!(matches!(error, CheckedPackageError::Stopped(cause) if cause == stop));
    }

    #[trace("FR-189-AC-27")]
    #[test]
    fn refuses_invalid_checked_package_before_producing_analyzer_input() {
        let bytes =
            include_bytes!("../tests/fixtures/formal-rules/checked-package-v2-invalid.json");
        let refusal =
            lower_selected_claims(&[fixture_id("claim/draft")], || read_checked_package(bytes))
                .expect_err("unsupported package is refused");
        assert!(matches!(
            refusal,
            CheckedPackageError::Invalid(message)
                if message.contains("checked package was refused")
        ));
    }
}
