// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Independent FR-312 conformance witnesses.
#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::unwrap_used,
    reason = "assertions name the exact nonconforming row"
)]

use super::*;
use crate::ops::assurance_depth::tests::{agree, bind_successor, event, propose};
use crate::runtime::assurance_depth::{DutyResult, FrozenRequest, Locator, Settlement};

fn settle_mixed(lab: &Lab, requests: Vec<FrozenRequest>) -> Vec<Settlement> {
    let mut proofs = vec![];
    for request in requests {
        let disposition = if request.duty.deadline.is_some() {
            DutyResult::Closed(
                coordinate("closed", BOARD, "original-duty"),
                r("accepted"),
                r("clock"),
                r("custody"),
            )
        } else {
            DutyResult::LocalOnly
        };
        let proof = Settlement {
            effect: c(&format!("effect-{}", request.duty.plan.revision)),
            duty: request.duty,
            disposition,
            duty_proof: None,
            effect_proof: None,
        };
        lab.settle(request.winner, request.frozen, &proof);
        proofs.push(proof);
    }
    proofs
}

fn withdraw(fixture: &Fixture, declaration: &EventId) -> Cut {
    let withdrawal=fixture.envelope("E331","owner","owner",Some(declaration),
        json!({"occurred_at":DATE,"revision":fixture.revision,"reason":{"code":"cancelled","detail":"original withdrawal"}}));
    let id: EventId = serde_json::from_value(withdrawal["event_id"].clone()).unwrap();
    let pending = fixture
        .call("design_approval.submit", &fixture.append(&withdrawal, 2))
        .unwrap();
    assert_eq!(pending.payload["rejection"]["status"], "unknown");
    let mut retirement = original(fixture, &id);
    retirement.kind = "E331".into();
    retirement.observation = Some(Observation::Retirement(id, c("withdrawal")));
    retirement
}

#[test]
#[ignore = "requires an explicit compatible signature-verify executable"]
#[trace("FR-311-AC-3", "FR-312-AC-4", "FR-312-AC-5", "FR-312-AC-6")]
fn tc_m70_signed_no_match_pends_real_accepted_revision_only_after_delivery() {
    let fixture = Fixture::new();
    let declaration = fixture.specify();
    let mut cut = original(&fixture, &declaration);
    let lab = Lab::new(&cut);
    let mut w = lab.writer();
    w.design_enrollment = Some(&fixture.enrollment);
    lab.submit(&w, &cut, 0, "M70-T01");
    choose(&lab, &w, &mut cut);
    agreement(&lab, &w, &mut cut);
    local(&mut cut, "E282", 23, Actor::EvidenceProducer);
    let receipt = proof(&cut, "review");
    attach(&mut cut, receipt.clone(), "accepted");
    lab.submit(&w, &cut, 3, "M70-T08-Agreed");
    cut.current.receipts = Some(vec![receipt]);
    local(
        &mut cut,
        "M70-DecisionEvaluation",
        24,
        Actor::AssessmentDecider,
    );
    evaluation(&mut cut, "accepted");
    lab.submit(&w, &cut, 4, "M70-T15");
    let mut retirement = withdraw(&fixture, &declaration);
    retirement.plan.clone_from(&retirement.id);
    lab.prior(cut.plan.clone(), 5);
    lab.disconnect(true);
    assert!(
        lab.call(&w, "assurance_depth.submit", &retirement, 0)
            .is_err()
    );
    assert_eq!(
        lab.call(&lab.writer(), "assurance_depth.current", &cut, 5)
            .unwrap()["verdict"],
        "allowed"
    );
    let query = owner::OwnerQuery {
        revision: fixture.revision.clone(),
        original: cut.original.clone(),
        purpose: owner::OwnerPurpose::PreapprovalWithdrawal,
        program_revision: cut.program.clone(),
    };
    let mut allowed = false;
    w.compare_design(&query, owner::OwnerCut::default(), &mut |peers| {
        allowed = peers.approval.is_some();
        Ok(())
    })
    .unwrap();
    assert!(allowed);
    lab.disconnect(false);
    let committed = lab
        .call(&w, "assurance_depth.reconcile", &retirement, 0)
        .unwrap();
    assert_eq!(committed["result"]["no_match"], json!(retirement.id));
    assert!(committed["permission"].is_object());
    assert_eq!(
        lab.call(&lab.writer(), "assurance_depth.current", &cut, 5)
            .unwrap()["verdict"],
        "denied"
    );
    let settled = Joined {
        lab: &lab,
        writer: &w,
        fixture: &fixture,
        cut: &retirement,
    }
    .dispatch(
        "design_approval.reconcile",
        &fixture.request(&retirement.original, 2),
    );
    assert_eq!(settled["decision"]["row"], "M02-T15b");
}

fn mixed(fixture: &Fixture, lab: &Lab, w: &Writer<'_>, cut: &mut Cut) {
    lab.submit(w, cut, 0, "M70-T01");
    choose(lab, w, cut);
    agreement(lab, w, cut);
    local(cut, "E282", 23, Actor::EvidenceProducer);
    let receipt = proof(cut, "review");
    attach(cut, receipt, "accepted");
    lab.submit(w, cut, 3, "M70-T08-Agreed");
    local(cut, "E280", 24, Actor::DepthProposer);
    cut.predecessor = Some(cut.plan.clone());
    cut.plan.revision = "2".into();
    cut.grant.principal.id = "lead".into();
    cut.policy.as_mut().unwrap().revision = c("second-policy");
    cut.policy.as_mut().unwrap().duration = Some((60, r("clock")));
    propose(cut);
    lab.submit(w, cut, 4, "M70-T14-Enough");
    local(cut, "E281", 25, Actor::IndependentReviewer);
    cut.grant.principal.id = "reviewer".into();
    agree(cut, &event(24));
    lab.submit(w, cut, 5, "M70-T06");
    assert_eq!(cut.program, fixture.program);
}

#[test]
#[ignore = "requires an explicit compatible signature-verify executable"]
#[trace("FR-311-AC-3", "FR-312-AC-3", "FR-312-AC-5", "FR-312-AC-6")]
fn tc_m70_mixed_retirement_keeps_t22_winner_through_lost_replies_and_e331() {
    let fixture = Fixture::new();
    let declaration = fixture.specify();
    let mut cut = original(&fixture, &declaration);
    let lab = Lab::new(&cut);
    let mut w = lab.writer();
    w.design_enrollment = Some(&fixture.enrollment);
    mixed(&fixture, &lab, &w, &mut cut);
    let key = lab.handoffs(&w, &cut).remove(0);
    lab.authorize(key.clone());
    let query = Locator {
        subject: cut.scope.subject.clone(),
        original: cut.original.clone(),
        expected_version: 6,
    };
    let agreement = cut.clone();
    local(
        &mut cut,
        "M70-DecisionEvaluation",
        26,
        Actor::AssessmentDecider,
    );
    bind_successor(&mut cut);
    lab.owner_peer(cut.peer.clone());
    evaluation(&mut cut, "superseded");
    let winner = cut.original.clone();
    w.compare_duty(&query, &key.request, &mut |_| {
        assert!(lab.call(&w, "assurance_depth.submit", &cut, 6).is_err());
        Ok(())
    })
    .unwrap();
    lab.disconnect(true);
    assert!(lab.call(&w, "assurance_depth.submit", &cut, 6).is_err());
    lab.replace(agreement.clone());
    w.compare_duty(&query, &key.request, &mut |_| Ok(()))
        .unwrap();
    lab.disconnect(false);
    lab.lose_local();
    assert!(lab.call(&w, "assurance_depth.reconcile", &cut, 6).is_err());
    let captured = lab
        .call(&lab.writer(), "assurance_depth.original", &cut, 6)
        .unwrap();
    let requests: Vec<FrozenRequest> =
        serde_json::from_value(captured["result"]["transition"]["settlement_requests"].clone())
            .unwrap();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[1].duty, key);
    assert_ne!(requests[0].duty.request, key.request);
    assert_eq!(
        lab.call(&w, "assurance_depth.submit", &cut, 6).unwrap(),
        captured
    );
    lab.replace(agreement);
    assert!(
        w.compare_duty(&query, &key.request, &mut |_| panic!("late issuance"))
            .is_err()
    );
    let mut source = withdraw(&fixture, &declaration);
    source.plan.clone_from(&cut.plan);
    let binding = lab.call(&w, "assurance_depth.submit", &source, 7).unwrap();
    assert_eq!(binding["result"]["bound_withdrawal"], json!(winner));
    let join = Joined {
        lab: &lab,
        writer: &w,
        fixture: &fixture,
        cut: &source,
    };
    let reconcile = || {
        join.dispatch(
            "design_approval.reconcile",
            &fixture.request(&source.original, 2),
        )
    };
    assert_eq!(reconcile()["rejection"]["status"], "unknown");
    let proofs = settle_mixed(&lab, requests);
    local(&mut cut, "M70-ScopedReadback", 27, Actor::SourceReader);
    cut.bytes = vec![27];
    let mut altered = proofs.clone();
    altered[1].effect.clone_from(&proofs[0].effect);
    cut.observation = Some(Observation::Settled(winner.clone(), c("cut"), altered));
    assert_eq!(
        lab.call(&w, "assurance_depth.submit", &cut, 7).unwrap()["source"],
        "M68/M31/frozen-custody"
    );
    cut.observation = Some(Observation::Settled(winner.clone(), c("cut"), proofs));
    lab.lose_local();
    assert!(lab.call(&w, "assurance_depth.submit", &cut, 7).is_err());
    let receipt = lab
        .call(&lab.writer(), "assurance_depth.reconcile", &cut, 7)
        .unwrap();
    let events = receipt["result"]["transition"]["emitted_events"]
        .as_array()
        .unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0]["causation_event_id"], json!(winner));
    assert_eq!(
        lab.call(&w, "assurance_depth.original", &cut, 7).unwrap(),
        receipt
    );
    let settled = reconcile();
    assert_eq!(settled["decision"]["row"], "M02-T15b", "{settled}");
}
