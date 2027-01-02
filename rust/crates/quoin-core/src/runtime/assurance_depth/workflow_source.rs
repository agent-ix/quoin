// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Fenced M71 workflow readback for M70's real source owner.

use super::{
    Bound, CoreError, Cut, DutyResult, EffectResult, FrozenRequest, Issuance, Locator, Observation,
    Peer, PriorPlan, Reference, SourcePermissionDomain, Sources, Subject, WorkflowAdmission,
    WorkflowEnrollment as MethodRelation,
};
use crate::ops::assurance_depth::model::Coordinate;
use crate::protocol::canonical_json;
use ix_factory_contracts::{
    error::ContractError,
    permission::{
        OriginalGroupPermissionDisposition, PendSourcePermissionDomain,
        ReadOriginalGroupPermissionDisposition,
    },
};
use ix_flow::{
    runner::Runner,
    workflow::{
        AssuranceEvent, AssuranceReadCut, Command, Consumer, Fence, M70AssuranceEnrollment,
        M71OriginalReceipt, Proof as FlowProof, Reply, Request,
    },
};
use ix_trace_rs::implements;
use std::cell::RefCell;
use std::time::Instant;

/// In-process request tying Flow's exact M72 gate proof to the M70 input
/// identity that selected it. Flow treats this value as opaque; M70 validates
/// the identity and workflow bindings inside the held Flow read callback.
struct WorkflowReadQuery {
    locator: Locator,
    peer: Peer,
}

/// The embedding service's held Flow read authority for one enrolled relation.
pub trait WorkflowReadCustody {
    /// Authenticate the current reader of this exact Flow original and hold the
    /// owner fence until the returned guard drops. `None` refuses the read.
    fn hold_assurance_read<'a>(
        &'a self,
        relation: &MethodRelation,
        request: &Request,
        admission: &M71OriginalReceipt,
        gate: &FlowProof,
    ) -> Option<Box<dyn Fence + 'a>>;
}

/// Relations the embedding service enrolled independently of any request.
#[derive(Clone, Copy)]
pub struct EnrolledWorkflow<'a> {
    /// Plan, scope and required method to one M71 invocation and definition.
    pub relations: &'a [MethodRelation],
    /// Holder of the Flow read fence for a matched relation.
    pub custody: &'a dyn WorkflowReadCustody,
}

struct WorkflowEnrollment<'a> {
    sources: &'a dyn Sources,
    enrolled: Option<EnrolledWorkflow<'a>>,
    locator: &'a Locator,
    original: &'a Cut,
    definition_id: RefCell<Option<String>>,
}

impl M70AssuranceEnrollment<WorkflowReadQuery> for WorkflowEnrollment<'_> {
    fn acquire_current_enrollment<'a>(
        &'a self,
        request: &Request,
        admission: &M71OriginalReceipt,
        gate: &FlowProof,
        query: &WorkflowReadQuery,
    ) -> Option<Box<dyn Fence + 'a>> {
        if query.locator.original != self.locator.original {
            return None;
        }
        let (definition_id, fence) = if let Some(enrolled) = self.enrolled {
            enrolled.hold(request, admission, gate, &query.peer)?
        } else {
            let owner = self.sources.workflow_assurance_enrollment(
                self.locator,
                self.original,
                &query.peer,
                request,
                admission,
                gate,
            )?;
            (owner.definition_id, owner.fence)
        };
        if definition_id.is_empty() {
            return None;
        }
        *self.definition_id.borrow_mut() = Some(definition_id);
        Some(fence)
    }
}

impl<'a> EnrolledWorkflow<'a> {
    /// Require exactly one relation for the assessed method that names the
    /// invocation and definition Flow resolved, then hold the owner's fence.
    #[implements("FR-312-AC-2", "FR-312-AC-5")]
    fn hold(
        self,
        request: &Request,
        admission: &M71OriginalReceipt,
        gate: &FlowProof,
        peer: &Peer,
    ) -> Option<(String, Box<dyn Fence + 'a>)> {
        let Peer::WorkflowBound(plan, scope, method, _, _, _, invocation, _) = peer else {
            return None;
        };
        let mut matching = self.relations.iter().filter(|relation| {
            relation.plan == *plan && relation.scope == *scope && relation.method == *method
        });
        let relation = matching.next()?;
        if matching.next().is_some()
            || relation.invocation != *invocation
            || relation.invocation != admission.correlation_id
            || relation.definition_id != admission.definition_id
            || relation.definition_hash != admission.definition_hash
        {
            return None;
        }
        let fence = self
            .custody
            .hold_assurance_read(relation, request, admission, gate)?;
        Some((relation.definition_id.clone(), fence))
    }
}

/// Adds the real ix-flow M71 owner read to an existing authenticated M70 source.
///
/// The wrapped source continues to own every non-workflow M70 read. For an
/// original workflow observation, this adapter resolves the exact M72 event
/// named by the authenticated M70 cut and holds Flow's owner fence until the
/// wrapped M70 callback has accepted and durably published its result.
pub struct WorkflowSources<'a> {
    inner: &'a dyn Sources,
    flow: Option<&'a Runner>,
    enrolled: Option<EnrolledWorkflow<'a>>,
}

impl<'a> WorkflowSources<'a> {
    /// Compose an existing deployment M70 source with its authenticated Flow owner.
    #[must_use]
    pub const fn new(inner: &'a dyn Sources, flow: &'a Runner) -> Self {
        Self {
            inner,
            flow: Some(flow),
            enrolled: None,
        }
    }

    /// Take the method relation from the service's enrollment, not the wrapped source.
    #[must_use]
    pub const fn with_enrollment(mut self, enrolled: EnrolledWorkflow<'a>) -> Self {
        self.enrolled = Some(enrolled);
        self
    }

    /// Keep workflow observations refusing until the deployment supplies the
    /// Flow-owned runner with its authenticated owner boundary.
    #[must_use]
    #[implements("FR-312-AC-2", "FR-312-AC-5")]
    pub const fn refusing(inner: &'a dyn Sources) -> Self {
        Self {
            inner,
            flow: None,
            enrolled: None,
        }
    }
}

impl Sources for WorkflowSources<'_> {
    fn compare(
        &self,
        query: &Locator,
        visit: &mut dyn FnMut(&Cut) -> Result<(), CoreError>,
    ) -> Result<(), CoreError> {
        self.inner.compare(query, visit)
    }

    fn domain(
        &self,
        subject: &Subject,
        prior: Option<&PriorPlan>,
    ) -> Option<SourcePermissionDomain> {
        self.inner.domain(subject, prior)
    }

    fn commit_time(&self, clock: &Reference) -> Option<String> {
        self.inner.commit_time(clock)
    }

    fn issuance(&self, request: &Coordinate) -> Option<Issuance> {
        self.inner.issuance(request)
    }

    fn duty_custody(&self, key: &FrozenRequest) -> Option<Bound<DutyResult>> {
        self.inner.duty_custody(key)
    }

    fn effect_custody(&self, key: &FrozenRequest) -> Option<Bound<EffectResult>> {
        self.inner.effect_custody(key)
    }

    fn peer(&self, query: &Locator, original: &Cut) -> Option<Peer> {
        self.inner.peer(query, original)
    }

    #[implements("FR-312-AC-2", "FR-312-AC-5")]
    fn with_peer(
        &self,
        query: &Locator,
        original: &Cut,
        visit: &mut dyn FnMut(Option<Peer>) -> Result<(), CoreError>,
    ) -> Result<(), CoreError> {
        let Some((event, source_reference)) = workflow_observation(original)? else {
            return self.inner.with_peer(query, original, visit);
        };
        let expected: Peer = serde_json::from_slice(&original.bytes)
            .map_err(|_| super::failure("M70/workflow-source-record"))?;
        let Peer::WorkflowBound(
            plan,
            scope,
            _method,
            _,
            expected_gate,
            receipt,
            expected_invocation,
            expected_definition_hash,
        ) = &expected
        else {
            return Err(super::failure("M70/workflow-source-record"));
        };
        if canonical_json(&expected)?.as_bytes() != original.bytes.as_slice()
            || query.original != original.original
            || plan != &original.plan
            || scope.as_ref() != &original.scope
            || expected_invocation.is_empty()
            || expected_definition_hash.is_empty()
            || expected_gate != event
            || receipt != source_reference
            || receipt.kind != "workflow"
            || receipt.issuer != event.issuer
            || receipt.issued_id != event.event_id
            || event.issuer != "ix-flow"
        {
            return Err(super::failure("M70/workflow-source-binding"));
        }
        let flow = self
            .flow
            .ok_or_else(|| super::failure("M70/Flow-owner-unavailable"))?;
        let flow_original = FlowProof {
            authority: event.issuer.clone(),
            reference: event.event_id.clone(),
        };
        let read_query = WorkflowReadQuery {
            locator: query.clone(),
            peer: expected,
        };
        let enrollment = WorkflowEnrollment {
            sources: self.inner,
            enrolled: self.enrolled,
            locator: query,
            original,
            definition_id: RefCell::new(None),
        };
        let result = flow.with_assurance_readback(
            &flow_original,
            &read_query,
            &enrollment,
            |flow_cut: &AssuranceReadCut,
             reply: &Reply,
             query,
             assurance_event: &AssuranceEvent| {
                let expected = &query.peer;
                let Peer::WorkflowBound(
                    plan,
                    scope,
                    method,
                    expected_run,
                    expected_gate,
                    receipt,
                    expected_invocation,
                    expected_definition_hash,
                ) = expected
                else {
                    return Err(super::failure("M70/workflow-source-record"));
                };
                let enrolled_definition_id = enrollment
                    .definition_id
                    .borrow()
                    .clone()
                    .ok_or_else(|| super::failure("M70/workflow-enrollment-unavailable"))?;
                let run_id = &flow_cut.original.run;
                let Some(reply_run) = reply.instance.get("id").and_then(serde_json::Value::as_str)
                else {
                    return Err(super::failure("M70/workflow-run"));
                };
                let Some(revision) = reply
                    .instance
                    .get("stateVersion")
                    .and_then(serde_json::Value::as_u64)
                else {
                    return Err(super::failure("M70/workflow-run"));
                };
                let run = Coordinate {
                    subject: Reference {
                        kind: "workflow_run".into(),
                        issuer: "ix-flow".into(),
                        issued_id: run_id.clone(),
                    },
                    revision: revision.to_string(),
                };
                let admission = &assurance_event.admission;
                if flow_cut.original.command != Command::Read
                    || !matches!(&flow_cut.consumer, Consumer::Assurance)
                    || !flow_cut.read
                    || flow_cut.read_token
                    || flow_cut.invocation != *expected_invocation
                    || flow_cut.definition_hash != *expected_definition_hash
                    || flow_cut.invocation.is_empty()
                    || flow_cut.definition_hash.is_empty()
                    || reply_run != run_id
                    || flow_cut.original.revision != revision
                    || (assurance_event.event_kind != "E287"
                        && assurance_event.event_kind != "E288")
                    || assurance_event.id != expected_gate.event_id
                    || !assurance_event
                        .subject_id
                        .strip_prefix(&format!("{reply_run}/"))
                        .and_then(|generation| generation.parse::<u64>().ok())
                        .is_some_and(|generation| generation > 0)
                    || admission.event_kind != "E284"
                    || admission.issuer != "ix-flow"
                    || admission.subject_id != reply_run
                    || admission.correlation_id != *expected_invocation
                    || admission.definition_id != enrolled_definition_id
                    || admission.definition_hash != *expected_definition_hash
                    || admission.subject_revision > revision
                    || admission.effect_intent_kind != "effect_intent"
                    || admission.effect_intent_issuer != "Board"
                    || admission.effect_intent_id != *expected_invocation
                    || expected_run != &run
                    || expected_gate != event
                    || receipt != source_reference
                    || plan != &original.plan
                    || scope.as_ref() != &original.scope
                {
                    return Err(super::failure("M70/workflow-source-binding"));
                }
                visit(Some(Peer::WorkflowAssured(
                    plan.clone(),
                    scope.clone(),
                    method.clone(),
                    run,
                    event.clone(),
                    receipt.clone(),
                    expected_invocation.clone(),
                    expected_definition_hash.clone(),
                    enrolled_definition_id,
                    Box::new(WorkflowAdmission {
                        id: admission.id.clone(),
                        kind: admission.kind.clone(),
                        issuer: admission.issuer.clone(),
                        event_kind: admission.event_kind.clone(),
                        schema_version: admission.schema_version.clone(),
                        hash: admission.hash.clone(),
                        subject_id: admission.subject_id.clone(),
                        subject_revision: admission.subject_revision,
                        case_revision: admission.case_revision.clone(),
                        assignment_epoch: admission.assignment_epoch,
                        correlation_id: admission.correlation_id.clone(),
                        effect_intent_kind: admission.effect_intent_kind.clone(),
                        effect_intent_issuer: admission.effect_intent_issuer.clone(),
                        effect_intent_id: admission.effect_intent_id.clone(),
                        definition_id: admission.definition_id.clone(),
                        definition_hash: admission.definition_hash.clone(),
                        canonical_bytes: admission.canonical_bytes.clone(),
                    }),
                )))
            },
        );
        result.map_err(|_| super::failure("M70/workflow-owner-unavailable"))?
    }

    fn permission_custody(
        &self,
        request: &ReadOriginalGroupPermissionDisposition,
        deadline: Instant,
    ) -> Result<OriginalGroupPermissionDisposition, ContractError> {
        self.inner.permission_custody(request, deadline)
    }

    fn permission_pend_and_read(
        &self,
        request: &PendSourcePermissionDomain,
        deadline: Instant,
    ) -> Option<Result<OriginalGroupPermissionDisposition, ContractError>> {
        self.inner.permission_pend_and_read(request, deadline)
    }

    fn permission_lookup_original(
        &self,
        request: &PendSourcePermissionDomain,
        deadline: Instant,
    ) -> Option<Result<Option<OriginalGroupPermissionDisposition>, ContractError>> {
        self.inner.permission_lookup_original(request, deadline)
    }

    #[cfg(unix)]
    fn open(
        &self,
        domain: &SourcePermissionDomain,
        deadline: Instant,
    ) -> Result<std::os::unix::net::UnixStream, ContractError> {
        self.inner.open(domain, deadline)
    }
}

fn workflow_observation(
    cut: &Cut,
) -> Result<Option<(&crate::ops::assurance_depth::model::EventId, &Reference)>, CoreError> {
    if cut.kind != "M70-ScopedReadback" {
        return Ok(None);
    }
    match &cut.observation {
        Some(Observation::Source(event, receipt)) if receipt.kind == "workflow" => {
            Ok(Some((event, receipt)))
        }
        _ => Ok(None),
    }
}

#[cfg(all(test, unix))]
#[path = "workflow_source/tests.rs"]
mod tests;
