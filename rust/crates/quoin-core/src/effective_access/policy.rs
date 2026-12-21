// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

use std::collections::BTreeMap;

use ix_trace_rs::implements;
use quoin_quire::paths::{Address, PathWitness, Record};
use serde_json::Value;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use super::types::{AdministrativeAction, Candidate, CandidateOutcome, Reason};
use super::walk::{
    APPROVAL, ASSIGNMENT_SCOPE, DELEGATE, DELEGATION_SCOPE, DELEGATION_SOURCE, GRANT_SCOPE, Walk,
};

pub(super) type Conditions<'a> = BTreeMap<(&'a Address, &'a str), bool>;

pub(super) fn text<'a>(record: &'a Record, field: &str) -> Option<&'a str> {
    record
        .fields
        .get(field)?
        .as_str()
        .filter(|value| !value.trim().is_empty())
}

pub(super) fn has_approvals(record: &Record) -> bool {
    record
        .fields
        .get("relationships")
        .and_then(Value::as_array)
        .is_some_and(|relations| {
            relations.iter().any(|relation| {
                relation.get("type").and_then(Value::as_str) == Some("approval_participant")
            })
        })
}

struct Assessment {
    outcome: CandidateOutcome,
    reasons: Vec<Reason>,
    condition: Option<bool>,
}

impl Assessment {
    fn new(outcome: CandidateOutcome) -> Self {
        Self {
            outcome,
            reasons: Vec::new(),
            condition: None,
        }
    }

    fn unknown(&mut self, reason: Reason) {
        if self.outcome != CandidateOutcome::Inapplicable {
            self.outcome = CandidateOutcome::Unknown;
        }
        self.reasons.push(reason);
    }

    fn exclude(&mut self, reason: Reason) {
        self.outcome = CandidateOutcome::Inapplicable;
        self.reasons.push(reason);
    }

    fn finish(self, path: PathWitness) -> Candidate {
        Candidate {
            path,
            outcome: self.outcome,
            reasons: self.reasons,
            condition: self.condition,
        }
    }

    #[implements("FR-268-AC-4")]
    fn tenant(&mut self, record: &Record, tenant: &str) {
        match text(record, "tenant") {
            Some(value) if value == tenant => (),
            Some(_) => self.exclude(Reason::TenantMismatch),
            None => self.unknown(Reason::UnverifiedTenant),
        }
    }

    #[implements("FR-268-AC-3")]
    fn validity(&mut self, record: &Record, as_of: OffsetDateTime, required: bool) {
        match record.fields.get("validity_interval") {
            Some(interval) => {
                let start = interval.get("start").and_then(timestamp);
                let end = interval.get("end");
                match (start, end.and_then(timestamp)) {
                    (Some(start), end_time)
                        if end.is_none() || end_time.is_some_and(|end| start < end) =>
                    {
                        if as_of < start {
                            self.exclude(Reason::NotYetActive);
                        } else if end_time.is_some_and(|end| as_of >= end) {
                            self.exclude(Reason::Expired);
                        }
                    }
                    _ => self.unknown(Reason::InvalidTime),
                }
            }
            None if required => self.unknown(Reason::InvalidTime),
            None => (),
        }
        if let Some(revoked) = record.fields.get("revoked_at") {
            match timestamp(revoked) {
                Some(revoked) if revoked <= as_of => self.exclude(Reason::Revoked),
                Some(_) => (),
                None => self.unknown(Reason::InvalidTime),
            }
        }
    }
}

fn timestamp(value: &Value) -> Option<OffsetDateTime> {
    OffsetDateTime::parse(value.as_str()?, &Rfc3339).ok()
}

pub(super) struct Policy<'a, 'b> {
    pub walk: &'a Walk<'b>,
    pub as_of: OffsetDateTime,
    pub conditions: Conditions<'b>,
    pub approvals_complete: bool,
}

impl Policy<'_, '_> {
    #[implements("FR-268-AC-2", "FR-268-AC-3", "FR-268-AC-4", "FR-268-AC-8")]
    pub fn operational(
        &self,
        path: PathWitness,
        origin: &Address,
        target: &Address,
        grant: bool,
        valid_action: bool,
    ) -> Candidate {
        let mut assessment = Assessment::new(CandidateOutcome::Allow);
        if !valid_action {
            assessment.unknown(Reason::InvalidPermission);
        }
        for address in std::iter::once(&path.root).chain(path.hops.iter().map(|hop| &hop.reached)) {
            if let Some(record) = self.walk.corpus.record(address)
                && matches!(
                    record.kind(),
                    Some("access_group" | "grant" | "permission" | "asset")
                )
            {
                assessment.tenant(record, &self.walk.request.scope);
            }
        }
        if let Some(record) = self.walk.corpus.record(origin) {
            if grant {
                self.grant(&mut assessment, origin, record);
            }
            assessment.validity(record, self.as_of, grant);
        } else {
            assessment.unknown(Reason::InvalidDecision);
        }
        self.access_scope(&mut assessment, origin, target, grant);
        assessment.finish(path)
    }

    fn grant(&self, assessment: &mut Assessment, origin: &Address, record: &Record) {
        match text(record, "decision") {
            Some("deny") if assessment.outcome == CandidateOutcome::Allow => {
                assessment.outcome = CandidateOutcome::Deny;
            }
            Some("allow" | "deny") => (),
            _ => assessment.unknown(Reason::InvalidDecision),
        }
        if let Some(condition) = record.fields.get("condition") {
            assessment.condition = condition
                .as_str()
                .and_then(|condition| self.conditions.get(&(origin, condition)).copied());
            match assessment.condition {
                Some(true) => (),
                Some(false) => assessment.exclude(Reason::ConditionFalse),
                None => assessment.unknown(Reason::UnsupportedCondition),
            }
        }
        if has_approvals(record) && !self.valid_approval(origin) {
            assessment.unknown(Reason::UnverifiedApproval);
        }
    }

    fn valid_approval(&self, grant: &Address) -> bool {
        let mut approvals = self.support(grant, APPROVAL.name);
        match (approvals.next(), approvals.next(), approvals.next()) {
            (Some(first), Some(second), None) => {
                self.approvals_complete && first.reached != second.reached
            }
            _ => false,
        }
    }

    fn access_scope(
        &self,
        assessment: &mut Assessment,
        origin: &Address,
        target: &Address,
        grant: bool,
    ) {
        let step = if grant { GRANT_SCOPE } else { ASSIGNMENT_SCOPE };
        let mut asset_scope = false;
        let mut organization_scope = false;
        for hop in self.support(origin, step.name) {
            if &hop.reached == target {
                return;
            }
            if self.walk.corpus.record(&hop.reached).and_then(Record::kind) == Some("asset") {
                asset_scope = true;
            } else {
                organization_scope = true;
            }
        }
        if asset_scope && !organization_scope {
            assessment.exclude(Reason::ScopeMismatch);
        } else {
            assessment.unknown(Reason::UnverifiedScope);
        }
    }

    #[implements("FR-268-AC-3", "FR-268-AC-6")]
    pub fn administrator(
        &self,
        path: PathWitness,
        delegation: &Address,
        action: AdministrativeAction,
    ) -> Option<Candidate> {
        let record = self.walk.corpus.record(delegation)?;
        let mut assessment = Assessment::new(CandidateOutcome::Allow);
        match text(record, "administrative_action") {
            Some(actual) if actual == action.as_str() => (),
            Some(actual) if super::valid_admin_action(actual) => return None,
            _ => assessment.unknown(Reason::InvalidAdministrativeAction),
        }
        assessment.tenant(record, &self.walk.request.scope);
        assessment.validity(record, self.as_of, true);
        if action != AdministrativeAction::EditPolicy {
            if let Some(target) = self.walk.corpus.record(&path.root) {
                assessment.tenant(target, &self.walk.request.scope);
            } else {
                assessment.unknown(Reason::UnverifiedTenant);
            }
        }
        if self.support(delegation, DELEGATE.name).count() != 1
            || self.support(delegation, "administration").count() != 1
        {
            assessment.unknown(Reason::InvalidAdministrativeAction);
        }
        if self
            .support(delegation, DELEGATION_SCOPE.name)
            .next()
            .is_none()
        {
            assessment.unknown(Reason::UnverifiedScope);
        }
        let mut sources = self.support(delegation, DELEGATION_SOURCE.name);
        match (sources.next(), sources.next()) {
            (Some(source), None) => {
                if let Some(source) = self.walk.corpus.record(&source.reached) {
                    assessment.validity(source, self.as_of, false);
                } else {
                    assessment.unknown(Reason::UnverifiedDelegationSource);
                }
            }
            _ => assessment.unknown(Reason::UnverifiedDelegationSource),
        }
        Some(assessment.finish(path))
    }

    fn support<'a>(
        &'a self,
        root: &Address,
        name: &'a str,
    ) -> impl Iterator<Item = &'a quoin_quire::paths::PathHop> + 'a {
        self.walk
            .supports
            .get(root)
            .into_iter()
            .flatten()
            .filter_map(move |path| path.hops.first().filter(|hop| hop.step == name))
    }
}
