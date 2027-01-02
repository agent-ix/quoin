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
        OriginalGroupPermissionDisposition, PendSourcePermissionDomain,
        ReadOriginalGroupPermissionDisposition, SourcePermissionDomain,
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
        Actor, Basis, Bound, Coordinate, Current, Cut, Deadline, Duty, DutyResult, EffectResult,
        EventId, FrozenRequest, Grant, Issuance, Latest, Observation, Outcome, Peer, Policy,
        Principal, Proof, Reference, RequiredMethod, RetirementSource, Revision, Run, Scope,
        Settlement, Subject, Watch, WorkflowAdmission, WorkflowEnrollment,
    },
};
mod enrolled_source;
mod joins;
#[cfg(unix)]
mod permission;
#[cfg(target_os = "linux")]
mod runtime_permission;
mod store;
mod workflow_source;

pub use enrolled_source::EnrolledPermissionSources;
#[cfg(target_os = "linux")]
pub use runtime_permission::{RuntimePermissionCaller, RuntimePermissionCustody};
pub use workflow_source::WorkflowSources;

/// Authenticated M70 enrollment result held through a Flow assurance read.
/// The definition ID comes from the same owner comparison as the fence.
pub struct WorkflowAssuranceOwner<'a> {
    /// Exact current M70 workflow-definition identity.
    pub definition_id: String,
    /// M70 owner boundary retained through the Flow visitor.
    pub fence: Box<dyn ix_flow::workflow::Fence + 'a>,
}

/// One guarded source selection for a Runtime invalidation.
#[derive(Clone, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct PriorPlan {
    /// The exact owning plan, even if later plans share its protected version.
    pub key: Coordinate,
    /// Protected version of this plan at the comparison.
    pub version: u64,
}

impl PriorPlan {
    #[implements("FR-312-AC-6")]
    fn matches(&self, plan: &Plan) -> bool {
        self.key == plan.key && self.version == plan.version
    }
}

impl From<&Plan> for PriorPlan {
    fn from(plan: &Plan) -> Self {
        Self {
            key: plan.key.clone(),
            version: plan.version,
        }
    }
}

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

    /// Resolve the enrolled source family for this exact prior plan. Only a
    /// subject with no prior plan uses the unversioned admission namespace.
    /// Unsupported topology or expiration must return None.
    fn domain(
        &self,
        subject: &Subject,
        prior: Option<&PriorPlan>,
    ) -> Option<SourcePermissionDomain>;

    /// Read a qualified commit clock under the protected writer lock.
    fn commit_time(&self, _clock: &Reference) -> Option<String> {
        None
    }

    /// Resolve a fresh M68 issuance grant at both reserved indexes.
    fn issuance(&self, _request: &Coordinate) -> Option<Issuance> {
        None
    }

    /// Read the authoritative M68 terminal disposition. Closed includes
    /// independent acceptance or waiver, terminal clock and final custody.
    /// `NeverAdmitted` requires permanent no-application and complete absence
    /// at both original indexes under the same native reservation fence.
    fn duty_custody(&self, _key: &FrozenRequest) -> Option<Bound<DutyResult>> {
        None
    }

    /// Resolve the actual M31 conflict key, intent, attempt, arguments and
    /// target to the original terminal receipt or accepted custody.
    fn effect_custody(&self, _key: &FrozenRequest) -> Option<Bound<EffectResult>> {
        None
    }

    /// Read the independent M45/M02, M68/Scheduler or M71 records for this
    /// original in the same protected comparison. The authenticated M70
    /// original cut supplies the exact plan, scope and method being assessed.
    /// For a workflow join, use the EventId in its `Observation::Source` as
    /// the M72 original; `Locator::original` is the separate M70 input
    /// identity. Use the actual owner codecs.
    fn peer(&self, _query: &Locator, _original: &Cut) -> Option<Peer> {
        None
    }

    /// Resolve the independently enrolled M70-to-M71 invocation binding.
    /// Implementations must read it from the protected owner enrollment, not
    /// from the workflow fields embedded in the assessment's source bytes.
    fn workflow_enrollment(
        &self,
        _plan: &Coordinate,
        _scope: &Scope,
        _method: &Coordinate,
    ) -> Option<WorkflowEnrollment> {
        None
    }

    /// Acquire the authenticated M70 enrollment fence for Flow's exact
    /// assurance read. Implementations must bind the current M70 locator,
    /// source original, plan, scope, and required method to this Flow request,
    /// admission, and gate before returning the held owner fence. A copied
    /// enrollment value is not sufficient. The default refuses the read.
    fn workflow_assurance_enrollment<'a>(
        &'a self,
        _query: &Locator,
        _original: &Cut,
        _peer: &Peer,
        _request: &ix_flow::workflow::Request,
        _admission: &ix_flow::workflow::M71OriginalReceipt,
        _gate: &ix_flow::workflow::Proof,
    ) -> Option<WorkflowAssuranceOwner<'a>> {
        None
    }

    /// Allow a peer owner with a callback boundary, such as M71, to hold its
    /// fence through the entire M70 acceptance and publication callback. For
    /// M71, resolve the observed M72 EventId from `original.observation`; do
    /// not use `query.original`, which names the M70 readback input. The
    /// default adapts the existing one-shot readbacks above.
    ///
    /// # Errors
    /// Propagates owner unavailability or the M70 callback failure.
    fn with_peer(
        &self,
        query: &Locator,
        original: &Cut,
        visit: &mut dyn FnMut(Option<Peer>) -> Result<(), CoreError>,
    ) -> Result<(), CoreError> {
        visit(self.peer(query, original))
    }

    /// Resolve Runtime's original from independent native custody in the
    /// enrolled tenant and namespace. The candidate receipt is never an input.
    ///
    /// # Errors
    /// Unqualified deployment, clock or namespace must hold publication.
    fn permission_custody(
        &self,
        _: &ReadOriginalGroupPermissionDisposition,
        _: Instant,
    ) -> Result<OriginalGroupPermissionDisposition, ix_factory_contracts::error::ContractError>
    {
        use ix_factory_contracts::error::{ContractError, ErrorCode};
        Err(ContractError::new(
            ErrorCode::UnsupportedBoundary,
            "native permission custody unavailable",
        ))
    }

    /// Handle a source pend and original read through an authenticated in-process Runtime
    /// owner when the embedding service has installed one. `None` keeps the existing
    /// authenticated private-channel path in use.
    fn permission_pend_and_read(
        &self,
        _: &PendSourcePermissionDomain,
        _: Instant,
    ) -> Option<
        Result<OriginalGroupPermissionDisposition, ix_factory_contracts::error::ContractError>,
    > {
        None
    }

    /// Look up a pending request in Runtime custody without changing it.
    /// `Some(Ok(None))` is Runtime's authoritative NoRecord; transport and
    /// authority failures remain errors and cannot authorize a new pend.
    #[implements("FR-312-AC-6")]
    fn permission_lookup_original(
        &self,
        _: &PendSourcePermissionDomain,
        _: Instant,
    ) -> Option<
        Result<
            Option<OriginalGroupPermissionDisposition>,
            ix_factory_contracts::error::ContractError,
        >,
    > {
        None
    }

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
        let mut reply = None;
        self.sources.with_peer(query, cut, &mut |peer| {
            if reply.is_some() {
                return Err(failure("M70/repeated-peer-comparison"));
            }
            reply = Some(self.apply_with_peer(query, cut, &guard, &mut state, peer)?);
            Ok(())
        })?;
        reply.ok_or_else(|| failure("M70/peer-comparison-unavailable"))
    }

    #[implements("FR-312-AC-3", "FR-312-AC-6")]
    fn apply_with_peer(
        &self,
        query: &Locator,
        original: &Cut,
        guard: &Guard<'_>,
        state: &mut Snapshot,
        peer: Option<Peer>,
    ) -> Result<Response, CoreError> {
        if let Some(key) = operation(original)
            && state
                .history
                .iter()
                .any(|record| operation(&record.cut).as_ref() == Some(&key))
        {
            return Err(failure("M70-T23/operation-reused"));
        }
        self.verify_design(original)?;
        let mut resolved = original.clone();
        self.resolve(query, &mut resolved, peer)?;
        let cut = &resolved;
        let (mut planned, permission) =
            if let Some(intent) = state.intents.iter().find(|i| i.subject == query.subject) {
                self.recover(state, query, cut, intent)?
            } else {
                let planned = match prepare(state, query, cut) {
                    Ok(value) => value,
                    Err(rejection) => return response(&rejection),
                };
                if let Some(reason) = planned.invalidation {
                    self.stage(guard, state, cut, planned.prior, reason)?;
                    let intent = state
                        .intents
                        .last()
                        .ok_or_else(|| failure("M31/missing-intent"))?;
                    self.recover(state, query, cut, intent)?
                } else {
                    (planned, None)
                }
            };
        if cut.kind == "E280"
            && planned.invalidation.is_some()
            && let Some((_, next)) = planned.plan.as_mut()
            && let ResultRecord::Transition(selected) = &mut planned.result
        {
            self.sample_clock(&mut resolved);
            next.agreement_deadline = reducer::deadline(
                &resolved,
                resolved
                    .policy
                    .as_ref()
                    .and_then(|p| p.agreement_duration.as_ref()),
            )
            .map_err(|e| failure(e.source))?;
            selected
                .agreement_deadline
                .clone_from(&next.agreement_deadline);
        }
        let cut = &resolved;
        if let ResultRecord::Transition(selection) = &mut planned.result {
            for publication in &mut selection.emitted_events {
                publication.producer_identity = Principal {
                    issuer: self.authority.subject.issuer.clone(),
                    id: self.authority.subject.issued_id.clone(),
                };
                publication.authority_reference = self.authority.clone();
            }
        }
        planned.install(state)?;
        let original = Original {
            cut: cut.clone(),
            result: planned.result,
            permission,
        };
        state.intents.retain(|i| i.original != cut.original);
        let reply = response(&original)?;
        state.history.push(original);
        guard.publish(self, state)?;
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
    prior: Option<PriorPlan>,
    result: ResultRecord,
    invalidation: Option<&'static str>,
}

impl Change {
    #[implements("FR-312-AC-3", "FR-312-AC-6")]
    fn install(&mut self, state: &mut Snapshot) -> Result<(), CoreError> {
        match self.plan.take() {
            Some((Some(key), next)) => {
                let prior = self
                    .prior
                    .as_ref()
                    .filter(|p| p.key == key)
                    .ok_or_else(|| failure("M70-T23/stale-plan"))?;
                let stored = state
                    .plans
                    .iter_mut()
                    .find(|p| prior.matches(p))
                    .ok_or_else(|| failure("M70-T23/stale-plan"))?;
                *stored = next;
            }
            Some((None, next)) => state.plans.push(next),
            None => {}
        }
        Ok(())
    }

    fn local(
        result: ResultRecord,
        prior: Option<PriorPlan>,
        invalidation: Option<&'static str>,
    ) -> Self {
        Self {
            plan: None,
            prior,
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

#[implements("FR-312-AC-1", "FR-312-AC-5")]
fn prepare_admission(
    state: &Snapshot,
    query: &Locator,
    cut: &Cut,
) -> Result<Change, reducer::Rejection> {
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
            Some(existing.into()),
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
        prior: prior.map(PriorPlan::from),
        result: ResultRecord::Transition(Box::new(selected)),
        invalidation: prior.map(|_| "admission-replacement"),
    })
}

#[implements("FR-312-AC-1", "FR-312-AC-3", "FR-312-AC-5")]
fn prepare(state: &Snapshot, query: &Locator, cut: &Cut) -> Result<Change, reducer::Rejection> {
    let live = state.live(&query.subject);
    let conflict = || reducer::refuse("M70-T23/current-plan");
    if matches!(cut.kind.as_str(), "E015" | "E016" | "E189") {
        return prepare_admission(state, query, cut);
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
                state.prior(&query.subject).map(PriorPlan::from),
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
                Some(plan.into()),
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
            Some(plan.into()),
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
        prior: Some(plan.into()),
        result: ResultRecord::Transition(Box::new(selected)),
        invalidation,
    })
}

impl Writer<'_> {
    #[implements("FR-312-AC-5")]
    fn sample_clock(&self, cut: &mut Cut) {
        let duration = cut.policy.as_ref().and_then(|p| match cut.kind.as_str() {
            "E280" => p.agreement_duration.as_ref(),
            "E281" => p.duration.as_ref(),
            _ => None,
        });
        cut.committed_at = duration.and_then(|(_, clock)| {
            self.sources
                .commit_time(clock)
                .map(|time| (clock.clone(), time))
        });
    }

    #[implements("FR-312-AC-2", "FR-312-AC-5")]
    fn resolve(
        &self,
        _query: &Locator,
        cut: &mut Cut,
        peer: Option<Peer>,
    ) -> Result<(), CoreError> {
        self.sample_clock(cut);
        cut.peer = peer;
        if cut.kind == "M70-DecisionEvaluation"
            && let Some(Peer::Retirement(source)) = &cut.peer
            && matches!(source.kind.as_str(), "E020" | "E331")
        {
            let mut original = cut.clone();
            original.original.clone_from(&source.event);
            original.kind.clone_from(&source.kind);
            original.bytes.clone_from(&source.bytes);
            self.verify_design(&original)?;
        }
        if let Some(Observation::Settled(winner, frozen, results)) = &mut cut.observation {
            for receipt in results {
                let key = FrozenRequest {
                    duty: receipt.duty.clone(),
                    winner: winner.clone(),
                    frozen: frozen.clone(),
                };
                receipt.duty_proof = if receipt.duty.deadline.is_some() {
                    self.sources.duty_custody(&key)
                } else {
                    None
                };
                receipt.effect_proof = self.sources.effect_custody(&key);
            }
        }
        Ok(())
    }

    #[implements("FR-312-AC-3", "FR-312-AC-6")]
    fn recover(
        &self,
        state: &Snapshot,
        query: &Locator,
        cut: &Cut,
        intent: &Intent,
    ) -> Result<(Change, Option<OriginalGroupPermissionDisposition>), CoreError> {
        if intent.original != cut.original
            || intent.request.causal_input.bytes != cut.bytes
            || intent.scope != cut.scope
            || intent.plan != cut.plan
            || intent.kind != cut.kind
        {
            return Err(failure("M70/original-pend-unresolved"));
        }
        #[cfg(not(unix))]
        {
            let _ = (state, query);
            Err(failure("M31/unsupported-transport"))
        }
        #[cfg(unix)]
        self.recover_permission(state, query, cut, intent)
    }

    #[cfg(unix)]
    #[implements("FR-312-AC-3", "FR-312-AC-6")]
    fn recover_permission(
        &self,
        state: &Snapshot,
        query: &Locator,
        cut: &Cut,
        intent: &Intent,
    ) -> Result<(Change, Option<OriginalGroupPermissionDisposition>), CoreError> {
        use permission::Lookup;
        let request = &intent.request;
        let enrolled = || self.sources.domain(&intent.subject, intent.prior.as_ref());
        if enrolled().as_ref() != Some(&request.domain) {
            return Err(failure("M31/enrollment-changed"));
        }
        let deadline = self.deadline()?;
        let lookup =
            if let Some(result) = self.sources.permission_lookup_original(request, deadline) {
                match result.map_err(|_| failure("M31/original-unconfirmed"))? {
                    Some(original) => {
                        permission::check_original(
                            |read, until| self.sources.permission_custody(read, until),
                            deadline,
                            &request.domain,
                            request,
                            &intent.canonical,
                            &original,
                        )
                        .map_err(|_| failure("M31/original-unconfirmed"))?;
                        Lookup::Found(Box::new(original))
                    }
                    None => permission::authoritative_absence(
                        &request.domain,
                        request,
                        &intent.canonical,
                        deadline,
                    )
                    .map_err(|_| failure("M31/original-unconfirmed"))?,
                }
            } else {
                permission::read_original(
                    |domain, until| self.sources.open(domain, until),
                    |read, until| self.sources.permission_custody(read, until),
                    deadline,
                    &request.domain,
                    request,
                    &intent.canonical,
                )
                .map_err(|_| failure("M31/original-unconfirmed"))?
            };
        // Only now compare the renewed owner facts. A recovered denial belongs
        // to Runtime even if the requested local change has ceased to apply.
        let planned = match prepare(state, query, cut) {
            Ok(change)
                if change.prior == intent.prior
                    && change.invalidation == Some(request.reason.as_str()) =>
            {
                change
            }
            _ if request.reason == "current-use-lost"
                && state.plan(&cut.plan).is_some_and(|p| {
                    p.version == query.expected_version
                        && intent.prior.as_ref().is_some_and(|prior| prior.matches(p))
                        && qualification::eligible(p, cut).is_ok()
                }) =>
            {
                let receipt = match lookup {
                    Lookup::Found(r) => Some(*r),
                    Lookup::Absent(_) => None,
                };
                if enrolled().as_ref() != Some(&request.domain) {
                    return Err(failure("M31/enrollment-changed"));
                }
                return Ok((
                    Change::local(
                        ResultRecord::Reconciled(Box::new(intent.clone()), receipt.is_some()),
                        intent.prior.clone(),
                        None,
                    ),
                    receipt,
                ));
            }
            _ => return Err(failure("M31/renewed-guard-unqualified")),
        };
        let receipt = match lookup {
            Lookup::Found(r) => *r,
            Lookup::Absent(absent) => {
                if let Some(result) = self.sources.permission_pend_and_read(request, deadline) {
                    // Test diagnostics retain the owner refusal that the production boundary
                    // intentionally normalizes to the stable M31 refusal.
                    #[cfg(test)]
                    let original = result.map_err(|error| {
                        failure("M31/original-unconfirmed")
                            .with_context("runtime_permission_error", error.message.to_string())
                    })?;
                    #[cfg(not(test))]
                    let original = result.map_err(|_| failure("M31/original-unconfirmed"))?;
                    permission::check_original(
                        |read, until| self.sources.permission_custody(read, until),
                        deadline,
                        &request.domain,
                        request,
                        &intent.canonical,
                        &original,
                    )
                    .map_err(|_| failure("M31/original-unconfirmed"))?;
                    original
                } else {
                    permission::pend_absent(
                        absent,
                        |domain, until| self.sources.open(domain, until),
                        |read, until| self.sources.permission_custody(read, until),
                    )
                    .map_err(|_| failure("M31/original-unconfirmed"))?
                }
            }
        };
        if enrolled().as_ref() != Some(&request.domain) {
            return Err(failure("M31/enrollment-changed"));
        }
        Ok((planned, Some(receipt)))
    }

    fn deadline(&self) -> Result<Instant, CoreError> {
        Instant::now()
            .checked_add(self.timeout)
            .ok_or_else(|| failure("M31/exchange-budget"))
    }

    #[implements("FR-312-AC-6")]
    fn stage(
        &self,
        guard: &Guard<'_>,
        state: &mut Snapshot,
        cut: &Cut,
        prior: Option<PriorPlan>,
        reason: &'static str,
    ) -> Result<(), CoreError> {
        let subject = &cut.scope.subject;
        let previous_plan = prior.as_ref().map(|p| &p.key);
        let previous = prior.as_ref().map_or(0, |p| p.version);
        let domain = self
            .sources
            .domain(subject, prior.as_ref())
            .filter(|d| d.source_authority == self.authority)
            .ok_or_else(|| failure("M31/unsupported-enrollment"))?;
        let invalidation_bytes =
            canonical_json(&(subject, &previous_plan, previous, &cut.original, reason))?
                .into_bytes();
        let operation = Reference {
            issuer: QUOIN.into(),
            kind: "invalidation".into(),
            issued_id: fresh().event_id,
        };
        let request = PendSourcePermissionDomain {
            operation: operation.clone(),
            domain,
            previous_owner_revision: previous.to_string(),
            reason: reason.into(),
            invalidation: OriginalEvidence {
                source: Coordinate {
                    subject: operation,
                    revision: previous.to_string(),
                },
                bytes: invalidation_bytes,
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
            prior,
            kind: cut.kind.clone(),
            scope: cut.scope.clone(),
            plan: cut.plan.clone(),
            subject: subject.clone(),
            original: cut.original.clone(),
            request,
            canonical,
        });
        guard.publish(self, state)
    }
}
#[cfg(all(test, unix))]
pub(in crate::runtime) mod tests;
