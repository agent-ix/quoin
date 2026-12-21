// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Loader for clause-keyed reporting pack data.

use std::path::{Path, PathBuf};

use serde::Deserialize;

const MAX_PACK_BYTES: u64 = 1024 * 1024;
const MAX_DEADLINE_HOURS: i64 = 87_600;
const MAX_DEADLINE_DAYS: i64 = 3_650;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ReportingPacks {
    schema: String,
    records: Vec<PackRecord>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PackRecord {
    pub regime: String,
    pub pack_ref: String,
    pub stage: String,
    pub clause: String,
    pub clause_id: Option<String>,
    pub recipient: String,
    pub contents: Vec<String>,
    pub deadline: Deadline,
    #[serde(default)]
    pub note: Option<String>,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Deadline {
    NoDeadline,
    AwareHours {
        hours: i64,
    },
    FixDays {
        days: i64,
    },
    AfterNotificationMonth,
    TrustAwareHours {
        ordinary_hours: i64,
        trust_hours: i64,
    },
    OnRequest,
    HandledMonth,
    CipAttemptNextDay,
    InformationDays {
        days: i64,
    },
}

/// Parse externally supplied per-regime data records, failing closed on drift.
pub(super) fn records(path: &Path) -> Result<Vec<PackRecord>, String> {
    let bytes = quoin_store::read_regular_file_bounded(path, MAX_PACK_BYTES)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    let pack: ReportingPacks = serde_json::from_slice(&bytes).map_err(|error| error.to_string())?;
    if pack.schema != "quoin.reporting-packs/v1" {
        return Err(format!(
            "unsupported reporting pack schema `{}`",
            pack.schema
        ));
    }
    for record in &pack.records {
        if record.stage.trim().is_empty()
            || record.pack_ref.trim().is_empty()
            || record.clause.trim().is_empty()
            || record.recipient.trim().is_empty()
            || record.contents.is_empty()
            || record
                .contents
                .iter()
                .any(|content| content.trim().is_empty())
        {
            return Err(format!(
                "{}: incomplete reporting rule record",
                path.display()
            ));
        }
        let valid = match record.deadline {
            Deadline::AwareHours { hours } => (1..=MAX_DEADLINE_HOURS).contains(&hours),
            Deadline::FixDays { days } | Deadline::InformationDays { days } => {
                (1..=MAX_DEADLINE_DAYS).contains(&days)
            }
            Deadline::TrustAwareHours {
                ordinary_hours,
                trust_hours,
            } => {
                (1..=MAX_DEADLINE_HOURS).contains(&ordinary_hours)
                    && (1..=MAX_DEADLINE_HOURS).contains(&trust_hours)
            }
            Deadline::NoDeadline
            | Deadline::AfterNotificationMonth
            | Deadline::OnRequest
            | Deadline::HandledMonth
            | Deadline::CipAttemptNextDay => true,
        };
        if !valid {
            return Err(format!(
                "{}: invalid deadline amount for {}",
                path.display(),
                record.clause
            ));
        }
    }
    Ok(pack.records)
}

/// Confirm a clause key exists in the exact installed CRA clause set.
pub(super) fn validate_cra_clause(clause: &str, modules_root: Option<&Path>) -> Result<(), String> {
    let discovered_root = std::env::var_os("IX_FILAMENT_MODULES_PATH")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let home_dir = std::env::var_os("HOME").map(PathBuf::from);
            let ix_home = quoin_modules::IxHome::resolve(
                std::env::var("IX_HOME").ok().as_deref(),
                home_dir.as_ref().map(|home| home.as_path()),
            );
            ix_home.modules_dir()
        });
    let path = modules_root
        .unwrap_or(&discovered_root)
        .join("spec-objects-security")
        .join("clauses/eu-cra-2024-2847.json");
    let bytes = quoin_store::read_regular_file_bounded(&path, MAX_PACK_BYTES)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    let set: ClauseSet = serde_json::from_slice(&bytes).map_err(|error| error.to_string())?;
    if set.schema_version != "clause-set-v1"
        || set.authority != "eu"
        || set.id != "cra-2024-2847"
        || set.version != "2024-11-20"
    {
        return Err(
            "installed CRA clause set identity/version did not match eu/cra-2024-2847@2024-11-20"
                .to_owned(),
        );
    }
    let title = set
        .clauses
        .iter()
        .find(|item| item.id == clause)
        .map(|item| item.title.as_str())
        .ok_or_else(|| format!("CRA clause set has no `{clause}` clause"))?;
    if title.is_empty() {
        return Err(format!("CRA clause `{clause}` has an empty source title"));
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClauseSet {
    schema_version: String,
    authority: String,
    id: String,
    version: String,
    clauses: Vec<Clause>,
}

#[derive(Deserialize)]
struct Clause {
    id: String,
    title: String,
}
