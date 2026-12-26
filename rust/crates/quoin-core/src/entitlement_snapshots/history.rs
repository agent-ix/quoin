// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! FR-270 validation and bitemporal selection from an immutable export history.

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;
use quoin_quire::paths::{Coverage, UtcTime};
use serde::Serialize;

use super::{
    Finding, LeftOut, SnapshotError,
    wire::{Completeness, Snapshot, Source, SourceKind},
};

type Observation = (UtcTime, UtcTime);

#[derive(Default)]
struct SourceHistory {
    observations: BTreeMap<Observation, Snapshot>,
    exports: BTreeMap<String, Observation>,
}

/// A validated, reusable set of dated customer exports.
#[derive(Default)]
pub struct History {
    tenants: BTreeMap<String, BTreeMap<Source, SourceHistory>>,
}

/// Outcome of ingesting an export.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ingestion {
    /// Added one observation.
    Added,
    /// This exact observation was already present.
    Repeated,
}

/// The export selected for an expected source at a requested point.
#[derive(Debug, Serialize)]
pub struct SourceEvidence<'history> {
    /// Expected source within the requested tenant.
    pub source: Source,
    /// Coverage after applying capture eligibility and freshness.
    pub coverage: Coverage,
    /// Exact selected export, including inactive records.
    pub snapshot: Option<&'history Snapshot>,
}

impl History {
    /// Refuse an export that an evaluation of this tenant and these sources
    /// would leave out at every point.
    ///
    /// # Errors
    /// Names the first export of another tenant or of a source not expected.
    #[implements("FR-270-AC-5", "FR-270-AC-7", "FR-270-AC-8", "FR-279-AC-11")]
    pub(crate) fn require_used(
        &self,
        tenant: &str,
        expected: &[Source],
    ) -> Result<(), SnapshotError> {
        for (owner, sources) in &self.tenants {
            for (origin, history) in sources {
                if owner == tenant && expected.contains(origin) {
                    continue;
                }
                let Some(export_id) = history.exports.keys().next().cloned() else {
                    continue;
                };
                let origin = origin.clone();
                return Err(if owner != tenant {
                    SnapshotError::ForeignTenant {
                        export_id,
                        origin,
                        tenant: owner.clone(),
                    }
                } else if origin.source_kind == SourceKind::Directory {
                    SnapshotError::OmittedDirectory { export_id, origin }
                } else {
                    SnapshotError::UnlistedSource { export_id, origin }
                });
            }
        }
        Ok(())
    }

    /// Name each export of this tenant that the times of a point leave out.
    #[implements("FR-270-AC-11")]
    pub(super) fn left_out(
        &self,
        tenant: &str,
        as_of: &UtcTime,
        known_at: &UtcTime,
    ) -> Vec<Finding> {
        let sources = self.tenants.get(tenant).into_iter().flatten();
        sources
            .flat_map(|(source, history)| {
                history.observations.values().filter_map(move |export| {
                    let reason = if &export.effective_at > as_of {
                        LeftOut::EffectiveAfterAsOf
                    } else if &export.captured_at > known_at {
                        LeftOut::CapturedAfterKnownAt
                    } else {
                        return None;
                    };
                    Some(Finding::ExportNotUsed {
                        source: source.clone(),
                        export_id: export.export_id.clone(),
                        reason,
                    })
                })
            })
            .collect()
    }

    /// Validate and add one export, or recognize an exact repeat.
    ///
    /// # Errors
    /// Rejects invalid exports and conflicting export IDs or observation times.
    #[implements("FR-270-AC-1", "FR-270-AC-2")]
    pub fn ingest(&mut self, mut snapshot: Snapshot) -> Result<Ingestion, SnapshotError> {
        validate(&snapshot)?;
        snapshot
            .accounts
            .sort_by(|a, b| a.principal.cmp(&b.principal));
        snapshot.memberships.sort_by(|a, b| a.id.cmp(&b.id));
        snapshot.grants.sort_by(|a, b| a.id.cmp(&b.id));
        let source = snapshot.source();
        let at = (snapshot.effective_at.clone(), snapshot.captured_at.clone());
        let history = self
            .tenants
            .entry(snapshot.tenant.clone())
            .or_default()
            .entry(source)
            .or_default();
        if let Some(existing) = history.exports.get(&snapshot.export_id) {
            if history.observations.get(existing) == Some(&snapshot) {
                return Ok(Ingestion::Repeated);
            }
            return Err(SnapshotError::ConflictingExport(snapshot.export_id));
        }
        if history.observations.contains_key(&at) {
            return Err(SnapshotError::ConflictingObservation(snapshot.export_id));
        }
        history
            .exports
            .insert(snapshot.export_id.clone(), at.clone());
        history.observations.insert(at, snapshot);
        Ok(Ingestion::Added)
    }

    /// Select the newest observation per expected source that was available at
    /// the cutoff, preserving the source's effective evidence coverage.
    ///
    /// # Errors
    /// Rejects invalid tenant or source identities, duplicate or empty source
    /// selections, and a knowledge cutoff earlier than the effective instant.
    #[implements("FR-270-AC-2", "FR-270-AC-5")]
    pub fn select(
        &self,
        tenant: &str,
        sources: &[Source],
        as_of: &UtcTime,
        known_at: &UtcTime,
    ) -> Result<Vec<SourceEvidence<'_>>, SnapshotError> {
        let expected: BTreeSet<_> = sources.iter().collect();
        if !token(tenant)
            || expected.len() != sources.len()
            || expected.is_empty()
            || expected
                .iter()
                .any(|source| !token(&source.source_authority))
            || known_at < as_of
        {
            return Err(SnapshotError::InvalidQuery(
                "tenant, sources or knowledge cutoff",
            ));
        }
        let histories = self.tenants.get(tenant);
        Ok(expected
            .into_iter()
            .map(|source| {
                let snapshot =
                    histories
                        .and_then(|sources| sources.get(source))
                        .and_then(|history| {
                            let bound = (as_of.clone(), known_at.clone());
                            history
                                .observations
                                .range(..=bound)
                                .rev()
                                .find(|((_, captured), _)| captured <= known_at)
                                .map(|(_, snapshot)| snapshot)
                        });
                let coverage = match snapshot {
                    None => Coverage::Unavailable,
                    Some(snapshot) if as_of >= &snapshot.fresh_until => Coverage::Stale,
                    Some(snapshot) => match snapshot.completeness {
                        Completeness::Complete => Coverage::Complete,
                        Completeness::Partial => Coverage::Partial,
                    },
                };
                SourceEvidence {
                    source: source.clone(),
                    coverage,
                    snapshot,
                }
            })
            .collect())
    }
}

fn validate(snapshot: &Snapshot) -> Result<(), SnapshotError> {
    let wrong_rows = if snapshot.source_kind == SourceKind::Directory {
        !snapshot.grants.is_empty()
    } else {
        !snapshot.accounts.is_empty() || !snapshot.memberships.is_empty()
    };
    if !token(&snapshot.export_id)
        || !token(&snapshot.tenant)
        || !token(&snapshot.source_authority)
        || snapshot.effective_at > snapshot.captured_at
        || snapshot.captured_at >= snapshot.fresh_until
        || wrong_rows
    {
        return Err(SnapshotError::InvalidExport(snapshot.export_id.clone()));
    }
    let accounts: BTreeSet<_> = snapshot.accounts.iter().map(|row| &row.principal).collect();
    let mut ids = BTreeSet::new();
    if accounts.len() != snapshot.accounts.len()
        || snapshot.memberships.iter().any(|row| {
            !token(&row.id)
                || !ids.insert(&row.id)
                || row.member == row.group
                || invalid_revocation(
                    &row.effective_at,
                    &snapshot.captured_at,
                    row.revoked_at.as_ref(),
                )
                || invalid_end(&row.effective_at, row.expected_until.as_ref())
        })
        || snapshot.grants.iter().any(|row| {
            !token(&row.id)
                || !token(&row.action)
                || !ids.insert(&row.id)
                || invalid_revocation(
                    &row.effective_at,
                    &snapshot.captured_at,
                    row.revoked_at.as_ref(),
                )
                || invalid_end(&row.effective_at, row.expires_at.as_ref())
        })
    {
        return Err(SnapshotError::InvalidRows(snapshot.export_id.clone()));
    }
    Ok(())
}

fn token(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 256
        && value.trim() == value
        && !value.chars().any(char::is_control)
}

fn invalid_end(start: &UtcTime, end: Option<&UtcTime>) -> bool {
    end.is_some_and(|end| end <= start)
}

fn invalid_revocation(start: &UtcTime, captured: &UtcTime, revoked: Option<&UtcTime>) -> bool {
    revoked.is_some_and(|end| end < start || end > captured)
}
