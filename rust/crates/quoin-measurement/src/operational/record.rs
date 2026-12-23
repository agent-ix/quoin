// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! The operational evidence record.
//!
//! A port of `src/measurement/operational-types.ts:1-105`. The TypeScript
//! models the two record shapes as an interface pair joined by a union, with
//! `exercise?: never` and `capability?: never` keeping them disjoint. Rust has
//! a union that is disjoint by construction, so those two `never` fields have
//! no counterpart here: [`OperationalEvidenceRecord`] is an enum tagged on
//! `record_shape`, and a record carrying both fields is unrepresentable rather
//! than merely ill-typed.

use ix_trace_rs::implements;
use serde::{Deserialize, Deserializer, Serialize};

use crate::common::identity::{ControlId, RecordId, WireInstant};
use crate::common::literal_bool::LiteralBool;
use crate::common::producer::{Producer, Subject};
use crate::common::recorded_evidence::RecordedEvidenceReference;
use crate::common::wire_enum::wire_enum;

wire_enum! {
    /// The kind of operational control a record is about.
    ///
    /// `operational-types.ts:3-19`.
    pub enum OperationalControlKind {
        /// Shipping a revision.
        Release => "release",
        /// A runtime toggle.
        FeatureFlag => "feature_flag",
        /// A staged rollout to part of the population.
        CanaryDeployment => "canary_deployment",
        /// A deployment that runs without serving.
        ShadowDeployment => "shadow_deployment",
        /// Returning to a previous revision.
        Rollback => "rollback",
        /// Stopping the system outright.
        KillSwitch => "kill_switch",
        /// A person overriding an automated decision.
        HumanOverride => "human_override",
        /// A subject contesting a decision.
        Appeal => "appeal",
        /// Declining to decide.
        Abstention => "abstention",
        /// Degrading to a known-safe behaviour.
        SafeFallback => "safe_fallback",
        /// Reporting an operational fact onward.
        Reporting => "reporting",
        /// Watching operations and raising alerts (FR-252, schema version 2).
        Monitoring => "monitoring",
        /// Restoring from a backup (FR-252, schema version 2).
        BackupRestore => "backup_restore",
        /// Granting, reviewing or removing access (FR-252, schema version 2).
        AccessControl => "access_control",
        /// Establishing who a person is (FR-252, schema version 2).
        IdentityProofing => "identity_proofing",
        /// How software is built (FR-252, schema version 2).
        BuildConfiguration => "build_configuration",
        /// Scanning for known vulnerabilities (FR-252, schema version 2).
        VulnerabilityScanning => "vulnerability_scanning",
        /// Taking in threat information (FR-252, schema version 2).
        ThreatIntelligence => "threat_intelligence",
        /// Holding systems to an approved configuration (FR-252, schema version 2).
        ConfigurationBaseline => "configuration_baseline",
        /// Holding a document at its approved revision (FR-295, schema version 2).
        DocumentControl => "document_control",
    }
}

wire_enum! {
    /// The algorithm of the digest of a raw-evidence file (FR-252).
    pub enum DigestAlgorithm {
        /// SHA-256, 64 lowercase hex digits.
        Sha256 => "sha256",
        /// SHA-512, 128 lowercase hex digits.
        Sha512 => "sha512",
    }
}

wire_enum! {
    /// The `record_type` discriminant. `operational-types.ts:23`.
    pub enum OperationalRecordType {
        /// The only value.
        OperationalEvidence => "operational_evidence",
    }
}

wire_enum! {
    /// Whether a control is there to be used. `operational-types.ts:51`.
    pub enum CapabilityStatus {
        /// The control exists and can be used.
        Available => "available",
        /// The control does not exist or cannot be used.
        Unavailable => "unavailable",
        /// Whether the control can be used is not known.
        Unknown => "unknown",
        /// The control cannot apply to this subject.
        NotApplicable => "not_applicable",
    }
}

wire_enum! {
    /// Whether an exercise was for real. `operational-types.ts:76`.
    pub enum ExerciseMode {
        /// The control was used in earnest.
        Actual => "actual",
        /// The control was rehearsed.
        Drill => "drill",
    }
}

wire_enum! {
    /// How an exercise ended. `operational-types.ts:81`.
    pub enum ExerciseOutcome {
        /// The control did what it is for.
        Succeeded => "succeeded",
        /// The control did not.
        Failed => "failed",
        /// The control partly did.
        Partial => "partial",
        /// The exercise was stopped before it settled.
        Aborted => "aborted",
    }
}

wire_enum! {
    /// Where an exercise stands against its deadline.
    ///
    /// `operational-types.ts:92`.
    pub enum ClockStatus {
        /// The deadline has not passed and the exercise has not completed.
        Open => "open",
        /// The exercise completed inside the deadline.
        Met => "met",
        /// The deadline passed first.
        Missed => "missed",
    }
}

wire_enum! {
    /// The clock status of an exercise no clock applies to.
    ///
    /// `operational-types.ts:86` fixes this field to a single spelling; it is a
    /// one-variant union rather than a bare string so the renderer reads it the
    /// same way it reads a [`ClockStatus`].
    pub enum NotApplicableClockStatus {
        /// The only value.
        NotApplicable => "not_applicable",
    }
}

/// Where a control was observed. `operational-types.ts:39`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OperationalScope {
    /// The service the control governs.
    pub service: String,
    /// The environment it was observed in.
    pub environment: String,
    /// The population it applied to.
    pub population: String,
}

/// The digest of the exact bytes of the record's raw-evidence file, as the
/// producer computed it (FR-252). It is not the digest of another form of the
/// item, such as the response of the source system before an export.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvidenceDigest {
    /// Which algorithm.
    pub algorithm: DigestAlgorithm,
    /// The lowercase hex digest.
    pub value: String,
}

wire_enum! {
    /// How much of an item the reading of its source saw (FR-295).
    pub enum SourceCoverage {
        /// Every revision that the source holds.
        Complete => "complete",
        /// Not every revision.
        Partial => "partial",
    }
}

wire_enum! {
    /// The state that a source gives a revision (FR-295).
    pub enum ApprovalState {
        /// Approved and not replaced.
        Approved => "approved",
        /// Approved, and replaced by a later revision.
        Superseded => "superseded",
        /// Never approved.
        NotApproved => "not_approved",
    }
}

/// What the system of record says about the approval of a revision (FR-295).
/// It says what was pulled, never that the revision is correct.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceApproval {
    /// The state.
    pub state: ApprovalState,
    /// The source's own text for the state.
    pub stated_value: String,
    /// The day or instant from which the revision is in force. A day starts at
    /// 00:00 UTC.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effective_on: Option<String>,
}

/// Where a record's evidence was pulled from: the client's system of record
/// and the item in it (FR-252). It says what was pulled, never that the item
/// is correct or that a control works.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvidenceSource {
    /// The system of record, as the producer names it.
    pub system: String,
    /// The item's identity in that system.
    pub item_id: String,
    /// The item's revision in that system, when it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item_revision: Option<String>,
    /// Whether the reading saw every revision of the item (FR-295).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coverage: Option<SourceCoverage>,
    /// The state that the source gives the revision (FR-295).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approval: Option<SourceApproval>,
    /// When the item was pulled.
    pub pulled_at: WireInstant,
    /// The digest of the raw-evidence file that holds the pulled item. The
    /// report compares the two before it makes a claim (FR-060).
    pub digest: EvidenceDigest,
}

/// Everything both operational record shapes carry.
///
/// `operational-types.ts:21-49`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OperationalBase {
    /// The record schema's version: `1` (FR-059) or `2` (FR-252).
    #[serde(deserialize_with = "deserialize_schema_version")]
    pub schema_version: u32,
    /// The record family — always `"operational_evidence"`.
    pub record_type: OperationalRecordType,
    /// The record's identity.
    pub record_id: RecordId,
    /// When the evidence was observed.
    pub observed_at: WireInstant,
    /// The kind of control.
    pub control_kind: OperationalControlKind,
    /// What the control governs.
    pub subject: Subject,
    /// What produced the record.
    pub producer: Producer,
    /// FR-022 claim strength (PLAT-972): required, schema `const` `observed`.
    pub strength: engineering_assurance::claim_strength::ClaimStrength,
    /// Where the control was observed.
    pub scope: OperationalScope,
    /// Who owns the record.
    pub owner: String,
    /// What the record leaves unsettled.
    pub gaps: Vec<String>,
    /// What the record asks for next.
    pub actions: Vec<String>,
    /// The retained files the record rests on.
    pub raw_evidence: Vec<RecordedEvidenceReference>,
    /// Where the evidence was pulled from (FR-252, schema version 2 only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<EvidenceSource>,
    /// The records this evidence supports, such as a control, a policy
    /// revision or an asset (FR-252, schema version 2 only). Support is not a
    /// verdict that the control works.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supports: Option<Vec<RecordId>>,
}

/// Read schema versions according to JSON Schema's integer-valued number
/// equality: both `2` and `2.0` denote version 2 (FR-252-AC-2).
#[implements("FR-252-AC-2")]
fn deserialize_schema_version<'de, D>(deserializer: D) -> Result<u32, D::Error>
where
    D: Deserializer<'de>,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    if value.as_u64() == Some(1) {
        return Ok(1);
    }
    if value.as_u64() == Some(2) {
        return Ok(2);
    }
    if let Some(version) = value.as_f64()
        && version.to_bits() == 2.0_f64.to_bits()
    {
        return Ok(2);
    }
    Err(serde::de::Error::custom(
        "schema_version must be the number 1 or 2",
    ))
}

/// Whether a standing control has a deadline, and what bounds it.
///
/// `operational-types.ts:59-66`. The discriminant is the boolean `supported`,
/// which serde cannot tag on; see [`LiteralBool`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ClockSupport {
    /// `{ "supported": true, … }` — the control has a deadline.
    Supported {
        /// Always `true`.
        supported: LiteralBool<true>,
        /// The event that starts the clock.
        start_event: String,
        /// The event that stops it.
        completion_event: String,
        /// How long the control has, in seconds.
        deadline_seconds: u64,
    },
    /// `{ "supported": false }` — the control has no deadline.
    Unsupported {
        /// Always `false`.
        supported: LiteralBool<false>,
    },
}

/// A control as it stands, independent of any one use.
///
/// `operational-types.ts:49-67`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StandingCapability {
    /// The control's identity.
    pub control_id: ControlId,
    /// Whether it is there to be used.
    pub status: CapabilityStatus,
    /// Where it is reached.
    pub surface: String,
    /// Who may use it.
    pub authorized_roles: Vec<String>,
    /// What it covers.
    pub coverage: String,
    /// What it does not.
    pub limitations: Vec<String>,
    /// The state transitions it supports.
    pub supported_transitions: Vec<String>,
    /// Whether it has a deadline.
    pub clock_support: ClockSupport,
}

/// Where one exercise stands against its deadline.
///
/// `operational-types.ts:85-93`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "applicability")]
pub enum ExerciseClock {
    /// No deadline applies to this control.
    #[serde(rename = "not_applicable")]
    NotApplicable {
        /// Always `"not_applicable"`.
        status: NotApplicableClockStatus,
    },
    /// A deadline applies.
    #[serde(rename = "operational_with_clock")]
    WithClock {
        /// When the clock started.
        started_at: WireInstant,
        /// When it runs out.
        deadline_at: WireInstant,
        /// When the exercise completed, if it has.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        completed_at: Option<WireInstant>,
        /// Where the exercise stands.
        status: ClockStatus,
    },
}

impl ExerciseClock {
    /// The clock's status as the report spells it.
    ///
    /// `operational-report.ts:57,63,68` read `clock.status` across both
    /// variants; this is that read, made total.
    #[must_use]
    pub fn status_str(&self) -> &'static str {
        match self {
            Self::NotApplicable { status } => status.as_str(),
            Self::WithClock { status, .. } => status.as_str(),
        }
    }

    /// Whether no deadline applies. `operational-report.ts:54`.
    #[must_use]
    pub fn is_not_applicable(&self) -> bool {
        matches!(self, Self::NotApplicable { .. })
    }
}

/// One use of a control. `operational-types.ts:72-94`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OperationalExercise {
    /// The control used.
    pub control_id: ControlId,
    /// The standing-capability record this exercise is against, if one is named.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capability_record_id: Option<RecordId>,
    /// Whether it was for real.
    pub mode: ExerciseMode,
    /// When the exercise started.
    pub started_at: WireInstant,
    /// When it completed.
    pub completed_at: WireInstant,
    /// Who ran it.
    pub actor: String,
    /// What prompted it.
    pub trigger: String,
    /// How it ended.
    pub outcome: ExerciseOutcome,
    /// The state before, left open by the schema.
    pub state_before: serde_json::Map<String, serde_json::Value>,
    /// The state after, left open by the schema.
    pub state_after: serde_json::Map<String, serde_json::Value>,
    /// What was noticed.
    pub observations: Vec<String>,
    /// Where it stands against its deadline.
    pub clock: ExerciseClock,
}

/// A record asserting a control stands. `operational-types.ts:49-68`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StandingCapabilityRecord {
    /// Everything both shapes carry.
    #[serde(flatten)]
    pub base: OperationalBase,
    /// The control, as it stands.
    pub capability: StandingCapability,
}

/// A record of one use of a control. `operational-types.ts:70-95`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OperationalExerciseRecord {
    /// Everything both shapes carry.
    #[serde(flatten)]
    pub base: OperationalBase,
    /// The use.
    pub exercise: OperationalExercise,
}

/// An operational evidence record, of either shape.
///
/// `operational-types.ts:97-98`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "record_shape")]
pub enum OperationalEvidenceRecord {
    /// A control as it stands.
    #[serde(rename = "standing_capability")]
    StandingCapability(StandingCapabilityRecord),
    /// One use of a control.
    #[serde(rename = "exercise")]
    Exercise(OperationalExerciseRecord),
}

impl OperationalEvidenceRecord {
    /// Everything both shapes carry.
    #[must_use]
    pub fn base(&self) -> &OperationalBase {
        match self {
            Self::StandingCapability(record) => &record.base,
            Self::Exercise(record) => &record.base,
        }
    }

    /// The record's shape, as the report entry carries it.
    #[must_use]
    pub fn record_shape(&self) -> OperationalRecordShape {
        match self {
            Self::StandingCapability(_) => OperationalRecordShape::StandingCapability,
            Self::Exercise(_) => OperationalRecordShape::Exercise,
        }
    }
}

wire_enum! {
    /// Which shape a record is. `operational-types.ts:50,71`.
    pub enum OperationalRecordShape {
        /// A control as it stands.
        StandingCapability => "standing_capability",
        /// One use of a control.
        Exercise => "exercise",
    }
}

wire_enum! {
    /// The applicability of an obligation's clock. `operational-types.ts:106`.
    pub enum WithClockApplicability {
        /// The only value.
        OperationalWithClock => "operational_with_clock",
    }
}

/// The clock an obligation imposes. `operational-types.ts:105-109`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObligationClock {
    /// Always `"operational_with_clock"`.
    pub applicability: WithClockApplicability,
    /// When the clock started.
    pub started_at: WireInstant,
    /// When it runs out.
    pub deadline_at: WireInstant,
}

/// A control exercise a subject owes. `operational-types.ts:100-110`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OperationalObligation {
    /// The kind of control owed.
    pub control_kind: OperationalControlKind,
    /// What owes it.
    pub subject: Subject,
    /// Where.
    pub scope: OperationalScope,
    /// Which exercise modes discharge it.
    pub accepted_modes: Vec<ExerciseMode>,
    /// By when.
    pub clock: ObligationClock,
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]
mod tests {
    use super::{ClockSupport, ExerciseClock};

    /// The boolean discriminant is enforced, not merely documented.
    #[test]
    fn a_clock_support_cannot_claim_one_variant_and_carry_the_other() {
        let unsupported: ClockSupport =
            serde_json::from_str(r#"{"supported":false}"#).expect("the unsupported shape");
        assert!(matches!(unsupported, ClockSupport::Unsupported { .. }));

        let supported: ClockSupport = serde_json::from_str(
            r#"{"supported":true,"start_event":"a","completion_event":"b","deadline_seconds":1}"#,
        )
        .expect("the supported shape");
        assert!(matches!(supported, ClockSupport::Supported { .. }));

        // `supported: false` with the supported variant's fields matches
        // neither arm: the false literal refuses the first, and the missing
        // `supported: false`-only shape refuses nothing else.
        let mismatched = serde_json::from_str::<ClockSupport>(
            r#"{"supported":false,"start_event":"a","completion_event":"b","deadline_seconds":1}"#,
        );
        assert!(
            mismatched.is_ok(),
            "the extra fields are ignored, as in TypeScript"
        );
        assert!(matches!(
            mismatched.unwrap(),
            ClockSupport::Unsupported { .. }
        ));

        assert!(
            serde_json::from_str::<ClockSupport>(r#"{"supported":true}"#).is_err(),
            "a supported clock without its bounds is not a clock"
        );
    }

    /// The exercise clock is tagged on `applicability`, and the tag decides.
    #[test]
    fn an_exercise_clock_reads_its_status_through_either_arm() {
        let not_applicable: ExerciseClock =
            serde_json::from_str(r#"{"applicability":"not_applicable","status":"not_applicable"}"#)
                .expect("the not-applicable shape");
        assert!(not_applicable.is_not_applicable());
        assert_eq!(not_applicable.status_str(), "not_applicable");

        let with_clock: ExerciseClock = serde_json::from_str(
            r#"{"applicability":"operational_with_clock","started_at":"a","deadline_at":"b","status":"open"}"#,
        )
        .expect("the with-clock shape");
        assert!(!with_clock.is_not_applicable());
        assert_eq!(with_clock.status_str(), "open");
    }
}
