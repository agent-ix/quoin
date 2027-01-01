// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! FR-312 protected production writer and original owner joins.
//! The embedder supplies service grants independently of each operation.
use super::design_approval::{self, response};
use crate::error::{CoreError, CoreErrorCode};
use crate::ops::assurance_depth::{
    AssessmentHost, Operation,
    model::{HASH, MACHINE, MODEL, Phase, Plan, Selection},
    operation, qualification, reducer,
};
use crate::ops::design_approval::model::{
    COMMON_REVISION, QUOIN, coordinate, digest, event_identity,
};
use crate::protocol::{Response, canonical_json};
use ix_factory_contracts::{
    codec,
    permission::{
        OriginalGroupPermissionDisposition, PendSourcePermissionDomain, SourcePermissionDomain,
    },
    scope::OriginalEvidence,
};
use ix_trace_rs::implements;
use serde_json::Value;
use std::path::Path;
use std::time::{Duration, Instant};
use store::{Guard, Intent, Original, ResultRecord, Snapshot};

pub use crate::ops::assurance_depth::{
    Locator,
    model::{
        Actor, Basis, Coordinate, Current, Cut, Duty, DutyResult, EventId, Grant, Latest,
        Observation, Outcome, Policy, Principal, Proof, Reference, RequiredMethod, Revision, Run,
        Scope, Settlement, Subject, Watch,
    },
};
mod joins;
#[cfg(unix)]
mod permission;
mod store;

/// Host grants for independently authenticated owner reads.
pub trait Sources {
    /// Visit the immutable cut once inside the owner serialization boundary.
    /// Authenticate original bytes, issuer, occurrence, scoped grants, full
    /// membership and original indexes with the owner's codecs. Hold the
    /// comparison against all source changes until the callback returns.
    /// Unavailable serialization must return without visiting.
    ///
    /// # Errors
    /// Return the owner's failure or propagate a publication failure.
    fn compare(
        &self,
        query: &Locator,
        visit: &mut dyn FnMut(&Cut) -> Result<(), CoreError>,
    ) -> Result<(), CoreError>;

    /// Return the enrolled whole source family for this subject and prior
    /// revision. Unsupported topology or expiration must return None.
    fn domain(&self, subject: &Subject, previous: u64) -> Option<SourcePermissionDomain>;

    /// Supply a fresh private channel to the same authenticated source owner.
    /// No request, credential or process launch crosses the assessment boundary.
    ///
    /// # Errors
    /// Return the original unavailable/unsupported disposition at the cutoff.
    #[cfg(unix)]
    fn open(
        &self,
        domain: &SourcePermissionDomain,
        deadline: Instant,
    ) -> Result<std::os::unix::net::UnixStream, ix_factory_contracts::error::ContractError>;
}

/// Service-side enrollment. All fields are supplied by the trusted embedder.
pub struct Writer<'a> {
    /// Nonroot service owner.
    pub uid: u32,
    /// Private persistent assessment directory.
    pub store: &'a Path,
    /// Published model revision.
    pub model: &'a str,
    /// Approved FR-020 revision.
    pub common: &'a str,
    /// Current authorized program.
    pub program: Coordinate,
    /// Source authority enrolled at Runtime.
    pub authority: Coordinate,
    /// Authenticated owner interfaces.
    pub sources: &'a dyn Sources,
    /// M02 enrollment path for original specification events.
    pub design_enrollment: Option<&'a Path>,
    /// Service-owned end-to-end exchange budget.
    pub timeout: Duration,
}

/// Execute an assessment through the native operation dispatcher.
///
/// # Errors
/// Returns typed host or input failure when authority is unavailable.
#[implements("FR-312-AC-1", "FR-312-AC-3")]
pub fn dispatch_embedded(
    op: &str,
    request: &Value,
    settings: &super::RuntimeSettings,
    writer: &Writer<'_>,
) -> Result<Response, CoreError> {
    super::dispatch_impl(op, request, settings, None, None, Some(writer))
}

fn failure(source: &'static str) -> CoreError {
    CoreError::new(CoreErrorCode::Refused, source).with_context("source", source)
}
fn fresh() -> EventId {
    EventId {
        issuer: QUOIN.into(),
        event_id: uuid::Uuid::new_v4().to_string(),
    }
}

impl Writer<'_> {
    fn validate(&self) -> Result<(), CoreError> {
        if self.uid == 0
            || self.model != MODEL
            || digest(MACHINE.as_bytes()) != HASH
            || self.common != COMMON_REVISION
            || !coordinate(&self.program)
            || !coordinate(&self.authority)
            || self.authority.subject.issuer != QUOIN
        {
            return Err(failure("M70/enrollment"));
        }
        Ok(())
    }

    #[implements("FR-312-AC-1")]
    fn authenticated(&self, query: &Locator, cut: &Cut) -> Result<(), CoreError> {
        self.validate()?;
        if cut.program != self.program
            || query.subject != cut.scope.subject
            || query.original != cut.original
            || cut.bytes.len() > 64 * 1024
            || !reducer::authority(cut)
        {
            return Err(failure("M70/original-authority"));
        }
        Ok(())
    }

    fn verify_design(&self, cut: &Cut) -> Result<(), CoreError> {
        if !matches!(
            cut.kind.as_str(),
            "E015" | "E016" | "E018" | "E019" | "E020" | "E331"
        ) {
            return Ok(());
        }
        let Subject::Design(revision) = &cut.scope.subject else {
            return Err(failure("M02/subject"));
        };
        let path = self
            .design_enrollment
            .ok_or_else(|| failure("M02/enrollment"))?;
        design_approval::verify_assessment_source(path, self.uid, revision, cut)
    }

    #[implements("FR-312-AC-3", "FR-312-AC-6")]
    fn apply(&self, op: Operation, query: &Locator, cut: &Cut) -> Result<Response, CoreError> {
        self.authenticated(query, cut)?;
        let (guard, mut state) = Guard::open(self)?;
        if op == Operation::Current {
            return joins::current(&state, cut, query.expected_version);
        }
        if let Some(original) = state.find(&cut.original) {
            if original.cut.bytes != cut.bytes
                || original.cut.scope != cut.scope
                || original.cut.kind != cut.kind
            {
                return Err(failure("M70-T23/conflicting-original"));
            }
            return response(original);
        }
        if op == Operation::Original {
            return Err(failure("M70/original-unavailable"));
        }
        if let Some(key) = operation(cut)
            && state
                .history
                .iter()
                .any(|record| operation(&record.cut).as_ref() == Some(&key))
        {
            return Err(failure("M70-T23/operation-reused"));
        }
        self.verify_design(cut)?;
        if let Some(intent) = state.intents.iter().find(|i| i.subject == query.subject)
            && (intent.original != cut.original || intent.request.causal_input.bytes != cut.bytes)
        {
            return Err(failure("M70/original-pend-unresolved"));
        }
        let mut planned = match prepare(&state, query, cut) {
            Ok(value) => value,
            Err(rejection) => return response(&rejection),
        };
        if let ResultRecord::Transition(selection) = &mut planned.result {
            for publication in &mut selection.emitted_events {
                publication.producer_identity = Principal {
                    issuer: self.authority.subject.issuer.clone(),
                    id: self.authority.subject.issued_id.clone(),
                };
                publication.authority_reference = self.authority.clone();
            }
        }
        let permission = if let Some(reason) = planned.invalidation {
            Some(self.pend(&guard, &mut state, cut, planned.version, reason)?)
        } else {
            if state.intents.iter().any(|i| i.original == cut.original) {
                return Err(failure("M31/changed-intent"));
            }
            None
        };
        if let Some((previous, next)) = planned.plan {
            if let Some(previous) = previous {
                let stored = state
                    .plans
                    .iter_mut()
                    .find(|p| p.key == previous && p.version == planned.version)
                    .ok_or_else(|| failure("M70-T23/stale-plan"))?;
                *stored = next;
            } else {
                state.plans.push(next);
            }
        }
        let original = Original {
            cut: cut.clone(),
            result: planned.result,
            permission,
        };
        state.intents.retain(|i| i.original != cut.original);
        let reply = response(&original)?;
        state.history.push(original);
        guard.publish(self, &state)?;
        Ok(reply)
    }
}

impl AssessmentHost for Writer<'_> {
    fn execute(&self, op: Operation, query: &Locator) -> Result<Response, CoreError> {
        self.validate()?;
        if !event_identity(&query.original) {
            return Err(failure("M70/original-identity"));
        }
        let mut reply = None;
        self.sources.compare(query, &mut |cut| {
            if reply.is_some() {
                return Err(failure("M70/repeated-comparison"));
            }
            reply = Some(self.apply(op, query, cut)?);
            Ok(())
        })?;
        reply.ok_or_else(|| failure("M70/owner-comparison-unavailable"))
    }
}

struct Change {
    plan: Option<(Option<Coordinate>, Plan)>,
    version: u64,
    result: ResultRecord,
    invalidation: Option<&'static str>,
}

impl Change {
    fn local(result: ResultRecord, version: u64, invalidation: Option<&'static str>) -> Self {
        Self {
            plan: None,
            version,
            result,
            invalidation,
        }
    }
}

#[implements("FR-312-AC-6")]
fn invalidation(selection: &Selection) -> Option<&'static str> {
    match selection.guard.as_str() {
        "DepthCurrent" if selection.row.starts_with("M70-T14") => Some("plan-replacement"),
        "DesignChanges" | "HoldRequested" => Some("assessment-held"),
        "DecideRejected" | "BoundFailure" => Some("assessment-rejected"),
        "DecisionSupersedes" | "OriginalRetirement" | "OriginalReviewSupersedes" => {
            Some("retirement-captured")
        }
        "BoardFindingObservation" => Some("finding-changed"),
        "QualificationObservation" => Some("qualification-changed"),
        "EligiblePartial" if selection.row == "M70-T09-Enough" => Some("coverage-lost"),
        _ => None,
    }
}

fn prepare_admission(state: &Snapshot, query: &Locator, cut: &Cut) -> Result<Change, reducer::Rejection> {
    let live = state.live(&query.subject);
    let conflict = || reducer::refuse("M70-T23/current-plan");
        let (plan, selected) = reducer::admission(cut)?;
        if state.fenced(&query.subject) {
            return Err(reducer::refuse("M70/withdrawal-fence"));
        }
        if let Some(existing) = live {
            if existing.scope != cut.scope {
                return Err(conflict());
            }
            return Ok(Change::local(
                ResultRecord::DuplicatePlan(existing.key.clone()),
                existing.version,
                None,
            ));
        }
        if query.expected_version != 0 || state.history.iter().any(|r| r.cut.plan == plan.key) {
            return Err(conflict());
        }
        let prior = state
            .plans
            .iter()
            .rev()
            .find(|p| p.scope.subject == query.subject && p.phase == Phase::Accepted);
        Ok(Change {
            plan: Some((None, plan)),
            version: prior.map_or(0, |p| p.version),
            result: ResultRecord::Transition(selected),
            invalidation: prior.map(|_| "admission-replacement"),
        })
}

#[implements("FR-312-AC-1", "FR-312-AC-3", "FR-312-AC-5")]
fn prepare(state: &Snapshot, query: &Locator, cut: &Cut) -> Result<Change, reducer::Rejection> {
    let live = state.live(&query.subject);
    let conflict = || reducer::refuse("M70-T23/current-plan");
    if matches!(cut.kind.as_str(), "E015" | "E016" | "E189") {
        return prepare_admission(state,query,cut);
    }
    if cut.kind == "E331" {
        if cut.grant.actor != Actor::SourceReader
            || !matches!(cut.observation.as_ref(),Some(Observation::Retirement(id,reason)) if id==&cut.original && coordinate(reason))
        {
            return Err(reducer::refuse("M70/E331-original"));
        }
        let Some(plan) = live else {
            if query.expected_version != 0 || cut.plan != cut.id {
                return Err(conflict());
            }
            return Ok(Change::local(
                ResultRecord::NoMatch(cut.id.clone()),
                0,
                Some("withdrawal-fence"),
            ));
        };
        if plan.version != query.expected_version || plan.scope != cut.scope || cut.plan != plan.key
        {
            return Err(conflict());
        }
        if let Some(existing) = &plan.retirement {
            return Ok(Change::local(
                ResultRecord::BoundWithdrawal(existing.first.clone()),
                plan.version,
                Some("withdrawal-fence"),
            ));
        }
    }
    let plan = if cut.kind == "E280" && cut.predecessor.is_some() {
        live
    } else {
        state.plan(&cut.plan)
    }
    .ok_or_else(conflict)?;
    if plan.version != query.expected_version || plan.scope != cut.scope {
        return Err(conflict());
    }
    if cut.kind == "M70-ScopedReadback"
        && matches!(&cut.observation, Some(Observation::Retirement(..)))
    {
        return Err(reducer::refuse("M02/original-retirement"));
    }
    if cut.kind == "M70-ScopedReadback"
        && plan.phase == Phase::Accepted
        && cut.grant.actor == Actor::SourceReader
        && let Some(Observation::Source(id, receipt)) = &cut.observation
        && id == &cut.original
    {
        if !qualification::loss(plan, cut, &receipt.kind) {
            return Err(conflict());
        }
        return Ok(Change::local(
            ResultRecord::Invalidated(plan.key.clone()),
            plan.version,
            Some("current-use-lost"),
        ));
    }
    let mut normalized;
    let input = if matches!(cut.kind.as_str(), "E331" | "E020") {
        normalized = cut.clone();
        normalized.kind = "M70-ScopedReadback".into();
        &normalized
    } else {
        cut
    };
    let (next, selected) = reducer::transition(plan, input, query.expected_version, fresh())?;
    if next.key != plan.key && state.history.iter().any(|r| r.cut.plan == next.key) {
        return Err(conflict());
    }
    let invalidation = invalidation(&selected);
    Ok(Change {
        plan: Some((Some(plan.key.clone()), next)),
        version: plan.version,
        result: ResultRecord::Transition(selected),
        invalidation,
    })
}

impl Writer<'_> {
    #[implements("FR-312-AC-6")]
    fn pend(
        &self,
        guard: &Guard<'_>,
        state: &mut Snapshot,
        cut: &Cut,
        previous: u64,
        reason: &'static str,
    ) -> Result<OriginalGroupPermissionDisposition, CoreError> {
        let subject = &cut.scope.subject;
        let domain = self
            .sources
            .domain(subject, previous)
            .filter(|d| d.source_authority == self.authority)
            .ok_or_else(|| failure("M31/unsupported-enrollment"))?;
        let invalidation_bytes =
            canonical_json(&(subject, &cut.plan, previous, &cut.original, reason))?.into_bytes();
        if !state.intents.iter().any(|i| i.original == cut.original) {
            let operation = Reference {
                issuer: QUOIN.into(),
                kind: "invalidation".into(),
                issued_id: fresh().event_id,
            };
            let request = PendSourcePermissionDomain {
                operation: operation.clone(),
                domain: domain.clone(),
                previous_owner_revision: previous.to_string(),
                reason: reason.into(),
                invalidation: OriginalEvidence {
                    source: Coordinate {
                        subject: operation,
                        revision: previous.to_string(),
                    },
                    bytes: invalidation_bytes.clone(),
                },
                causal_input: OriginalEvidence {
                    source: Coordinate {
                        subject: Reference {
                            kind: "event".into(),
                            issuer: cut.original.issuer.clone(),
                            issued_id: cut.original.event_id.clone(),
                        },
                        revision: cut.plan.revision.clone(),
                    },
                    bytes: cut.bytes.clone(),
                },
            };
            let canonical =
                codec::encode(&request).map_err(|_| failure("M31/invalid-original-request"))?;
            state.intents.push(Intent {
                subject: subject.clone(),
                original: cut.original.clone(),
                request,
                canonical,
            });
            guard.publish(self, state)?;
        }
        let intent = state
            .intents
            .iter()
            .find(|i| {
                i.subject == *subject
                    && i.original == cut.original
                    && i.request.reason == reason
                    && i.request.previous_owner_revision == previous.to_string()
                    && i.request.causal_input.bytes == cut.bytes
                    && i.request.invalidation.bytes == invalidation_bytes
                    && i.request.domain == domain
            })
            .ok_or_else(|| failure("M31/changed-intent"))?;
        #[cfg(unix)]
        {
            let deadline = Instant::now()
                .checked_add(self.timeout)
                .ok_or_else(|| failure("M31/exchange-budget"))?;
            let original = permission::require_original(
                |until| self.sources.open(&domain, until),
                deadline,
                &domain,
                &intent.request,
                &intent.canonical,
            )
            .map_err(|error| {
                failure("M31/original-unconfirmed").with_context("condition", error.code.as_str())
            })?;
            if self.sources.domain(subject, previous).as_ref() != Some(&domain) {
                return Err(failure("M31/enrollment-changed"));
            }
            Ok(original)
        }
        #[cfg(not(unix))]
        {
            let _ = intent;
            Err(failure("M31/unsupported-transport"))
        }
    }
}
#[cfg(all(test, unix))]
pub(in crate::runtime) mod tests;
