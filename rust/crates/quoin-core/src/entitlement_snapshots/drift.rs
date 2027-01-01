// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! FR-270 evidence comparison for entity records and scoped access decisions.

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;
use quoin_quire::paths::{
    Address, Corpus, Coverage, PathWitness, ReportStatus, Truncation, UtcTime,
};
use serde::Serialize;

use crate::effective_access::{
    AccessDecision, AccessReport, Action, Candidate, CandidateOutcome, Decision, Reason,
    group_in_tenant,
};

use super::{
    Account, AccountRestriction, AccountStatus, AssetBinding, Grant, Membership, PointReport,
    RowOrigin, Source, SourceEvidence, SourceKind, wire::Snapshot,
};

/// Scoped operational access identity.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct AccessKey {
    /// Qualified subject.
    pub principal: Address,
    /// Qualified Security resource.
    pub security_asset: Address,
    /// Exact permission verb.
    pub action: String,
}

impl AccessKey {
    pub(super) fn operational(decision: &AccessDecision) -> Option<Self> {
        let Action::Operational(action) = &decision.action else {
            return None;
        };
        Some(Self {
            principal: decision.principal.clone(),
            security_asset: decision.target.clone(),
            action: action.clone(),
        })
    }
}

/// Why the request's approved declarations leave one access unjudged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UnjudgedReason {
    /// Its loss stays unproven only because nothing shows the earlier tenant of a group.
    LossUnproven,
    /// The previous point may have allowed it.
    PreviousAccessUnjudged,
    /// Whether its approved grant was withdrawn: the current approved declarations do not
    /// cover the previous point.
    WithdrawalUnjudged,
}

/// An access that only the approved declarations of the previous point can judge.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct UnjudgedAccess {
    /// Affected access identity.
    pub access: AccessKey,
    /// What stays undecided.
    pub reason: UnjudgedReason,
}

/// Every access that the request cannot judge without earlier approved declarations.
#[implements("FR-270-AC-16")]
pub(super) fn unjudged(
    previous: &PointReport<'_>,
    current: &PointReport<'_>,
    approved: &Corpus,
    previous_as_of: &UtcTime,
    changes: &[AccessDelta],
    open: &BTreeSet<AccessKey>,
) -> Vec<UnjudgedAccess> {
    let losses = without_earlier_approval(current, approved, changes, open);
    let mut earlier = earlier_unjudged(previous, approved);
    earlier.retain(|access| !losses.contains(access));
    let mut withdrawals = if approved.covers(previous_as_of) {
        BTreeSet::new()
    } else {
        withdrawal_unjudged(previous, current)
    };
    withdrawals.retain(|access| !losses.contains(access) && !earlier.contains(access));
    let entry = |reason| move |access| UnjudgedAccess { access, reason };
    let losses = losses.into_iter().map(entry(UnjudgedReason::LossUnproven));
    let earlier = earlier
        .into_iter()
        .map(entry(UnjudgedReason::PreviousAccessUnjudged));
    let withdrawals = withdrawals
        .into_iter()
        .map(entry(UnjudgedReason::WithdrawalUnjudged));
    losses.chain(earlier).chain(withdrawals).collect()
}

/// Whether a left out export is one that became available after the knowledge cutoff.
#[implements("FR-270-AC-17")]
pub(super) fn captured_late(finding: &Finding) -> bool {
    matches!(
        finding,
        Finding::ExportNotUsed {
            reason: LeftOut::CapturedAfterKnownAt,
            ..
        }
    )
}

/// One comparison finding visible to an access reviewer.
#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Finding {
    /// A configured membership remained present beyond its expected end.
    OverdueMembership {
        /// Exact evidence supporting the configured edge.
        edge: super::MembershipOrigin,
    },
    /// A directory explicitly marked an account as orphaned.
    OrphanedAccount {
        /// Qualified account.
        principal: Address,
        /// Directory that supplied the state.
        source: Source,
        /// Export that supplied the state.
        export_id: String,
    },
    /// An actively referenced principal is absent from the complete directory set.
    PrincipalMissingFromDirectory {
        /// Qualified principal.
        principal: Address,
        /// Source and active membership or grant that refers to the principal.
        origin: RowOrigin,
    },
    /// Observed configuration allows a permission beyond approval.
    WidenedPermission {
        /// Affected access identity.
        access: AccessKey,
    },
    /// Observed configuration has a path to a permission beyond approval, and the
    /// evidence leaves open whether something else denies it.
    WideningUnproven {
        /// Affected access identity.
        access: AccessKey,
    },
    /// Approval allows access absent from the covered configuration.
    MissingConfiguredPermission {
        /// Affected access identity.
        access: AccessKey,
    },
    /// A compared approval withdrawal leaves an effective configured allowance.
    MissingRemoval {
        /// Affected access identity.
        access: AccessKey,
    },
    /// Available configuration evidence cannot prove an approved withdrawal.
    WithdrawalUnproven {
        /// Affected access identity.
        access: AccessKey,
    },
    /// The times of the current point leave a supplied export out.
    ExportNotUsed {
        /// Source of the export.
        source: Source,
        /// Producer's export ID.
        export_id: String,
        /// The time that leaves it out.
        reason: LeftOut,
    },
    /// The evaluation reached a limit, so the findings do not cover every access.
    EvaluationStopped {
        /// The answer that is cut short.
        evaluation: Evaluated,
        /// Each limit that it reached.
        limits: Vec<Truncation>,
    },
    /// A source has no fresh and complete export, so the findings say nothing about
    /// what it leaves out.
    SourceNotCovered {
        /// The expected source.
        source: Source,
        /// The export that was used.
        #[serde(skip_serializing_if = "Option::is_none")]
        export_id: Option<String>,
        /// What it covers.
        coverage: Coverage,
    },
}

/// One of the two answers that a point compares.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Evaluated {
    /// Access by the approved declarations.
    Approved,
    /// Access by the observed configuration.
    Configured,
}

/// Why a point does not use a supplied export.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LeftOut {
    /// It is an observation after the evaluation instant.
    EffectiveAfterAsOf,
    /// It became available after the knowledge cutoff.
    CapturedAfterKnownAt,
}

/// A changed pairing between an inventory item and a Security resource.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct BindingChange {
    /// Binding at the earlier point.
    pub before: AssetBinding,
    /// Binding at the current point.
    pub after: AssetBinding,
}

/// Classification of a configured access transition.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AccessChange {
    /// Effective access appeared.
    Added,
    /// A previously configured allowance ceased under complete evidence.
    Removed,
    /// Available evidence cannot establish that a previous allowance ceased.
    RemovalUnproven,
    /// The available decision changed.
    DecisionChanged,
}

/// One configured access transition within the same query.
#[derive(Debug, Serialize)]
pub struct AccessDelta {
    /// Exact principal, Security resource and action.
    pub access: AccessKey,
    /// Inventory identity joined to the access resource when established.
    pub governed_asset: Option<Address>,
    /// Earlier evaluated decision.
    pub before: Decision,
    /// Current evaluated decision.
    pub after: Decision,
    /// Interpretation of the transition under the source coverage.
    pub change: AccessChange,
}

/// Typed source row preserved in a comparison.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", content = "row", rename_all = "snake_case")]
pub enum RowValue<'history> {
    /// Directory account.
    Account(&'history Account),
    /// Directory membership.
    Membership(&'history Membership),
    /// Application grant.
    Grant(&'history Grant),
}

/// Classification of a source-record change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RowChange {
    /// The later export includes a row absent from the earlier export.
    Added,
    /// Both exports include the row with different values.
    Changed,
    /// A fresh complete later export omits a previously observed row.
    Removed,
    /// Later evidence cannot prove absence of the earlier row.
    RemovalUnproven,
}

/// One difference between source records at two selected points.
#[derive(Debug, Serialize)]
pub struct RowDelta<'history> {
    /// Authority for this row.
    pub source: Source,
    /// Source record key, or qualified principal for an account row.
    pub id: String,
    /// Earlier selected version.
    pub before: Option<RowValue<'history>>,
    /// Later selected version.
    pub after: Option<RowValue<'history>>,
    /// Change under the selected source's coverage.
    pub change: RowChange,
}

fn access_map(report: &AccessReport) -> BTreeMap<AccessKey, Decision> {
    report
        .decisions
        .iter()
        .filter_map(|decision| AccessKey::operational(decision).map(|key| (key, decision.decision)))
        .collect()
}

fn complete(point: &PointReport<'_>) -> bool {
    point.configured.status == ReportStatus::Complete
        && point
            .sources
            .iter()
            .all(|source| source.coverage == Coverage::Complete)
}

/// Whether the current point selected an older export than the previous one,
/// because its knowledge cutoff leaves out the later export.
fn older(before: &SourceEvidence<'_>, after: &SourceEvidence<'_>) -> bool {
    let observed = |evidence: &SourceEvidence<'_>| {
        let export = evidence.snapshot?;
        Some((export.effective_at.clone(), export.captured_at.clone()))
    };
    observed(after) < observed(before)
}

/// Whether the current point has the evidence to prove that an earlier
/// allowance ended.
#[implements("FR-270-AC-5", "FR-270-AC-9")]
fn covers_removal(previous: &PointReport<'_>, current: &PointReport<'_>) -> bool {
    let mut sources = previous.sources.iter().zip(&current.sources);
    complete(current) && !sources.any(|(before, after)| older(before, after))
}

fn nodes(path: &PathWitness) -> impl Iterator<Item = &Address> {
    std::iter::once(&path.root).chain(path.hops.iter().map(|hop| &hop.reached))
}

/// Whether the `approved` declarations say that this is a group of another tenant.
fn foreign_group(approved: &Corpus, scope: &str, node: &Address) -> bool {
    approved.record(node).is_some_and(|record| {
        record.kind() == Some("access_group")
            && group_in_tenant(record, scope) == CandidateOutcome::Inapplicable
    })
}

/// The groups on the path that are of another tenant in the `approved` declarations.
fn foreign_groups<'path>(
    approved: &Corpus,
    scope: &str,
    path: &'path PathWitness,
) -> Vec<&'path Address> {
    nodes(path)
        .filter(|node| foreign_group(approved, scope, node))
        .collect()
}

fn denied(candidate: &Candidate) -> bool {
    candidate.outcome == CandidateOutcome::Deny
}

/// The accesses that a path of the current point may still give, so that no
/// evidence proves their loss. A path is closed only if the exports end it, or
/// if a group on it is of another tenant at both points. Without the `earlier`
/// declarations, nothing shows the earlier tenant of a group. An applicable denial
/// closes every path. An approved record that changed closes none.
#[implements("FR-270-AC-5", "FR-270-AC-10", "FR-270-AC-12", "FR-270-AC-13")]
pub(super) fn open_accesses(
    current: &PointReport<'_>,
    earlier: Option<&Corpus>,
    approved: &Corpus,
) -> BTreeSet<AccessKey> {
    let scope = current.configured.request.scope.as_str();
    let foreign = |group: &Address| {
        foreign_group(approved, scope, group)
            && earlier.is_some_and(|earlier| foreign_group(earlier, scope, group))
    };
    let closed = |candidate: &Candidate| {
        let mut reasons = candidate.reasons.iter();
        reasons.any(|reason| {
            matches!(
                reason,
                Reason::NotYetActive | Reason::Expired | Reason::Revoked
            )
        }) || nodes(&candidate.path).any(foreign)
    };
    let decisions = current.configured.decisions.iter();
    decisions
        .filter(|decision| {
            !decision.candidates.iter().any(denied) && !decision.candidates.iter().all(closed)
        })
        .filter_map(AccessKey::operational)
        .collect()
}

/// The unproven losses among the `open` accesses that earlier declarations equal to the
/// current ones would prove: those that rest on where a group was.
#[implements("FR-270-AC-13")]
fn without_earlier_approval(
    current: &PointReport<'_>,
    approved: &Corpus,
    changes: &[AccessDelta],
    open: &BTreeSet<AccessKey>,
) -> BTreeSet<AccessKey> {
    let open_anyway = open_accesses(current, Some(approved), approved);
    let losses = changes
        .iter()
        .filter(|delta| delta.change == AccessChange::RemovalUnproven)
        .map(|delta| &delta.access);
    let withdrawals = current.findings.iter().filter_map(|finding| match finding {
        Finding::WithdrawalUnproven { access } => Some(access),
        _ => None,
    });
    losses
        .chain(withdrawals)
        .filter(|access| open.contains(*access) && !open_anyway.contains(*access))
        .cloned()
        .collect()
}

/// The accesses whose withdrawal cannot be judged because the current approved
/// declarations, which serve the earlier point too, do not cover it: an approved path
/// allows them there, and the current approval denies them.
#[implements("FR-270-AC-15")]
fn withdrawal_unjudged(
    previous: &PointReport<'_>,
    current: &PointReport<'_>,
) -> BTreeSet<AccessKey> {
    let approved = access_map(&current.approved);
    let has = |decision: &AccessDecision, outcome| {
        decision
            .candidates
            .iter()
            .any(|candidate| candidate.outcome == outcome)
    };
    let decisions = previous.approved.decisions.iter();
    decisions
        .filter(|decision| {
            has(decision, CandidateOutcome::Allow) && !has(decision, CandidateOutcome::Deny)
        })
        .filter_map(AccessKey::operational)
        .filter(|access| {
            let now = approved.get(access).copied();
            now.unwrap_or(current.approved.absence) == Decision::Deny
        })
        .collect()
}

/// The accesses that the earlier point denies only because a group on a path is of
/// another tenant in the `approved` declarations, which are the current ones. A path does
/// not count if a denial applied whenever these groups were of the evaluated tenant.
#[implements("FR-270-AC-14")]
fn earlier_unjudged(previous: &PointReport<'_>, approved: &Corpus) -> BTreeSet<AccessKey> {
    let report = &previous.configured;
    let scope = report.request.scope.as_str();
    let is_denial = |node: &Address| {
        let input = report.inputs.get(node);
        input.is_some_and(|input| input.fields.get("decision").is_some_and(|it| it == "deny"))
    };
    let closed_by_groups = |candidate: &Candidate| {
        let path = &candidate.path;
        let groups = foreign_groups(approved, scope, path).len();
        // Each foreign record on the path gives one `TenantMismatch`, so more closing
        // reasons than foreign groups means that something else closes it too.
        let closing = candidate.reasons.iter().filter(|reason| {
            matches!(
                reason,
                Reason::TenantMismatch
                    | Reason::NotYetActive
                    | Reason::Expired
                    | Reason::Revoked
                    | Reason::ScopeMismatch
                    | Reason::ConditionFalse
            )
        });
        groups > 0 && closing.count() == groups && !nodes(path).any(is_denial)
    };
    // Whether a denial applies if every foreign group on the path of `allowance` is of
    // the evaluated tenant: these groups are all that keeps the denial from applying.
    let denied_with = |allowance: &Candidate, candidates: &[Candidate]| {
        let assumed = foreign_groups(approved, scope, &allowance.path);
        candidates.iter().any(|candidate| {
            let groups = foreign_groups(approved, scope, &candidate.path);
            nodes(&candidate.path).any(is_denial)
                && candidate.reasons.len() == groups.len()
                && groups.iter().all(|group| assumed.contains(group))
        })
    };
    let disabled = |principal: &Address| {
        previous.account_restrictions.get(principal) == Some(&AccountRestriction::Disabled)
    };
    let decisions = report.decisions.iter();
    decisions
        .filter(|decision| {
            decision.decision == Decision::Deny
                && !decision.candidates.iter().any(denied)
                && decision.candidates.iter().any(|candidate| {
                    closed_by_groups(candidate) && !denied_with(candidate, &decision.candidates)
                })
                && !disabled(&decision.principal)
        })
        .filter_map(AccessKey::operational)
        .collect()
}

#[implements("FR-270-AC-4", "FR-270-AC-5")]
pub(super) fn findings(point: &PointReport<'_>, configured: &Corpus) -> Vec<Finding> {
    let approved = access_map(&point.approved);
    let access = access_map(&point.configured);
    let mut findings = stopped(point);
    findings.extend(uncovered(point));
    findings.extend(population_findings(point, configured));
    let has_path = with_path(&point.configured);
    let keys: BTreeSet<_> = approved.keys().chain(access.keys()).collect();
    for key in keys {
        let approval = approved.get(key).copied().unwrap_or(point.approved.absence);
        let configured = access.get(key).copied().unwrap_or(point.configured.absence);
        match (approval, configured) {
            (Decision::Deny, Decision::Allow) => findings.push(Finding::WidenedPermission {
                access: key.clone(),
            }),
            (Decision::Deny, Decision::Unknown) if has_path.contains(key) => {
                findings.push(Finding::WideningUnproven {
                    access: key.clone(),
                });
            }
            (Decision::Allow, Decision::Deny)
                if complete(point) && !point.adjusted_allowances.contains(key) =>
            {
                findings.push(Finding::MissingConfiguredPermission {
                    access: key.clone(),
                });
            }
            _ => (),
        }
    }
    findings
}

/// The accesses that some path gives or may give. An export that is partial or too
/// old leaves the decision open, and the path stands in it all the same.
#[implements("FR-270-AC-20")]
fn with_path(report: &AccessReport) -> BTreeSet<AccessKey> {
    let can_give = |candidate: &Candidate| {
        matches!(
            candidate.outcome,
            CandidateOutcome::Allow | CandidateOutcome::Unknown
        )
    };
    let decisions = report.decisions.iter();
    decisions
        .filter(|decision| decision.candidates.iter().any(can_give))
        .filter_map(AccessKey::operational)
        .collect()
}

/// An answer that a limit cut short leaves accesses without a verdict.
#[implements("FR-270-AC-18")]
fn stopped(point: &PointReport<'_>) -> Vec<Finding> {
    [
        (Evaluated::Approved, &point.approved),
        (Evaluated::Configured, &point.configured),
    ]
    .into_iter()
    .filter(|(_, report)| !report.truncation.is_empty())
    .map(|(evaluation, report)| Finding::EvaluationStopped {
        evaluation,
        limits: report.truncation.clone(),
    })
    .collect()
}

/// The sources whose evidence is partial, too old or not there.
#[implements("FR-270-AC-19")]
fn uncovered<'point>(point: &'point PointReport<'_>) -> impl Iterator<Item = Finding> + 'point {
    (point.sources.iter())
        .filter(|evidence| evidence.coverage != Coverage::Complete)
        .map(|evidence| Finding::SourceNotCovered {
            source: evidence.source.clone(),
            export_id: evidence.snapshot.map(|used| used.export_id.clone()),
            coverage: evidence.coverage,
        })
}

fn population_findings(point: &PointReport<'_>, configured: &Corpus) -> Vec<Finding> {
    let mut findings = Vec::new();
    let time = &point.configured.request.as_of;
    let directories: Vec<_> = point
        .sources
        .iter()
        .filter(|source| source.source.source_kind == SourceKind::Directory)
        .collect();
    let covered = !directories.is_empty()
        && directories
            .iter()
            .all(|source| source.coverage == Coverage::Complete);
    let accounts: BTreeSet<_> = directories
        .iter()
        .filter_map(|source| source.snapshot)
        .flat_map(|snapshot| snapshot.accounts.iter().map(|account| &account.principal))
        .collect();
    for evidence in &point.sources {
        if matches!(evidence.coverage, Coverage::Stale | Coverage::Unavailable) {
            continue;
        }
        let Some(snapshot) = evidence.snapshot else {
            continue;
        };
        for account in &snapshot.accounts {
            if account.status == AccountStatus::Orphaned {
                findings.push(Finding::OrphanedAccount {
                    principal: account.principal.clone(),
                    source: evidence.source.clone(),
                    export_id: snapshot.export_id.clone(),
                });
            }
        }
        let origin = |id: &str| RowOrigin {
            source: evidence.source.clone(),
            export_id: snapshot.export_id.clone(),
            row_id: id.to_owned(),
        };
        let missing = |principal: &Address| {
            covered
                && !accounts.contains(principal)
                && configured
                    .record(principal)
                    .is_some_and(|record| record.kind() == Some("principal"))
        };
        for row in snapshot.memberships.iter().filter(|row| row.active(time)) {
            if row
                .expected_until
                .as_ref()
                .is_some_and(|until| time >= until)
            {
                findings.push(Finding::OverdueMembership {
                    edge: super::MembershipOrigin {
                        group: row.group.clone(),
                        member: row.member.clone(),
                        origin: origin(&row.id),
                    },
                });
            }
            if missing(&row.member) {
                findings.push(Finding::PrincipalMissingFromDirectory {
                    principal: row.member.clone(),
                    origin: origin(&row.id),
                });
            }
        }
        for row in snapshot.grants.iter().filter(|row| row.active(time)) {
            if missing(&row.grantee) {
                findings.push(Finding::PrincipalMissingFromDirectory {
                    principal: row.grantee.clone(),
                    origin: origin(&row.id),
                });
            }
        }
    }
    findings
}

#[implements("FR-270-AC-4", "FR-270-AC-5", "FR-270-AC-9", "FR-270-AC-10")]
pub(super) fn withdrawals(
    previous: &PointReport<'_>,
    current: &mut PointReport<'_>,
    rebound: &BTreeSet<&Address>,
    open: &BTreeSet<AccessKey>,
) {
    let before = access_map(&previous.approved);
    let approved = access_map(&current.approved);
    let configured = access_map(&current.configured);
    let covered = covers_removal(previous, current);
    for (access, old) in before {
        if old != Decision::Allow
            || approved
                .get(&access)
                .copied()
                .unwrap_or(current.approved.absence)
                != Decision::Deny
        {
            continue;
        }
        if rebound.contains(&access.security_asset) {
            current
                .findings
                .push(Finding::WithdrawalUnproven { access });
            continue;
        }
        match configured
            .get(&access)
            .copied()
            .unwrap_or(current.configured.absence)
        {
            Decision::Allow => current.findings.push(Finding::MissingRemoval { access }),
            Decision::Deny if covered && !open.contains(&access) => {}
            Decision::Deny | Decision::Unknown => current
                .findings
                .push(Finding::WithdrawalUnproven { access }),
        }
    }
}

pub(super) fn rebound_assets(bindings: &[BindingChange]) -> BTreeSet<&Address> {
    bindings
        .iter()
        .flat_map(|change| [&change.before.security_asset, &change.after.security_asset])
        .collect()
}

#[implements("FR-270-AC-3")]
pub(super) fn bindings(
    previous: &PointReport<'_>,
    current: &PointReport<'_>,
) -> Vec<BindingChange> {
    let by_governed: BTreeMap<_, _> = current
        .bindings
        .iter()
        .map(|pair| (&pair.governed_asset, pair))
        .collect();
    let by_security: BTreeMap<_, _> = current
        .bindings
        .iter()
        .map(|pair| (&pair.security_asset, pair))
        .collect();
    let mut changes = BTreeSet::new();
    for before in &previous.bindings {
        let matches = [
            by_governed.get(&before.governed_asset),
            by_security.get(&before.security_asset),
        ];
        for after in matches.into_iter().flatten() {
            if before != *after {
                changes.insert(BindingChange {
                    before: before.clone(),
                    after: (*after).clone(),
                });
            }
        }
    }
    changes.into_iter().collect()
}

#[implements("FR-270-AC-4", "FR-270-AC-5", "FR-270-AC-9", "FR-270-AC-10")]
pub(super) fn decisions(
    previous: &PointReport<'_>,
    current: &PointReport<'_>,
    rebound: &BTreeSet<&Address>,
    open: &BTreeSet<AccessKey>,
) -> Vec<AccessDelta> {
    let before = access_map(&previous.configured);
    let after = access_map(&current.configured);
    let keys: BTreeSet<_> = before.keys().chain(after.keys()).collect();
    let inventory: BTreeMap<_, _> = previous
        .bindings
        .iter()
        .chain(&current.bindings)
        .map(|pair| (&pair.security_asset, &pair.governed_asset))
        .collect();
    let covered = covers_removal(previous, current);
    keys.into_iter()
        .filter_map(|key| {
            let before = before
                .get(key)
                .copied()
                .unwrap_or(previous.configured.absence);
            let after = after
                .get(key)
                .copied()
                .unwrap_or(current.configured.absence);
            let binding_changed = rebound.contains(&key.security_asset);
            let change = match (before, after) {
                (Decision::Allow, Decision::Deny)
                    if covered && !binding_changed && !open.contains(key) =>
                {
                    AccessChange::Removed
                }
                (Decision::Allow, Decision::Deny | Decision::Unknown) => {
                    AccessChange::RemovalUnproven
                }
                (Decision::Deny, Decision::Allow) if !binding_changed => AccessChange::Added,
                _ if before == after => return None,
                _ => AccessChange::DecisionChanged,
            };
            Some(AccessDelta {
                access: key.clone(),
                governed_asset: if binding_changed {
                    None
                } else {
                    inventory.get(&key.security_asset).map(|id| (*id).clone())
                },
                before,
                after,
                change,
            })
        })
        .collect()
}

fn snapshot_rows(snapshot: Option<&Snapshot>) -> BTreeMap<(u8, &str), RowValue<'_>> {
    let mut rows = BTreeMap::new();
    if let Some(snapshot) = snapshot {
        rows.extend(
            snapshot
                .accounts
                .iter()
                .map(|row| ((0, row.principal.as_str()), RowValue::Account(row))),
        );
        rows.extend(
            snapshot
                .memberships
                .iter()
                .map(|row| ((1, row.id.as_str()), RowValue::Membership(row))),
        );
        rows.extend(
            snapshot
                .grants
                .iter()
                .map(|row| ((2, row.id.as_str()), RowValue::Grant(row))),
        );
    }
    rows
}

#[implements("FR-270-AC-4", "FR-270-AC-5", "FR-270-AC-9")]
pub(super) fn rows<'history>(
    previous: &PointReport<'history>,
    current: &PointReport<'history>,
) -> Vec<RowDelta<'history>> {
    let mut differences = Vec::new();
    for (before, after) in previous.sources.iter().zip(&current.sources) {
        let old_rows = snapshot_rows(before.snapshot);
        let new_rows = snapshot_rows(after.snapshot);
        let keys: BTreeSet<_> = old_rows.keys().chain(new_rows.keys()).collect();
        for key in keys {
            let old = old_rows.get(key).copied();
            let new = new_rows.get(key).copied();
            let change = match (old, new) {
                (None, Some(_)) => RowChange::Added,
                (Some(_), None)
                    if after.coverage == Coverage::Complete && !older(before, after) =>
                {
                    RowChange::Removed
                }
                (Some(_), None) => RowChange::RemovalUnproven,
                (Some(old), Some(new)) if old != new => RowChange::Changed,
                _ => continue,
            };
            differences.push(RowDelta {
                source: after.source.clone(),
                id: key.1.to_owned(),
                before: old,
                after: new,
                change,
            });
        }
    }
    differences
}
