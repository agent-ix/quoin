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

use super::permission::tests::{error_frame, frame, original};
use super::*;
use crate::ops::assurance_depth::tests::*;
use crate::ops::design_approval::model::BOARD;
use crate::runtime::RuntimeSettings;
use ix_factory_contracts::{
    error::{ContractError, ErrorCode},
    permission::ReadOriginalGroupPermissionDisposition,
};
use ix_trace_rs::trace;
use serde_json::json;
use std::cell::{Cell, RefCell};
use std::fs;
use std::io::{Read, Write};
use std::os::unix::{
    fs::{MetadataExt, PermissionsExt},
    net::UnixStream,
};
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Runtime {
    selectors: Vec<u8>,
    originals: Vec<OriginalGroupPermissionDisposition>,
    spent: bool,
}
impl Runtime {
    fn claim(&mut self) -> bool {
        if self.spent || !self.originals.is_empty() {
            return false;
        }
        self.spent = true;
        true
    }
    fn exchange(&mut self, mut peer: UnixStream, lost: bool) {
        let mut selector = [0];
        peer.read_exact(&mut selector).unwrap();
        let mut n = [0; 4];
        peer.read_exact(&mut n).unwrap();
        let mut body = vec![0; usize::try_from(u32::from_be_bytes(n)).unwrap()];
        peer.read_exact(&mut body).unwrap();
        self.selectors.push(selector[0]);
        let reply = match selector[0] {
            2 => {
                let query: ReadOriginalGroupPermissionDisposition = codec::decode(&body).unwrap();
                self.originals
                    .iter()
                    .find(|r| r.operation == query.operation && r.domain == query.domain)
                    .map_or_else(
                        || error_frame(ErrorCode::NoRecord),
                        |r| frame(0, &codec::encode(r).unwrap()),
                    )
            }
            1 => {
                let request: PendSourcePermissionDomain = codec::decode(&body).unwrap();
                let record = original(&request);
                assert_eq!(record.request_bytes, body);
                self.originals.push(record.clone());
                if lost {
                    return;
                }
                frame(0, &codec::encode(&record).unwrap())
            }
            _ => panic!("unexpected selector"),
        };
        peer.write_all(&reply).unwrap();
    }
}

pub(in crate::runtime) struct Lab {
    dir: tempfile::TempDir,
    cut: RefCell<Cut>,
    owner: Arc<Mutex<Runtime>>,
    lose_ack: Cell<bool>,
    enrolled: Cell<bool>,
}
impl Sources for Lab {
    fn compare(
        &self,
        _: &Locator,
        visit: &mut dyn FnMut(&Cut) -> Result<(), CoreError>,
    ) -> Result<(), CoreError> {
        visit(&self.cut.borrow())
    }
    fn domain(&self, subject: &Subject, _: u64) -> Option<SourcePermissionDomain> {
        self.enrolled.get().then(|| SourcePermissionDomain {
            native_authority: r("runtime"),
            tenant: r("tenant"),
            source_authority: c("authority"),
            participant: r("participant"),
            participant_epoch: "1".into(),
            domain: c("domain"),
            membership_rule: c("rule"),
            source: c("source"),
            scope: OriginalEvidence {
                source: c("subject"),
                bytes: serde_json::to_vec(subject).unwrap(),
            },
        })
    }
    fn open(
        &self,
        _: &SourcePermissionDomain,
        deadline: Instant,
    ) -> Result<UnixStream, ContractError> {
        assert!(deadline > Instant::now());
        let (client, server) = UnixStream::pair().unwrap();
        let owner = Arc::clone(&self.owner);
        let lost = self.lose_ack.get();
        std::thread::spawn(move || owner.lock().unwrap().exchange(server, lost));
        Ok(client)
    }
}
impl Lab {
    pub(in crate::runtime) fn replace(&self, cut: Cut) {
        self.cut.replace(cut);
    }
    pub(in crate::runtime) fn new(cut: &Cut) -> Self {
        Self {
            dir: tempfile::Builder::new()
                .permissions(fs::Permissions::from_mode(0o700))
                .tempdir_in("/tmp")
                .unwrap(),
            cut: RefCell::new(cut.clone()),
            owner: Arc::default(),
            lose_ack: Cell::new(false),
            enrolled: Cell::new(true),
        }
    }
    pub(in crate::runtime) fn writer(&self) -> Writer<'_> {
        Writer {
            uid: self.dir.path().metadata().unwrap().uid(),
            store: self.dir.path(),
            model: MODEL,
            common: COMMON_REVISION,
            program: self.cut.borrow().program.clone(),
            authority: c("authority"),
            design_enrollment: None,
            sources: self,
            timeout: Duration::from_secs(5),
        }
    }
    pub(in crate::runtime) fn call(
        &self,
        writer: &Writer<'_>,
        op: &str,
        cut: &Cut,
        n: u64,
    ) -> Result<Value, CoreError> {
        self.cut.replace(cut.clone());
        dispatch_embedded(
            op,
            &serde_json::to_value(locator(cut, n)).unwrap(),
            &RuntimeSettings::default(),
            writer,
        )
        .map(|r| r.payload)
    }
    pub(in crate::runtime) fn submit(
        &self,
        writer: &Writer<'_>,
        cut: &Cut,
        n: u64,
        row: &str,
    ) -> Value {
        let value = self.call(writer, "assurance_depth.submit", cut, n).unwrap();
        assert_eq!(value["result"]["transition"]["row"], row, "{value}");
        value
    }
    fn state(&self) -> Snapshot {
        Guard::open(&self.writer()).unwrap().1
    }
}
fn locator(cut: &Cut, n: u64) -> Locator {
    Locator {
        subject: cut.scope.subject.clone(),
        original: cut.original.clone(),
        expected_version: n,
    }
}
fn candidate() -> Cut {
    let mut cut = base(Subject::Candidate(c("head")));
    local(&mut cut, "E189", 20, Actor::ReviewReader);
    cut.original.issuer = BOARD.into();
    cut
}
pub(in crate::runtime) fn choose(lab: &Lab, w: &Writer<'_>, cut: &mut Cut) {
    local(cut, "E280", 21, Actor::DepthProposer);
    cut.grant.principal.id = "lead".into();
    propose(cut);
    lab.submit(w, cut, 1, "M70-T04");
}
pub(in crate::runtime) fn agreement(lab: &Lab, w: &Writer<'_>, cut: &mut Cut) {
    local(cut, "E281", 22, Actor::IndependentReviewer);
    cut.grant.principal.id = "reviewer".into();
    agree(cut, &event(21));
    lab.submit(w, cut, 2, "M70-T06");
}
fn agreed(cut: &mut Cut) -> Lab {
    let lab = Lab::new(cut);
    let w = lab.writer();
    lab.submit(&w, cut, 0, "M70-T02");
    choose(&lab, &w, cut);
    agreement(&lab, &w, cut);
    lab
}

#[test]
#[trace("FR-312-AC-1", "FR-312-AC-3", "FR-312-AC-4", "FR-312-AC-6")]
fn tc_m70_batch_replay_and_current_use_invalidation() {
    let mut cut = candidate();
    cut.scope.subject = Subject::Batch(c("batch"), c("head"), vec![c("head"), c("second")]);
    cut.grant.scope = cut.scope.subject.clone();
    let lab = Lab::new(&cut);
    let w = lab.writer();
    let mut malformed = serde_json::to_value(locator(&cut, 0)).unwrap();
    malformed["authority"] = json!("caller");
    assert!(
        dispatch_embedded(
            "assurance_depth.submit",
            &malformed,
            &RuntimeSettings::default(),
            &w
        )
        .is_err()
    );
    let mut wrong = cut.clone();
    if let Subject::Batch(_, _, members) = &mut wrong.scope.subject {
        members.pop();
        members.push(c("head"));
    }
    wrong.grant.scope = wrong.scope.subject.clone();
    assert!(lab.call(&w, "assurance_depth.submit", &wrong, 0).is_err());
    lab.submit(&w, &cut, 0, "M70-T02");
    let mut duplicate = cut.clone();
    duplicate.original.event_id = event(71).event_id;
    assert_eq!(
        lab.call(&w, "assurance_depth.submit", &duplicate, 0)
            .unwrap()["result"]["duplicate_plan"],
        json!(cut.plan)
    );
    choose(&lab, &w, &mut cut);
    agreement(&lab, &w, &mut cut);
    local(&mut cut, "E282", 23, Actor::EvidenceProducer);
    let receipt = proof(&cut, "review");
    attach(&mut cut, receipt.clone(), "accepted");
    assert_eq!(
        lab.call(&w, "assurance_depth.submit", &cut, 2).unwrap()["source"],
        "M70-T23/current-plan"
    );
    lab.submit(&w, &cut, 3, "M70-T08-Agreed");
    cut.current.receipts = Some(vec![receipt]);
    local(
        &mut cut,
        "M70-DecisionEvaluation",
        24,
        Actor::AssessmentDecider,
    );
    evaluation(&mut cut, "accepted");
    let original = lab.submit(&w, &cut, 4, "M70-T15");
    assert_eq!(
        original["result"]["transition"]["emitted_events"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let use_now =
        |cut: &Cut| lab.call(&w, "assurance_depth.current", cut, 5).unwrap()["verdict"].clone();
    assert_eq!(use_now(&cut), "allowed");
    let mut changed = cut.clone();
    changed.current.receipts.as_mut().unwrap()[0]
        .references
        .reverse();
    assert_eq!(use_now(&changed), "unknown");
    changed.bytes.push(32);
    assert!(
        lab.call(&w, "assurance_depth.original", &changed, 4)
            .is_err()
    );
    let mut loss = cut.clone();
    local(&mut loss, "M70-ScopedReadback", 25, Actor::SourceReader);
    loss.current.status = Some((c("status"), false));
    loss.observation = Some(Observation::Source(loss.original.clone(), r("subject")));
    loss.bytes = vec![25];
    assert_eq!(use_now(&loss), "denied");
    lab.call(&w, "assurance_depth.reconcile", &loss, 5).unwrap();
    assert_eq!(use_now(&cut), "denied");
    assert_eq!(lab.owner.lock().unwrap().selectors, [2, 1]);
    assert_eq!(
        canonical_json(
            &lab.call(&lab.writer(), "assurance_depth.original", &cut, 4)
                .unwrap()
        )
        .unwrap(),
        canonical_json(&original).unwrap()
    );
    assert_eq!(lab.state().history.len(), 7);
}

#[test]
#[trace("FR-312-AC-3", "FR-312-AC-5", "FR-312-AC-6")]
fn tc_m70_lost_ack_recovers_original_before_custody_in_both_claim_orders() {
    for claim_first in [false, true] {
        let mut cut = candidate();
        cut.policy.as_mut().unwrap().duration = Some((60, cut.clock.clone()));
        let lab = agreed(&mut cut);
        let w = lab.writer();
        let admission = locator(&cut, 3);
        let duty = lab.state().plans[0].duties[0].clone();
        w.compare_duty(&admission, &duty, &mut |exact| {
            assert_eq!(*exact, duty);
            assert!(Guard::open(&w).is_err());
            Ok(())
        })
        .unwrap();
        if claim_first {
            assert!(lab.owner.lock().unwrap().claim());
        }
        let agreement_cut = cut.clone();
        local(&mut cut, "E196", 26, Actor::ReviewReader);
        cut.original.issuer = BOARD.into();
        let winner = cut.original.clone();
        cut.bytes = vec![26, 0, 255];
        cut.observation = Some(Observation::Retirement(winner.clone(), c("reason")));
        lab.enrolled.set(false);
        assert!(lab.call(&w, "assurance_depth.submit", &cut, 3).is_err());
        assert!(lab.state().intents.is_empty());
        lab.enrolled.set(true);
        lab.lose_ack.set(true);
        assert!(lab.call(&w, "assurance_depth.submit", &cut, 3).is_err());
        let before = lab.state();
        assert_eq!(before.history.len(), 3);
        assert_eq!(before.plans[0].phase, Phase::Agreed);
        assert_eq!(before.intents.len(), 1);
        assert_eq!(before.intents[0].request.causal_input.bytes, cut.bytes);
        lab.lose_ack.set(false);
        let mut changed = cut.clone();
        changed.bytes.push(1);
        assert!(
            lab.call(&w, "assurance_depth.reconcile", &changed, 3)
                .is_err()
        );
        let result = lab
            .call(&lab.writer(), "assurance_depth.reconcile", &cut, 3)
            .unwrap();
        assert_eq!(result["result"]["transition"]["phase"], "RetirePending");
        assert_eq!(
            lab.state().history[3]
                .permission
                .as_ref()
                .unwrap()
                .request_bytes,
            before.intents[0].canonical
        );
        assert!(lab.state().intents.is_empty());
        {
            let mut peer = lab.owner.lock().unwrap();
            assert_eq!(peer.selectors, [2, 1, 2]);
            assert_eq!(peer.originals.len(), 1);
            assert!(!peer.claim());
            assert_eq!(peer.spent, claim_first);
        }
        lab.cut.replace(agreement_cut);
        assert!(
            w.compare_duty(&admission, &duty, &mut |_| panic!("late admission"))
                .is_err()
        );
        local(&mut cut, "M70-ScopedReadback", 27, Actor::SourceReader);
        cut.bytes = vec![27];
        cut.observation = Some(Observation::Settled(winner.clone(), c("cut"), vec![]));
        assert_eq!(
            lab.call(&w, "assurance_depth.submit", &cut, 4).unwrap()["source"],
            "M68/M31/frozen-custody"
        );
        let disposition = settlement_disposition(claim_first);
        let mut proof = Settlement {
            duty,
            disposition,
            effect: c("settled"),
        };
        proof.effect.revision.clear();
        cut.observation = Some(Observation::Settled(
            winner.clone(),
            c("cut"),
            vec![proof.clone()],
        ));
        assert_eq!(
            lab.call(&w, "assurance_depth.submit", &cut, 4).unwrap()["source"],
            "M68/M31/frozen-custody"
        );
        proof.effect = c("settled");
        cut.observation = Some(Observation::Settled(winner.clone(), c("cut"), vec![proof]));
        let final_ = lab.submit(&w, &cut, 4, "M70-Retirement-Finalize");
        assert_eq!(
            final_["result"]["transition"]["emitted_events"][0]["causation_event_id"],
            json!(winner)
        );
        assert_eq!(
            lab.call(&w, "assurance_depth.submit", &cut, 4).unwrap(),
            final_
        );
    }
}

fn settlement_disposition(claim_first: bool) -> DutyResult {
    let board = |kind| {
        let mut id = c(kind);
        id.subject.issuer = BOARD.into();
        id
    };
    if claim_first {
        DutyResult::Closed(
            board("closed"),
            r("acceptance"),
            r("clock_retired"),
            r("custody"),
        )
    } else {
        DutyResult::NeverAdmitted(board("request"), board("agreement_index"), board("fence"))
    }
}

#[test]
#[trace("FR-312-AC-2", "FR-312-AC-3", "FR-312-AC-5", "FR-312-AC-6")]
fn tc_m70_hold_refusal_successor_and_untimed_duties() {
    let mut cut = candidate();
    cut.policy
        .as_mut()
        .unwrap()
        .mandatory
        .push(method("second"));
    cut.current.agreement = Some((c("record"), cut.policy.as_ref().unwrap().mandatory.clone()));
    let lab = agreed(&mut cut);
    let w = lab.writer();
    let duties = lab.state().plans[0].duties.clone();
    assert!(
        w.compare_duty(&locator(&cut, 3), &duties[0], &mut |_| panic!("untimed"))
            .is_err()
    );
    local(&mut cut, "E282", 23, Actor::EvidenceProducer);
    let receipt = proof(&cut, "review");
    attach(&mut cut, receipt.clone(), "accepted");
    lab.submit(&w, &cut, 3, "M70-T09-Agreed");
    cut.current.receipts = Some(vec![receipt]);
    local(&mut cut, "M70-ScopedReadback", 24, Actor::SourceReader);
    cut.observation = Some(Observation::Scheduled(Box::new(Watch {
        duty: duties[0].clone(),
        event: event(80),
        job: c("job"),
        registration: c("registration"),
        watch: c("watch"),
        missing: r("missing"),
    })));
    cut.bytes = vec![24];
    lab.submit(&w, &cut, 4, "M70-T18-Readback-Gathering");
    assert_eq!(lab.state().plans[0].evidence.len(), 1);
    local(
        &mut cut,
        "M70-DecisionEvaluation",
        25,
        Actor::AssessmentDecider,
    );
    evaluation(&mut cut, "accepted");
    let refusal = lab.submit(&w, &cut, 5, "M70-T17-Gathering");
    assert_eq!(
        refusal["result"]["transition"]["diagnostics"],
        json!([c("second")])
    );
    local(
        &mut cut,
        "M70-DecisionEvaluation",
        26,
        Actor::AssessmentDecider,
    );
    evaluation(&mut cut, "held");
    lab.submit(&w, &cut, 5, "M70-T12");
    local(&mut cut, "E280", 27, Actor::DepthProposer);
    cut.predecessor = Some(cut.plan.clone());
    cut.plan.revision = "2".into();
    propose(&mut cut);
    lab.submit(&w, &cut, 6, "M70-T14-Held");
    let plan = lab.state().plans.remove(0);
    assert!(plan.evidence.is_empty() && plan.agreement.is_none());
    assert_eq!(plan.duties, duties);
    local(
        &mut cut,
        "M70-DecisionEvaluation",
        28,
        Actor::AssessmentDecider,
    );
    cut.observation = Some(Observation::Retirement(
        cut.original.clone(),
        c("retirement"),
    ));
    evaluation(&mut cut, "superseded");
    lab.submit(&w, &cut, 7, "M70-T22-Chosen");
    local(&mut cut, "M70-ScopedReadback", 29, Actor::SourceReader);
    cut.bytes = vec![29];
    cut.observation = Some(Observation::Settled(
        event(28),
        c("cut"),
        duties
            .into_iter()
            .map(|duty| Settlement {
                duty,
                disposition: DutyResult::LocalOnly,
                effect: c("final"),
            })
            .collect(),
    ));
    lab.submit(&w, &cut, 8, "M70-Retirement-Finalize");
    assert_eq!(lab.owner.lock().unwrap().selectors, [2, 1, 2, 1, 2, 1]);
}

fn qualifying(cut: &Cut, name: &str, n: u128, outcome: Outcome) -> Proof {
    let mut item = proof(cut, name);
    item.receipt.issued_id = name.into();
    item.ordinary_fit = None;
    let mut result = run(cut, outcome);
    result.method = c(name);
    result.id.subject.issued_id = format!("run-{n}");
    result.recorded = event(n);
    result.outbox = event(n);
    if let Basis::Sealed {
        run, comparison, ..
    } = &mut result.basis
    {
        run.clone_from(&result.id);
        *comparison = event(n + 1);
    }
    item.qualification = Some(result);
    item
}
fn index(item: &Proof) -> Latest {
    let run = item.qualification.as_ref().unwrap();
    Latest {
        method: item.method.clone(),
        index: c(&format!("index-{}", item.method.subject.kind)),
        selected: Some(run.id.clone()),
        run: Some(run.clone()),
    }
}

#[test]
#[trace("FR-312-AC-2", "FR-312-AC-4", "FR-312-AC-6")]
fn tc_m70_ordered_current_qualification_and_adverse_divergence() {
    let mut cut = candidate();
    let methods = vec![method("qualification"), method("qualification2")];
    cut.policy.as_mut().unwrap().mandatory = methods.clone();
    cut.current.agreement = Some((c("record"), methods));
    let lab = agreed(&mut cut);
    let w = lab.writer();
    local(&mut cut, "E282", 23, Actor::EvidenceProducer);
    let first = qualifying(&cut, "qualification", 40, Outcome::Passed);
    attach(&mut cut, first.clone(), "accepted");
    lab.submit(&w, &cut, 3, "M70-T09-Agreed");
    cut.current.receipts = Some(vec![first.clone()]);
    local(&mut cut, "E282", 24, Actor::EvidenceProducer);
    let second = qualifying(&cut, "qualification2", 42, Outcome::Passed);
    attach(&mut cut, second.clone(), "accepted");
    lab.submit(&w, &cut, 4, "M70-T08-Gathering");
    cut.current.receipts = Some(vec![first.clone(), second.clone()]);
    local(
        &mut cut,
        "M70-DecisionEvaluation",
        25,
        Actor::AssessmentDecider,
    );
    evaluation(&mut cut, "accepted");
    cut.current.latest = Some(vec![index(&second), index(&first)]);
    assert_eq!(
        lab.call(&w, "assurance_depth.submit", &cut, 5).unwrap()["source"],
        "M76/current-index"
    );
    cut.current.latest = Some(vec![index(&first), index(&second)]);
    let accepted = lab.submit(&w, &cut, 5, "M70-T15");
    let current = |cut: &Cut| lab.call(&w, "assurance_depth.current", cut, 6).unwrap();
    assert_eq!(current(&cut)["verdict"], "allowed");
    cut.current.latest.as_mut().unwrap()[1].run = None;
    assert_eq!(current(&cut)["verdict"], "unknown");
    let failed = qualifying(&cut, "qualification", 44, Outcome::Failed);
    cut.current.latest.as_mut().unwrap()[0] = index(&failed);
    cut.current.findings = None;
    assert_eq!(current(&cut)["source"], "M76/applicable-adverse");
    assert_eq!(
        lab.call(&w, "assurance_depth.original", &cut, 6).unwrap(),
        accepted
    );
}

#[test]
#[trace("FR-312-AC-2", "FR-312-AC-3", "FR-312-AC-6")]
fn tc_m70_observation_and_adverse_rejection_fence_before_output() {
    let mut cut = candidate();
    let methods = vec![method("qualification")];
    cut.policy.as_mut().unwrap().mandatory = methods.clone();
    cut.current.agreement = Some((c("record"), methods));
    let lab = agreed(&mut cut);
    let w = lab.writer();
    let record = run(&cut, Outcome::Failed);
    local(&mut cut, "E319", 40, Actor::QualificationReader);
    cut.run = Some(record.clone());
    cut.bytes = vec![40];
    let seen = lab.submit(&w, &cut, 3, "M70-T29-Agreed");
    assert_eq!(seen["result"]["transition"]["emitted_events"], json!([]));
    assert_eq!(lab.state().plans[0].evidence.len(), 0);
    local(&mut cut, "E282", 41, Actor::EvidenceProducer);
    let mut item = proof(&cut, "qualification");
    item.ordinary_fit = None;
    item.qualification = Some(record);
    cut.current.receipts = None;
    attach(&mut cut, item, "adverse");
    let rejected = lab.submit(&w, &cut, 4, "M70-T25-Agreed");
    let event = &rejected["result"]["transition"]["emitted_events"][0];
    assert_eq!(
        event["producer_identity"]["id"],
        w.authority.subject.issued_id
    );
    assert_eq!(event["causation_event_id"], json!(cut.original));
    assert_eq!(lab.owner.lock().unwrap().selectors, [2, 1, 2, 1]);
    let path = lab.dir.path().join("assessment.json");
    let mut stored: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    stored["snapshot"]["history"][4]["permission"] = Value::Null;
    stored["checksum"] = json!(digest(
        canonical_json(&stored["snapshot"]).unwrap().as_bytes()
    ));
    fs::write(&path, serde_json::to_vec(&stored).unwrap()).unwrap();
    assert!(lab.call(&w, "assurance_depth.original", &cut, 4).is_err());
}

#[test]
#[trace("FR-312-AC-2", "FR-312-AC-3", "FR-312-AC-6")]
fn tc_m70_latest_coverage_loss_findings_and_rejection_each_pend() {
    let mut cut = candidate();
    let methods = vec![method("review"), method("second")];
    cut.policy.as_mut().unwrap().mandatory = methods.clone();
    cut.current.agreement = Some((c("record"), methods));
    let lab = agreed(&mut cut);
    let w = lab.writer();
    local(&mut cut, "E282", 23, Actor::EvidenceProducer);
    let first = proof(&cut, "review");
    attach(&mut cut, first.clone(), "accepted");
    lab.submit(&w, &cut, 3, "M70-T09-Agreed");
    cut.current.receipts = Some(vec![first.clone()]);
    local(&mut cut, "E282", 24, Actor::EvidenceProducer);
    let mut second = proof(&cut, "second");
    second.receipt = r("second-proof");
    attach(&mut cut, second, "accepted");
    lab.submit(&w, &cut, 4, "M70-T08-Gathering");
    local(&mut cut, "E282", 25, Actor::EvidenceProducer);
    let mut fresh = proof(&cut, "review");
    fresh.receipt = r("fresh-proof");
    attach(&mut cut, fresh, "accepted");
    cut.current.receipts = None;
    assert_eq!(
        lab.call(&w, "assurance_depth.submit", &cut, 5).unwrap()["source"],
        "M70/current-coverage"
    );
    cut.current.receipts = Some(vec![first]);
    lab.submit(&w, &cut, 5, "M70-T09-Enough");
    for (version, kind) in [(6_u64, "E192"), (7, "E193"), (8, "E195")] {
        local(
            &mut cut,
            kind,
            20 + u128::from(version),
            Actor::FindingReader,
        );
        cut.original.issuer = BOARD.into();
        cut.bytes = kind.as_bytes().to_vec();
        cut.observation = Some(Observation::Source(cut.original.clone(), r(kind)));
        let result = lab.submit(&w, &cut, version, &format!("M70-T18-{kind}-Gathering"));
        assert!(result["permission"].is_object());
        assert_eq!(result["result"]["transition"]["emitted_events"], json!([]));
    }
    local(
        &mut cut,
        "M70-DecisionEvaluation",
        29,
        Actor::AssessmentDecider,
    );
    cut.current.findings = Some((c("index"), vec![r("blocking")]));
    evaluation(&mut cut, "rejected");
    lab.submit(&w, &cut, 9, "M70-T16-Gathering");
    assert_eq!(
        lab.owner.lock().unwrap().selectors,
        [2, 1, 2, 1, 2, 1, 2, 1, 2, 1]
    );
    assert_eq!(lab.state().plans[0].evidence.len(), 3);
}

#[test]
#[trace("FR-312-AC-1", "FR-312-AC-3")]
fn tc_m70_exact_local_risk_refusal_and_distinct_dispute() {
    let mut cut = candidate();
    let lab = Lab::new(&cut);
    let w = lab.writer();
    lab.submit(&w, &cut, 0, "M70-T02");
    local(&mut cut, "M70-DepthRequest", 83, Actor::DepthProposer);
    cut.policy.as_mut().unwrap().risk = Err(vec![c("missing")]);
    let request = json!({"occurred_at":AT,"plan":cut.plan,"expected_revision":"1",
        "original_operation":r("attempt"),"proposed_scope":cut.scope.subject});
    envelope(&mut cut, &request, "1", None);
    let refused = lab.submit(&w, &cut, 1, "M70-T05");
    assert_eq!(
        refused["result"]["transition"]["diagnostics"],
        json!([c("missing")])
    );
    assert_eq!(lab.state().plans[0].version, 1);
    cut.policy.as_mut().unwrap().risk = Ok(c("risk"));
    assert_eq!(
        lab.call(&w, "assurance_depth.reconcile", &cut, 1).unwrap(),
        refused
    );
    cut.original = event(84);
    envelope(&mut cut, &request, "1", None);
    assert!(lab.call(&w, "assurance_depth.submit", &cut, 1).is_err());
    choose(&lab, &w, &mut cut);
    local(&mut cut, "E501", 85, Actor::IndependentReviewer);
    cut.grant.principal.id = "reviewer".into();
    let objection = json!({"occurred_at":AT,"plan":cut.plan,"objection":c("reason")});
    envelope(&mut cut, &objection, "1", Some(&event(21)));
    lab.submit(&w, &cut, 2, "M70-T07");
    let plan = lab.state().plans.remove(0);
    assert_eq!(plan.phase, Phase::Proposed);
    assert!(plan.duties.is_empty() && plan.agreement.is_none());
}

#[test]
#[trace("FR-312-AC-2", "FR-312-AC-5")]
fn tc_m70_one_shot_expiry_and_historical_workflow_do_not_award_evidence() {
    let mut cut = candidate();
    cut.policy.as_mut().unwrap().duration = Some((60, cut.clock.clone()));
    let lab = agreed(&mut cut);
    let w = lab.writer();
    let duty = lab.state().plans[0].duties[0].clone();
    let (_, clock, due) = duty.deadline.clone().unwrap();
    local(&mut cut, "E282", 23, Actor::EvidenceProducer);
    let first = proof(&cut, "review");
    attach(&mut cut, first.clone(), "accepted");
    lab.submit(&w, &cut, 3, "M70-T08-Agreed");
    local(&mut cut, "M70-ScopedReadback", 24, Actor::SourceReader);
    cut.bytes = vec![24];
    cut.observation = Some(Observation::Expired(
        Box::new(duty.clone()),
        c("admission"),
        clock.clone(),
        due + 1,
    ));
    assert_eq!(
        lab.call(&w, "assurance_depth.submit", &cut, 4).unwrap()["source"],
        "M70/owner-observation"
    );
    cut.observation = Some(Observation::Expired(
        Box::new(duty),
        c("admission"),
        clock,
        due,
    ));
    lab.submit(&w, &cut, 4, "M70-T18-Readback-Enough");
    cut.original = event(25);
    cut.bytes = vec![25];
    let mut workflow = r("historical");
    workflow.issued_id = "M71-run-and-gate".into();
    cut.observation = Some(Observation::Source(event(86), workflow));
    lab.submit(&w, &cut, 5, "M70-T18-Readback-Enough");
    assert_eq!(lab.state().plans[0].evidence, [first]);
}
