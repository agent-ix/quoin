// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! NIST SP 800-82 Rev. 3 Table 22 membership (FR-181).
//!
//! Identifier data comes from the official NIST Appendix F Table 22 at
//! <https://nvlpubs.nist.gov/nistpubs/SpecialPublications/NIST.SP.800-82r3.pdf>.

use std::collections::BTreeSet;

use quoin_quire_types::{ClauseBindingOutcome, ClauseBindingReport};
use serde::{Deserialize, Serialize};

use super::evaluate::EvaluateError;

pub(crate) const PROFILE_NAME: &str = "nist-sp800-82r3-ot";
pub(crate) const SET_AUTHORITY: &str = "nist";
pub(crate) const SET_ID: &str = "sp800-53";
pub(crate) const SET_VERSION: &str = "5.2.0";

/// An OT impact level selected by the profile context.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum ImpactLevel {
    /// Low-impact OT baseline.
    Low,
    /// Moderate-impact OT baseline.
    Moderate,
    /// High-impact OT baseline.
    High,
}

impl ImpactLevel {
    pub(crate) fn parse(value: Option<&String>) -> Result<Option<Self>, EvaluateError> {
        match value.map(String::as_str) {
            None => Ok(None),
            Some("low") => Ok(Some(Self::Low)),
            Some("moderate") => Ok(Some(Self::Moderate)),
            Some("high") => Ok(Some(Self::High)),
            Some(value) => Err(EvaluateError::UnsupportedOverlayLevel(value.to_owned())),
        }
    }
}

/// Table 22 selection and its difference from the standard baseline result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct OverlayEvaluation {
    /// The overlay identity.
    pub(crate) source: String,
    /// The Table 22 impact level.
    pub(crate) level: ImpactLevel,
    /// All base controls and enhancements selected by Table 22.
    pub(crate) selected_controls: Vec<String>,
    /// Table 22 members that the standard baseline report did not bind.
    pub(crate) added_controls: Vec<String>,
    /// Standard baseline bindings omitted from Table 22.
    pub(crate) removed_controls: Vec<String>,
    /// Selected Table 22 enhancement identifiers.
    pub(crate) selected_enhancements: Vec<String>,
    /// Table 22 members whose ordinary baseline result remains unresolved.
    pub(crate) unresolved_controls: Vec<String>,
}

pub(super) fn table22_ids(level: ImpactLevel) -> Result<BTreeSet<String>, EvaluateError> {
    let column = match level {
        ImpactLevel::Low => 1,
        ImpactLevel::Moderate => 2,
        ImpactLevel::High => 3,
    };
    let mut ids = BTreeSet::new();
    for line in include_str!("nist_sp800_82r3_table22_ids.txt").lines() {
        let fields: Vec<&str> = line.split('|').collect();
        if fields.len() != 4 {
            return Err(EvaluateError::OverlayDataInvalid);
        }
        for id in fields[column].split(',').filter(|id| !id.is_empty()) {
            ids.insert(id.to_owned());
        }
    }
    if ids.is_empty() {
        return Err(EvaluateError::OverlayDataInvalid);
    }
    Ok(ids)
}

#[cfg(test)]
pub(super) fn all_table22_ids() -> Result<BTreeSet<String>, EvaluateError> {
    let mut ids = table22_ids(ImpactLevel::Low)?;
    ids.extend(table22_ids(ImpactLevel::Moderate)?);
    ids.extend(table22_ids(ImpactLevel::High)?);
    Ok(ids)
}

pub(crate) fn evaluate(
    level: ImpactLevel,
    report: &ClauseBindingReport,
) -> Result<OverlayEvaluation, EvaluateError> {
    let selected = table22_ids(level)?;
    let binding: BTreeSet<String> = report
        .clauses
        .iter()
        .filter(|clause| clause.outcome == ClauseBindingOutcome::Binding)
        .map(|clause| clause.clause_id.clone())
        .collect();
    let outcomes: std::collections::BTreeMap<&str, ClauseBindingOutcome> = report
        .clauses
        .iter()
        .map(|clause| (clause.clause_id.as_str(), clause.outcome))
        .collect();
    if let Some(missing) = selected
        .iter()
        .find(|id| !outcomes.contains_key(id.as_str()))
    {
        return Err(EvaluateError::OverlayClauseMissing(missing.clone()));
    }
    let mut unresolved = Vec::new();
    for id in &selected {
        if outcomes.get(id.as_str()) == Some(&ClauseBindingOutcome::Unresolved) {
            unresolved.push(id.clone());
        }
    }
    let added = selected
        .difference(&binding)
        .filter(|id| outcomes.get(id.as_str()) == Some(&ClauseBindingOutcome::NotBinding))
        .cloned()
        .collect();
    let removed = binding.difference(&selected).cloned().collect();
    let enhancements = selected
        .iter()
        .filter(|id| id.contains('('))
        .cloned()
        .collect();
    Ok(OverlayEvaluation {
        source: "NIST SP 800-82 Rev. 3 Appendix F Table 22".to_owned(),
        level,
        selected_controls: selected.into_iter().collect(),
        added_controls: added,
        removed_controls: removed,
        selected_enhancements: enhancements,
        unresolved_controls: unresolved,
    })
}

#[cfg(test)]
#[allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "in tests, a panic is the failure report"
)]
mod tests {
    use ix_trace_rs::trace;
    use serde_json::json;

    use super::{ImpactLevel, evaluate};
    use quoin_quire_types::ClauseBindingReport;

    fn report() -> ClauseBindingReport {
        let mut value = json!({
            "schemaVersion": "clause-binding-v1",
            "clauseSet": {"authority": "nist", "id": "sp800-53", "version": "5.2.0"},
            "context": {"baseline": "high"},
            "clauses": [
                {"clauseId": "AC-3(11)", "force": "mandatory", "outcome": "not_binding", "reasons": [], "expectedOutputs": []},
                {"clauseId": "AU-4(1)", "force": "mandatory", "outcome": "not_binding", "reasons": [], "expectedOutputs": []},
                {"clauseId": "PE-17", "force": "mandatory", "outcome": "binding", "reasons": [], "expectedOutputs": []},
                {"clauseId": "PE-22", "force": "mandatory", "outcome": "binding", "reasons": [], "expectedOutputs": []},
                {"clauseId": "SC-10", "force": "mandatory", "outcome": "binding", "reasons": [], "expectedOutputs": []},
                {"clauseId": "SI-8(2)", "force": "mandatory", "outcome": "binding", "reasons": [], "expectedOutputs": []},
                {"clauseId": "CA-8(1)", "force": "mandatory", "outcome": "binding", "reasons": [], "expectedOutputs": []},
                {"clauseId": "IA-11", "force": "mandatory", "outcome": "binding", "reasons": [], "expectedOutputs": []}
            ]
        });
        let clauses = value["clauses"].as_array_mut().expect("clause rows");
        for id in super::all_table22_ids().expect("Table 22 identifiers") {
            if !clauses.iter().any(|clause| clause["clauseId"] == id) {
                clauses.push(json!({"clauseId": id, "force": "mandatory", "outcome": "not_binding", "reasons": [], "expectedOutputs": []}));
            }
        }
        serde_json::from_value(value).expect("valid clause-binding-v1")
    }

    #[trace("FR-181-AC-12")]
    #[test]
    fn submission_plat2487_table_22_has_named_baseline_witnesses_and_explicit_deltas() {
        let report = report();
        let low = evaluate(ImpactLevel::Low, &report).expect("low overlay");
        let moderate = evaluate(ImpactLevel::Moderate, &report).expect("moderate overlay");
        let high = evaluate(ImpactLevel::High, &report).expect("high overlay");

        assert!(low.selected_controls.contains(&"AU-4(1)".to_owned()));
        assert!(!low.selected_controls.contains(&"AC-3(11)".to_owned()));
        assert!(!low.selected_controls.contains(&"PE-17".to_owned()));
        assert!(low.selected_controls.contains(&"IA-11".to_owned()));
        assert!(!low.selected_controls.contains(&"SI-8".to_owned()));
        assert!(moderate.selected_controls.contains(&"PE-17".to_owned()));
        assert!(moderate.selected_controls.contains(&"PE-22".to_owned()));
        assert!(!moderate.selected_controls.contains(&"AC-3(11)".to_owned()));
        assert!(moderate.selected_controls.contains(&"IA-11".to_owned()));
        assert!(!moderate.selected_controls.contains(&"SC-10".to_owned()));
        assert!(!moderate.selected_controls.contains(&"SI-8(2)".to_owned()));
        assert!(moderate.selected_controls.contains(&"SI-8".to_owned()));
        assert!(!moderate.selected_controls.contains(&"CA-8".to_owned()));
        assert!(
            !moderate
                .selected_enhancements
                .contains(&"SI-8(2)".to_owned())
        );
        assert!(high.selected_controls.contains(&"AC-3(11)".to_owned()));
        assert!(high.selected_enhancements.contains(&"AC-3(11)".to_owned()));
        assert!(high.selected_controls.contains(&"IA-11".to_owned()));
        assert!(!high.selected_controls.contains(&"SC-10".to_owned()));
        assert!(!high.selected_controls.contains(&"SI-8(2)".to_owned()));
        assert!(!high.selected_controls.contains(&"CA-8(1)".to_owned()));
        assert!(high.selected_controls.contains(&"CA-8".to_owned()));
        assert!(high.selected_controls.contains(&"SI-8".to_owned()));
        assert!(!high.selected_enhancements.contains(&"CA-8(1)".to_owned()));
        assert!(!high.selected_enhancements.contains(&"SI-8(2)".to_owned()));
        assert!(low.added_controls.contains(&"AU-4(1)".to_owned()));
        assert!(high.added_controls.contains(&"AC-3(11)".to_owned()));
        assert!(high.removed_controls.contains(&"CA-8(1)".to_owned()));
        assert!(high.removed_controls.contains(&"SC-10".to_owned()));
        assert!(high.removed_controls.contains(&"SI-8(2)".to_owned()));
        assert!(moderate.removed_controls.contains(&"SC-10".to_owned()));
        assert!(moderate.removed_controls.contains(&"SI-8(2)".to_owned()));
    }
}
