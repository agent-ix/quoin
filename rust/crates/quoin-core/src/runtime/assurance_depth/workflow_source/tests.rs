// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    reason = "assertions report the exact boundary"
)]

use super::*;
use crate::ops::assurance_depth::model::{Actor, EventId};
use crate::ops::assurance_depth::tests::{c, local};
use crate::runtime::assurance_depth::tests::{agreed, candidate, locator};
use crate::runtime::production::{AssessmentEnrollment, dispatch_with_owner_callbacks};
use ix_trace_rs::trace;
use std::cell::Cell as Counter;

/// Records which enrolled relations reach the owner, and holds no fence.
#[derive(Default)]
struct Custody {
    reads: Counter<usize>,
}

impl WorkflowReadCustody for Custody {
    fn hold_assurance_read<'a>(
        &'a self,
        _: &MethodRelation,
        _: &Request,
        _: &M71OriginalReceipt,
        _: &FlowProof,
    ) -> Option<Box<dyn Fence + 'a>> {
        self.reads.set(self.reads.get() + 1);
        None
    }
}

const GATE: &str = "evt_0123e456-e89b-12d3-a456-426614174000";

fn relation(cut: &Cut) -> MethodRelation {
    MethodRelation {
        plan: cut.plan.clone(),
        scope: Box::new(cut.scope.clone()),
        method: c("method"),
        invocation: "invocation-1".into(),
        definition_id: "definition-1".into(),
        definition_hash: "hash-1".into(),
    }
}

fn peer(cut: &Cut) -> Peer {
    let gate = EventId {
        issuer: "ix-flow".into(),
        event_id: GATE.into(),
    };
    let receipt = Reference {
        kind: "workflow".into(),
        issuer: "ix-flow".into(),
        issued_id: GATE.into(),
    };
    Peer::WorkflowBound(
        cut.plan.clone(),
        Box::new(cut.scope.clone()),
        c("method"),
        c("run"),
        gate,
        receipt,
        "invocation-1".into(),
        "hash-1".into(),
    )
}

#[test]
#[trace("FR-312-AC-2")]
fn only_the_one_enrolled_relation_reaches_the_read_owner() {
    let cut = candidate();
    let request = Request {
        run: "demo".into(),
        key: "request/1".into(),
        revision: 1,
        gate: None,
        command: Command::Read,
    };
    let admission = M71OriginalReceipt {
        id: "evt_admission".into(),
        kind: "workflow".into(),
        issuer: "ix-flow".into(),
        event_kind: "E284".into(),
        schema_version: "1".into(),
        hash: "hash".into(),
        subject_id: "demo".into(),
        subject_revision: 0,
        case_revision: None,
        assignment_epoch: None,
        correlation_id: "invocation-1".into(),
        effect_intent_kind: "effect_intent".into(),
        effect_intent_issuer: "Board".into(),
        effect_intent_id: "invocation-1".into(),
        definition_id: "definition-1".into(),
        definition_hash: "hash-1".into(),
        canonical_bytes: vec![1],
    };
    let gate = FlowProof {
        authority: "ix-flow".into(),
        reference: GATE.into(),
    };
    let reads = |relations: &[MethodRelation]| {
        let custody = Custody::default();
        let enrolled = EnrolledWorkflow {
            relations,
            custody: &custody,
        };
        assert!(
            enrolled
                .hold(&request, &admission, &gate, &peer(&cut))
                .is_none()
        );
        custody.reads.get()
    };
    let exact = relation(&cut);
    assert_eq!(reads(std::slice::from_ref(&exact)), 1);

    let mut method = exact.clone();
    method.method = c("other-method");
    let mut plan = exact.clone();
    plan.plan = c("other-plan");
    let mut scope = exact.clone();
    scope.scope.pins.push(cut.plan.subject.clone());
    let mut invocation = exact.clone();
    invocation.invocation = "invocation-2".into();
    let mut definition = exact.clone();
    definition.definition_id = "definition-2".into();
    let mut hash = exact.clone();
    hash.definition_hash = "hash-2".into();
    for wrong in [method, plan, scope, invocation, definition, hash] {
        assert_eq!(reads(&[wrong]), 0);
    }
    assert_eq!(reads(&[]), 0);
    assert_eq!(reads(&[exact.clone(), exact]), 0);
}

#[test]
#[trace("FR-312-AC-2")]
fn production_dispatch_refuses_a_workflow_gate_flow_does_not_hold() {
    let mut cut = candidate();
    let lab = agreed(&mut cut);
    local(&mut cut, "M70-ScopedReadback", 40, Actor::SourceReader);
    let bound = peer(&cut);
    let Peer::WorkflowBound(_, _, _, _, gate, receipt, _, _) = &bound else {
        unreachable!("workflow peer");
    };
    cut.observation = Some(Observation::Source(gate.clone(), receipt.clone()));
    cut.bytes = canonical_json(&bound).unwrap().into_bytes();
    lab.replace(cut.clone());

    let flow_home = tempfile::tempdir().expect("temporary Flow Runner root");
    let flow = Runner::new(flow_home.path().to_owned(), std::path::Path::new("."));
    let custody = Custody::default();
    let relations = [relation(&cut)];
    let writer = lab.writer();
    let enrollment = AssessmentEnrollment {
        uid: writer.uid,
        store: writer.store,
        model: writer.model,
        common: writer.common,
        program: writer.program.clone(),
        authority: writer.authority.clone(),
        quoin_sources: &lab,
        #[cfg(target_os = "linux")]
        runtime_permission: None,
        workflow: Some(EnrolledWorkflow {
            relations: &relations,
            custody: &custody,
        }),
        design_enrollment: None,
        timeout: std::time::Duration::from_secs(5),
    };
    let before = lab.state_json();
    let error = dispatch_with_owner_callbacks(
        "assurance_depth.submit",
        &serde_json::to_value(locator(&cut, 3)).unwrap(),
        &crate::runtime::RuntimeSettings::default(),
        &flow_home.path().join("m02-enrollment.json"),
        None,
        Some(&flow),
        None,
        &enrollment,
    )
    .expect_err("an unrecorded Flow gate must refuse");
    assert_eq!(error.message.as_ref(), "M70/workflow-owner-unavailable");
    assert_eq!(custody.reads.get(), 0);
    assert_eq!(lab.state_json(), before);
}
