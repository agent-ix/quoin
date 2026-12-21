// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! FR-270 account eligibility from dated directory observations.

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;
use quoin_quire::paths::{Address, Coverage};
use serde::Serialize;

use crate::effective_access::{AccessReport, Decision};

use super::{AccessKey, AccountStatus, SourceEvidence, SourceKind};

/// Directory qualification of a principal's configured allowances.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AccountRestriction {
    /// Fresh complete directory evidence agrees that the principal is disabled.
    Disabled,
    /// Directory evidence of disablement is incomplete or disputed.
    Uncertain,
}

#[implements("FR-270-AC-4", "FR-270-AC-5")]
pub(super) fn restrictions(
    evidence: &[SourceEvidence<'_>],
) -> BTreeMap<Address, AccountRestriction> {
    let mut complete = true;
    let mut disabled = BTreeSet::new();
    let mut non_disabled = BTreeSet::new();
    for source in evidence
        .iter()
        .filter(|source| source.source.source_kind == SourceKind::Directory)
    {
        complete &= source.coverage == Coverage::Complete;
        if !matches!(source.coverage, Coverage::Complete | Coverage::Partial) {
            continue;
        }
        if let Some(snapshot) = source.snapshot {
            for account in &snapshot.accounts {
                match account.status {
                    AccountStatus::Disabled => disabled.insert(&account.principal),
                    AccountStatus::Active | AccountStatus::Orphaned => {
                        non_disabled.insert(&account.principal)
                    }
                };
            }
        }
    }
    disabled
        .into_iter()
        .map(|principal| {
            let restriction = if complete && !non_disabled.contains(principal) {
                AccountRestriction::Disabled
            } else {
                AccountRestriction::Uncertain
            };
            (principal.clone(), restriction)
        })
        .collect()
}

#[implements("FR-270-AC-4", "FR-270-AC-5")]
pub(super) fn apply(
    report: &mut AccessReport,
    restrictions: &BTreeMap<Address, AccountRestriction>,
) -> BTreeSet<AccessKey> {
    let mut adjusted = BTreeSet::new();
    for decision in &mut report.decisions {
        if decision.decision == Decision::Allow
            && let Some(restriction) = restrictions.get(&decision.principal)
            && let Some(access) = AccessKey::operational(decision)
        {
            decision.decision = match restriction {
                AccountRestriction::Disabled => Decision::Deny,
                AccountRestriction::Uncertain => Decision::Unknown,
            };
            adjusted.insert(access);
        }
    }
    adjusted
}
