// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The versioned Lean proof observation shared by production and intake.

use std::collections::BTreeSet;

use ix_trace_rs::implements;
use quoin_quire_types::FormalizationIdentity;
use serde::{Deserialize, Serialize};

/// The only Lean version the producer accepts as a checking toolchain.
pub const LEAN_VERSION: &str = "4.36.0";
/// The compiler revision published with that release.
pub const LEAN_COMMIT: &str = "611c117bfaf7b7ae1cfcf246ce6fba31e8f509e9";
/// The producer's maximum input and output JSON size in bytes.
pub const MAX_REPORT_BYTES: usize = 1024 * 1024;
/// The maximum number of selected criterion/theorem pairs per report.
const MAX_SELECTIONS: usize = 256;

/// Axiom names that can pass after the producer verifies their pinned origin.
pub const PERMITTED_AXIOMS: &[&str] = &["Classical.choice", "Quot.sound", "propext"];

/// The toolchain identity reported by the selected Lean compiler.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LeanToolchain {
    /// The reported version.
    pub version: String,
    /// The full compiler revision.
    pub commit: String,
}

impl LeanToolchain {
    /// Whether this identity matches the release selected by FR-240.
    #[must_use]
    pub fn is_pinned(&self) -> bool {
        self.version == LEAN_VERSION && self.commit == LEAN_COMMIT
    }
}

/// A consumer-selected theorem and the exact Quire criterion it formalizes.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProofSelection {
    /// Repository-relative Lean source file, with slash separators.
    pub path: String,
    /// The defining Lake module name.
    pub module: String,
    /// The canonical spelling of the qualified Lean theorem name.
    pub qualified_name: String,
    /// Quire's stable declaration identity.
    pub symbol_id: String,
    /// The authored coverage-row identity.
    pub criterion: FormalizationIdentity,
}

/// Selection input for the producer. It asserts no check result.
#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProofSelections {
    /// Criterion/theorem pairs in the requested order.
    pub selections: Vec<ProofSelection>,
}

/// One observation report, selected and checked against a single revision.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProofReport {
    /// The report schema version.
    pub schema: ProofReportSchema,
    /// Full Git object id for the source snapshot.
    pub revision: String,
    /// Path of the committed JSON document that selected the theorem pairs.
    pub selection_path: String,
    /// Observed compiler identity, if the compiler could be identified.
    pub toolchain: Option<LeanToolchain>,
    /// Results in the order the consumer selected them.
    pub observations: Vec<ProofObservation>,
}

/// The closed set of formats understood by this producer and its reader.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProofReportSchema {
    /// The first revision-bound theorem observation.
    #[serde(rename = "quoin.lean-proof-observation/v1")]
    V1,
}

/// One selected theorem and observed result.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProofObservation {
    /// The exact selection, without normalization.
    pub selection: ProofSelection,
    /// The outcome from the isolated build and proof inspection.
    pub result: ProofResult,
}

/// A theorem check outcome. A complete axiom set is present when inspected.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case", deny_unknown_fields)]
pub enum ProofResult {
    /// The kernel replay and axiom-policy check succeeded.
    Checked {
        /// Complete sorted list of relied-upon axioms.
        axioms: Vec<String>,
    },
    /// The selected theorem failed a proof check.
    Rejected {
        /// The failing stage or proof condition.
        reason: ProofRejection,
        /// Complete sorted axiom set, when inspection reached completion.
        #[serde(skip_serializing_if = "Option::is_none")]
        axioms: Option<Vec<String>>,
    },
    /// The selected proof could not be checked.
    Unavailable {
        /// The missing or unverified prerequisite.
        reason: ProofUnavailability,
    },
}

/// Proof checks that produced a definitive failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProofRejection {
    /// The exact defining module failed to build.
    BuildFailed,
    /// Fresh kernel replay refused the resulting module.
    KernelRejected,
    /// The selected name did not denote exactly one theorem.
    NotTheorem,
    /// The selected theorem belongs to another module.
    WrongModule,
    /// The complete dependency walk found an axiom outside the allowlist.
    ForbiddenAxiom,
    /// An allowed name resolved to a declaration other than the pinned axiom.
    UntrustedAxiom,
}

/// Conditions that prevented a definitive theorem check.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProofUnavailability {
    /// The pinned compiler, Lake, or the kernel checker could not be invoked.
    ToolUnavailable,
    /// The observed compiler identity did not match the pinned release.
    WrongToolchain,
    /// The reviewed input or isolated build boundary could not be established.
    EnvironmentUnavailable,
    /// Lean did not produce a complete axiom inspection.
    InspectionUnavailable,
}

impl ProofResult {
    /// Classify a complete axiom inspection under the pinned acceptance policy.
    #[must_use]
    #[implements("FR-240-AC-1", "FR-240-AC-2")]
    pub fn from_axioms(mut axioms: Vec<String>, untrusted_origin: bool) -> Self {
        axioms.sort_unstable();
        axioms.dedup();
        if untrusted_origin {
            Self::Rejected {
                reason: ProofRejection::UntrustedAxiom,
                axioms: Some(axioms),
            }
        } else if axioms
            .iter()
            .all(|axiom| PERMITTED_AXIOMS.contains(&axiom.as_str()))
        {
            Self::Checked { axioms }
        } else {
            Self::Rejected {
                reason: ProofRejection::ForbiddenAxiom,
                axioms: Some(axioms),
            }
        }
    }

    /// Whether this observation represents a passing theorem.
    #[must_use]
    pub const fn is_checked(&self) -> bool {
        matches!(self, Self::Checked { .. })
    }
}

/// A stable refusal from pure observation validation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ProofFormatError {
    /// Input exceeds the format's byte ceiling.
    #[error("lean-proof-size: JSON exceeds the byte ceiling")]
    TooLarge,
    /// Input is not an instance of the closed versioned shape.
    #[error("lean-proof-format: JSON does not match the expected format")]
    Format,
    /// The selected revision is not a full Git object id.
    #[error("lean-proof-revision: expected a full lowercase Git object id")]
    Revision,
    /// The selected theorem or criterion identities are malformed.
    #[error("lean-proof-selection: invalid or duplicate theorem selection")]
    Selection,
    /// A toolchain or result is inconsistent with the proof policy.
    #[error("lean-proof-outcome: inconsistent toolchain or proof result")]
    Outcome,
}

fn read_json<'a, T: Deserialize<'a>>(bytes: &'a [u8]) -> Result<T, ProofFormatError> {
    if bytes.len() > MAX_REPORT_BYTES {
        return Err(ProofFormatError::TooLarge);
    }
    serde_json::from_slice(bytes).map_err(|_| ProofFormatError::Format)
}

/// Read and validate the producer's selection input.
///
/// # Errors
///
/// Returns the format, size, or selection refusal without touching a checkout.
#[implements("FR-240-AC-6")]
pub fn parse_selections(bytes: &[u8]) -> Result<ProofSelections, ProofFormatError> {
    let input: ProofSelections = read_json(bytes)?;
    validate_selections(input.selections.iter())?;
    Ok(input)
}

/// Read and validate a report before producing or admitting its bytes.
///
/// # Errors
///
/// Returns a stable refusal when the shape, revision, selections, or outcomes
/// are inconsistent. Repository identity and signature are checked by intake.
#[implements("FR-240-AC-6")]
pub fn parse_report(bytes: &[u8]) -> Result<ProofReport, ProofFormatError> {
    let report: ProofReport = read_json(bytes)?;
    if !matches!(report.revision.len(), 40 | 64) || !lower_hex(&report.revision) {
        return Err(ProofFormatError::Revision);
    }
    validate_selection_path(&report.selection_path)?;
    validate_selections(report.observations.iter().map(|entry| &entry.selection))?;
    if report.toolchain.as_ref().is_some_and(|toolchain| {
        !label(&toolchain.version) || toolchain.commit.len() != 40 || !lower_hex(&toolchain.commit)
    }) || report
        .observations
        .iter()
        .any(|entry| !valid_result(&entry.result, report.toolchain.as_ref()))
    {
        return Err(ProofFormatError::Outcome);
    }
    Ok(report)
}

#[implements("FR-240-AC-6")]
fn valid_result(result: &ProofResult, toolchain: Option<&LeanToolchain>) -> bool {
    let pinned = toolchain.is_some_and(LeanToolchain::is_pinned);
    match result {
        ProofResult::Unavailable {
            reason: ProofUnavailability::WrongToolchain,
        } => toolchain.is_some() && !pinned,
        ProofResult::Unavailable { .. } => toolchain.is_none() || pinned,
        ProofResult::Checked { axioms }
        | ProofResult::Rejected {
            reason: ProofRejection::ForbiddenAxiom,
            axioms: Some(axioms),
        } => {
            pinned
                && axioms.iter().all(|axiom| label(axiom))
                && ProofResult::from_axioms(axioms.clone(), false) == *result
        }
        ProofResult::Rejected {
            reason: ProofRejection::UntrustedAxiom,
            axioms: Some(axioms),
        } => {
            pinned
                && axioms.iter().all(|axiom| label(axiom))
                && axioms
                    .iter()
                    .any(|axiom| PERMITTED_AXIOMS.contains(&axiom.as_str()))
                && ProofResult::from_axioms(axioms.clone(), true) == *result
        }
        ProofResult::Rejected { reason, axioms } => {
            pinned
                && !matches!(
                    reason,
                    ProofRejection::ForbiddenAxiom | ProofRejection::UntrustedAxiom
                )
                && axioms.is_none()
        }
    }
}

#[allow(
    clippy::case_sensitive_file_extension_comparisons,
    reason = "the observation format requires the exact lowercase .lean suffix"
)]
fn validate_selections<'a>(
    selections: impl ExactSizeIterator<Item = &'a ProofSelection>,
) -> Result<(), ProofFormatError> {
    if !(1..=MAX_SELECTIONS).contains(&selections.len()) {
        return Err(ProofFormatError::Selection);
    }
    let mut unique = BTreeSet::new();
    for selection in selections {
        if !safe_path(&selection.path)
            || !selection.path.ends_with(".lean")
            || !safe_path(&selection.criterion.document)
            || !label(&selection.criterion.source)
            || !label(&selection.criterion.id)
            || !label(&selection.qualified_name)
            || !label(&selection.module)
            || selection.module.starts_with('-')
            || selection.symbol_id
                != format!("lean:{}::{}", selection.path, selection.qualified_name)
            || !unique.insert((&selection.symbol_id, &selection.criterion))
        {
            return Err(ProofFormatError::Selection);
        }
    }
    Ok(())
}

fn label(value: &str) -> bool {
    !value.is_empty() && value.trim() == value && !value.chars().any(char::is_control)
}

fn lower_hex(value: &str) -> bool {
    value
        .bytes()
        .all(|byte| byte.is_ascii_digit() || matches!(byte, b'a'..=b'f'))
}

/// Check the relative path spelling shared by producer and intake.
///
/// # Errors
///
/// Returns a selection refusal unless this is a safe repository-relative JSON path.
#[implements("FR-240-AC-6")]
#[allow(
    clippy::case_sensitive_file_extension_comparisons,
    reason = "the observation format requires the exact lowercase .json suffix"
)]
pub fn validate_selection_path(path: &str) -> Result<(), ProofFormatError> {
    if safe_path(path) && path.ends_with(".json") {
        Ok(())
    } else {
        Err(ProofFormatError::Selection)
    }
}

fn safe_path(path: &str) -> bool {
    label(path)
        && !path.contains(['\\', ':'])
        && path.split('/').all(|part| !matches!(part, "" | "." | ".."))
}

#[cfg(test)]
mod tests {
    use ix_trace_rs::trace;
    use serde_json::{Value, json};

    use super::{LEAN_COMMIT, LEAN_VERSION, ProofFormatError, parse_report};

    fn candidate() -> Value {
        json!({
            "schema": "quoin.lean-proof-observation/v1",
            "selection_path": "spec/lean-proofs.json",
            "revision": "e593d45eb2ff64d851086249094f615aac8d6a58",
            "toolchain": { "version": LEAN_VERSION, "commit": LEAN_COMMIT },
            "observations": [{
                "selection": {
                    "path": "Proof.lean", "module": "Proof",
                    "qualified_name": "Demo.proof", "symbol_id": "lean:Proof.lean::Demo.proof",
                    "criterion": { "source": "acceptance-criterion", "document": "spec/FR-001.md", "id": "FR-001-AC-1" }
                },
                "result": { "outcome": "checked", "axioms": ["propext"] }
            }]
        })
    }

    #[trace("FR-240-AC-6")]
    #[test]
    #[allow(clippy::indexing_slicing, reason = "fixed JSON fixture keys")]
    fn rejects_an_inconsistent_proof_report() {
        let valid = candidate();
        assert!(parse_report(valid.to_string().as_bytes()).is_ok());
        let mut untrusted = valid.clone();
        untrusted["observations"][0]["result"] =
            json!({"outcome":"rejected", "reason":"untrusted_axiom", "axioms":["propext"]});
        assert!(parse_report(untrusted.to_string().as_bytes()).is_ok());
        untrusted["observations"][0]["result"]["axioms"] = json!(["customPick"]);
        assert_eq!(
            parse_report(untrusted.to_string().as_bytes()),
            Err(ProofFormatError::Outcome)
        );
        let mut unknown = valid.clone();
        unknown["schema"] = json!("quoin.lean-proof-observation/v2");
        assert_eq!(
            parse_report(unknown.to_string().as_bytes()),
            Err(ProofFormatError::Format)
        );
        let mut duplicate = valid.clone();
        duplicate["observations"] = json!([valid["observations"][0], valid["observations"][0]]);
        assert_eq!(
            parse_report(duplicate.to_string().as_bytes()),
            Err(ProofFormatError::Selection)
        );
        let mut wrong_id = valid.clone();
        wrong_id["observations"][0]["selection"]["symbol_id"] =
            json!("lean:Wrong.lean::Demo.proof");
        assert_eq!(
            parse_report(wrong_id.to_string().as_bytes()),
            Err(ProofFormatError::Selection)
        );
        let mut contradiction = valid;
        contradiction["observations"][0]["result"]["axioms"] = json!(["sorryAx"]);
        assert_eq!(
            parse_report(contradiction.to_string().as_bytes()),
            Err(ProofFormatError::Outcome)
        );
    }
}
