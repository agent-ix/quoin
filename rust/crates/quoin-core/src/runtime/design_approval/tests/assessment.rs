// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

use super::*;
use crate::ops::assurance_depth::tests::{attach, base, c, evaluation, local, proof, r};
use crate::ops::design_approval::model::digest;
use crate::runtime::assurance_depth::{
    Actor, Cut, Observation, Sources, Subject as PlanSubject, Writer,
    tests::{Lab, agreement, choose},
};

fn original(fixture: &Fixture, id: &EventId) -> Cut {
    let mut cut = base(PlanSubject::Design(fixture.revision.clone()));
    cut.scope.authors = vec![principal("steward"), principal("designer")];
    cut.original = id.clone();
    cut.program = fixture.program.clone();
    cut.bytes = fixture.receipt(id)["provenance"]["original"]
        .as_str()
        .unwrap()
        .as_bytes()
        .to_vec();
    cut
}

struct Joined<'a> {
    lab: &'a Lab,
    writer: &'a Writer<'a>,
    fixture: &'a Fixture,
    cut: &'a Cut,
}
impl owner::OwnerSource for Joined<'_> {
    fn compare(
        &self,
        query: &owner::OwnerQuery,
        visit: &mut dyn FnMut(&owner::OwnerCut) -> Result<(), CoreError>,
    ) -> Result<(), CoreError> {
        let peers = if self.cut.kind == "E331" {
            owner::OwnerCut {
                withdrawal: Some(owner::WithdrawalReadback {
                    original: query.original.clone(),
                    revision: query.revision.clone(),
                    source_digest: digest(&self.cut.bytes),
                    review: owner::ReviewClosure::NoOpenReview(coordinate(
                        "index",
                        BOARD,
                        "M45-complete",
                    )),
                    lookup: owner::WithdrawalLookup::CapturedPending,
                }),
                ..Default::default()
            }
        } else {
            let mut source = self.cut.clone();
            source.original = query.original.clone();
            self.lab.replace(source);
            self.fixture.owners.current.take()
        };
        visit(&peers)
    }
}
impl Joined<'_> {
    fn dispatch(&self, op: &str, request: &Value) -> Value {
        let flow =
            ix_flow::runner::Runner::new(self.fixture.root.path().to_owned(), Path::new("."));
        let domain = self.lab.domain(&self.cut.scope.subject, None);
        let enrollment = crate::runtime::production::AssessmentEnrollment {
            uid: self.writer.uid,
            store: self.writer.store,
            model: self.writer.model,
            common: self.writer.common,
            program: self.writer.program.clone(),
            authority: self.writer.authority.clone(),
            quoin_sources: self.writer.sources,
            #[cfg(target_os = "linux")]
            runtime_permission: None,
            workflow: None,
            design_enrollment: self.writer.design_enrollment,
            timeout: self.writer.timeout,
        };
        crate::runtime::production::dispatch_with_owner_callbacks(
            op,
            request,
            &RuntimeSettings::default(),
            &self.fixture.enrollment,
            Some(self),
            Some(&flow),
            domain,
            &enrollment,
        )
        .unwrap()
        .payload
    }
}

#[test]
#[ignore = "requires an explicit compatible signature-verify executable"]
#[trace("FR-311-AC-3", "FR-312-AC-1", "FR-312-AC-5", "FR-312-AC-6")]
fn tc_m70_signed_withdrawal_no_match_preagreement_and_empty_agreement() {
    for version in 0..=3 {
        let fixture = Fixture::new();
        let declaration = fixture.specify();
        let mut cut = original(&fixture, &declaration);
        let delayed = cut.clone();
        let lab = Lab::new(&cut);
        let mut writer = lab.writer();
        writer.design_enrollment = Some(&fixture.enrollment);
        if version > 0 {
            lab.submit(&writer, &cut, 0, "M70-T01");
        }
        if version >= 2 {
            cut.policy.as_mut().unwrap().mandatory.clear();
            cut.current.agreement = Some((c("record"), vec![]));
            choose(&lab, &writer, &mut cut);
        }
        if version == 3 {
            agreement(&lab, &writer, &mut cut);
        }
        let withdrawal=fixture.envelope("E331","owner","owner",Some(&declaration),
            json!({"occurred_at":DATE,"revision":fixture.revision,"reason":{"code":"cancelled","detail":"scope withdrawn"}}));
        let request = fixture.append(&withdrawal, 2);
        let id: EventId = serde_json::from_value(withdrawal["event_id"].clone()).unwrap();
        let pending = fixture.call("design_approval.submit", &request).unwrap();
        assert_eq!(pending.payload["rejection"]["status"], "unknown");
        let mut retirement = original(&fixture, &id);
        retirement.kind = "E331".into();
        if version == 0 {
            retirement.plan.clone_from(&retirement.id);
        }
        retirement.observation = Some(Observation::Retirement(id.clone(), c("withdrawal")));
        let join = Joined {
            lab: &lab,
            writer: &writer,
            cut: &retirement,
            fixture: &fixture,
        };
        let reconcile = || join.dispatch("design_approval.reconcile", &fixture.request(&id, 2));
        let mut altered = retirement.clone();
        altered.bytes.push(32);
        assert!(
            lab.call(&writer, "assurance_depth.submit", &altered, version)
                .is_err()
        );
        let result = lab
            .call(&writer, "assurance_depth.submit", &retirement, version)
            .unwrap();
        if version == 0 {
            assert_eq!(result["result"]["no_match"], json!(retirement.id));
            assert_eq!(
                lab.call(&writer, "assurance_depth.submit", &delayed, 0)
                    .unwrap()["source"],
                "M70/withdrawal-fence"
            );
        } else {
            assert_eq!(result["result"]["transition"]["phase"], "RetirePending");
            assert_eq!(reconcile()["rejection"]["status"], "unknown");
            local(&mut cut, "M70-ScopedReadback", 30, Actor::SourceReader);
            cut.observation = Some(Observation::Settled(id.clone(), c("cut"), vec![]));
            cut.bytes = vec![30];
            lab.submit(&writer, &cut, version + 1, "M70-Retirement-Finalize");
        }
        let settled = reconcile();
        assert_eq!(settled["decision"]["row"], "M02-T15b", "{settled}");
    }
}

#[test]
#[ignore = "requires an explicit compatible signature-verify executable"]
#[trace("FR-311-AC-3", "FR-312-AC-4")]
fn tc_m70_signed_m02_publication_compares_original_accepted_evidence() {
    let fixture = Fixture::new();
    let declaration = fixture.specify();
    fixture.submit_and_review(&declaration);
    let mut cut = original(&fixture, &declaration);
    let lab = Lab::new(&cut);
    let mut writer = lab.writer();
    writer.design_enrollment = Some(&fixture.enrollment);
    lab.submit(&writer, &cut, 0, "M70-T01");
    choose(&lab, &writer, &mut cut);
    agreement(&lab, &writer, &mut cut);
    local(&mut cut, "E282", 23, Actor::EvidenceProducer);
    let evidence = proof(&cut, "review");
    attach(&mut cut, evidence.clone(), "accepted");
    lab.submit(&writer, &cut, 3, "M70-T08-Agreed");
    cut.current.receipts = Some(vec![evidence]);
    local(
        &mut cut,
        "M70-DecisionEvaluation",
        24,
        Actor::AssessmentDecider,
    );
    evaluation(&mut cut, "accepted");
    lab.submit(&writer, &cut, 4, "M70-T15");
    let join = Joined {
        lab: &lab,
        writer: &writer,
        cut: &cut,
        fixture: &fixture,
    };
    let accepted = join.dispatch("design_approval.submit", &fixture.approval_request());
    assert_eq!(accepted["decision"]["row"], "M02-T12", "{accepted}");
    let issued = &accepted["decision"]["emitted_events"][0]["event"];
    assert_eq!(issued["event_kind"], "E018");
    assert_eq!(
        issued["payload"]["acceptance_evidence"],
        json!([{"id":"first"},{"id":"second"}])
    );
    cut.kind = "E018".into();
    cut.original = serde_json::from_value(issued["event_id"].clone()).unwrap();
    cut.bytes = canonical_json(issued).unwrap().into_bytes();
    cut.grant.actor = Actor::ApprovalReader;
    cut.observation = Some(Observation::Source(cut.original.clone(), r("E018")));
    let recorded = lab.submit(&writer, &cut, 5, "M70-T21");
    assert_eq!(
        recorded["result"]["transition"]["emitted_events"],
        json!([])
    );
}

#[test]
#[ignore = "requires an explicit compatible signature-verify executable"]
#[trace("FR-311-AC-3", "FR-312-AC-2", "FR-312-AC-6")]
fn tc_m70_original_design_changes_hold_without_an_assessment_decision() {
    let fixture = Fixture::new();
    let declaration = fixture.specify();
    fixture.submit_and_review(&declaration);
    let mut cut = original(&fixture, &declaration);
    let lab = Lab::new(&cut);
    let mut writer = lab.writer();
    writer.design_enrollment = Some(&fixture.enrollment);
    lab.submit(&writer, &cut, 0, "M70-T01");
    choose(&lab, &writer, &mut cut);
    agreement(&lab, &writer, &mut cut);
    local(&mut cut, "E282", 23, Actor::EvidenceProducer);
    let accepted = proof(&cut, "review");
    attach(&mut cut, accepted, "accepted");
    lab.submit(&writer, &cut, 3, "M70-T08-Agreed");
    let (changes, _, _) = open_findings(&fixture);
    let enrollment = Enrollment::load(&fixture.enrollment, fixture.uid).unwrap();
    let snapshot = Locked::open(&enrollment.store, fixture.uid)
        .unwrap()
        .read(fixture.uid)
        .unwrap();
    let (_, output) = original_output(&snapshot, &fixture.revision, &changes).unwrap();
    cut.original = changes;
    cut.kind = "E019".into();
    cut.bytes = canonical_json(&output.event).unwrap().into_bytes();
    cut.grant.actor = Actor::DesignReviewReader;
    cut.observation = Some(Observation::Source(cut.original.clone(), r("E019")));
    let held = lab.submit(&writer, &cut, 4, "M70-T19-Enough");
    assert_eq!(held["result"]["transition"]["emitted_events"], json!([]));
    assert_eq!(held["result"]["transition"]["phase"], "Held");
    assert!(held["permission"].is_object());
}

#[path = "assessment/ordered.rs"]
mod ordered;

#[path = "assessment/withdrawal.rs"]
mod withdrawal;
