// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! FR-312 strict decoding of locally owned assessment requests.
use super::model::{
    Coordinate, Cut, EventId, MODEL, Object, Outcome, Proof, Reference, RequiredMethod, Subject,
};
use super::qualification::Fit;
use crate::ops::design_approval::model::{Envelope, QUOIN, coordinate, reference};
use ix_trace_rs::implements;
use serde::Deserialize;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

type Local = Envelope<Object, String, String, Reference, Coordinate>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Proposed {
    occurred_at: String,
    risk: Coordinate,
    methods: Vec<RequiredMethod>,
    scope: Subject,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Agreement {
    occurred_at: String,
    assessment_plan: Coordinate,
    acceptance: Coordinate,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Dispute {
    occurred_at: String,
    plan: Coordinate,
    objection: Coordinate,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Depth {
    occurred_at: String,
    plan: Coordinate,
    expected_revision: String,
    original_operation: Reference,
    proposed_scope: Subject,
    proposed_risk: Option<Coordinate>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Evaluation {
    occurred_at: String,
    plan: Coordinate,
    expected_revision: String,
    decision_kind: Decision,
    governing_authority: Coordinate,
    original_operation: Reference,
    decision_evidence: Coordinate,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Decision {
    Accepted,
    Rejected,
    Held,
    Superseded,
    CoverageCheck,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Legacy {
    occurred_at: String,
    required_method: Coordinate,
    evidence: Vec<Object>,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Evidence {
    ReviewProof(Legacy),
    Qualification(Box<Qualification>),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Qualification {
    occurred_at: String,
    required_method: Coordinate,
    evidence: Vec<Object>,
    plan_id: Reference,
    plan_revision: Coordinate,
    subject: Subject,
    subject_revision: Subject,
    qualification_record: EventId,
    run_id: Coordinate,
    model_revision: Reference,
    implementation_revision: Reference,
    limits: Object,
    outcome: Outcome,
    disposition: Fit,
}

impl Qualification {
    fn matches(&self, proof: &Proof, at: &str) -> bool {
        let Some(run) = &proof.qualification else {
            return false;
        };
        self.occurred_at == at
            && self.required_method == proof.method
            && self.evidence == proof.references
            && self.plan_id == proof.plan.subject
            && self.plan_revision == proof.plan
            && self.subject == proof.scope.subject
            && self.subject_revision == proof.scope.subject
            && self.qualification_record == run.recorded
            && self.run_id == run.id
            && self.model_revision == run.model
            && self.implementation_revision == run.implementation
            && self.limits == run.limits
            && self.outcome == run.outcome
    }
}

pub(super) enum Input {
    Proposed(Coordinate, Vec<RequiredMethod>),
    Agreed(Coordinate, EventId),
    Disputed(EventId),
    Risk(Reference),
    Evaluation(Decision, Reference),
    Evidence(Option<Fit>),
}

#[implements("FR-312-AC-2")]
fn proof(event: Local, cut: &Cut) -> Option<Input> {
    let proof = cut.proof.as_ref()?;
    if proof.original != cut.original
        || proof.producer != cut.grant.principal
        || proof.version.to_string() != event.schema_version
    {
        return None;
    }
    let at = event.occurred_at.timestamp;
    let value = serde_json::Value::Object(event.payload);
    let ordinary = match proof.version {
        1 => serde_json::from_value::<Legacy>(value).ok()?,
        2 => match serde_json::from_value::<Evidence>(value).ok()? {
            Evidence::ReviewProof(v) if proof.qualification.is_none() => v,
            Evidence::Qualification(v) if v.matches(proof, &at) => {
                return Some(Input::Evidence(Some(v.disposition)));
            }
            _ => return None,
        },
        _ => return None,
    };
    (ordinary.occurred_at == at
        && ordinary.required_method == proof.method
        && ordinary.evidence == proof.references)
        .then_some(Input::Evidence(None))
}

#[implements("FR-312-AC-1", "FR-312-AC-2")]
pub(super) fn decode(cut: &Cut) -> Option<Input> {
    quoin_store::parse_strict_json(&cut.bytes).ok()?;
    let event: Local = serde_json::from_slice(&cut.bytes).ok()?;
    let producer = match cut.kind.as_str() {
        "E281" | "E501" => "Authorized reviewer",
        "E282" => "Review or proof producer",
        _ => "Assessment authority",
    };
    if event.event_id != cut.original
        || event.event_id.issuer != QUOIN
        || event.event_kind != cut.kind
        || event.producer != producer
        || event.model_revision.subject.issuer != QUOIN
        || event.model_revision.subject.kind != "machine"
        || event.model_revision.subject.issued_id != "M70"
        || event.occurred_at.clock != cut.clock
        || event.occurred_at.timestamp != cut.timestamp
        || event.producer_identity != cut.grant.principal
        || event.authority_reference != cut.grant.authority
        || event.subject_kind != "assurance_plan"
        || event.subject_revision != cut.plan
        || event.subject_id != cut.plan.subject
        || event.program_revision != cut.program
        || event.model_revision.revision != MODEL
        || !coordinate(&event.model_revision)
        || !reference(&event.occurred_at.clock)
        || OffsetDateTime::parse(&event.occurred_at.timestamp, &Rfc3339).is_err()
        || OffsetDateTime::parse(&event.observed_at, &Rfc3339).is_err()
        || event.correlation_id.is_empty()
    {
        return None;
    }
    if event.event_kind == "E282" {
        return proof(event, cut);
    }
    if event.schema_version != "1" {
        return None;
    }
    let at = event.occurred_at.timestamp;
    let payload = serde_json::Value::Object(event.payload);
    match cut.kind.as_str() {
        "E280" => {
            let v: Proposed = serde_json::from_value(payload).ok()?;
            (v.occurred_at == at && v.scope == cut.scope.subject)
                .then_some(Input::Proposed(v.risk, v.methods))
        }
        "E281" => {
            let v: Agreement = serde_json::from_value(payload).ok()?;
            (v.occurred_at == at
                && v.assessment_plan == cut.plan
                && Some(&v.acceptance) == cut.record.as_ref()
                && coordinate(&v.acceptance))
            .then_some(Input::Agreed(v.acceptance, event.causation_event_id?))
        }
        "E501" => {
            let v: Dispute = serde_json::from_value(payload).ok()?;
            (v.occurred_at == at && v.plan == cut.plan && coordinate(&v.objection))
                .then_some(Input::Disputed(event.causation_event_id?))
        }
        "M70-DepthRequest" => {
            let v: Depth = serde_json::from_value(payload).ok()?;
            (v.occurred_at == at
                && v.plan == cut.plan
                && v.proposed_scope == cut.scope.subject
                && v.expected_revision == cut.plan.revision
                && reference(&v.original_operation)
                && v.proposed_risk.as_ref().is_none_or(coordinate))
            .then_some(Input::Risk(v.original_operation))
        }
        "M70-DecisionEvaluation" => {
            let v: Evaluation = serde_json::from_value(payload).ok()?;
            (v.occurred_at == at
                && v.plan == cut.plan
                && v.expected_revision == cut.plan.revision
                && v.governing_authority == cut.grant.authority
                && reference(&v.original_operation)
                && coordinate(&v.decision_evidence)
                && cut.record.as_ref() == Some(&v.decision_evidence))
            .then_some(Input::Evaluation(v.decision_kind, v.original_operation))
        }
        _ => None,
    }
}
#[implements("FR-312-AC-3")]
pub(crate) fn operation(cut: &Cut) -> Option<Reference> {
    match decode(cut)? {
        Input::Risk(op) | Input::Evaluation(_, op) => Some(op),
        _ => None,
    }
}
