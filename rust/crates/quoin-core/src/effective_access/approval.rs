// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Findings about who approved a grant, beside the access that it gives.

use std::collections::BTreeSet;

use ix_trace_rs::implements;
use quoin_quire::paths::{Address, Corpus};
use serde::Serialize;

use super::origin;
use super::policy::{has_approvals, text};
use super::types::{AccessReport, CandidateOutcome};
use super::walk::{APPROVAL, GRANT_RECIPIENT};

/// What is noteworthy about the approval of a grant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalFindingKind {
    /// The grant names no requester and no approver.
    NoApprover,
    /// The approver receives the access, directly or as a member of a group.
    ApprovedByBeneficiary,
}

/// A finding about one grant. It changes no access decision.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct ApprovalFinding {
    /// The grant.
    pub grant: Address,
    /// What was found.
    pub kind: ApprovalFindingKind,
    /// The approver, if the grant names one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approver: Option<Address>,
}

/// An access report with the findings about the approval of its grants.
#[derive(Debug, Clone, Serialize)]
pub struct ReviewedAccess {
    /// The access decisions.
    #[serde(flatten)]
    pub report: AccessReport,
    /// Findings about each `allow` grant that a listed decision rests on or can
    /// rest on, in the order of the grants.
    pub approval_findings: Vec<ApprovalFinding>,
}

/// Name the grants of a report that nobody approved, or that a person approved
/// who receives the access.
///
/// A grant whose own rules exclude it is left out. A requester who is also the
/// approver makes the decision itself unknown.
#[must_use]
#[implements("FR-268-AC-15")]
pub fn review(corpus: &Corpus, report: AccessReport) -> ReviewedAccess {
    let grants: BTreeSet<&Address> = report
        .decisions
        .iter()
        .flat_map(|decision| &decision.candidates)
        .filter(|candidate| candidate.outcome != CandidateOutcome::Inapplicable)
        .filter_map(|candidate| origin(&candidate.path, GRANT_RECIPIENT.name))
        .collect();
    let approval_findings = grants
        .into_iter()
        .filter_map(|grant| finding(corpus, &report, grant))
        .collect();
    ReviewedAccess {
        report,
        approval_findings,
    }
}

fn finding(corpus: &Corpus, report: &AccessReport, grant: &Address) -> Option<ApprovalFinding> {
    let record = corpus.record(grant)?;
    if text(record, "decision") != Some("allow") {
        return None;
    }
    if !has_approvals(record) {
        return Some(ApprovalFinding {
            grant: grant.clone(),
            kind: ApprovalFindingKind::NoApprover,
            approver: None,
        });
    }
    let mut participants = report
        .supporting_paths
        .get(grant)?
        .iter()
        .filter_map(|path| path.hops.first())
        .filter(|hop| hop.step == APPROVAL.name)
        .map(|hop| &hop.reached);
    // The authored order gives the requester first and the approver second.
    let (_, Some(approver), None) = (
        participants.next(),
        participants.next(),
        participants.next(),
    ) else {
        return None;
    };
    beneficiaries(corpus, grant)
        .contains(approver)
        .then(|| ApprovalFinding {
            grant: grant.clone(),
            kind: ApprovalFindingKind::ApprovedByBeneficiary,
            approver: Some(approver.clone()),
        })
}

/// The recipients of a grant and the members of each group among them.
fn beneficiaries<'a>(corpus: &'a Corpus, grant: &Address) -> BTreeSet<&'a Address> {
    let mut found = BTreeSet::new();
    let mut open: Vec<_> = corpus.related_targets(grant, "granted_to").collect();
    while let Some(subject) = open.pop() {
        if found.insert(subject) {
            open.extend(corpus.related_targets(subject, "has_member"));
        }
    }
    found
}
