// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::unwrap_used,
    reason = "a panic reports the exact failing conformance witness"
)]

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::trace;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::*;
use crate::ops::design_approval::model::{
    ApprovalRequest, COMMON, COMMON_REVISION, Coordinate, Declaration, MACHINE, MODEL_SHA256,
    ReadyCase, Reason, RetirementRequest, Revision, SpecRef, Started, Submission, Withdrawal,
};

const DATE: &str = "2026-12-31T20:00:00Z";
const NEW_DATE: &str = "2026-12-31T21:00:00Z";
const RETIREMENT_EVENT: &str = "0fbbd721-bfcc-4b8a-b825-112c0cd5a531";
const ALLOCATED_EVENT: &str = "17513925-bfba-4cf8-ba09-7be726e3e745";
const ALLOCATED_RETIREMENT: &str = "57915c87-5610-4500-a0eb-adc07027d204";
const TABLE_SHA256: &str = "ca476d45bf5adbb8a018cf8d92d3c4e737bfe4a78571dfb46d160d05e3566db2";

struct Case {
    id: String,
    operation: String,
    from: Phase,
    to: Phase,
    actor: Role,
    event: Kind,
    guard: String,
    on_unknown: Option<OnUnknown>,
    effects: Vec<String>,
    outputs: Vec<String>,
}

fn columns(line: &str) -> Vec<&str> {
    line.trim_matches('|').split('|').map(str::trim).collect()
}

fn contract_cases() -> Vec<Case> {
    let doc = quoin_quire::validate::frontmatter(MACHINE).expect("pinned M02 frontmatter");
    let operating = &doc["operating_contract"];
    assert_eq!(operating["common_contract"], COMMON);
    assert_eq!(operating["common_revision"], COMMON_REVISION);
    assert_eq!(operating["initial_state"], "Draft");
    assert_eq!(operating["clocks"], json!([]));
    let (states, table) = MACHINE
        .split_once("## States\n")
        .unwrap()
        .1
        .split_once("## Transitions\n")
        .unwrap();
    let names = states
        .lines()
        .filter(|line| line.starts_with("| ") && !line.starts_with("| State"))
        .map(|line| columns(line)[0])
        .collect::<BTreeSet<_>>();
    let (rows, output_table) = table.split_once("## Output bindings\n").unwrap();
    let bindings = output_table
        .split_once("## Operating rules")
        .unwrap()
        .0
        .lines()
        .filter(|line| line.starts_with("| M02-T"))
        .map(|line| {
            let values = columns(line);
            let outputs = if values[2] == "—" {
                Vec::new()
            } else {
                values[2].split(", ").map(ToOwned::to_owned).collect()
            };
            (values[0], (values[1], outputs))
        })
        .collect::<BTreeMap<_, _>>();
    let body = rows
        .lines()
        .filter(|line| line.starts_with("| ") && !line.starts_with("| From"))
        .map(|line| {
            let values = columns(line);
            assert_eq!(values[4], "");
            (values[2], (values[0], values[1], values[3]))
        })
        .collect::<BTreeMap<_, _>>();
    assert_reachability(
        names,
        &body,
        operating["terminal_states"].as_array().unwrap(),
    );
    let transitions = operating["transitions"].as_array().unwrap();
    assert_eq!(transitions.len(), 23);
    assert_eq!(body.len(), transitions.len());
    assert_eq!(bindings.len(), transitions.len());
    let ids = transitions
        .iter()
        .map(|row| row["id"].as_str().unwrap())
        .collect::<BTreeSet<_>>();
    assert_eq!(ids.len(), 23);
    transitions
        .iter()
        .map(|entry| {
            let id = entry["id"].as_str().unwrap();
            let operation = entry["operation"].as_str().unwrap();
            let (from, to, guard) = body[operation];
            let (bound, outputs) = &bindings[id];
            assert_eq!(*bound, operation);
            assert_eq!(entry["emitted_events"], json!(outputs));
            assert_eq!(entry["guard_mode"] == "unconditional", guard.is_empty());
            let on_unknown = (!guard.is_empty()).then(|| {
                let clause = operating["guards"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|value| value["clause"] == guard)
                    .unwrap();
                serde_json::from_value(clause["on_unknown"].clone()).unwrap()
            });
            Case {
                id: id.into(),
                operation: operation.into(),
                from: serde_json::from_value(json!(from)).unwrap(),
                to: serde_json::from_value(json!(to)).unwrap(),
                actor: serde_json::from_value(entry["actor"].clone()).unwrap(),
                event: serde_json::from_value(json!(short_kind(entry["event"].as_str().unwrap())))
                    .unwrap(),
                guard: guard.into(),
                on_unknown,
                effects: serde_json::from_value(entry["permitted_effects"].clone()).unwrap(),
                outputs: outputs.clone(),
            }
        })
        .collect()
}

fn assert_reachability(
    names: BTreeSet<&str>,
    body: &BTreeMap<&str, (&str, &str, &str)>,
    terminals: &[Value],
) {
    let mut reachable = BTreeSet::from(["Draft"]);
    loop {
        let previous = reachable.len();
        for (from, to, _) in body.values() {
            if reachable.contains(from) {
                reachable.insert(to);
            }
        }
        if reachable.len() == previous {
            break;
        }
    }
    assert_eq!(names, reachable);
    assert_eq!(names.len(), 8);
    for state in names {
        if !terminals.iter().any(|value| value == state) {
            assert!(
                body.values()
                    .any(|(source, target, _)| *source == state && target != source)
            );
        }
    }
}

fn short_kind(uri: &str) -> &str {
    uri.rsplit('/').next().unwrap()
}

fn reference(id: &str) -> Reference {
    Reference {
        kind: "fixture".into(),
        issuer: QUOIN.into(),
        issued_id: id.into(),
    }
}

fn coordinate(id: &str) -> Coordinate {
    Coordinate {
        subject: reference(id),
        revision: "1".into(),
    }
}

fn event(id: &str) -> EventId {
    EventId {
        issuer: QUOIN.into(),
        event_id: id.into(),
    }
}

fn object(value: Value) -> Object {
    let Value::Object(object) = value else {
        panic!("expected a fixture object")
    };
    object
}

fn who(id: &str) -> Principal {
    Principal {
        issuer: QUOIN.into(),
        id: id.into(),
    }
}

fn reason() -> Reason {
    Reason {
        code: "cancelled".into(),
        detail: "Original authorized withdrawal".into(),
    }
}

struct Witness {
    data: RevisionState,
    event: Envelope<Object>,
    input: Input,
    evidence: Evidence,
    policy: Policy,
}

fn witness(case: &Case) -> Witness {
    let specification = SpecRef {
        repository: "example/design".into(),
        specification_id: "design".into(),
    };
    let revision = Revision {
        specification: specification.clone(),
        revision: "one".into(),
    };
    let mut state = RevisionState::draft(revision.clone(), vec![who("author"), who("coauthor")]);
    state.declaration = Some(event("original-declaration"));
    state.submission = Some(event("original-submission"));
    state.phase = case.from;
    let actor = match case.operation.as_str() {
        "refuse_self_review" => who("coauthor"),
        "request_changes" => who("reviewer"),
        _ => who("actor"),
    };
    let incoming = event("source");
    let finding = Finding {
        id: reference("finding-1"),
        record: object(json!({"id":"finding-1","detail":"original"})),
    };
    let review = Review {
        id: "review-1".into(),
        original: if case.event == Kind::E191 {
            incoming.clone()
        } else {
            event("review")
        },
        revision: revision.clone(),
        reviewer: if case.event == Kind::E191 {
            actor.clone()
        } else {
            who("reviewer")
        },
        methods: vec![object(json!({"id":"base"}))],
        findings: vec![finding.clone()],
    };
    state.review = Some(review.clone());
    state.projected_review = Some(event("projected"));
    state.changes = Some(Changes {
        review: review.clone(),
        projected: event("projected"),
        requested: event("changes"),
        required: vec![finding.clone()],
    });
    state.resubmission = Some(event("resubmission"));
    let input = witness_input(case, &mut state, &actor);
    Witness {
        event: witness_envelope(case, specification, revision, &actor, incoming),
        input,
        data: state,
        evidence: witness_evidence(case, review, finding),
        policy: Policy {
            actor,
            role: case.actor,
            next_id: ALLOCATED_EVENT.into(),
            retirement_id: ALLOCATED_RETIREMENT.into(),
            case_ids: vec!["allocated-M04".into()],
            occurred_at: Occurrence {
                clock: reference("host-clock"),
                timestamp: NEW_DATE.into(),
            },
            observed_at: NEW_DATE.into(),
            current_governing: false,
            pending_obligations: false,
            registered_wait: false,
        },
    }
}

fn witness_input(case: &Case, state: &mut RevisionState, actor: &Principal) -> Input {
    let revision = &state.revision;
    let specification = &revision.specification;
    let successor = if case.operation.contains("with_successor") {
        Retirement::Successor(SpecRef {
            specification_id: "replacement".into(),
            ..specification.clone()
        })
    } else {
        Retirement::Withdrawn(reason())
    };
    let request_id = "04c846af-2468-4092-9c1d-bc95422425ad".to_owned();
    match case.event {
        E015 => Input::Declaration(Declaration {
            occurred_at: DATE.into(),
            specification: specification.clone(),
            revision: revision.clone(),
            requirements: Vec::new(),
        }),
        E016 => Input::Submission(Submission {
            occurred_at: DATE.into(),
            design_revision: revision.clone(),
            machines: Vec::new(),
            contracts: Vec::new(),
        }),
        E322 => Input::Start(Started {
            occurred_at: DATE.into(),
            specification_revision: revision.clone(),
            designer: actor.clone(),
        }),
        E191 => Input::Review,
        E017 => Input::SelfReview,
        E192 => Input::Finding,
        E194 => Input::Verification,
        E331 => Input::Withdrawal(Withdrawal {
            occurred_at: DATE.into(),
            revision: revision.clone(),
            reason: reason(),
        }),
        Kind::ApprovalRequested => Input::Approval(ApprovalRequest {
            occurred_at: DATE.into(),
            owner_approval_request_id: "original-owner-request".into(),
            specification_revision: revision.clone(),
            requested_by: actor.clone(),
        }),
        Kind::RetirementRequested => Input::Retirement(RetirementRequest {
            occurred_at: DATE.into(),
            owner_retirement_request_id: request_id,
            revision: revision.clone(),
            disposition: successor,
            requested_by: actor.clone(),
        }),
        Kind::RetirementPrepared => {
            let receipt = Prepared {
                owner_retirement_request_id: request_id,
                retirement_receipt_id: "retirement-receipt".into(),
                retirement_event_identity: event(RETIREMENT_EVENT),
                revision: revision.clone(),
                disposition: successor,
                occurred_at: DATE.into(),
            };
            state.preparation = Some(receipt.clone());
            Input::Prepared(receipt)
        }
        _ => panic!("no witness for {}", case.operation),
    }
}

fn witness_evidence(case: &Case, review: Review, finding: Finding) -> Evidence {
    Evidence {
        validation: Fact::Known(Validation {
            valid: case.operation != "reject_invalid",
            source_digest: "source".into(),
            diagnostics: Vec::new(),
        }),
        scope_and_requirements: Fact::Known(true),
        coverage: Fact::Known(Coverage {
            missing: if case.operation == "refuse_incomplete" {
                vec!["M02".into()]
            } else {
                Vec::new()
            },
            no_further_design: Some(true),
        }),
        review: Fact::Known(Some(review)),
        review_accepted: Fact::Known(true),
        owner_request_open: true,
        findings: Fact::Known(Some(if case.event == E192 {
            vec![finding]
        } else {
            vec![]
        })),
        findings_answered: Fact::Known(true),
        approval: Fact::Known(if case.operation == "refuse_approval" {
            Approval::Adverse(vec!["current adverse proof".into()])
        } else {
            let repeated = object(json!({"id":"same"}));
            Approval::Allowed(vec![
                vec![object(json!({"id":"first"})), repeated.clone()],
                vec![repeated, object(json!({"id":"last"}))],
            ])
        }),
        withdrawal: Fact::Known(true),
        successor: Fact::Known(true),
        ready_cases: Fact::Known(vec![ReadyCase {
            case: reference("affected-case"),
            case_revision: coordinate("affected-case"),
            governing_plan_revision: coordinate("governing-plan"),
        }]),
        references: vec![reference("original-evidence")],
        owner_proof: None,
    }
}

fn witness_envelope(
    case: &Case,
    specification: SpecRef,
    revision: Revision,
    actor: &Principal,
    incoming: EventId,
) -> Envelope<Object> {
    Envelope {
        event_kind: case.event,
        event_id: incoming,
        producer: case.actor,
        producer_identity: actor.clone(),
        schema_version: "1".into(),
        subject_kind: "specification".into(),
        subject_id: specification,
        subject_revision: revision,
        occurred_at: Occurrence {
            clock: reference("clock"),
            timestamp: DATE.into(),
        },
        observed_at: DATE.into(),
        authority_reference: coordinate("grant"),
        model_revision: coordinate("model"),
        correlation_id: "original".into(),
        causation_event_id: None,
        evidence_references: vec![],
        program_revision: coordinate("program"),
        case_revision: None,
        assignment_epoch: None,
        session_generation: None,
        provider_generation: None,
        effect_intent_id: None,
        payload: Object::new(),
    }
}

#[trace("FR-311-AC-5")]
#[test]
fn tc_m02_pinned_table_all_rows_and_outputs() {
    assert_eq!(
        format!("{:x}", Sha256::digest(MACHINE.as_bytes())),
        MODEL_SHA256
    );
    let table = MACHINE
        .lines()
        .skip(795)
        .take(62)
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    assert_eq!(
        format!("{:x}", Sha256::digest(table.as_bytes())),
        TABLE_SHA256
    );
    for case in contract_cases() {
        let rule = RULES
            .iter()
            .find(|rule| json!(rule.row) == case.id)
            .unwrap();
        assert_eq!(
            (!rule.guard.is_empty()).then_some(rule.on_unknown),
            case.on_unknown
        );
        let proof = witness(&case);
        let actual = transition(
            &proof.data,
            &proof.event,
            &proof.input,
            &proof.evidence,
            &proof.policy,
        )
        .unwrap_or_else(|error| panic!("{} should move: {error:?}", case.id));
        let decision = actual.decision;
        assert_eq!(json!(decision.row), case.id, "{}", case.operation);
        assert_eq!(decision.next, case.to);
        assert_eq!(actual.state.phase, case.to);
        assert_eq!(decision.source_version, proof.data.version);
        assert_eq!(decision.target_version, proof.data.version + 1);
        assert_eq!(decision.evidence, proof.evidence.references);
        assert_eq!(json!(decision.permitted_effects), json!(case.effects));
        let kinds = decision
            .emitted_events
            .iter()
            .map(|output| json!(output.event.event_kind))
            .collect::<Vec<_>>();
        assert_eq!(
            kinds,
            case.outputs
                .iter()
                .map(|kind| json!(short_kind(kind)))
                .collect::<Vec<_>>()
        );
        assert_outputs(&case, &decision);
        assert_envelopes(&proof, &decision);
        validate_schema(&decision, None);
    }
}

#[trace("FR-311-AC-5")]
#[test]
#[ignore = "requires the authorized local Board Git library with the pinned M04 schema"]
fn tc_m02_retirement_output_matches_pinned_board_schema() {
    let repo = std::env::var_os("QUOIN_TEST_BOARD_REPO").expect("set the local Board Git library");
    let source = std::process::Command::new("git")
        .arg("-C").arg(repo).args(["show", "afd561e4c1af20fdad5173eed03e8ee83703547b:spec/machines/plan-and-dependency-order/M04-ReadinessEvaluationRequested.md"])
        .output().unwrap();
    assert!(
        source.status.success(),
        "{}",
        String::from_utf8_lossy(&source.stderr)
    );
    let schema = std::str::from_utf8(&source.stdout).unwrap();
    for case in contract_cases()
        .into_iter()
        .filter(|case| case.operation.starts_with("retire_"))
    {
        let proof = witness(&case);
        let decision = transition(
            &proof.data,
            &proof.event,
            &proof.input,
            &proof.evidence,
            &proof.policy,
        )
        .unwrap()
        .decision;
        validate_schema(&decision, Some(schema));
    }
}

fn validate_schema(decision: &Decision, board_schema: Option<&str>) {
    use quoin_jsonschema::{FormatCheck, SchemaValidator};
    use std::path::Path;

    for output in &decision.emitted_events {
        let spec = match output.event.event_kind {
            Kind::E017 => include_str!("../../../../../../spec/events/E017.md"),
            Kind::E018 => include_str!("../../../../../../spec/events/E018.md"),
            Kind::E019 => include_str!("../../../../../../spec/events/E019.md"),
            Kind::E020 => include_str!("../../../../../../spec/events/E020.md"),
            Kind::RetirementPrepared => {
                include_str!("../../../../../../spec/events/M02-RetirementPrepared.md")
            }
            Kind::ReadinessEvaluationRequested => {
                let Some(schema) = board_schema else {
                    continue;
                };
                schema
            }
            kind => panic!("M02 emitted unsupported event {kind:?}"),
        };
        let schema: Value = serde_json::from_str(
            spec.split_once("```json\n")
                .unwrap()
                .1
                .split_once("\n```")
                .unwrap()
                .0,
        )
        .unwrap();
        let validator = SchemaValidator::compile_with_formats(
            Path::new("pinned-M02-event-schema"),
            &schema,
            &[],
            &[
                FormatCheck {
                    name: "uuid",
                    check: |value| uuid::Uuid::parse_str(value).is_ok(),
                },
                FormatCheck {
                    name: "date-time",
                    check: |value| {
                        time::OffsetDateTime::parse(
                            value,
                            &time::format_description::well_known::Rfc3339,
                        )
                        .is_ok()
                    },
                },
            ],
        )
        .unwrap();
        assert!(
            validator.is_valid(&output.event.payload),
            "{:?}: {:?}",
            output.event.event_kind,
            validator.errors(&output.event.payload)
        );
    }
}

fn assert_envelopes(proof: &Witness, decision: &Decision) {
    let mut requests = 0;
    for output in &decision.emitted_events {
        let event = &output.event;
        let mut expected_id = event_id_for_output(event.event_kind);
        let mut cause = &proof.event.event_id;
        let expected_case_revision = if event.event_kind == Kind::ReadinessEvaluationRequested {
            let affected = &proof.evidence.ready_cases.as_ref().unwrap()[requests];
            cause = &decision.emitted_events[0].event.event_id;
            expected_id = &proof.policy.case_ids[requests];
            requests += 1;
            assert_eq!(
                event.payload,
                json!({"occurred_at":NEW_DATE,"original_cause":cause,
                "case":affected.case,"case_revision":affected.case_revision,"governing_plan_revision":affected.governing_plan_revision})
            );
            Some(&affected.case_revision)
        } else {
            None
        };
        let (role, actor) = if event.event_kind == Kind::E019 {
            (Reviewer, &proof.data.review.as_ref().unwrap().reviewer)
        } else {
            (proof.policy.role, &proof.policy.actor)
        };
        let occurred_at = if event.event_kind == E017 {
            &proof.event.occurred_at
        } else {
            &proof.policy.occurred_at
        };
        assert_eq!(
            event.event_id,
            EventId {
                issuer: QUOIN.into(),
                event_id: expected_id.into()
            }
        );
        assert_eq!(event.schema_version, "1");
        assert_eq!((&event.producer, &event.producer_identity), (&role, actor));
        assert_eq!(
            (
                &event.subject_kind,
                &event.subject_id,
                &event.subject_revision
            ),
            (
                &proof.event.subject_kind,
                &proof.event.subject_id,
                &proof.event.subject_revision
            )
        );
        assert_eq!(&event.occurred_at, occurred_at);
        assert_eq!(event.observed_at, NEW_DATE);
        assert_eq!(event.authority_reference, proof.event.authority_reference);
        assert_eq!(
            event.model_revision.subject,
            Reference {
                kind: "model_revision".into(),
                issuer: QUOIN.into(),
                issued_id: "M02".into()
            }
        );
        assert_eq!(event.model_revision.revision, super::super::model::MODEL);
        assert_eq!(event.correlation_id, proof.event.correlation_id);
        assert_eq!(event.causation_event_id.as_ref(), Some(cause));
        assert_eq!(event.evidence_references, proof.evidence.references);
        assert_eq!(event.program_revision, proof.event.program_revision);
        assert_eq!(event.case_revision.as_ref(), expected_case_revision);
        assert!(
            event.assignment_epoch.is_none()
                && event.session_generation.is_none()
                && event.provider_generation.is_none()
                && event.effect_intent_id.is_none()
        );
    }
}

fn event_id_for_output(kind: Kind) -> &'static str {
    if kind == Kind::E020 {
        RETIREMENT_EVENT
    } else {
        ALLOCATED_EVENT
    }
}

fn assert_outputs(case: &Case, decision: &Decision) {
    let Some(output) = decision.emitted_events.first() else {
        return;
    };
    let body = &output.event.payload;
    assert_eq!(body["occurred_at"], output.event.occurred_at.timestamp);
    match case.operation.as_str() {
        "approve" => assert_eq!(
            body["acceptance_evidence"],
            json!([{"id":"first"},{"id":"same"},{"id":"same"},{"id":"last"}])
        ),
        "record_review" => {
            assert_eq!(body["occurred_at"], DATE);
            assert_eq!(body["methods"], json!([{"id":"base"}]));
            assert_eq!(
                body["findings"],
                json!([{"id":"finding-1","detail":"original"}])
            );
        }
        "request_changes" => {
            assert_eq!(output.event.producer_identity, who("reviewer"));
            assert_eq!(
                body["required_changes"],
                json!([{"id":"finding-1","detail":"original"}])
            );
        }
        "prepare_retirement_with_successor" | "prepare_retirement_without_successor" => {
            assert!(output.local_receipt);
            assert_ne!(
                body["retirement_receipt_id"],
                body["owner_retirement_request_id"]
            );
            assert_ne!(
                body["retirement_event_identity"]["event_id"],
                body["retirement_receipt_id"]
            );
        }
        "retire_with_successor" | "retire_without_successor" => {
            assert_eq!(output.event.event_id, event(RETIREMENT_EVENT));
            let request = &decision.emitted_events[1].event;
            assert_eq!(
                request.payload["original_cause"],
                json!(output.event.event_id)
            );
            assert_eq!(
                request.causation_event_id,
                Some(output.event.event_id.clone())
            );
            assert_eq!(request.payload["occurred_at"], body["occurred_at"]);
        }
        _ => panic!("unexpected output for {}", case.operation),
    }
}

#[trace("FR-311-AC-5")]
#[test]
fn tc_m02_missing_authority_does_not_select_a_complement() {
    for case in contract_cases()
        .into_iter()
        .filter(|case| !case.guard.is_empty())
    {
        let mut input = witness(&case);
        let source = Fact::<bool>::missing(QUOIN, "owner-original");
        match case.operation.as_str() {
            "declare" | "reject_invalid" | "specify" => {
                input.evidence.validation = Fact::missing(QUOIN, "quire");
            }
            "submit_specified" | "submit_designed" | "refuse_incomplete" => {
                input.evidence.coverage = Fact::missing(QUOIN, "coverage");
            }
            "record_review" | "request_changes" | "resubmit_changes" => {
                input.evidence.review = Fact::missing(BOARD, "M45");
            }
            "approve" | "refuse_approval" => input.evidence.owner_request_open = false,
            "withdraw_draft" | "withdraw_specified" | "withdraw_design" | "withdraw_review"
            | "withdraw_changes" => input.evidence.withdrawal = source,
            "prepare_retirement_with_successor" => input.evidence.successor = source,
            "retire_with_successor" | "retire_without_successor" => {
                input.evidence.ready_cases = Fact::missing(BOARD, "M04");
            }
            "start_design" | "refuse_self_review" | "prepare_retirement_without_successor" => {
                continue;
            }
            _ => panic!("missing unknown witness for {}", case.operation),
        }
        let result = transition(
            &input.data,
            &input.event,
            &input.input,
            &input.evidence,
            &input.policy,
        );
        assert!(
            matches!(result, Err(Rejection::Unknown { missing }) if missing.iter().any(|gap| gap.guard == case.guard && Some(gap.on_unknown) == case.on_unknown)),
            "{}",
            case.id
        );
    }
}

#[trace("FR-311-AC-3", "FR-311-AC-5")]
#[test]
fn tc_m02_proved_adverse_denies_even_when_other_sources_are_unknown() {
    let case = contract_cases()
        .into_iter()
        .find(|case| case.operation == "refuse_approval")
        .unwrap();
    let mut proof = witness(&case);
    proof.evidence.review = Fact::missing(BOARD, "unknown-review");
    proof.evidence.findings = Fact::missing(BOARD, "unknown-findings");
    let decision = transition(
        &proof.data,
        &proof.event,
        &proof.input,
        &proof.evidence,
        &proof.policy,
    )
    .unwrap()
    .decision;
    assert_eq!(decision.row, T13);
    assert_eq!(decision.diagnostics, ["current adverse proof"]);
    assert_eq!(decision.emitted_events, []);
    proof.evidence.owner_request_open = false;
    assert!(matches!(
        transition(
            &proof.data,
            &proof.event,
            &proof.input,
            &proof.evidence,
            &proof.policy
        ),
        Err(Rejection::Unknown { .. })
    ));
}

#[trace("FR-311-AC-3", "FR-311-AC-5")]
#[test]
fn tc_m02_owner_independence_and_existing_governing_cannot_spend_an_unknown_cut() {
    let case = contract_cases()
        .into_iter()
        .find(|case| case.operation == "approve")
        .unwrap();
    for author in [true, false] {
        let mut proof = witness(&case);
        proof.policy.current_governing = !author;
        if author {
            proof.data.authors.push(proof.policy.actor.clone());
        }
        proof.evidence.approval = Fact::missing(QUOIN, "current protected M70 comparison");
        let result = transition(
            &proof.data,
            &proof.event,
            &proof.input,
            &proof.evidence,
            &proof.policy,
        );
        assert!(matches!(result, Err(Rejection::Unknown { .. })));
    }
}
