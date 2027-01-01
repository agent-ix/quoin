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

use super::model::*;
use super::reducer;
use crate::ops::design_approval::model::{COMMON_REVISION, QUOIN, SpecRef, digest};
use ix_factory_contracts::{Validate, machine::MachineOperatingContract};
use ix_trace_rs::trace;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) const AT: &str = "2026-12-31T12:00:00Z";
pub(crate) fn r(kind: &str) -> Reference {
    Reference {
        kind: kind.into(),
        issuer: QUOIN.into(),
        issued_id: format!("original-{kind}"),
    }
}
pub(crate) fn c(kind: &str) -> Coordinate {
    Coordinate {
        subject: r(kind),
        revision: "1".into(),
    }
}
pub(crate) fn event(n: u128) -> EventId {
    EventId {
        issuer: QUOIN.into(),
        event_id: uuid::Uuid::from_u128(n).to_string(),
    }
}
fn principal(id: &str) -> Principal {
    Principal {
        issuer: QUOIN.into(),
        id: id.into(),
    }
}
pub(crate) fn method(id: &str) -> RequiredMethod {
    RequiredMethod {
        method: c(id),
        qualification: id.starts_with("qualification"),
    }
}

pub(crate) fn base(subject: Subject) -> Cut {
    Cut {
        id: c("cut"),
        program: c("program"),
        scope: Scope {
            subject: subject.clone(),
            pins: vec![r("model"), r("implementation")],
            authors: vec![principal("author")],
        },
        grant: Grant {
            principal: principal("reviewer"),
            actor: Actor::SourceReader,
            role: c("role"),
            task: c("task"),
            authority: c("authority"),
            scope: subject,
        },
        policy: Some(Policy {
            revision: c("policy"),
            mandatory: vec![method("review")],
            risk: Ok(c("risk")),
            duration: None,
            agreement_duration: None,
        }),
        original: event(20),
        kind: "E015".into(),
        bytes: vec![10],
        plan: c("assurance_plan"),
        predecessor: None,
        record: Some(c("record")),
        current: Current {
            receipts: Some(vec![]),
            latest: Some(vec![]),
            findings: Some((c("findings"), vec![])),
            status: Some((c("status"), true)),
            agreement: Some((c("record"), vec![method("review")])),
            fences: Some((c("eligibility"), c("applicability"))),
        },
        proof: None,
        run: None,
        observation: None,
        peer: None,
        committed_at: None,
        clearance: None,
        timestamp: AT.into(),
        clock: r("clock"),
    }
}
pub(crate) fn proof(cut: &Cut, name: &str) -> Proof {
    Proof {
        original: cut.original.clone(),
        version: 2,
        plan: cut.plan.clone(),
        scope: cut.scope.clone(),
        method: c(name),
        producer: cut.grant.principal.clone(),
        receipt: r("proof"),
        references: vec![
            json!({"id":"first"}).as_object().unwrap().clone(),
            json!({"id":"second"}).as_object().unwrap().clone(),
        ],
        ordinary_fit: Some(true),
        qualification: None,
    }
}

pub(crate) fn run(cut: &Cut, outcome: Outcome) -> Run {
    Run {
        id: c("run"),
        plan: cut.plan.clone(),
        scope: cut.scope.clone(),
        method: c("qualification"),
        recorded: event(40),
        outbox: event(40),
        model: r("model"),
        implementation: r("implementation"),
        limits: Object::new(),
        custody: r("cleanup"),
        outcome,
        basis: Basis::Sealed {
            comparison: event(41),
            manifest: c("manifest"),
            run: c("run"),
            fit: Some(true),
            complete: true,
            mismatches: if outcome == Outcome::Failed {
                vec![(c("row"), c("case"), Some(true))]
            } else {
                vec![]
            },
        },
    }
}

pub(crate) fn envelope(cut: &mut Cut, payload: &Value, version: &str, cause: Option<&EventId>) {
    let mut model = c("machine");
    model.revision = MODEL.into();
    model.subject.issued_id = "M70".into();
    let issuer = match cut.kind.as_str() {
        "E281" | "E501" => "Authorized reviewer",
        "E282" => "Review or proof producer",
        _ => "Assessment authority",
    };
    cut.bytes=serde_json::to_vec(&json!({
        "event_id":cut.original,"event_kind":cut.kind,"schema_version":version,
        "producer":issuer,"producer_identity":cut.grant.principal,
        "subject_kind":"assurance_plan","subject_id":cut.plan.subject,"subject_revision":cut.plan,
        "occurred_at":{"clock":cut.clock,"timestamp":AT},"observed_at":AT,
        "authority_reference":cut.grant.authority,"model_revision":model,"correlation_id":"group",
        "causation_event_id":cause,"evidence_references":[],"program_revision":cut.program,"payload":payload
    })).unwrap();
}

pub(crate) fn local(cut: &mut Cut, kind: &str, n: u128, actor: Actor) {
    cut.kind = kind.into();
    cut.original = event(n);
    cut.grant.actor = actor;
}

pub(crate) fn evaluation(cut: &mut Cut, kind: &str) {
    let mut operation = r("decision");
    operation.issued_id.clone_from(&cut.original.event_id);
    let payload = json!({"occurred_at":AT,"plan":cut.plan,"expected_revision":cut.plan.revision,"decision_kind":kind,"governing_authority":cut.grant.authority,"original_operation":operation,"decision_evidence":cut.record});
    envelope(cut, &payload, "1", None);
}

pub(crate) fn propose(cut: &mut Cut) {
    let payload = json!({"occurred_at":AT,"risk":c("risk"),"methods":cut.policy.as_ref().unwrap().mandatory,"scope":cut.scope.subject});
    envelope(cut, &payload, "1", None);
}
pub(crate) fn agree(cut: &mut Cut, proposal: &EventId) {
    let payload = json!({"occurred_at":AT,"assessment_plan":cut.plan,"acceptance":cut.record});
    envelope(cut, &payload, "1", Some(proposal));
}
pub(crate) fn attach(cut: &mut Cut, p: Proof, disposition: &str) {
    let mut payload = json!({"occurred_at":AT,"required_method":p.method,"evidence":p.references});
    if p.version == 2 {
        if let Some(run) = &p.qualification {
            payload = json!({"occurred_at":AT,"kind":"qualification","required_method":p.method,"evidence":p.references,"plan_id":p.plan.subject,"plan_revision":p.plan,
                "subject":p.scope.subject,"subject_revision":p.scope.subject,"qualification_record":run.recorded,"run_id":run.id,"model_revision":run.model,
                "implementation_revision":run.implementation,"limits":run.limits,"outcome":run.outcome,"disposition":disposition});
        } else {
            payload["kind"] = json!("review_proof");
        }
    }
    envelope(cut, &payload, &p.version.to_string(), None);
    cut.proof = Some(p);
}
pub(crate) fn design() -> Subject {
    Subject::Design(Revision {
        specification: SpecRef {
            repository: "fixture/repository".into(),
            specification_id: "S1".into(),
        },
        revision: "revision".into(),
    })
}

fn witness(phase: Phase, guard: &str, kind: &str, actor: Actor) -> (Plan, Cut) {
    let mut cut = base(design());
    let (mut plan, _) = reducer::admission(&cut).unwrap();
    plan.phase = phase;
    plan.proposal = Some((event(1), principal("lead")));
    plan.risk = Some(c("risk"));
    plan.methods = vec![method("review")];
    plan.agreement = Some((event(2), c("record")));
    plan.hold = Some(event(3));
    cut.clearance = Some((event(3), true));
    local(&mut cut, kind, 20, actor);
    if matches!(kind, "E192" | "E193" | "E195" | "E196") {
        cut.original.issuer = crate::ops::design_approval::model::BOARD.into();
    }
    match guard {
        "DepthCurrent" => {
            if phase != Phase::Proposed {
                cut.predecessor = Some(cut.plan.clone());
                cut.plan.revision = "2".into();
            }
            propose(&mut cut);
        }
        "RiskUnverified" => {
            cut.policy.as_mut().unwrap().risk = Err(vec![c("source")]);
            let payload = json!({"occurred_at":AT,"plan":cut.plan,"expected_revision":"1","original_operation":r("attempt"),"proposed_scope":cut.scope.subject});
            envelope(&mut cut, &payload, "1", None);
        }
        "DepthAgreement" => agree(&mut cut, &event(1)),
        "DepthDispute" => {
            let payload = json!({"occurred_at":AT,"plan":cut.plan,"objection":c("reason")});
            envelope(&mut cut, &payload, "1", Some(&event(1)));
        }
        "DecideAccepted" => {
            let mut previous = proof(&cut, "review");
            previous.original = event(4);
            plan.evidence = vec![previous];
            cut.current.receipts = Some(plan.evidence.clone());
            evaluation(&mut cut, "accepted");
        }
        "DecideRejected" => {
            cut.current.findings = Some((c("index"), vec![r("blocking")]));
            evaluation(&mut cut, "rejected");
        }
        "DecideIncomplete" => evaluation(&mut cut, "accepted"),
        "HoldRequested" => evaluation(&mut cut, "held"),
        "VerifiedEmptyCoverage" => {
            plan.methods.clear();
            cut.policy.as_mut().unwrap().mandatory.clear();
            cut.current.agreement = Some((c("record"), vec![]));
            evaluation(&mut cut, "coverage_check");
        }
        "DecisionSupersedes" | "OriginalRetirement" | "OriginalReviewSupersedes" => {
            cut.observation = Some(Observation::Retirement(cut.original.clone(), c("reason")));
            if guard == "DecisionSupersedes" {
                bind_successor(&mut cut);
                evaluation(&mut cut, "superseded");
            }
        }
        "RetirementProgress" | "RetirementSettled" => {
            plan.retirement = Some(Retirement {
                first: event(5),
                phase: Phase::Agreed,
                frozen: c("frozen"),
                requests: vec![],
                settlement: None,
            });
            cut.observation = Some(if guard == "RetirementProgress" {
                Observation::Progress(event(5), r("readback"))
            } else {
                Observation::Settled(event(5), c("frozen"), vec![])
            });
        }
        "SourceObservation"
        | "BoardFindingObservation"
        | "DesignChanges"
        | "GroundedApprovalObservation" => {
            cut.observation = Some(Observation::Source(
                cut.original.clone(),
                r(if guard == "SourceObservation" {
                    "E191"
                } else {
                    kind
                }),
            ));
        }
        "QualificationObservation" => {
            plan.methods = vec![method("qualification")];
            let original = run(&cut, Outcome::Passed);
            cut.original = original.recorded.clone();
            cut.run = Some(original);
        }
        _ => evidence_case(&mut plan, &mut cut, guard),
    }
    (plan, cut)
}

fn evidence_case(plan: &mut Plan, cut: &mut Cut, guard: &str) {
    let mut incoming = proof(cut, "review");
    if guard == "BoundFailure" {
        plan.methods = vec![method("qualification")];
        incoming.method = c("qualification");
        incoming.ordinary_fit = None;
        incoming.qualification = Some(run(cut, Outcome::Failed));
    }
    if guard == "InsufficientOrStillHeld" {
        incoming.ordinary_fit = Some(false);
    }
    if guard.ends_with("Partial") {
        plan.methods.push(method("second"));
    }
    cut.current.agreement = Some((c("record"), plan.methods.clone()));
    attach(
        cut,
        incoming,
        if guard == "BoundFailure" {
            "adverse"
        } else {
            "accepted"
        },
    );
}

fn remove_guard(plan: &mut Plan, cut: &mut Cut, guard: &str) -> &'static str {
    match guard {
        "DepthCurrent" => {
            cut.policy.as_mut().unwrap().risk = Err(vec![c("risk-index")]);
            "M70/current-risk-methods"
        }
        "RiskUnverified" => {
            cut.policy.as_mut().unwrap().risk = Err(vec![]);
            "M70/risk-sources"
        }
        "DepthAgreement" => {
            plan.proposal.as_mut().unwrap().1 = cut.grant.principal.clone();
            "M70/independent-reviewer"
        }
        "DepthDispute" => {
            plan.proposal.as_mut().unwrap().0 = event(99);
            "M70/original-proposal"
        }
        "HoldRequested" => {
            plan.scope.authors.push(cut.grant.principal.clone());
            cut.scope = plan.scope.clone();
            "M70/independent-decider"
        }
        "DecideAccepted" => {
            cut.current.findings = None;
            "M46/closure"
        }
        "DecideRejected" => {
            cut.current.findings = None;
            "M70/rejection-basis"
        }
        "DecideIncomplete" => {
            cut.current.latest = None;
            "M70/missing-methods"
        }
        "VerifiedEmptyCoverage" => {
            cut.current.agreement = None;
            "M70/empty-coverage"
        }
        "QualificationObservation" => {
            cut.run.as_mut().unwrap().outbox = event(98);
            "M76/basis"
        }
        "EligibleComplete" => {
            cut.current.receipts = None;
            "M70/current-coverage"
        }
        "EligiblePartial" => {
            cut.current.agreement.as_mut().unwrap().1.pop();
            "M70/current-coverage"
        }
        "HeldEligibleComplete" => {
            cut.clearance = None;
            "M70/hold-clearance"
        }
        "HeldEligiblePartial" => {
            cut.clearance = Some((event(94), true));
            "M70/hold-clearance"
        }
        "BoundFailure" => {
            let run = cut.proof.as_mut().unwrap().qualification.as_mut().unwrap();
            let Basis::Sealed { mismatches, .. } = &mut run.basis else {
                panic!("expected comparator")
            };
            mismatches[0].2 = None;
            "E282/method-fit"
        }
        "InsufficientOrStillHeld" => {
            cut.proof.as_mut().unwrap().ordinary_fit = None;
            "E282/method-fit"
        }
        "OriginalRetirement" | "OriginalReviewSupersedes" => {
            cut.observation = Some(Observation::Retirement(event(90), c("reason")));
            "M70/first-candidate"
        }
        "DecisionSupersedes" => {
            cut.peer = None;
            "M70/first-candidate"
        }
        "RetirementProgress" => {
            cut.observation = Some(Observation::Progress(event(6), r("pending")));
            "M68/M31/frozen-custody"
        }
        "RetirementSettled" => {
            cut.observation = Some(Observation::Settled(event(5), c("foreign"), vec![]));
            "M68/M31/frozen-custody"
        }
        "SourceObservation"
        | "BoardFindingObservation"
        | "DesignChanges"
        | "GroundedApprovalObservation" => {
            cut.observation = Some(Observation::Source(
                cut.original.clone(),
                r("unrelated-proof"),
            ));
            "M70/owner-observation"
        }
        _ => panic!("uncovered guard {guard}"),
    }
}

type Rows = BTreeMap<&'static str, (&'static str, &'static str, &'static str)>;
fn reachable_rows(operating: &MachineOperatingContract) -> Rows {
    let table = MACHINE
        .split_once("## Transitions\n")
        .unwrap()
        .1
        .split_once("## Operating Rules")
        .unwrap()
        .0;
    let rows: Rows = table
        .lines()
        .filter(|line| line.starts_with("| ") && !line.starts_with("| From"))
        .map(|line| {
            let row = line
                .trim_matches('|')
                .split('|')
                .map(str::trim)
                .collect::<Vec<_>>();
            (row[2], (row[0], row[1], row[3]))
        })
        .collect();
    assert_eq!(rows.len(), 70);
    let mut reached = BTreeSet::from([operating.initial_state.as_str()]);
    let mut exits = operating
        .terminal_states
        .iter()
        .map(String::as_str)
        .collect::<BTreeSet<_>>();
    for _ in 0..10 {
        for &(from, to, _) in rows.values() {
            if reached.contains(from) {
                reached.insert(to);
            }
            if exits.contains(to) {
                exits.insert(from);
            }
        }
    }
    assert_eq!(reached.len(), 10);
    assert_eq!(reached, exits);
    rows
}

#[test]
#[trace("FR-312-AC-7", "FR-312-AC-1", "FR-312-AC-2", "FR-312-AC-5")]
fn tc_m70_all_operating_rows_and_unknown_dispositions() {
    assert_eq!(digest(MACHINE.as_bytes()), HASH);
    let doc = quoin_quire::validate::frontmatter(MACHINE).unwrap();
    let operating: MachineOperatingContract =
        serde_json::from_value(doc["operating_contract"].clone()).unwrap();
    operating.validate().unwrap();
    assert_eq!(operating.common_revision, COMMON_REVISION);
    assert_eq!(operating.guards.len(), 25);
    assert_eq!(operating.transitions.len(), 70);
    let mut rows = reachable_rows(&operating);
    for row in operating.transitions {
        let (from, to, guard) = rows.remove(row.operation.as_str()).unwrap();
        let actor = serde_json::from_value(json!(row.actor)).unwrap();
        let (plan, mut cut) = witness(
            serde_json::from_value(json!(from)).unwrap(),
            guard,
            row.event.rsplit('/').next().unwrap(),
            actor,
        );
        let (next, selection) = reducer::transition(&plan, &cut, plan.version, event(30))
            .unwrap_or_else(|error| panic!("{} {error:?}", row.id));
        assert_eq!(selection.row, row.id);
        assert_eq!(selection.operation, row.operation);
        assert_eq!(selection.guard, guard);
        assert_eq!(format!("{:?}", next.phase), to);
        assert!(row.permitted_effects.is_empty() && selection.permitted_effects.is_empty());
        let events = selection
            .emitted_events
            .iter()
            .map(|e| format!("{QUOIN}/{}", e.event_kind))
            .collect::<Vec<_>>();
        assert_eq!(events, row.emitted_events);
        for output in selection.emitted_events {
            assert_eq!(output.event_id, event(30));
            assert_eq!(output.subject_revision, next.key);
            assert_eq!(output.payload.occurred_at, AT);
            assert_eq!(
                output.causation_event_id.as_ref(),
                Some(if to == "Superseded" {
                    &plan.retirement.as_ref().unwrap().first
                } else {
                    &cut.original
                })
            );
            assert_eq!(format!("{:?}", output.payload.result), to);
        }
        if !selection.diagnostics.is_empty() {
            assert_eq!(plan, next);
            assert_eq!(
                selection.diagnostics,
                vec![c(if guard == "RiskUnverified" {
                    "source"
                } else {
                    "review"
                })]
            );
        }
        let mut wrong = cut.clone();
        wrong.grant.actor = if actor == Actor::SourceReader {
            Actor::DepthProposer
        } else {
            Actor::SourceReader
        };
        assert!(
            reducer::transition(&plan, &wrong, plan.version, event(30)).is_err(),
            "{}",
            row.id
        );
        let mut source = plan.clone();
        let expected = remove_guard(&mut source, &mut cut, guard);
        if matches!(
            cut.kind.as_str(),
            "E280" | "E281" | "E501" | "E282" | "M70-DepthRequest" | "M70-DecisionEvaluation"
        ) {
            assert!(super::wire::decode(&cut).is_some(), "{}", row.id);
        }
        let before = source.clone();
        let missing = reducer::transition(&source, &cut, source.version, event(30)).unwrap_err();
        assert_eq!(before, source);
        assert_eq!(missing.source, expected, "{}", row.id);
        assert_eq!(
            serde_json::to_value(&missing).unwrap(),
            json!({"source":expected,"disposition":missing.disposition})
        );
        let binding = operating.guards.iter().find(|g| g.clause == guard).unwrap();
        assert_eq!(missing.disposition, binding.on_unknown, "{}", row.id);
    }
    assert!(rows.is_empty());
}

#[test]
#[trace("FR-312-AC-1", "FR-312-AC-3", "FR-312-AC-7")]
fn tc_m70_creation_risk_independence_and_history() {
    let mut source = base(design());
    assert_eq!(reducer::admission(&source).unwrap().1.row, "M70-T01");
    source.kind = "E016".into();
    assert_eq!(reducer::admission(&source).unwrap().1.row, "M70-T01");
    let (chosen, mut agreement) = witness(
        Phase::Chosen,
        "DepthAgreement",
        "E281",
        Actor::IndependentReviewer,
    );
    for who in ["lead", "author"] {
        agreement.grant.principal = principal(who);
        agree(&mut agreement, &event(1));
        assert_eq!(
            reducer::transition(&chosen, &agreement, 1, event(10))
                .unwrap_err()
                .source,
            "M70/independent-reviewer"
        );
    }
    let (plan, mut cut) = witness(
        Phase::Proposed,
        "DepthCurrent",
        "E280",
        Actor::DepthProposer,
    );
    cut.policy
        .as_mut()
        .unwrap()
        .mandatory
        .push(method("second"));
    assert!(reducer::transition(&plan, &cut, 1, event(10)).is_err());
    cut.policy.as_mut().unwrap().risk = Ok(c("wrong-risk"));
    cut.policy.as_mut().unwrap().mandatory.pop();
    assert!(reducer::transition(&plan, &cut, 1, event(10)).is_err());
    let (mut plan, cut) = witness(Phase::Held, "DepthCurrent", "E280", Actor::DepthProposer);
    plan.evidence.push(proof(&cut, "review"));
    plan.duties.push(Duty {
        request: c("request"),
        program: cut.program.clone(),
        scope: plan.scope.clone(),
        methods: plan.methods.clone(),
        plan: plan.key.clone(),
        method: c("review"),
        agreement: plan.agreement.clone().unwrap(),
        policy: c("policy"),
        deadline: None,
    });
    let next = reducer::transition(&plan, &cut, 1, event(10)).unwrap().0;
    assert_ne!(next.key, plan.key);
    assert_eq!(next.duties, plan.duties);
    assert!(next.evidence.is_empty() && next.agreement.is_none());
    let mut terminal = plan.clone();
    terminal.phase = Phase::Rejected;
    let mut original = cut.clone();
    original.plan.clone_from(&terminal.key);
    assert_eq!(
        reducer::transition(&terminal, &original, 1, event(10))
            .unwrap_err()
            .source,
        "M70-T24/terminal"
    );
}

#[test]
#[trace("FR-312-AC-2", "FR-312-AC-4")]
fn tc_m70_qualification_versions_fit_and_precedence() {
    let (plan, mut cut) = witness(Phase::Held, "BoundFailure", "E282", Actor::EvidenceProducer);
    cut.current.receipts = None;
    cut.clearance = None;
    let mut p = cut.proof.clone().unwrap();
    let actual = |cut: &Cut| reducer::transition(&plan, cut, 1, event(30)).map(|(_, s)| s.row);
    let mut run = p.qualification.take().unwrap();
    if let Basis::Sealed {
        mismatches,
        complete,
        ..
    } = &mut run.basis
    {
        mismatches.push((c("row2"), c("case2"), None));
        *complete = false;
    }
    p.qualification = Some(run.clone());
    attach(&mut cut, p.clone(), "adverse");
    assert_eq!(actual(&cut).unwrap(), "M70-T25-Held");
    if let Basis::Sealed { mismatches, .. } = &mut run.basis {
        mismatches[0].2 = Some(false);
    }
    p.qualification = Some(run.clone());
    attach(&mut cut, p.clone(), "insufficient");
    assert!(actual(&cut).is_err());
    if let Basis::Sealed {
        mismatches,
        complete,
        ..
    } = &mut run.basis
    {
        mismatches.pop();
        *complete = true;
    }
    p.qualification = Some(run.clone());
    attach(&mut cut, p.clone(), "insufficient");
    assert_eq!(actual(&cut).unwrap(), "M70-T27-Held");
    run.basis = Basis::Interrupted(event(50), run.id.clone(), c("winner"), c("no-seal"));
    p.qualification = Some(run.clone());
    attach(&mut cut, p.clone(), "insufficient");
    assert!(actual(&cut).is_err());
    run.outcome = Outcome::Inconclusive;
    p.qualification = Some(run.clone());
    attach(&mut cut, p.clone(), "insufficient");
    assert_eq!(actual(&cut).unwrap(), "M70-T27-Held");
    run.basis = Basis::Legacy;
    run.outcome = Outcome::Failed;
    p.version = 1;
    p.qualification = Some(run);
    attach(&mut cut, p.clone(), "adverse");
    assert_eq!(actual(&cut).unwrap(), "M70-T25-Held");
    p.version = 2;
    attach(&mut cut, p, "adverse");
    assert!(actual(&cut).is_err());
    let (plan, mut cut) = witness(
        Phase::Agreed,
        "EligibleComplete",
        "E282",
        Actor::EvidenceProducer,
    );
    let mut ordinary = proof(&cut, "review");
    ordinary.version = 1;
    attach(&mut cut, ordinary, "accepted");
    assert_eq!(
        reducer::transition(&plan, &cut, 1, event(30))
            .unwrap()
            .1
            .row,
        "M70-T08-Agreed"
    );
}

pub(crate) fn bind_successor(cut: &mut Cut) {
    let mut source = event(91);
    source.issuer = crate::ops::design_approval::model::BOARD.into();
    cut.observation = Some(Observation::Retirement(source.clone(), c("replacement")));
    cut.peer = Some(Peer::Retirement(Box::new(RetirementSource {
        kind: "E196".into(),
        event: source,
        bytes: b"frozen original E196".to_vec(),
        occurred_at: AT.into(),
        scope: cut.scope.clone(),
        reason: c("replacement"),
        successor: Some(c("successor")),
    })));
}
