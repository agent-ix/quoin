// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Evaluate operational access and delegated administration over Quire paths.

mod approval;
mod policy;
mod types;
mod walk;

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;
pub(crate) use quoin_quire::paths::read_time;
use quoin_quire::paths::{Address, Corpus, Direction, PathWitness, Record, ReportStatus};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

pub use approval::{ApprovalFinding, ApprovalFindingKind, ReviewedAccess, review};
pub use types::{
    AccessDecision, AccessError, AccessQuery, AccessReport, AccessRequest, Action,
    AdministrativeAction, Candidate, CandidateOutcome, ConditionInput, Decision, DecisionInput,
    Reason, read_address, read_limits,
};

pub(crate) use self::policy::group_in_tenant;
use self::policy::{Conditions, Policy, SCOPE, active, has_approvals, permission_verb};
use self::walk::{
    APPROVAL, ASSET, ASSIGNMENT_SCOPE, ASSIGNMENT_SUBJECT, DELEGATE, DELEGATION_SCOPE,
    DELEGATION_SOURCE, GRANT_RECIPIENT, GRANT_SCOPE, ORG_SCOPE, RESOURCE, SUBJECTS, Walk,
    administration,
};

type Decisions = BTreeMap<(Address, Address, Action), Vec<Candidate>>;

/// Evaluate the named access query over an already loaded module corpus.
///
/// # Errors
/// Returns an invalid request or Quire's fatal policy, source or query error.
#[implements("FR-268-AC-1", "FR-268-AC-5", "FR-268-AC-7")]
pub fn evaluate(corpus: &Corpus, request: &AccessRequest) -> Result<AccessReport, AccessError> {
    let conditions = validate(corpus, request)?;
    let as_of = instant(request)?;
    let mut walk = Walk::new(corpus, request, as_of, Some(conditions));
    let paths = walk.primary()?;
    let approvals_complete = gather_support(&mut walk, &paths)?;
    let policy = Policy {
        walk: &walk,
        approvals_complete,
    };
    let mut decisions = Decisions::new();
    for path in paths {
        let evaluated = match &request.query {
            AccessQuery::Administrators { action, .. } => administrator(&policy, path, *action),
            AccessQuery::FromPrincipal { .. } => operational(&policy, path, false),
            AccessQuery::ToResource { .. } => operational(&policy, path, true),
        };
        if let Some((key, candidate)) = evaluated {
            decisions.entry(key).or_default().push(candidate);
        }
    }
    Ok(report(walk, decisions))
}

fn instant(request: &AccessRequest) -> Result<OffsetDateTime, AccessError> {
    OffsetDateTime::parse(request.as_of.as_str(), &Rfc3339)
        .map_err(|_| AccessError::InvalidRequest("invalid evaluation time"))
}

/// The subjects that approved assignments give one role.
pub(crate) struct RoleSubjects {
    /// Principals and groups, those of an unknown assignment included.
    pub(crate) subjects: BTreeSet<Address>,
    /// Whether every assignment is decided and the search was exhaustive.
    pub(crate) complete: bool,
}

/// Find the subjects of one role at the instant of `request`. The seed of its
/// query, the tenant of a group and the asset scope of an assignment are not
/// used.
///
/// # Errors
/// Returns an error for an invalid instant or a path request Quire declines.
#[implements("FR-279-AC-9")]
pub(crate) fn role_subjects(
    corpus: &Corpus,
    request: &AccessRequest,
    role: &Address,
) -> Result<RoleSubjects, AccessError> {
    let as_of = instant(request)?;
    let mut walk = Walk::new(corpus, request, as_of, None);
    let assignments = walk.assignments(role)?;
    let mut complete = walk.support(
        assignments.clone(),
        ASSIGNMENT_SUBJECT.reversed(),
        &BTreeSet::new(),
    )? && walk.gaps.is_empty()
        && walk.truncation.is_empty();
    let mut subjects = BTreeSet::new();
    for assignment in &assignments {
        let named: Vec<_> = walk
            .supports
            .get(assignment)
            .into_iter()
            .flatten()
            .filter_map(|path| Some(path.hops.last()?.reached.clone()))
            .collect();
        let outcome = active(corpus.record(assignment), as_of);
        complete &= !named.is_empty()
            && matches!(
                outcome,
                CandidateOutcome::Allow | CandidateOutcome::Inapplicable
            );
        if outcome != CandidateOutcome::Inapplicable {
            subjects.extend(named);
        }
    }
    Ok(RoleSubjects { subjects, complete })
}

fn validate<'a>(
    corpus: &Corpus,
    request: &'a AccessRequest,
) -> Result<Conditions<'a>, AccessError> {
    if request.scope.trim().is_empty() {
        return Err(AccessError::InvalidRequest("tenant scope is empty"));
    }
    let (seed, types) = match &request.query {
        AccessQuery::FromPrincipal { principal } => (principal, SUBJECTS),
        AccessQuery::ToResource { resource } => (resource, ASSET),
        AccessQuery::Administrators { target, action } => {
            (target, administration(*action).from_types)
        }
    };
    if let Some(record) = corpus.record(seed)
        && !record.kind().is_some_and(|kind| types.contains(&kind))
    {
        return Err(AccessError::InvalidRequest(
            "seed record type does not match the query",
        ));
    }
    let mut conditions = Conditions::new();
    for input in &request.conditions {
        if input.condition.trim().is_empty()
            || conditions
                .insert((&input.grant, input.condition.as_str()), input.satisfied)
                .is_some()
        {
            return Err(AccessError::InvalidRequest(
                "empty or duplicate condition input",
            ));
        }
    }
    Ok(conditions)
}

fn gather_support(walk: &mut Walk<'_>, paths: &[PathWitness]) -> Result<bool, AccessError> {
    if let AccessQuery::Administrators { action, .. } = walk.request.query {
        let delegations: BTreeSet<_> = paths
            .iter()
            .filter_map(|path| origin(path, DELEGATE.name).cloned())
            .collect();
        let scoped = delegations
            .iter()
            .filter(|delegation| {
                walk.corpus
                    .related_targets(delegation, SCOPE)
                    .filter_map(|scope| walk.corpus.record(scope)?.kind())
                    .any(|kind| ORG_SCOPE.contains(&kind))
            })
            .cloned()
            .collect();
        walk.support(delegations.clone(), DELEGATION_SCOPE, &scoped)?;
        for step in [
            DELEGATION_SOURCE,
            DELEGATE,
            administration(action).reversed(),
        ] {
            walk.support(delegations.clone(), step, &BTreeSet::new())?;
        }
        return Ok(true);
    }

    let mut grants = Targets::new();
    let mut assignments = Targets::new();
    let mut approvals = BTreeSet::new();
    for path in paths {
        let target = match &walk.request.query {
            AccessQuery::ToResource { .. } => Some(&path.root),
            _ => path.hops.last().map(|hop| &hop.reached),
        };
        if let Some(grant) = origin(path, GRANT_RECIPIENT.name) {
            grants.entry(grant.clone()).or_default().extend(target);
            if walk.corpus.record(grant).is_some_and(has_approvals) {
                approvals.insert(grant.clone());
            }
        }
        if let Some(assignment) = origin(path, ASSIGNMENT_SUBJECT.name) {
            assignments
                .entry(assignment.clone())
                .or_default()
                .extend(target);
        }
    }
    for (sources, step) in [(grants, GRANT_SCOPE), (assignments, ASSIGNMENT_SCOPE)] {
        let covered = covered(walk.corpus, &sources);
        walk.support(sources.into_keys().collect(), step, &covered)?;
    }
    let complete = walk.support(approvals, APPROVAL, &BTreeSet::new())?;
    for support in walk.supports.values_mut() {
        // Approval roles are defined by authored order, rather than by target order.
        support.sort_by(|left, right| {
            left.hops
                .first()
                .map(|hop| &hop.occurrence)
                .cmp(&right.hops.first().map(|hop| &hop.occurrence))
        });
    }
    Ok(complete)
}

/// The assets that the paths of a query reach through each grant or assignment.
type Targets<'a> = BTreeMap<Address, BTreeSet<&'a Address>>;

/// The sources whose known scopes name every asset that they lead to. A further
/// scope of such a source changes nothing.
#[implements("FR-268-AC-11")]
fn covered(corpus: &Corpus, sources: &Targets<'_>) -> BTreeSet<Address> {
    sources
        .iter()
        .filter(|(source, targets)| {
            let scopes: BTreeSet<_> = corpus.related_targets(source, SCOPE).collect();
            targets.is_subset(&scopes)
        })
        .map(|(source, _)| source.clone())
        .collect()
}

fn origin<'a>(path: &'a PathWitness, step: &str) -> Option<&'a Address> {
    let mut previous = &path.root;
    for hop in &path.hops {
        if hop.step == step {
            return Some(match hop.direction {
                Direction::Forward => previous,
                Direction::Reverse => &hop.reached,
            });
        }
        previous = &hop.reached;
    }
    None
}

type DecisionKey = (Address, Address, Action);

fn operational(
    policy: &Policy<'_, '_>,
    path: PathWitness,
    reverse: bool,
) -> Option<(DecisionKey, Candidate)> {
    let end = &path.hops.last()?.reached;
    let (principal, target) = if reverse {
        (end, &path.root)
    } else {
        (&path.root, end)
    };
    let permission =
        origin(&path, RESOURCE.name).and_then(|address| policy.walk.corpus.record(address));
    let action = permission
        .and_then(permission_verb)
        .map_or(Action::Unspecified, |verb| {
            Action::Operational(verb.to_owned())
        });
    let grant = origin(&path, GRANT_RECIPIENT.name);
    let source = grant
        .or_else(|| origin(&path, ASSIGNMENT_SUBJECT.name))
        .cloned()?;
    let key = (principal.clone(), target.clone(), action);
    let is_grant = grant.is_some();
    let candidate = policy.operational(path, &source, &key.1, is_grant, permission);
    Some((key, candidate))
}

fn administrator(
    policy: &Policy<'_, '_>,
    path: PathWitness,
    action: AdministrativeAction,
) -> Option<(DecisionKey, Candidate)> {
    let delegate = path.hops.last()?.reached.clone();
    let delegation = origin(&path, DELEGATE.name).cloned()?;
    let key = (delegate, path.root.clone(), Action::Administrative(action));
    let candidate = policy.administrator(path, &delegation, action)?;
    Some((key, candidate))
}

fn valid_admin_action(value: &str) -> bool {
    [
        AdministrativeAction::IssueGrant,
        AdministrativeAction::RevokeGrant,
        AdministrativeAction::ApproveGrant,
        AdministrativeAction::ReviewGrant,
        AdministrativeAction::MaintainMembership,
        AdministrativeAction::EditPolicy,
    ]
    .iter()
    .any(|action| action.as_str() == value)
}

#[implements("FR-268-AC-2", "FR-268-AC-5")]
fn decision(candidates: &[Candidate], incomplete: bool) -> Decision {
    let has = |outcome| {
        candidates
            .iter()
            .any(|candidate| candidate.outcome == outcome)
    };
    if has(CandidateOutcome::Deny) {
        Decision::Deny
    } else if incomplete || has(CandidateOutcome::Unknown) {
        Decision::Unknown
    } else if has(CandidateOutcome::Allow) {
        Decision::Allow
    } else {
        Decision::Deny
    }
}

#[implements(
    "FR-268-AC-1",
    "FR-268-AC-5",
    "FR-268-AC-8",
    "FR-268-AC-22",
    "FR-268-AC-23"
)]
fn report(walk: Walk<'_>, candidates: Decisions) -> AccessReport {
    // Even an explicit deny can have been lifted since old records were read.
    let is_covered = walk.corpus.covers(&walk.request.as_of);
    let truncated = !walk.gaps.is_empty() || !walk.truncation.is_empty();
    let unbound = candidates.iter().any(|((_, _, action), candidates)| {
        *action == Action::Unspecified
            && candidates
                .iter()
                .any(|candidate| candidate.outcome == CandidateOutcome::Unknown)
    });
    let incomplete = truncated || unbound;
    let decisions: Vec<_> = candidates
        .into_iter()
        .map(|((principal, target, action), candidates)| AccessDecision {
            principal,
            target,
            action,
            decision: if is_covered {
                decision(&candidates, incomplete)
            } else {
                Decision::Unknown
            },
            candidates,
        })
        .collect();
    let records = decisions
        .iter()
        .flat_map(|decision| decision.candidates.iter().map(|candidate| &candidate.path))
        .chain(walk.supports.values().flatten())
        .flat_map(|path| {
            std::iter::once(&path.root).chain(path.hops.iter().map(|hop| &hop.reached))
        })
        .collect::<BTreeSet<_>>();
    let inputs = records
        .into_iter()
        .filter_map(|address| {
            let record = walk.corpus.record(address)?;
            Some((address.clone(), decision_input(record)))
        })
        .collect();
    AccessReport {
        schema: "quoin.effective-access/v1",
        request: walk.request.clone(),
        policy: walk.policy,
        members: walk.members,
        observations: walk.corpus.observations(),
        not_applied: walk.not_applied.into_iter().collect(),
        decisions,
        absence: decision(&[], incomplete),
        supporting_paths: walk.supports,
        inputs,
        gaps: walk.gaps.into_iter().collect(),
        truncation: walk.truncation.into_iter().collect(),
        status: if truncated {
            ReportStatus::Partial
        } else {
            ReportStatus::Complete
        },
    }
}

fn decision_input(record: &Record) -> DecisionInput {
    let fields = [
        "tenant",
        "verb",
        "decision",
        "condition",
        "validity_interval",
        "revoked_at",
        "administrative_action",
        "relationships",
        "resource",
    ]
    .into_iter()
    .filter_map(|name| Some((name.to_owned(), record.fields.get(name)?.clone())))
    .collect();
    DecisionInput {
        revision: record.revision.clone(),
        path: record.path.clone(),
        kind: record.kind().unwrap_or_default().to_owned(),
        fields,
    }
}
