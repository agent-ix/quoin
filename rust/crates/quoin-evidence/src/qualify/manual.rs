// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The manual acts of FR-116: a signed Inspection attestation and a signed
//! waiver, each a JSON record the host admits through its introducing commit.
//!
//! Pure: the host reads the file, verifies the commit signature and compares
//! the inspected material; this module only judges what the host admitted.

use ix_trace_rs::implements;
use quoin_quire_types::TargetLocus;
use serde::{Deserialize, Serialize};

use super::premises::{refusal, reliance};
use super::{
    Cause, Decision, HostObservations, INSPECTION_USE_DECISION, Premise, Qualification, Refusal,
    RunLocator,
};
use crate::observation::Tool;

/// The protocol of an Inspection attestation file.
pub const INSPECTION_PROTOCOL: &str = "quoin.inspection-attestation/v1";
/// The protocol of a waiver file.
pub const WAIVER_PROTOCOL: &str = "quoin.waiver/v1";
/// The declared method a manual Inspection discharges.
pub const INSPECTION_METHOD: &str = "Inspection";

/// A signed Inspection attestation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InspectionAttestation {
    /// Always [`INSPECTION_PROTOCOL`].
    pub protocol: String,
    /// Each target inspected, with its own material and findings.
    pub targets: Vec<InspectedTarget>,
    /// The inspection procedure followed.
    pub procedure: String,
    /// The tool that recorded the attestation.
    pub recording_tool: Tool,
    /// Why CI is not applicable.
    pub ci_not_applicable_reason: CiNotApplicable,
}

/// One inspected target.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InspectedTarget {
    /// The exact FR-078 target.
    pub target: TargetLocus,
    /// Repository paths examined.
    pub material: Vec<String>,
    /// The questions asked and what was found.
    pub questions: Vec<InspectionQuestion>,
}

/// One inspection question.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InspectionQuestion {
    /// The question id.
    pub id: String,
    /// The question asked.
    pub text: String,
    /// What was found.
    pub finding: Finding,
    /// The inspector's note.
    pub note: String,
}

/// An inspection finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Finding {
    /// The question is satisfied.
    Pass,
    /// It is not.
    Fail,
}

/// The bounded reasons CI cannot perform an act.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CiNotApplicable {
    /// The question needs a person's judgement.
    RequiresHumanJudgement,
    /// The material is not in the repository CI reads.
    ExternalMaterial,
    /// The act needs a physical environment.
    PhysicalEnvironment,
}

impl CiNotApplicable {
    /// The stable name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::RequiresHumanJudgement => "requires-human-judgement",
            Self::ExternalMaterial => "external-material",
            Self::PhysicalEnvironment => "physical-environment",
        }
    }
}

/// A signed waiver: a named person's decision not to require the act.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Waiver {
    /// Always [`WAIVER_PROTOCOL`].
    pub protocol: String,
    /// The waived obligation id.
    pub obligation: String,
    /// The exact FR-078 target.
    pub target: TargetLocus,
    /// The approval this waiver records.
    pub approval_ref: String,
    /// Why the act is waived.
    pub reason: String,
}

/// What the host established about the signer of a manual record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Signer {
    /// A mapped principal of the allowed-signers file, with the admission
    /// reference.
    Admitted {
        /// The principal.
        actor: String,
        /// The host's authority-admission reference.
        admission_ref: String,
    },
    /// An evaluated signature that admits nobody.
    Rejected(String),
    /// No evaluated signature.
    Unavailable(String),
}

/// A manual record as the host admitted it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signed<T> {
    /// The record's repository path.
    pub file: String,
    /// The commit that introduced these exact bytes, when one exists.
    pub commit: Option<String>,
    /// Who signed that commit.
    pub signer: Signer,
    /// The record.
    pub record: T,
}

/// An admitted Inspection attestation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdmittedInspection {
    /// The signed record.
    pub signed: Signed<InspectionAttestation>,
    /// Per entry of `targets`: whether the material is unchanged between the
    /// introducing commit and the selected HEAD; `None` when not compared.
    pub material_current: Vec<Option<bool>>,
}

/// An admitted waiver.
pub type AdmittedWaiver = Signed<Waiver>;

fn locator<T>(signed: &Signed<T>, entry: &str) -> RunLocator {
    RunLocator {
        record: signed.file.clone(),
        run: signed.commit.clone().unwrap_or_default(),
        entry: entry.to_owned(),
    }
}

/// Qualify one Inspection target from the attestations naming it. Each pair is
/// an attestation and the index of its matching `targets` entry.
///
/// A current attestation with a failing finding fails the target whatever else
/// passes; otherwise one clean current attestation qualifies it.
#[implements("FR-116-AC-2", "FR-116-AC-9")]
#[must_use]
pub fn qualify_inspection(
    obligation: &str,
    declared_method: Option<&str>,
    attestations: &[(&AdmittedInspection, usize)],
    host: &HostObservations,
) -> Qualification {
    let mut decisions = Vec::new();
    let mut refusals = Vec::new();
    let mut failed = false;
    for (admitted, index) in attestations {
        let locator = locator(&admitted.signed, obligation);
        let before = refusals.len();
        let mut provenance = vec![
            "producer-definition:inspection-act/1".to_owned(),
            "basis:conditional-on-host-admitted-observations".to_owned(),
        ];
        let Some(target) = admitted.signed.record.targets.get(*index) else {
            continue;
        };
        if let Some(unread) = unread_protocol(&admitted.signed.record.protocol, &locator) {
            refusals.push(unread);
            continue;
        }
        if declared_method != Some(INSPECTION_METHOD) {
            refusals.push(refusal(
                Cause::QualificationRejected,
                Premise::MethodActPairing,
                &locator,
                &format!(
                    "a manual inspection discharges {INSPECTION_METHOD}; the obligation declares {}",
                    declared_method.unwrap_or("no method")
                ),
            ));
        }
        let actor = signer_premise(&admitted.signed.signer, &locator, &mut refusals);
        if let Some((actor, admission_ref)) = actor {
            provenance.push(format!("actor-authority:{actor}:{admission_ref}"));
            provenance.push(format!(
                "execution:manual:{actor}:{}",
                admitted.signed.record.ci_not_applicable_reason.as_str()
            ));
        }
        revision_premise(
            admitted,
            *index,
            host,
            &locator,
            &mut provenance,
            &mut refusals,
        );
        let tool = &admitted.signed.record.recording_tool;
        reliance(
            host.reliance_for(INSPECTION_USE_DECISION),
            INSPECTION_USE_DECISION,
            Some((&tool.name, &tool.version)),
            &locator,
            &mut provenance,
            &mut refusals,
        );
        if target.questions.is_empty() || target.material.is_empty() {
            refusals.push(refusal(
                Cause::Absent,
                Premise::ToolAndConfiguration,
                &locator,
                "the attestation records no question or no examined material",
            ));
        }
        let failing = failing_questions(target);
        if !failing.is_empty() {
            let current = admitted.material_current.get(*index) == Some(&Some(true));
            failed |= current && actor.is_some();
            refusals.push(refusal(
                Cause::Failed,
                Premise::ToolAndConfiguration,
                &locator,
                &format!("inspection questions failed: {}", failing.join(", ")),
            ));
        }
        if refusals.len() == before
            && let Some((actor, _)) = actor
        {
            provenance.push(format!("procedure:{}", admitted.signed.record.procedure));
            decisions.push(Decision {
                locator,
                method: INSPECTION_METHOD.to_owned(),
                actor: actor.to_owned(),
                provenance,
            });
        }
    }
    if !failed && !decisions.is_empty() {
        return Qualification::Qualified(decisions);
    }
    if refusals.is_empty() {
        refusals.push(Refusal {
            cause: Cause::Unevaluated,
            premise: Some(Premise::ActorAuthority),
            locator: None,
            detail: Premise::ActorAuthority.detail("no inspection attestation names this target"),
        });
    }
    super::sort_refusals(&mut refusals);
    Qualification::NotQualified(refusals)
}

fn failing_questions(target: &InspectedTarget) -> Vec<&str> {
    target
        .questions
        .iter()
        .filter(|question| question.finding == Finding::Fail)
        .map(|question| question.id.as_str())
        .collect()
}

/// An attestation of a protocol this build does not read is unevaluated.
fn unread_protocol(protocol: &str, locator: &RunLocator) -> Option<Refusal> {
    (protocol != INSPECTION_PROTOCOL).then(|| {
        refusal(
            Cause::Unevaluated,
            Premise::ToolAndConfiguration,
            locator,
            &format!("the attestation protocol {protocol:?} is not read"),
        )
    })
}

fn signer_premise<'a>(
    signer: &'a Signer,
    locator: &RunLocator,
    refusals: &mut Vec<Refusal>,
) -> Option<(&'a str, &'a str)> {
    let (cause, reason) = match signer {
        Signer::Admitted {
            actor,
            admission_ref,
        } => return Some((actor, admission_ref)),
        Signer::Rejected(reason) => (Cause::QualificationRejected, reason),
        Signer::Unavailable(reason) => (Cause::Unevaluated, reason),
    };
    refusals.push(refusal(cause, Premise::ActorAuthority, locator, reason));
    None
}

/// A manual act's performed revision is its introducing commit; it stays
/// current while the inspected material is unchanged at the selected HEAD.
fn revision_premise(
    admitted: &AdmittedInspection,
    index: usize,
    host: &HostObservations,
    locator: &RunLocator,
    provenance: &mut Vec<String>,
    refusals: &mut Vec<Refusal>,
) {
    let premise = Premise::PerformedRevision;
    let (Some(performed), Some(head)) = (&admitted.signed.commit, &host.selected_head) else {
        refusals.push(refusal(
            Cause::Unevaluated,
            premise,
            locator,
            "no introducing commit or no selected source HEAD to compare",
        ));
        return;
    };
    match admitted.material_current.get(index) {
        Some(Some(true)) => {
            provenance.push(format!("performed-revision:{performed}"));
            provenance.push(format!("selected-head:{head}"));
        }
        Some(Some(false)) => refusals.push(refusal(
            Cause::WrongRevision,
            premise,
            locator,
            &format!(
                "the inspected material changed between {performed} and {head}, or has uncommitted changes"
            ),
        )),
        _ => refusals.push(refusal(
            Cause::Unevaluated,
            premise,
            locator,
            "the inspected material could not be compared",
        )),
    }
}

/// The result a waiver contributes: its own `waived` cause, never a pass. A
/// waiver nobody is admitted to have signed is unevaluated.
#[implements("FR-116-AC-17")]
#[must_use]
pub fn waiver_result(admitted: &AdmittedWaiver) -> Refusal {
    let waiver = &admitted.record;
    let locator = locator(admitted, &waiver.obligation);
    if waiver.protocol != WAIVER_PROTOCOL {
        return refusal(
            Cause::Unevaluated,
            Premise::ActorAuthority,
            &locator,
            &format!("the waiver protocol {:?} is not read", waiver.protocol),
        );
    }
    match &admitted.signer {
        Signer::Admitted { actor, .. } => Refusal {
            cause: Cause::Waived,
            premise: None,
            locator: Some(locator),
            detail: format!(
                "waived by {actor} under {}: {}",
                waiver.approval_ref, waiver.reason
            ),
        },
        Signer::Rejected(reason) | Signer::Unavailable(reason) => refusal(
            Cause::Unevaluated,
            Premise::ActorAuthority,
            &locator,
            &format!("the waiver is not admitted: {reason}"),
        ),
    }
}
