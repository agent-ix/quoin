// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;
use quoin_quire::paths::{
    Address, Corpus,
    Direction::{Forward, Reverse},
    NotApplied, PathGap, PathQueryError, PathQueryReport, PathWitness, PolicyIdentity, QueryMember,
    Repeat, ReportStatus, Search, Step, Truncation,
};

use time::OffsetDateTime;

use super::policy::{Conditions, ruled_out};
use super::types::{AccessQuery, AccessRequest, AdministrativeAction};

pub(super) const SUBJECTS: &[&str] = &["principal", "access_group"];
pub(super) const GROUP: &[&str] = &["access_group"];
pub(super) const PRINCIPAL: &[&str] = &["principal"];
pub(super) const ASSET: &[&str] = &["asset"];
pub(super) const POLICY: &[&str] = &["governance_policy"];
pub(super) const GRANT: &[&str] = &["grant"];
const ASSIGNMENT: &[&str] = &["role_assignment"];
const PERMISSION: &[&str] = &["permission"];
const ROLE: &[&str] = &["role"];
const DELEGATION: &[&str] = &["delegation"];
pub(super) const ORG_SCOPE: &[&str] = &["organizational_unit", "team"];
const ACCESS_SCOPE: &[&str] = &["organizational_unit", "team", "asset"];
const ONE: Repeat = Repeat { min: 1, max: 1 };

pub(super) const GRANT_RECIPIENT: Step = Step::new(
    "grant_recipient",
    "agent-ix/spec-objects-governance:granted_to",
    Reverse,
    SUBJECTS,
    GRANT,
    ONE,
);
pub(super) const ASSIGNMENT_SUBJECT: Step = Step::new(
    "assignment_subject",
    "agent-ix/spec-objects-governance:assigned_principal",
    Reverse,
    SUBJECTS,
    ASSIGNMENT,
    ONE,
);
pub(super) const RESOURCE: Step = Step::new(
    "resource",
    "agent-ix/spec-objects-security:acts_on",
    Forward,
    PERMISSION,
    ASSET,
    ONE,
);
pub(super) const DELEGATE: Step = Step::new(
    "delegate",
    "agent-ix/spec-objects-governance:delegated_to",
    Forward,
    DELEGATION,
    PRINCIPAL,
    ONE,
);
pub(super) const GRANT_SCOPE: Step = Step::new(
    "grant_scope",
    "agent-ix/spec-objects-governance:access_scope",
    Forward,
    GRANT,
    ACCESS_SCOPE,
    ONE,
);
pub(super) const ASSIGNMENT_SCOPE: Step = Step::new(
    "assignment_scope",
    "agent-ix/spec-objects-governance:access_scope",
    Forward,
    ASSIGNMENT,
    ACCESS_SCOPE,
    ONE,
);
pub(super) const DELEGATION_SCOPE: Step = Step::new(
    "delegation_scope",
    "agent-ix/spec-objects-governance:delegation_scope",
    Forward,
    DELEGATION,
    ORG_SCOPE,
    ONE,
);
pub(super) const DELEGATION_SOURCE: Step = Step::new(
    "delegation_source",
    "agent-ix/spec-objects-governance:delegated_from",
    Forward,
    DELEGATION,
    ASSIGNMENT,
    ONE,
);
pub(super) const APPROVAL: Step = Step::new(
    "approval",
    "agent-ix/spec-objects-governance:approval_participant",
    Forward,
    GRANT,
    PRINCIPAL,
    ONE,
);

const MEMBERSHIP: Step = Step::new(
    "membership",
    "agent-ix/spec-objects-governance:has_member",
    Reverse,
    SUBJECTS,
    GROUP,
    Repeat { min: 0, max: 64 },
);
const GRANT_PERMISSION: Step = Step::new(
    "grant_permission",
    "agent-ix/spec-objects-governance:confers_permission",
    Forward,
    GRANT,
    PERMISSION,
    ONE,
);
const ASSIGNMENT_ROLE: Step = Step::new(
    "assignment_role",
    "agent-ix/spec-objects-governance:assigned_role",
    Forward,
    ASSIGNMENT,
    ROLE,
    ONE,
);
const ROLE_PERMISSION: Step = Step::new(
    "role_permission",
    "agent-ix/spec-objects-security:grants_permission",
    Forward,
    ROLE,
    PERMISSION,
    ONE,
);

const GRANT_ROUTE: [Step; 4] = [MEMBERSHIP, GRANT_RECIPIENT, GRANT_PERMISSION, RESOURCE];
const ROLE_ROUTE: [Step; 5] = [
    MEMBERSHIP,
    ASSIGNMENT_SUBJECT,
    ASSIGNMENT_ROLE,
    ROLE_PERMISSION,
    RESOURCE,
];

pub(super) fn administration(action: AdministrativeAction) -> Step {
    let (family, kinds) = match action {
        AdministrativeAction::IssueGrant
        | AdministrativeAction::RevokeGrant
        | AdministrativeAction::ApproveGrant
        | AdministrativeAction::ReviewGrant => {
            ("agent-ix/spec-objects-governance:administers_grant", GRANT)
        }
        AdministrativeAction::MaintainMembership => (
            "agent-ix/spec-objects-governance:administers_membership",
            GROUP,
        ),
        AdministrativeAction::EditPolicy => (
            "agent-ix/spec-objects-governance:administers_policy",
            POLICY,
        ),
    };
    Step::new("administration", family, Reverse, kinds, DELEGATION, ONE)
}

pub(super) struct Walk<'a> {
    pub corpus: &'a Corpus,
    pub request: &'a AccessRequest,
    pub as_of: OffsetDateTime,
    /// The supplied evaluations of grant conditions. Without them, the walk is
    /// not about the query of the request, and only dates rule a record out.
    pub conditions: Option<Conditions<'a>>,
    pub policy: PolicyIdentity,
    pub gaps: BTreeSet<PathGap>,
    pub truncation: BTreeSet<Truncation>,
    pub members: Vec<QueryMember>,
    pub not_applied: BTreeSet<NotApplied>,
    pub supports: BTreeMap<Address, Vec<PathWitness>>,
}

impl<'a> Walk<'a> {
    pub(super) fn new(
        corpus: &'a Corpus,
        request: &'a AccessRequest,
        as_of: OffsetDateTime,
        conditions: Option<Conditions<'a>>,
    ) -> Self {
        Self {
            corpus,
            request,
            as_of,
            conditions,
            policy: PolicyIdentity {
                id: "regulated-assurance".to_owned(),
                version: "1".to_owned(),
            },
            gaps: BTreeSet::new(),
            truncation: BTreeSet::new(),
            members: Vec::new(),
            not_applied: BTreeSet::new(),
            supports: BTreeMap::new(),
        }
    }

    /// `settled` records need no further target of theirs for the answer.
    #[implements("FR-268-AC-10", "FR-268-AC-11")]
    fn search(
        &mut self,
        seeds: &[Address],
        steps: &[Step],
        settled: &BTreeSet<Address>,
    ) -> Result<PathQueryReport, PathQueryError> {
        let walk: &Self = self;
        let search = Search {
            policy: &walk.policy,
            scope: &walk.request.scope,
            as_of: &walk.request.as_of,
            seeds,
            steps,
            limits: walk.request.limits,
            admits: &|address, record| {
                !settled.contains(address) && !ruled_out(walk, address, record)
            },
        };
        let report = walk.corpus.search(&search)?;
        let not_applied = walk.corpus.not_applied(&search);
        self.not_applied.extend(not_applied);
        self.members.clone_from(&report.members);
        self.gaps.extend(report.gaps.iter().cloned());
        self.truncation.extend(report.truncation.iter().copied());
        Ok(report)
    }

    #[implements("FR-268-AC-1", "FR-268-AC-2", "FR-268-AC-5", "FR-268-AC-6")]
    pub(super) fn primary(&mut self) -> Result<Vec<PathWitness>, PathQueryError> {
        let request = self.request;
        match &request.query {
            AccessQuery::FromPrincipal { principal } => self.operational(principal, false),
            AccessQuery::ToResource { resource } => self.operational(resource, true),
            AccessQuery::Administrators { target, action } => Ok(self
                .search(
                    std::slice::from_ref(target),
                    &[administration(*action), DELEGATE],
                    &BTreeSet::new(),
                )?
                .paths),
        }
    }

    fn operational(
        &mut self,
        seed: &Address,
        reverse: bool,
    ) -> Result<Vec<PathWitness>, PathQueryError> {
        let seeds = std::slice::from_ref(seed);
        let mut paths = Vec::new();
        for route in [GRANT_ROUTE.as_slice(), ROLE_ROUTE.as_slice()] {
            let report = if reverse {
                let reversed: Vec<_> = route.iter().rev().map(Step::reversed).collect();
                self.search(seeds, &reversed, &BTreeSet::new())?
            } else {
                self.search(seeds, route, &BTreeSet::new())?
            };
            paths.extend(report.paths);
        }
        Ok(paths)
    }

    /// The assignments of one role.
    pub(super) fn assignments(
        &mut self,
        role: &Address,
    ) -> Result<BTreeSet<Address>, PathQueryError> {
        let report = self.search(
            std::slice::from_ref(role),
            &[ASSIGNMENT_ROLE.reversed()],
            &BTreeSet::new(),
        )?;
        Ok(report
            .paths
            .iter()
            .filter_map(|path| Some(path.hops.last()?.reached.clone()))
            .collect())
    }

    #[implements("FR-268-AC-6", "FR-268-AC-8")]
    pub(super) fn support(
        &mut self,
        seeds: BTreeSet<Address>,
        step: Step,
        settled: &BTreeSet<Address>,
    ) -> Result<bool, PathQueryError> {
        if seeds.is_empty() {
            return Ok(true);
        }
        let report = self.search(&seeds.into_iter().collect::<Vec<_>>(), &[step], settled)?;
        for path in report.paths {
            self.supports
                .entry(path.root.clone())
                .or_default()
                .push(path);
        }
        Ok(report.status == ReportStatus::Complete)
    }
}
