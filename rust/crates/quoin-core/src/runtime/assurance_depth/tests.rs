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

mod prior;

#[test]
#[trace("FR-312-AC-6")]
fn tc_m70_runtime_enrollment_rejects_a_different_full_domain() {
    let cut = candidate();
    let lab = Lab::new(&cut);
    lab.enrolled.set(true);
    let domain = lab.domain(&cut.scope.subject, None).unwrap();
    let source = EnrolledPermissionSources::new(&lab, domain.clone());
    assert_eq!(
        source.domain(&cut.scope.subject, None),
        Some(domain.clone())
    );

    let mut wrong = domain.clone();
    wrong.participant_epoch = "2".into();
    assert_eq!(
        source.domain(&cut.scope.subject, None),
        Some(domain.clone())
    );
    let read = ReadOriginalGroupPermissionDisposition {
        operation: r("operation"),
        domain: wrong,
    };
    assert_eq!(
        source
            .permission_custody(&read, Instant::now() + Duration::from_secs(1))
            .unwrap_err()
            .code,
        ErrorCode::MismatchedPins
    );
}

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
    disconnected: Cell<bool>,
    expected_prior: RefCell<Option<PriorPlan>>,
    issuance: RefCell<Option<Duty>>,
    time: RefCell<String>,
    peer: RefCell<Option<Peer>>,
    custody: RefCell<Vec<Bound<DutyResult>>>,
    effects: RefCell<Vec<Bound<EffectResult>>>,
    lose_local: Cell<bool>,
}
impl Sources for Lab {
    fn compare(
        &self,
        _: &Locator,
        visit: &mut dyn FnMut(&Cut) -> Result<(), CoreError>,
    ) -> Result<(), CoreError> {
        let compared = self.cut.borrow().clone();
        visit(&compared)?;
        if self.lose_local.replace(false) {
            return Err(failure("lab/lost-local-reply"));
        }
        Ok(())
    }
    fn commit_time(&self, clock: &Reference) -> Option<String> {
        (clock == &r("clock")).then(|| self.time.borrow().clone())
    }
    fn issuance(&self, key: &Coordinate) -> Option<Issuance> {
        let duty = self
            .issuance
            .borrow()
            .clone()
            .filter(|d| d.request == *key)?;
        let mut grant = self.cut.borrow().grant.clone();
        grant.authority = c("issuance");
        grant.principal.id = "issuer".into();
        grant.actor = Actor::DutyIssuer;
        Some(Issuance {
            duty,
            grant,
            binding: c("assignment"),
            receiver: c("receiver"),
        })
    }
    fn peer(&self, _: &Locator, _: &Cut) -> Option<Peer> {
        self.peer.borrow().clone()
    }
    fn duty_custody(&self, key: &FrozenRequest) -> Option<Bound<DutyResult>> {
        self.custody
            .borrow()
            .iter()
            .find(|d| d.key.duty.request == key.duty.request)
            .cloned()
    }
    fn effect_custody(&self, key: &FrozenRequest) -> Option<Bound<EffectResult>> {
        self.effects
            .borrow()
            .iter()
            .find(|e| e.key.duty.request == key.duty.request)
            .cloned()
    }
    fn permission_custody(
        &self,
        read: &ReadOriginalGroupPermissionDisposition,
        deadline: Instant,
    ) -> Result<OriginalGroupPermissionDisposition, ContractError> {
        assert!(deadline > Instant::now());
        self.owner
            .lock()
            .unwrap()
            .originals
            .iter()
            .find(|v| v.operation == read.operation && v.domain == read.domain)
            .cloned()
            .ok_or_else(|| ContractError::new(ErrorCode::NoRecord, "no owner original"))
    }
    fn domain(
        &self,
        subject: &Subject,
        prior: Option<&PriorPlan>,
    ) -> Option<SourcePermissionDomain> {
        if self
            .expected_prior
            .borrow()
            .as_ref()
            .is_some_and(|expected| Some(expected) != prior)
        {
            return None;
        }
        self.enrolled.get().then(|| SourcePermissionDomain {
            native_authority: r("runtime"),
            tenant: r("tenant"),
            source_authority: c("authority"),
            participant: r("participant"),
            participant_epoch: "1".into(),
            domain: c("domain"),
            membership_rule: c("rule"),
            source: prior.map_or_else(|| c("source"), |p| p.key.clone()),
            scope: OriginalEvidence {
                source: c("subject"),
                bytes: serde_json::to_vec(&(subject, prior)).unwrap(),
            },
        })
    }
    fn open(
        &self,
        _: &SourcePermissionDomain,
        deadline: Instant,
    ) -> Result<UnixStream, ContractError> {
        assert!(deadline > Instant::now());
        if self.disconnected.get() {
            return Err(ContractError::new(
                ErrorCode::Unavailable,
                "parent channel unavailable",
            ));
        }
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
            disconnected: Cell::new(false),
            expected_prior: RefCell::default(),
            issuance: RefCell::default(),
            time: RefCell::new("2027-01-01T00:10:05.789Z".into()),
            peer: RefCell::default(),
            custody: RefCell::default(),
            effects: RefCell::default(),
            lose_local: Cell::new(false),
        }
    }
    pub(in crate::runtime) fn prior(&self, key: Coordinate, version: u64) {
        self.expected_prior
            .replace(Some(PriorPlan { key, version }));
    }
    pub(in crate::runtime) fn owner_peer(&self, peer: Option<Peer>) {
        self.peer.replace(peer);
    }
    pub(in crate::runtime) fn lose_local(&self) {
        self.lose_local.set(true);
    }
    pub(in crate::runtime) fn disconnect(&self, value: bool) {
        self.disconnected.set(value);
    }
    pub(in crate::runtime) fn authorize(&self, duty: Duty) {
        self.issuance.replace(Some(duty));
    }
    pub(in crate::runtime) fn settle(
        &self,
        winner: EventId,
        frozen: Coordinate,
        proof: &Settlement,
    ) {
        let key = FrozenRequest {
            duty: proof.duty.clone(),
            winner,
            frozen,
        };
        self.custody.borrow_mut().push(Bound {
            key: key.clone(),
            outcome: proof.disposition.clone(),
        });
        self.effects.borrow_mut().push(Bound {
            key,
            outcome: match proof.disposition {
                DutyResult::Closed(..) => {
                    EffectResult::Custody(c("intent"), c("attempt"), proof.effect.clone())
                }
                _ => EffectResult::FinalNonapplication(proof.effect.clone(), c("effect-fence")),
            },
        });
    }
    pub(in crate::runtime) fn handoffs(&self, w: &Writer<'_>, cut: &Cut) -> Vec<Duty> {
        let value = self.call(w, "assurance_depth.original", cut, 0).unwrap();
        serde_json::from_value(value["result"]["transition"]["handoffs"].clone()).unwrap()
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
        let duty = lab.handoffs(&w, &cut).remove(0);
        assert!(
            w.compare_duty(&admission, &duty.request, &mut |_| panic!(
                "missing independent authority"
            ))
            .is_err()
        );
        lab.authorize(duty.clone());
        w.compare_duty(&admission, &duty.request, &mut |exact| {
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
            w.compare_duty(&admission, &duty.request, &mut |_| panic!("late admission"))
                .is_err()
        );
        finalize(&lab, cut, duty, &winner, claim_first);
    }
}

fn finalize(lab: &Lab, mut cut: Cut, duty: Duty, winner: &EventId, claim_first: bool) {
    let w = lab.writer();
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
        duty_proof: None,
        effect_proof: None,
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
    lab.settle(winner.clone(), c("cut"), &proof);
    cut.observation = Some(Observation::Settled(winner.clone(), c("cut"), vec![proof]));
    let held = || {
        assert_eq!(
            lab.call(&w, "assurance_depth.submit", &cut, 4).unwrap()["source"],
            "M68/M31/frozen-custody"
        );
    };
    lab.custody.borrow_mut()[0].key.winner = event(98);
    held();
    lab.custody.borrow_mut()[0].key.winner.clone_from(winner);
    lab.effects.borrow_mut()[0].key.frozen = c("foreign");
    held();
    lab.effects.borrow_mut()[0].key.frozen = c("cut");
    lab.custody.borrow_mut()[0].outcome = settlement_disposition(!claim_first);
    held();
    lab.custody.borrow_mut()[0].outcome = settlement_disposition(claim_first);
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
    let duties = lab.handoffs(&w, &cut);
    assert!(
        w.compare_duty(&locator(&cut, 3), &duties[0].request, &mut |_| panic!(
            "untimed"
        ))
        .is_err()
    );
    local(&mut cut, "E282", 23, Actor::EvidenceProducer);
    let receipt = proof(&cut, "review");
    attach(&mut cut, receipt.clone(), "accepted");
    lab.submit(&w, &cut, 3, "M70-T09-Agreed");
    cut.current.receipts = Some(vec![receipt]);
    check_watch(&lab, &mut cut, &duties[0]);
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
    assert_eq!(
        lab.call(&w, "assurance_depth.submit", &cut, 7).unwrap()["source"],
        "M70/first-candidate"
    );
    bind_successor(&mut cut);
    lab.owner_peer(cut.peer.clone());
    lab.submit(&w, &cut, 7, "M70-T22-Chosen");
    local(&mut cut, "M70-ScopedReadback", 29, Actor::SourceReader);
    cut.bytes = vec![29];
    cut.observation = Some(Observation::Settled(
        event(28),
        c("cut"),
        duties
            .into_iter()
            .map(|duty| Settlement {
                effect: c(&format!("final-{}", duty.method.subject.kind)),
                duty,
                disposition: DutyResult::LocalOnly,
                duty_proof: None,
                effect_proof: None,
            })
            .collect(),
    ));
    let Some(Observation::Settled(winner, frozen, requests)) = &cut.observation else {
        panic!("settlement")
    };
    for proof in requests {
        lab.settle(winner.clone(), frozen.clone(), proof);
    }
    lab.submit(&w, &cut, 8, "M70-Retirement-Finalize");
    assert_eq!(lab.owner.lock().unwrap().selectors, [2, 1, 2, 1, 2, 1]);
}

fn check_watch(lab: &Lab, cut: &mut Cut, duty: &Duty) {
    let w = lab.writer();
    local(cut, "M70-ScopedReadback", 24, Actor::SourceReader);
    cut.observation = Some(Observation::Scheduled(Box::new(Watch {
        duty: duty.clone(),
        event: event(80),
        job: c("job"),
        registration: c("registration"),
        watch: c("watch"),
        missing: r("missing"),
        instance: c("instance"),
        deadline: "2027-01-01T02:00:00Z".into(),
    })));
    cut.bytes = vec![24];
    let Some(Observation::Scheduled(watch)) = &cut.observation else {
        panic!("watch")
    };
    let mut wrong = watch.clone();
    wrong.deadline = AT.into();
    lab.owner_peer(Some(Peer::Scheduled(wrong, watch.clone())));
    assert_eq!(
        lab.call(&w, "assurance_depth.submit", cut, 4).unwrap()["source"],
        "M70/owner-observation"
    );
    lab.owner_peer(Some(Peer::Scheduled(watch.clone(), watch.clone())));
    let seen = lab.submit(&w, cut, 4, "M70-T18-Readback-Gathering");
    assert_eq!(
        lab.call(&lab.writer(), "assurance_depth.original", cut, 4)
            .unwrap(),
        seen
    );
    assert_eq!(lab.state().plans[0].evidence.len(), 1);
}

pub(in crate::runtime) fn qualifying(cut: &Cut, name: &str, n: u128, outcome: Outcome) -> Proof {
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
pub(in crate::runtime) fn index(item: &Proof) -> Latest {
    let run = item.qualification.as_ref().unwrap();
    Latest {
        method: item.method.clone(),
        index: c(&format!("index-{}", item.method.subject.kind)),
        selected: Some(run.id.clone()),
        run: Some(run.clone()),
    }
}

#[test]
#[trace("FR-312-AC-2", "FR-312-AC-4")]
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
    let live = current(&cut);
    assert_eq!(live["verdict"], "allowed");
    assert_eq!(live["comparison"]["receipts"], json!(cut.current.receipts));
    assert_eq!(live["comparison"]["latest"], json!(cut.current.latest));
    assert_eq!(live["original_outbox"]["event_id"], live["original"]);
    let mut unknown = cut.clone();
    unknown.current.receipts = None;
    assert!(current(&unknown)["comparison"]["receipts"].is_null());
    cut.current.latest.as_mut().unwrap()[1].run = None;
    assert_eq!(current(&cut)["verdict"], "unknown");
    let failed = qualifying(&cut, "qualification", 44, Outcome::Failed);
    cut.current.latest.as_mut().unwrap()[0] = index(&failed);
    cut.current.findings = None;
    assert_eq!(current(&cut)["source"], "M76/applicable-adverse");
    assert_eq!(current(&cut)["adverse"], json!(failed.qualification));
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
#[trace("FR-312-AC-3")]
fn tc_m70_legacy_workflow_peer_history_remains_decodable() {
    let cut = candidate();
    let legacy = Peer::Workflow(
        cut.plan.clone(),
        Box::new(cut.scope.clone()),
        c("review"),
        c("run"),
        event(86),
        r("workflow"),
    );
    let bytes = canonical_json(&legacy).unwrap();
    assert_eq!(serde_json::from_str::<Peer>(&bytes).unwrap(), legacy);
}

#[test]
#[trace("FR-312-AC-2", "FR-312-AC-5")]
fn tc_m70_one_shot_expiry_and_historical_workflow_do_not_award_evidence() {
    let mut cut = candidate();
    cut.policy.as_mut().unwrap().duration = Some((60, cut.clock.clone()));
    let lab = agreed(&mut cut);
    let w = lab.writer();

    let duty = lab.handoffs(&w, &cut).remove(0);
    let due = Box::new(duty.deadline.clone().unwrap());
    assert_eq!(due.armed, "2027-01-01T00:10:05.789Z");
    assert_eq!(due.due, "2027-01-01T00:11:05.789Z");
    assert_eq!(due.cause, event(22));
    local(&mut cut, "E282", 23, Actor::EvidenceProducer);
    let first = proof(&cut, "review");
    attach(&mut cut, first.clone(), "accepted");
    lab.submit(&w, &cut, 3, "M70-T08-Agreed");
    local(&mut cut, "M70-ScopedReadback", 24, Actor::SourceReader);
    cut.bytes = vec![24];
    let admission = c("admission");
    let instance = c("instance");
    let mut fence = c("expiry");
    fence.subject.issuer = BOARD.into();
    lab.owner_peer(Some(Peer::Expiry(
        Box::new(duty.clone()),
        admission.clone(),
        instance.clone(),
        due.clone(),
        fence,
    )));
    let mut wrong = due.clone();
    wrong.due = AT.into();
    for (id, time) in [(admission.clone(), wrong), (c("other"), due.clone())] {
        cut.observation = Some(Observation::Expired(
            Box::new(duty.clone()),
            id,
            instance.clone(),
            time,
        ));
        assert_eq!(
            lab.call(&w, "assurance_depth.submit", &cut, 4).unwrap()["source"],
            "M70/owner-observation"
        );
    }
    cut.observation = Some(Observation::Expired(
        Box::new(duty),
        admission,
        instance,
        due,
    ));
    lab.submit(&w, &cut, 4, "M70-T18-Readback-Enough");
    cut.original = event(25);
    let owner = Peer::WorkflowAssured(
        cut.plan.clone(),
        Box::new(cut.scope.clone()),
        c("review"),
        c("run"),
        event(86),
        r("workflow"),
        "Board/intent".into(),
        "definition-hash".into(),
        "definition".into(),
        Box::new(WorkflowAdmission {
            id: "e284-original".into(),
            kind: "workflow.admitted".into(),
            issuer: "ix-flow".into(),
            event_kind: "E284".into(),
            schema_version: "1".into(),
            hash: "e284-hash".into(),
            subject_id: c("run").subject.issued_id,
            subject_revision: 5,
            case_revision: None,
            assignment_epoch: None,
            correlation_id: "Board/intent".into(),
            effect_intent_kind: c("review").subject.kind,
            effect_intent_issuer: c("review").subject.issuer,
            effect_intent_id: c("review").subject.issued_id,
            definition_id: "definition".into(),
            definition_hash: "definition-hash".into(),
            canonical_bytes: b"original-e284".to_vec(),
        }),
    );
    cut.bytes = canonical_json(&owner).unwrap().into_bytes();
    cut.observation = Some(Observation::Source(event(86), r("workflow")));
    for wrong_method in [false, true] {
        let mut wrong = owner.clone();
        if let Peer::WorkflowAssured(_, scope, method, ..) = &mut wrong {
            if wrong_method {
                *method = c("unrelated");
            } else {
                scope.subject = design();
            }
        }
        lab.owner_peer(Some(wrong));
        assert_eq!(
            lab.call(&w, "assurance_depth.submit", &cut, 5).unwrap()["source"],
            "M70/owner-observation"
        );
    }
    lab.owner_peer(Some(owner));
    let seen = lab.submit(&w, &cut, 5, "M70-T18-Readback-Enough");
    assert_eq!(seen["result"]["transition"]["emitted_events"], json!([]));
    assert_eq!(lab.state().plans[0].evidence, [first]);
}

#[test]
#[trace("FR-312-AC-3", "FR-312-AC-5")]
fn tc_m70_separate_commit_clocks_and_original_authority() {
    let mut cut = candidate();
    let p = cut.policy.as_mut().unwrap();
    p.agreement_duration = Some((30, r("clock")));
    p.duration = Some((60, r("clock")));
    let lab = Lab::new(&cut);
    let w = lab.writer();
    lab.submit(&w, &cut, 0, "M70-T02");
    choose(&lab, &w, &mut cut);
    let original = lab.call(&w, "assurance_depth.original", &cut, 0).unwrap();
    let clock = &original["result"]["transition"]["agreement_deadline"];
    assert_eq!(clock["due"], "2027-01-01T00:10:35.789Z");
    assert_eq!(clock["cause"], json!(event(21)));
    lab.time.replace("2027-01-01T00:10:15.111Z".into());
    assert_eq!(
        lab.call(&w, "assurance_depth.reconcile", &cut, 0).unwrap(),
        original
    );
    agreement(&lab, &w, &mut cut);
    let duty = lab.handoffs(&w, &cut).remove(0);
    assert_eq!(
        duty.deadline.as_ref().unwrap().due,
        "2027-01-01T00:11:15.111Z"
    );
    let key = duty.request.clone();
    let mut altered = duty.clone();
    altered.method = c("alias");
    lab.authorize(altered);
    let query = locator(&cut, 3);
    assert!(
        w.compare_duty(&query, &key, &mut |_| panic!("wrong grant"))
            .is_err()
    );
    lab.authorize(duty);
    cut.bytes.push(32);
    lab.replace(cut.clone());
    assert!(
        w.compare_duty(&query, &key, &mut |_| panic!("changed envelope"))
            .is_err()
    );
}

#[test]
#[trace("FR-312-AC-3", "FR-312-AC-4", "FR-312-AC-6")]
fn tc_m70_recovery_resolves_runtime_before_changed_current_use() {
    for committed in [false, true] {
        let mut cut = candidate();
        let lab = agreed(&mut cut);
        let w = lab.writer();
        local(&mut cut, "E282", 23, Actor::EvidenceProducer);
        let evidence = proof(&cut, "review");
        attach(&mut cut, evidence.clone(), "accepted");
        lab.submit(&w, &cut, 3, "M70-T08-Agreed");
        cut.current.receipts = Some(vec![evidence]);
        local(
            &mut cut,
            "M70-DecisionEvaluation",
            24,
            Actor::AssessmentDecider,
        );
        evaluation(&mut cut, "accepted");
        lab.submit(&w, &cut, 4, "M70-T15");
        let mut loss = cut.clone();
        local(&mut loss, "M70-ScopedReadback", 25, Actor::SourceReader);
        loss.bytes = vec![25];
        loss.current.status = Some((c("withdrawal"), false));
        loss.observation = Some(Observation::Source(loss.original.clone(), r("subject")));
        lab.disconnect(!committed);
        lab.lose_ack.set(committed);
        assert!(lab.call(&w, "assurance_depth.submit", &loss, 5).is_err());
        let request = lab.state().intents.remove(0).canonical;
        if !committed {
            assert_eq!(
                lab.call(&lab.writer(), "assurance_depth.current", &cut, 5)
                    .unwrap()["verdict"],
                "allowed"
            );
            assert_eq!(lab.owner.lock().unwrap().selectors, Vec::<u8>::new());
        }
        lab.disconnect(false);
        lab.lose_ack.set(false);
        loss.current.status.clone_from(&cut.current.status);
        let result = lab
            .call(&lab.writer(), "assurance_depth.reconcile", &loss, 5)
            .unwrap();
        assert_eq!(result["result"]["reconciled"][1], committed);
        assert_eq!(
            result["result"]["reconciled"][0]["canonical"],
            json!(request)
        );
        assert!(lab.state().intents.is_empty());
        assert_eq!(
            lab.call(&w, "assurance_depth.original", &loss, 5).unwrap(),
            result
        );
        assert_eq!(
            lab.owner.lock().unwrap().selectors,
            if committed { vec![2, 1, 2] } else { vec![2] }
        );
        assert_eq!(
            lab.call(&w, "assurance_depth.current", &cut, 5).unwrap()["verdict"],
            if committed { "denied" } else { "allowed" }
        );
        assert_eq!(lab.state().plans[0].phase, Phase::Accepted);
    }
}
