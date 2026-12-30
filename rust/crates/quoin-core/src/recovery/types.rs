// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The answer of a recovery query (FR-305).

use quoin_quire::paths::Address;
use serde::Serialize;

/// Why a recovery query was refused.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum RecoveryError {
    /// No record has the name.
    #[error("unknown_{subject}: no record is named `{name}`{unread}")]
    Unknown {
        /// What was asked about: `system` or `process`.
        subject: &'static str,
        /// The name as given.
        name: String,
        /// The note about unread files, which can hold it.
        unread: String,
    },
    /// Several records have the name.
    #[error("ambiguous_{subject}: `{name}` names {found}")]
    Ambiguous {
        /// What was asked about: `system` or `process`.
        subject: &'static str,
        /// The name as given.
        name: String,
        /// What it names.
        found: String,
    },
    /// The record is of another kind.
    #[error("not_a_{subject}: `{found}` is no {kind}")]
    NotOfKind {
        /// What was asked about: `system` or `process`.
        subject: &'static str,
        /// The record type that it needs.
        kind: &'static str,
        /// The record that has the name.
        found: String,
    },
    /// The time of the question cannot be read.
    #[error("invalid_time: `{0}` is no date and no date-time with an offset")]
    InvalidTime(String),
}

/// Something that is missing or cannot be trusted.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Gap {
    /// What is wrong.
    pub code: &'static str,
    /// The record or file in question, when there is one.
    pub record: Option<String>,
    /// What an operator needs to know to repair it.
    pub detail: String,
}

/// What is needed to restore a system and the systems that need it.
#[derive(Debug, Clone, Serialize)]
pub struct RecoveryReport {
    /// Version of this form.
    pub schema: &'static str,
    /// The system asked about.
    pub system: Address,
    /// The time of the question.
    pub as_of: String,
    /// Whether the answer has no gap.
    pub complete: bool,
    /// The system asked about and every system that needs it, each after those
    /// of them that it needs.
    pub restore_order: Vec<SystemPlan>,
    /// What those systems need and the restore order does not hold, in the order
    /// in which it must stand.
    pub prerequisites: Vec<Address>,
    /// Gaps that no single system of the answer owns.
    pub gaps: Vec<Gap>,
}

/// What is needed to restore one system.
#[derive(Debug, Clone, Serialize)]
pub struct SystemPlan {
    /// Its address.
    pub system: Address,
    /// Its title.
    pub title: Option<String>,
    /// Its file below the member root.
    pub file: String,
    /// The criticality that its owner states.
    pub criticality: Option<String>,
    /// 1 if it needs none of the restore order, else after the last of them;
    /// none on or behind a cycle.
    pub order: Option<usize>,
    /// Whether this is the system asked about.
    pub requested: bool,
    /// The systems that it names with `depends_on`.
    pub depends_on: Vec<Address>,
    /// The systems that it names with `runs_on`.
    pub runs_on: Vec<Address>,
    /// Who owns it.
    pub owners: Vec<Address>,
    /// Its recovery targets.
    pub recovery_targets: Vec<Target>,
    /// The backup with the latest passed check.
    pub last_good_backup: Option<Backup>,
    /// The runbooks that name it or that its last drill followed.
    pub runbooks: Vec<Runbook>,
    /// The latest drill.
    pub last_drill: Option<Drill>,
    /// What is missing or cannot be trusted about this system.
    pub gaps: Vec<Gap>,
}

/// A recovery target.
#[derive(Debug, Clone, Serialize)]
pub struct Target {
    /// Its address.
    pub record: Address,
    /// Longest time the system may be down.
    pub max_downtime_minutes: Option<u64>,
    /// Most data it may lose.
    pub max_data_loss_minutes: Option<u64>,
    /// Days between drills.
    pub test_interval_days: Option<u64>,
    /// Who set it.
    pub set_by: Vec<Address>,
}

/// A backup whose last check passed.
#[derive(Debug, Clone, Serialize)]
pub struct Backup {
    /// Its address.
    pub record: Address,
    /// The date of the passed check.
    pub checked_on: String,
    /// Where it is kept.
    pub location: Option<String>,
    /// The key that it needs.
    pub key: Option<String>,
    /// Where that key is held.
    pub key_held_at: Option<String>,
}

/// A runbook of a system.
#[derive(Debug, Clone, Serialize)]
pub struct Runbook {
    /// Its address.
    pub record: Address,
    /// Its title.
    pub title: Option<String>,
    /// Its file below the member root.
    pub file: String,
    /// `restore_order`, `last_drill` or both.
    pub via: Vec<&'static str>,
}

/// A recovery drill.
#[derive(Debug, Clone, Serialize)]
pub struct Drill {
    /// Its address.
    pub record: Address,
    /// `exercise` or `imported`.
    pub record_source: Option<String>,
    /// Where it ran.
    pub environment: Option<String>,
    /// Start, as written.
    pub started: Option<String>,
    /// End, as written.
    pub ended: String,
    /// `passed` or `failed`.
    pub result: Option<String>,
    /// Measured time down.
    pub measured_downtime_minutes: Option<u64>,
    /// Measured data lost.
    pub measured_data_loss_minutes: Option<u64>,
    /// The date the next test is due.
    pub valid_until: Option<String>,
    /// Whether it passed, holds for the day of the question and has no gap.
    pub in_effect: bool,
}
