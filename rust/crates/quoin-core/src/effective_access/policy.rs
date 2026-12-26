// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;
use quoin_quire::paths::{Address, PathWitness, Record};
use serde_json::Value;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use super::types::{AccessQuery, AdministrativeAction, Candidate, CandidateOutcome, Reason};
use super::walk::{
    APPROVAL, ASSIGNMENT_SCOPE, DELEGATE, DELEGATION_SCOPE, DELEGATION_SOURCE, GRANT_SCOPE, Walk,
};

pub(super) const SCOPE: &str = "applies_to_scope";

pub(super) type Conditions<'a> = BTreeMap<(&'a Address, &'a str), bool>;

pub(super) fn text<'a>(record: &'a Record, field: &str) -> Option<&'a str> {
    record
        .fields
        .get(field)?
        .as_str()
        .filter(|value| !value.trim().is_empty())
}

fn declarations<'a>(record: &'a Record, verb: &'a str) -> impl Iterator<Item = &'a Value> {
    record
        .fields
        .get("relationships")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(move |relation| relation.get("type").and_then(Value::as_str) == Some(verb))
}

pub(super) fn has_approvals(record: &Record) -> bool {
    declarations(record, "approval_participant")
        .next()
        .is_some()
}

#[implements("FR-268-AC-9")]
pub(super) fn permission_verb(record: &Record) -> Option<&str> {
    let verb = text(record, "verb")?;
    let mut bytes = verb.bytes();
    matches!(bytes.next(), Some(b'a'..=b'z' | b'A'..=b'Z' | b'_')).then_some(())?;
    bytes
        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        .then_some(verb)
}

fn single_line(value: &str) -> bool {
    !value.contains([
        '\r', '\n', '\u{0085}', '\u{2028}', '\u{2029}', '\u{000b}', '\u{000c}',
    ])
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
        match text(record, "tenant").filter(|value| {
            matches!(record.kind(), Some("asset" | "permission")) || single_line(value)
        }) {
            Some(value) if value == tenant => (),
            Some(_) => self.exclude(Reason::TenantMismatch),
            None => self.unknown(Reason::UnverifiedTenant),
        }
    }

    /// Apply the caller's evaluation of the condition of a grant.
    #[implements("FR-268-AC-4")]
    fn condition(&mut self, supplied: &Conditions<'_>, grant: &Address, record: &Record) {
        let Some(condition) = record.fields.get("condition") else {
            return;
        };
        self.condition = condition
            .as_str()
            .and_then(|condition| supplied.get(&(grant, condition)).copied());
        match self.condition {
            Some(true) => (),
            Some(false) => self.exclude(Reason::ConditionFalse),
            None => self.unknown(Reason::UnsupportedCondition),
        }
    }

    #[implements("FR-268-AC-3")]
    fn validity(&mut self, record: &Record, as_of: OffsetDateTime) {
        match interval(record) {
            Some((start, _)) if as_of < start => self.exclude(Reason::NotYetActive),
            Some((_, Some(end))) if as_of >= end => self.exclude(Reason::Expired),
            Some(_) => (),
            None => self.unknown(Reason::InvalidTime),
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

/// Whether a record's own declarations rule out every path through it, so that
/// nothing that is missing at the record, or behind it, can change the answer.
#[implements("FR-268-AC-11")]
pub(super) fn ruled_out(walk: &Walk<'_>, address: &Address, record: &Record) -> bool {
    let kind = record.kind();
    let mut assessment = Assessment::new(CandidateOutcome::Allow);
    if matches!(kind, Some("grant" | "role_assignment" | "delegation")) {
        assessment.validity(record, walk.as_of);
    }
    if let Some(conditions) = &walk.conditions {
        if matches!(
            kind,
            Some("access_group" | "grant" | "permission" | "asset" | "delegation")
        ) {
            assessment.tenant(record, &walk.request.scope);
        }
        if kind == Some("grant") {
            assessment.condition(conditions, address, record);
        }
        let elsewhere = match &walk.request.query {
            AccessQuery::Administrators { action, .. } => {
                kind == Some("delegation") && names_another_action(record, *action)
            }
            AccessQuery::ToResource { resource } => {
                matches!(kind, Some("grant" | "role_assignment"))
                    && covers_other_assets_only(walk, address, record, resource)
            }
            AccessQuery::FromPrincipal { .. } => false,
        };
        if elsewhere {
            return true;
        }
    }
    assessment.outcome == CandidateOutcome::Inapplicable
}

fn names_another_action(record: &Record, action: AdministrativeAction) -> bool {
    text(record, "administrative_action")
        .is_some_and(|actual| actual != action.as_str() && super::valid_admin_action(actual))
}

/// Whether each scope that a record declares is a known asset, and none is
/// `resource`. A faulty record can have a scope that nobody reads.
fn covers_other_assets_only(
    walk: &Walk<'_>,
    address: &Address,
    record: &Record,
    resource: &Address,
) -> bool {
    let declared: BTreeSet<_> = declarations(record, SCOPE)
        .map(|relation| relation.get("target").and_then(Value::as_str))
        .collect();
    let mut resolved = 0;
    for scope in walk.corpus.related_targets(address, SCOPE) {
        if scope == resource || walk.corpus.record(scope).and_then(Record::kind) != Some("asset") {
            return false;
        }
        resolved += 1;
    }
    resolved > 0 && resolved == declared.len() && !walk.corpus.is_faulty(address)
}

fn interval(record: &Record) -> Option<(OffsetDateTime, Option<OffsetDateTime>)> {
    let value = record.fields.get("validity_interval")?.as_object()?;
    if value
        .keys()
        .any(|key| !matches!(key.as_str(), "start" | "end"))
    {
        return None;
    }
    let start = timestamp(value.get("start")?)?;
    let Some(end) = value.get("end") else {
        return Some((start, None));
    };
    let end = timestamp(end)?;
    (start < end).then_some((start, Some(end)))
}

fn timestamp(value: &Value) -> Option<OffsetDateTime> {
    let text = value.as_str()?;
    let (date, clock) = text.split_once('T')?;
    let [_, _, b':', _, _, b':', b'0'..=b'5', _, suffix @ ..] = clock.as_bytes() else {
        return None;
    };
    let offset = if let Some(fraction) = suffix.strip_prefix(b".") {
        let digits = fraction
            .iter()
            .take_while(|byte| byte.is_ascii_digit())
            .count();
        if !(1..=6).contains(&digits) {
            return None;
        }
        fraction.get(digits..)?
    } else {
        suffix
    };
    if date.len() == 10 && matches!(offset, b"Z" | [b'+' | b'-', _, _, b':', _, _]) {
        OffsetDateTime::parse(text, &Rfc3339).ok()
    } else {
        None
    }
}

/// Whether an assignment is active, by the date rule of an operational path.
#[implements("FR-279-AC-9")]
pub(super) fn active(record: Option<&Record>, as_of: OffsetDateTime) -> CandidateOutcome {
    let mut assessment = Assessment::new(CandidateOutcome::Allow);
    match record {
        Some(record) => assessment.validity(record, as_of),
        None => assessment.unknown(Reason::InvalidTime),
    }
    assessment.outcome
}

/// Whether access can pass through an approved group, by the tenant rule of an
/// operational path.
#[implements("FR-279-AC-9")]
pub(crate) fn group_in_tenant(group: &Record, tenant: &str) -> CandidateOutcome {
    let mut assessment = Assessment::new(CandidateOutcome::Allow);
    assessment.tenant(group, tenant);
    assessment.outcome
}

pub(super) struct Policy<'a, 'b> {
    pub walk: &'a Walk<'b>,
    pub approvals_complete: bool,
}

impl Policy<'_, '_> {
    #[implements(
        "FR-268-AC-2",
        "FR-268-AC-3",
        "FR-268-AC-4",
        "FR-268-AC-8",
        "FR-268-AC-9"
    )]
    pub(super) fn operational(
        &self,
        path: PathWitness,
        origin: &Address,
        target: &Address,
        grant: bool,
        permission: Option<&Record>,
    ) -> Candidate {
        let mut assessment = Assessment::new(CandidateOutcome::Allow);
        if !permission.is_some_and(|record| {
            permission_verb(record).is_some()
                && !record.fields.contains_key("resource")
                && declarations(record, "acts_on").count() == 1
        }) {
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
            assessment.validity(record, self.walk.as_of);
        } else {
            assessment.unknown(Reason::InvalidDecision);
        }
        self.access_scope(&mut assessment, origin, target, grant);
        assessment.finish(path)
    }

    #[implements("FR-268-AC-9")]
    fn grant(&self, assessment: &mut Assessment, origin: &Address, record: &Record) {
        if declarations(record, "confers_permission").count() != 1
            || declarations(record, "granted_to").count() != 1
        {
            assessment.unknown(Reason::InvalidGrant);
        }
        match text(record, "decision") {
            Some("deny") if assessment.outcome == CandidateOutcome::Allow => {
                assessment.outcome = CandidateOutcome::Deny;
            }
            Some("allow" | "deny") => (),
            _ => assessment.unknown(Reason::InvalidDecision),
        }
        if let Some(conditions) = &self.walk.conditions {
            assessment.condition(conditions, origin, record);
        }
        if has_approvals(record) && !self.valid_approval(origin, record) {
            assessment.unknown(Reason::UnverifiedApproval);
        }
    }

    #[implements("FR-268-AC-8")]
    fn valid_approval(&self, grant: &Address, record: &Record) -> bool {
        if !self.approvals_complete {
            return false;
        }
        let mut authored = declarations(record, "approval_participant");
        let mut approvals = self.support(grant, APPROVAL.name);
        let (Some(first), Some(second), None) =
            (approvals.next(), approvals.next(), approvals.next())
        else {
            return false;
        };
        let (Some(first_ref), Some(second_ref), None) =
            (authored.next(), authored.next(), authored.next())
        else {
            return false;
        };
        first.reached != second.reached
            && approval_has_authority(first_ref, &first.reached)
            && approval_has_authority(second_ref, &second.reached)
    }

    fn access_scope(
        &self,
        assessment: &mut Assessment,
        origin: &Address,
        target: &Address,
        grant: bool,
    ) {
        let step = if grant { GRANT_SCOPE } else { ASSIGNMENT_SCOPE };
        let declared = self
            .walk
            .corpus
            .record(origin)
            .map_or(0, |record| declarations(record, SCOPE).count());
        let mut assets = 0;
        for hop in self.support(origin, step.name) {
            if &hop.reached == target {
                return;
            }
            if self.walk.corpus.record(&hop.reached).and_then(Record::kind) == Some("asset") {
                assets += 1;
            }
        }
        if assets > 0 && assets == declared {
            assessment.exclude(Reason::ScopeMismatch);
        } else {
            assessment.unknown(Reason::UnverifiedScope);
        }
    }

    #[implements("FR-268-AC-3", "FR-268-AC-6")]
    pub(super) fn administrator(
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
        assessment.validity(record, self.walk.as_of);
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
                    assessment.validity(source, self.walk.as_of);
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

fn approval_has_authority(declaration: &Value, reached: &Address) -> bool {
    let Some((scheme, reference)) = declaration
        .get("target")
        .and_then(Value::as_str)
        .and_then(|target| target.split_once("://"))
    else {
        return false;
    };
    let (Some((org, rest)), Some((reached_org, reached_repo))) =
        (reference.split_once('/'), reached.repo().split_once('/'))
    else {
        return false;
    };
    let Some((repo, record)) = rest.split_once('/') else {
        return false;
    };
    scheme.eq_ignore_ascii_case("ix")
        && org.eq_ignore_ascii_case(reached_org)
        && repo.eq_ignore_ascii_case(reached_repo)
        && !record.is_empty()
}
