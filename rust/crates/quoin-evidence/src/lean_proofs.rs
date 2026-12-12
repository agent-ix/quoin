// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The versioned Lean proof observation shared by production and intake.

use ix_trace_rs::implements;
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;

/// The only Lean version the producer accepts as a checking toolchain.
pub const LEAN_VERSION: &str = "4.36.0";
/// The compiler revision published with that release.
pub const LEAN_COMMIT: &str = "611c117bfaf7b7ae1cfcf246ce6fba31e8f509e9";
/// The producer's maximum input and output JSON size in bytes.
pub const MAX_REPORT_BYTES: usize = 1024 * 1024;
/// Maximum number of modules or proof results in one invocation.
pub const MAX_ENTRIES: usize = 256;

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

/// Committed Lake modules selected for export and proof checking.
#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProofModules {
    /// Exact, case-sensitive Lake module names, sorted after parsing.
    pub modules: Vec<String>,
}

/// One observation report. The Quire boundary validates the embedded compiler export.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProofReport<M = Box<RawValue>> {
    /// The report schema version.
    pub schema: ProofReportSchema,
    /// Path of the committed JSON document that selected the modules.
    pub modules_path: String,
    /// Complete compiler export, including the source revision and toolchain.
    pub manifest: M,
    /// One result per native binding, in order across the manifest's modules.
    pub results: Vec<ProofResult>,
}

/// The closed set of formats understood by this producer and its reader.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProofReportSchema {
    /// Compiler-authored theorem bindings with results.
    #[serde(rename = "quoin.lean-proof-observation/v2")]
    V2,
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
    /// The module list path or selected modules are malformed.
    #[error("lean-proof-modules: invalid module list path or empty, invalid or duplicate modules")]
    Modules,
    /// The results are inconsistent with the proof policy.
    #[error("lean-proof-outcome: missing, excessive or inconsistent proof results")]
    Outcome,
}

fn read_json<'a, T: Deserialize<'a>>(bytes: &'a [u8]) -> Result<T, ProofFormatError> {
    if bytes.len() > MAX_REPORT_BYTES {
        return Err(ProofFormatError::TooLarge);
    }
    serde_json::from_slice(bytes).map_err(|_| ProofFormatError::Format)
}

/// Read and validate the producer's committed module list.
///
/// # Errors
/// Returns a format, size, or module list refusal without touching a checkout.
#[implements("FR-240-AC-6")]
pub fn parse_modules(
    bytes: &[u8],
    valid_name: impl Fn(&str) -> bool,
) -> Result<ProofModules, ProofFormatError> {
    let mut input: ProofModules = read_json(bytes)?;
    if !(1..=MAX_ENTRIES).contains(&input.modules.len())
        || input.modules.iter().any(|module| !valid_name(module))
    {
        return Err(ProofFormatError::Modules);
    }
    input.modules.sort_unstable();
    if input
        .modules
        .windows(2)
        .any(|pair| matches!(pair, [first, second] if first == second))
    {
        return Err(ProofFormatError::Modules);
    }
    Ok(input)
}

/// Validate a report envelope before handing its compiler export to Quire.
///
/// # Errors
/// Returns a refusal for an invalid shape, path or proof result. The receiver
/// validates the compiler export, result correspondence and Git revision.
#[implements("FR-240-AC-6")]
pub fn parse_report(bytes: &[u8]) -> Result<ProofReport, ProofFormatError> {
    let report: ProofReport = read_json(bytes)?;
    validate_modules_path(&report.modules_path)?;
    if !(1..=MAX_ENTRIES).contains(&report.results.len())
        || report.results.iter().any(|result| !valid_result(result))
    {
        return Err(ProofFormatError::Outcome);
    }
    Ok(report)
}

#[implements("FR-240-AC-6")]
fn valid_result(result: &ProofResult) -> bool {
    // Lean's quoted names can contain controls. Preserve the compiler's
    // spelling so sorting and the axiom allowlist use the original name.
    match result {
        ProofResult::Unavailable {
            reason: ProofUnavailability::WrongToolchain,
        } => false,
        ProofResult::Unavailable { .. } => true,
        ProofResult::Checked { axioms }
        | ProofResult::Rejected {
            reason: ProofRejection::ForbiddenAxiom,
            axioms: Some(axioms),
        } => {
            !axioms.iter().any(String::is_empty)
                && ProofResult::from_axioms(axioms.clone(), false) == *result
        }
        ProofResult::Rejected {
            reason: ProofRejection::UntrustedAxiom,
            axioms: Some(axioms),
        } => {
            !axioms.iter().any(String::is_empty)
                && axioms
                    .iter()
                    .any(|axiom| PERMITTED_AXIOMS.contains(&axiom.as_str()))
                && ProofResult::from_axioms(axioms.clone(), true) == *result
        }
        ProofResult::Rejected { reason, axioms } => {
            !matches!(
                reason,
                ProofRejection::ForbiddenAxiom | ProofRejection::UntrustedAxiom
            ) && axioms.is_none()
        }
    }
}

/// Check the relative module list path shared by producer and intake.
///
/// # Errors
/// Returns a refusal unless this is a safe repository-relative JSON path.
#[implements("FR-240-AC-6")]
#[allow(
    clippy::case_sensitive_file_extension_comparisons,
    reason = "the observation format requires the exact lowercase .json suffix"
)]
pub fn validate_modules_path(path: &str) -> Result<(), ProofFormatError> {
    if !path.is_empty()
        && path.trim() == path
        && !path.chars().any(char::is_control)
        && !path.contains(['\\', ':'])
        && path.split('/').all(|part| !matches!(part, "" | "." | ".."))
        && path.ends_with(".json")
    {
        Ok(())
    } else {
        Err(ProofFormatError::Modules)
    }
}

#[cfg(test)]
mod tests {
    use ix_trace_rs::trace;
    use serde_json::{Value, json};

    use super::{ProofFormatError, parse_modules, parse_report};

    fn candidate() -> Value {
        json!({
            "schema": "quoin.lean-proof-observation/v2",
            "modules_path": "spec/lean-proofs.json",
            "manifest": {"schema":"ix-trace-lean.bindings/v1"},
            "results": [{ "outcome": "checked", "axioms": ["propext"] }]
        })
    }

    #[trace("FR-240-AC-6")]
    #[test]
    fn module_list_is_order_independent_and_rejects_duplicates() {
        let valid_name = |module: &str| matches!(module, "One" | "Two");
        let modules = parse_modules(br#"{"modules":["Two","One"]}"#, valid_name);
        assert!(modules.is_ok_and(|list| list.modules == ["One", "Two"]));
        for invalid in [
            br#"{"modules":["One","One"]}"#.as_slice(),
            br#"{"modules":[]}"#,
            br#"{"modules":["NoSuchName"]}"#,
            br#"{"modules":["One"],"unexpected":true}"#,
        ] {
            assert!(parse_modules(invalid, valid_name).is_err());
        }
    }

    #[trace("FR-240-AC-6")]
    #[test]
    #[allow(clippy::indexing_slicing, reason = "fixed JSON fixture keys")]
    fn rejects_an_inconsistent_proof_report() {
        let valid = candidate();
        assert!(parse_report(valid.to_string().as_bytes()).is_ok());
        let mut untrusted = valid.clone();
        untrusted["results"][0] =
            json!({"outcome":"rejected", "reason":"untrusted_axiom", "axioms":["propext"]});
        assert!(parse_report(untrusted.to_string().as_bytes()).is_ok());
        untrusted["results"][0]["axioms"] = json!(["customPick"]);
        assert!(matches!(
            parse_report(untrusted.to_string().as_bytes()),
            Err(ProofFormatError::Outcome)
        ));
        let mut old = valid.clone();
        old["schema"] = json!("quoin.lean-proof-observation/v1");
        assert!(matches!(
            parse_report(old.to_string().as_bytes()),
            Err(ProofFormatError::Format)
        ));
        let mut empty = valid.clone();
        empty["results"] = json!([]);
        assert!(matches!(
            parse_report(empty.to_string().as_bytes()),
            Err(ProofFormatError::Outcome)
        ));
        let mut wrong_path = valid.clone();
        wrong_path["modules_path"] = json!("../elsewhere.json");
        assert!(matches!(
            parse_report(wrong_path.to_string().as_bytes()),
            Err(ProofFormatError::Modules)
        ));
        let mut contradiction = valid;
        contradiction["results"][0]["axioms"] = json!(["sorryAx"]);
        assert!(matches!(
            parse_report(contradiction.to_string().as_bytes()),
            Err(ProofFormatError::Outcome)
        ));
    }
}
