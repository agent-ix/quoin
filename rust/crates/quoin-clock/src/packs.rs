// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Loader for clause-keyed reporting pack data.

use std::path::{Path, PathBuf};

use serde::Deserialize;

use super::Regime;

const REPORTING_PACKS: &str = include_str!("../packs/reporting-rules-v1.json");

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ReportingPacks {
    schema: String,
    records: Vec<PackRecord>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PackRecord {
    pub regime: Regime,
    pub pack_ref: String,
    pub stage: String,
    pub clause: String,
    pub clause_id: Option<String>,
    pub recipient: String,
    pub contents: Vec<String>,
    pub deadline: Deadline,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Deadline {
    ClauseTitle,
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

/// Parse the embedded per-regime data records, failing closed on a schema drift.
pub(super) fn records() -> Result<Vec<PackRecord>, String> {
    let pack: ReportingPacks =
        serde_json::from_str(REPORTING_PACKS).map_err(|error| error.to_string())?;
    if pack.schema != "quoin.reporting-packs/v1" {
        return Err(format!(
            "unsupported reporting pack schema `{}`",
            pack.schema
        ));
    }
    Ok(pack.records)
}

/// Read a reporting deadline from the exact installed CRA clause-set title.
pub(super) fn cra_deadline(clause: &str, modules_root: Option<&Path>) -> Result<Deadline, String> {
    let discovered_root = std::env::var_os("IX_FILAMENT_MODULES_PATH")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let home_dir = std::env::var_os("HOME").map(PathBuf::from);
            let ix_home = quoin_modules::IxHome::resolve(
                std::env::var("IX_HOME").ok().as_deref(),
                home_dir.as_deref().map(PathBuf::as_path),
            );
            ix_home.modules_dir()
        });
    let path = modules_root
        .unwrap_or(&discovered_root)
        .join("spec-objects-security")
        .join("clauses/eu-cra-2024-2847.json");
    let metadata =
        std::fs::metadata(&path).map_err(|error| format!("{}: {error}", path.display()))?;
    if metadata.len() > 1 << 20 {
        return Err(format!("{}: clause set is over 1 MiB", path.display()));
    }
    let bytes = std::fs::read(&path).map_err(|error| format!("{}: {error}", path.display()))?;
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
    if title.contains("within 24 hours") {
        Ok(Deadline::AwareHours { hours: 24 })
    } else if title.contains("within 72 hours") {
        Ok(Deadline::AwareHours { hours: 72 })
    } else if title.contains("14 days from available fix or mitigation") {
        Ok(Deadline::FixDays { days: 14 })
    } else if title.contains("within a month of notification") {
        Ok(Deadline::AfterNotificationMonth)
    } else if clause == "Art14(8)" && title.contains("impacted users") {
        Ok(Deadline::OnRequest)
    } else {
        Err(format!(
            "CRA clause `{clause}` has unsupported reporting title `{title}`"
        ))
    }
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
