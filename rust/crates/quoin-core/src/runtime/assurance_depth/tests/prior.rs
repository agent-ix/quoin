// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The plan's key and version must come from the same guarded selection.
use super::*;

fn admission(id: u128) -> Cut {
    let mut cut = candidate();
    cut.plan.subject.issued_id = format!("plan-{id}");
    cut.original.event_id = event(id).event_id;
    cut.bytes = cut.original.event_id.as_bytes().to_vec();
    cut
}

fn terminal(lab: &Lab, id: u128, reject: bool) -> Cut {
    let w = lab.writer();
    let mut cut = admission(id);
    if reject {
        let methods = vec![method("qualification")];
        cut.policy.as_mut().unwrap().mandatory.clone_from(&methods);
        cut.current.agreement = Some((c("record"), methods));
    }
    lab.submit(&w, &cut, 0, "M70-T02");
    local(&mut cut, "E280", id + 1, Actor::DepthProposer);
    cut.grant.principal.id = "lead".into();
    propose(&mut cut);
    lab.submit(&w, &cut, 1, "M70-T04");
    local(&mut cut, "E281", id + 2, Actor::IndependentReviewer);
    cut.grant.principal.id = "reviewer".into();
    agree(&mut cut, &event(id + 1));
    lab.submit(&w, &cut, 2, "M70-T06");
    local(&mut cut, "E282", id + 3, Actor::EvidenceProducer);
    if reject {
        lab.prior(cut.plan.clone(), 3);
        let failed = qualifying(&cut, "qualification", id + 10, Outcome::Failed);
        attach(&mut cut, failed, "adverse");
        lab.submit(&w, &cut, 3, "M70-T25-Agreed");
    } else {
        let receipt = proof(&cut, "review");
        attach(&mut cut, receipt.clone(), "accepted");
        lab.submit(&w, &cut, 3, "M70-T08-Agreed");
        cut.current.receipts = Some(vec![receipt]);
        local(
            &mut cut,
            "M70-DecisionEvaluation",
            id + 4,
            Actor::AssessmentDecider,
        );
        evaluation(&mut cut, "accepted");
        lab.submit(&w, &cut, 4, "M70-T15");
    }
    cut
}

fn recover_prior(lab: &Lab, cut: &Cut, version: u64, a: &Cut, b: &Cut) -> Value {
    let prior = PriorPlan {
        key: a.plan.clone(),
        version: 5,
    };
    let before = lab.owner.lock().unwrap().originals.len();
    let start = lab.owner.lock().unwrap().selectors.len();
    lab.prior(a.plan.clone(), 5);
    lab.lose_ack.set(true);
    assert!(
        lab.call(&lab.writer(), "assurance_depth.submit", cut, version)
            .is_err()
    );
    let pending = lab.state().intents.remove(0);
    assert_eq!(pending.prior.as_ref(), Some(&prior));
    assert_eq!(pending.request.previous_owner_revision, "5");
    let expected = lab.domain(&cut.scope.subject, Some(&prior)).unwrap();
    assert_eq!(pending.request.domain, expected);
    assert_eq!(pending.request.domain.source, a.plan);
    assert_eq!(
        pending.request.invalidation.bytes,
        canonical_json(&(
            &cut.scope.subject,
            &a.plan,
            5,
            &cut.original,
            &pending.request.reason
        ))
        .unwrap()
        .into_bytes()
    );
    lab.lose_ack.set(false);
    // Even at the same protected version a different plan cannot take over the retry.
    lab.prior(b.plan.clone(), 5);
    assert!(
        lab.call(&lab.writer(), "assurance_depth.reconcile", cut, version)
            .is_err()
    );
    assert_eq!(lab.state().intents[0].canonical, pending.canonical);
    assert_eq!(&lab.owner.lock().unwrap().selectors[start..], &[2, 1]);
    lab.prior(a.plan.clone(), 5);
    let result = lab
        .call(&lab.writer(), "assurance_depth.reconcile", cut, version)
        .unwrap();
    assert!(lab.state().intents.is_empty());
    assert_eq!(
        lab.call(&lab.writer(), "assurance_depth.original", cut, version)
            .unwrap(),
        result
    );
    let runtime = lab.owner.lock().unwrap();
    assert_eq!(&runtime.selectors[start..], &[2, 1, 2]);
    assert_eq!(runtime.originals.len(), before + 1);
    assert_eq!(runtime.originals[before].domain, expected);
    assert_eq!(runtime.originals[before].request_bytes, pending.canonical);
    result
}

#[test]
#[trace("FR-312-AC-3", "FR-312-AC-6")]
fn tc_m70_prior_admission_uses_accepted_a_after_rejected_b() {
    let lab = Lab::new(&candidate());
    let a = terminal(&lab, 100, false);
    lab.prior(a.plan.clone(), 5);
    let b = terminal(&lab, 200, true);
    let state = lab.state();
    assert_eq!(state.plan(&a.plan).unwrap().version, 5);
    assert_eq!(state.plan(&b.plan).unwrap().version, 4);
    assert_eq!(state.plan(&b.plan).unwrap().phase, Phase::Rejected);
    let result = recover_prior(&lab, &admission(300), 0, &a, &b);
    assert_eq!(result["result"]["transition"]["row"], "M70-T02");
}

#[test]
#[trace("FR-312-AC-3", "FR-312-AC-6")]
fn tc_m70_prior_delayed_loss_for_a_never_pends_same_version_b() {
    let lab = Lab::new(&candidate());
    let a = terminal(&lab, 100, false);
    lab.prior(a.plan.clone(), 5);
    let b = terminal(&lab, 200, false);
    let state = lab.state();
    assert_eq!(state.plan(&a.plan).unwrap().version, 5);
    assert_eq!(state.plan(&b.plan).unwrap().version, 5);
    let mut loss = a.clone();
    local(&mut loss, "M70-ScopedReadback", 300, Actor::SourceReader);
    loss.current.status = Some((c("status"), false));
    loss.observation = Some(Observation::Source(loss.original.clone(), r("subject")));
    loss.bytes = vec![30];
    let result = recover_prior(&lab, &loss, 5, &a, &b);
    assert_eq!(result["result"]["invalidated"], json!(a.plan));
    assert_eq!(
        lab.call(&lab.writer(), "assurance_depth.current", &b, 5)
            .unwrap()["verdict"],
        "allowed"
    );
}
