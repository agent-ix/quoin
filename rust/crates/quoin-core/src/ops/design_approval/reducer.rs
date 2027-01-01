// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

use ix_trace_rs::implements;
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::model::{
    BOARD, Changes, Envelope, EventId, Finding, Input, Kind, Object, Occurrence, Phase, Prepared,
    Principal, QUOIN, ReadyCase, Reference, Retirement, Review, RevisionState, Role,
};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) enum Row {
    #[serde(rename = "M02-T01")]
    T01,
    #[serde(rename = "M02-T02")]
    T02,
    #[serde(rename = "M02-T03")]
    T03,
    #[serde(rename = "M02-T04")]
    T04,
    #[serde(rename = "M02-T05")]
    T05,
    #[serde(rename = "M02-T06")]
    T06,
    #[serde(rename = "M02-T07")]
    T07,
    #[serde(rename = "M02-T08")]
    T08,
    #[serde(rename = "M02-T09")]
    T09,
    #[serde(rename = "M02-T10")]
    T10,
    #[serde(rename = "M02-T11")]
    T11,
    #[serde(rename = "M02-T12")]
    T12,
    #[serde(rename = "M02-T13")]
    T13,
    #[serde(rename = "M02-T15a")]
    T15a,
    #[serde(rename = "M02-T15b")]
    T15b,
    #[serde(rename = "M02-T15c")]
    T15c,
    #[serde(rename = "M02-T15d")]
    T15d,
    #[serde(rename = "M02-T15e")]
    T15e,
    #[serde(rename = "M02-T16a")]
    T16a,
    #[serde(rename = "M02-T17a")]
    T17a,
    #[serde(rename = "M02-T16")]
    T16,
    #[serde(rename = "M02-T17")]
    T17,
    #[serde(rename = "M02-T18")]
    T18,
}

struct Rule {
    row: Row,
    source: Phase,
    target: Phase,
    kind: Kind,
    actor: Role,
    guard: &'static str,
    on_unknown: OnUnknown,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum OnUnknown {
    Refuse,
    WaitForEvidence,
}

use Kind::{E015, E016, E017, E191, E192, E194, E322, E331};
use Phase::{
    Approved, ChangesRequested, Draft, Specified, Superseded, UnderDesign, UnderReview, Withdrawn,
};
use Role::{Designer, FindingReader, Owner, Planner, Reviewer, SpecSteward};
use Row::{
    T01, T02, T03, T04, T05, T06, T07, T08, T09, T10, T11, T12, T13, T15a, T15b, T15c, T15d, T15e,
    T16, T16a, T17, T17a, T18,
};

const fn rule(
    row: Row,
    source: Phase,
    target: Phase,
    kind: Kind,
    actor: Role,
    guard: &'static str,
) -> Rule {
    let on_unknown = match row {
        T04 | T17a => OnUnknown::Refuse,
        _ => OnUnknown::WaitForEvidence,
    };
    Rule {
        row,
        source,
        target,
        kind,
        actor,
        guard,
        on_unknown,
    }
}

const RULES: [Rule; 23] = [
    rule(
        T01,
        Draft,
        Draft,
        E015,
        SpecSteward,
        "AuthorMayDeclareValidRevision",
    ),
    rule(
        T02,
        Draft,
        Specified,
        E015,
        Planner,
        "SpecificationMayBeSpecified",
    ),
    rule(T03, Draft, Draft, E015, SpecSteward, "DeclarationIsInvalid"),
    rule(
        T04,
        Specified,
        UnderDesign,
        E322,
        Designer,
        "DesignerAuthorized",
    ),
    rule(
        T05,
        Specified,
        UnderReview,
        E016,
        Designer,
        "SpecifiedRevisionReadyForReview",
    ),
    rule(
        T06,
        UnderDesign,
        UnderReview,
        E016,
        Designer,
        "DesignReadyForReview",
    ),
    rule(
        T07,
        UnderDesign,
        UnderDesign,
        E016,
        Designer,
        "DesignNotReadyForReview",
    ),
    rule(
        T08,
        UnderReview,
        UnderReview,
        E191,
        Reviewer,
        "ReviewIsIndependentAndCurrent",
    ),
    rule(
        T09,
        UnderReview,
        UnderReview,
        E017,
        Reviewer,
        "ReviewIsSelfAuthored",
    ),
    rule(
        T10,
        UnderReview,
        ChangesRequested,
        E192,
        FindingReader,
        "QualifiedM45M46SourceFindings",
    ),
    rule(
        T11,
        ChangesRequested,
        UnderReview,
        E194,
        FindingReader,
        "FindingsAnswered",
    ),
    rule(
        T12,
        UnderReview,
        Approved,
        Kind::ApprovalRequested,
        Owner,
        "ApproveWithOwnerRequest",
    ),
    rule(
        T13,
        UnderReview,
        UnderReview,
        Kind::ApprovalRequested,
        Owner,
        "RefuseWithOwnerRequest",
    ),
    rule(
        T15a,
        Draft,
        Withdrawn,
        E331,
        Owner,
        "WithdrawalWithOwnerReadback",
    ),
    rule(
        T15b,
        Specified,
        Withdrawn,
        E331,
        Owner,
        "WithdrawalWithOwnerReadback",
    ),
    rule(
        T15c,
        UnderDesign,
        Withdrawn,
        E331,
        Owner,
        "WithdrawalWithOwnerReadback",
    ),
    rule(
        T15d,
        UnderReview,
        Withdrawn,
        E331,
        Owner,
        "WithdrawalWithOwnerReadback",
    ),
    rule(
        T15e,
        ChangesRequested,
        Withdrawn,
        E331,
        Owner,
        "WithdrawalWithOwnerReadback",
    ),
    rule(
        T16a,
        Approved,
        Approved,
        Kind::RetirementRequested,
        Owner,
        "OwnerRetirementRequestWithSuccessor",
    ),
    rule(
        T17a,
        Approved,
        Approved,
        Kind::RetirementRequested,
        Owner,
        "OwnerRetirementRequestWithoutSuccessor",
    ),
    rule(
        T16,
        Approved,
        Superseded,
        Kind::RetirementPrepared,
        Owner,
        "RetirementHasSuccessor",
    ),
    rule(
        T17,
        Approved,
        Withdrawn,
        Kind::RetirementPrepared,
        Owner,
        "RetirementHasNoSuccessor",
    ),
    rule(T18, Approved, Approved, E015, SpecSteward, ""),
];

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Gap {
    pub(crate) owner: String,
    pub(crate) source: String,
    pub(crate) detail: String,
}

impl Gap {
    pub(crate) fn new(owner: &str, source: &str, detail: &str) -> Self {
        Self {
            owner: owner.into(),
            source: source.into(),
            detail: detail.into(),
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) enum Fact<T> {
    Known(T),
    Unknown(Vec<Gap>),
}

impl<T> Fact<T> {
    pub(crate) fn missing(owner: &str, source: &str) -> Self {
        Self::Unknown(vec![Gap::new(
            owner,
            source,
            "authoritative readback unavailable",
        )])
    }

    pub(crate) fn as_ref(&self) -> Option<&T> {
        match self {
            Self::Known(value) => Some(value),
            Self::Unknown(_) => None,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct Validation {
    pub(crate) valid: bool,
    pub(crate) diagnostics: Vec<String>,
    pub(crate) source_digest: String,
}

#[derive(Clone, Debug)]
pub(crate) struct Coverage {
    pub(crate) missing: Vec<String>,
    pub(crate) no_further_design: Option<bool>,
}

#[derive(Clone, Debug)]
pub(crate) enum Approval {
    Allowed(Vec<Vec<Object>>),
    Denied(Vec<String>),
    Adverse(Vec<String>),
}

#[derive(Debug)]
pub(crate) struct Evidence {
    pub(crate) validation: Fact<Validation>,
    pub(crate) scope_and_requirements: Fact<bool>,
    pub(crate) coverage: Fact<Coverage>,
    pub(crate) review: Fact<Option<Review>>,
    pub(crate) review_accepted: Fact<bool>,
    pub(crate) findings: Fact<Option<Vec<Finding>>>,
    pub(crate) findings_answered: Fact<bool>,
    pub(crate) owner_request_open: bool,
    pub(crate) approval: Fact<Approval>,
    pub(crate) withdrawal: Fact<bool>,
    pub(crate) successor: Fact<bool>,
    pub(crate) ready_cases: Fact<Vec<ReadyCase>>,
    pub(crate) references: Vec<Reference>,
    pub(crate) owner_proof: Option<serde_json::Value>,
}

impl Default for Evidence {
    fn default() -> Self {
        Self {
            validation: Fact::missing(QUOIN, "quire-validation"),
            scope_and_requirements: Fact::missing(QUOIN, "specification"),
            coverage: Fact::missing(QUOIN, "design-coverage"),
            review: Fact::missing(BOARD, "M45-review-record"),
            review_accepted: Fact::missing(BOARD, "M45-review-acceptance"),
            findings: Fact::missing(BOARD, "M46-finding-record"),
            findings_answered: Fact::missing(BOARD, "M46-verification-record"),
            owner_request_open: false,
            approval: Fact::missing(QUOIN, "M70-current-use-readback"),
            withdrawal: Fact::Unknown(vec![
                Gap::new(
                    BOARD,
                    "M45-withdrawal-readback",
                    "authoritative readback unavailable",
                ),
                Gap::new(
                    QUOIN,
                    "M70-preapproval-withdrawal-readback",
                    "authoritative readback unavailable",
                ),
            ]),
            successor: Fact::missing(QUOIN, "successor-specification"),
            ready_cases: Fact::missing(BOARD, "M04-current-affected-ready-case"),
            references: Vec::new(),
            owner_proof: None,
        }
    }
}

#[derive(Debug)]
pub(crate) struct Policy {
    pub(crate) actor: Principal,
    pub(crate) role: Role,
    pub(crate) next_id: String,
    pub(crate) retirement_id: String,
    pub(crate) case_ids: Vec<String>,
    pub(crate) occurred_at: Occurrence,
    pub(crate) observed_at: String,
    pub(crate) current_governing: bool,
    pub(crate) pending_obligations: bool,
    pub(crate) registered_wait: bool,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct GuardGap {
    pub(crate) row: Row,
    pub(crate) guard: String,
    pub(crate) on_unknown: OnUnknown,
    pub(crate) evidence: Vec<Gap>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub(crate) enum Rejection {
    Unknown {
        missing: Vec<GuardGap>,
    },
    Ambiguous {
        rows: Vec<Row>,
    },
    Terminal,
    Waiting,
    Blocked {
        guards: Vec<String>,
    },
    NoApplicableTransition {
        phase: Phase,
        actor: Role,
        trigger: Kind,
        model: String,
    },
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) enum Effect {
    #[serde(rename = "ix://agent-ix/quoin/publish-governing-revision")]
    PublishGoverningRevision,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Output {
    pub(crate) event: Envelope<serde_json::Value>,
    pub(crate) local_receipt: bool,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Decision {
    pub(crate) row: Row,
    pub(crate) source_version: u64,
    pub(crate) target_version: u64,
    pub(crate) next: Phase,
    pub(crate) permitted_effects: Vec<Effect>,
    pub(crate) emitted_events: Vec<Output>,
    pub(crate) evidence: Vec<Reference>,
    pub(crate) owner_proof: Option<serde_json::Value>,
    pub(crate) diagnostics: Vec<String>,
}

pub(crate) struct Transition {
    pub(crate) decision: Decision,
    pub(crate) state: RevisionState,
}

struct Checks {
    missing: Vec<Gap>,
    result: bool,
}

impl Checks {
    const fn new() -> Self {
        Self {
            missing: Vec::new(),
            result: true,
        }
    }

    fn check<T>(&mut self, fact: &Fact<T>, predicate: impl FnOnce(&T) -> bool) {
        match fact {
            Fact::Known(value) => self.result &= predicate(value),
            Fact::Unknown(gaps) => self.missing.extend(gaps.iter().cloned()),
        }
    }
}

struct Selection<'a> {
    state: &'a RevisionState,
    event: &'a Envelope<Object>,
    input: &'a Input,
    evidence: &'a Evidence,
    policy: &'a Policy,
}

impl Selection<'_> {
    fn evaluate(&self, row: Row) -> Checks {
        let evidence = self.evidence;
        let mut checks = Checks::new();
        match row {
            T01 | T03 => checks.check(&evidence.validation, |value| value.valid == (row == T01)),
            T02 => {
                checks.result = self.state.declaration.is_some();
                checks.check(&evidence.validation, |value| value.valid);
                checks.check(&evidence.scope_and_requirements, |value| *value);
            }
            T04 | T18 => {}
            T05 | T06 | T07 => {
                checks.check(&evidence.coverage, |cover| match row {
                    T05 => cover.missing.is_empty() && cover.no_further_design == Some(true),
                    T06 => cover.missing.is_empty(),
                    _ => !cover.missing.is_empty(),
                });
                if row == T05
                    && evidence
                        .coverage
                        .as_ref()
                        .is_some_and(|cover| cover.no_further_design.is_none())
                {
                    checks.missing.push(Gap::new(
                        QUOIN,
                        "no-further-design-assessment",
                        "current independent assessment unavailable",
                    ));
                }
            }
            T08 => {
                checks.check(&evidence.review, |review| {
                    review.as_ref().is_some_and(|review| {
                        review.original == self.event.event_id
                            && review.revision == self.state.revision
                            && review.reviewer == self.policy.actor
                            && !self.state.authors.contains(&review.reviewer)
                    })
                });
            }
            T09 => checks.result = self.state.authors.contains(&self.policy.actor),
            T10 => {
                checks.check(&evidence.review_accepted, |accepted| *accepted);
                checks.check(&evidence.review, |review| {
                    review
                        .as_ref()
                        .is_some_and(|review| review.reviewer == self.policy.actor)
                        && *review == self.state.review
                });
                checks.check(&evidence.findings, |finding| {
                    finding.as_ref().is_some_and(|set| {
                        super::model::exact_nonempty(set.iter().map(|item| &item.id))
                    })
                });
                checks.result &= self.state.projected_review.is_some();
            }
            T11 => {
                checks.check(&evidence.review, |review| {
                    review.is_some() && *review == self.state.review
                });
                checks.check(&evidence.findings_answered, |value| *value);
                checks.result &= self.state.resubmission.is_some() && self.state.changes.is_some();
            }
            T12 | T13 => self.approval(row, &mut checks),
            T15a | T15b | T15c | T15d | T15e => {
                checks.check(&evidence.withdrawal, |value| *value);
            }
            T16a | T17a | T16 | T17 => self.retirement(row, &mut checks),
        }
        checks
    }

    fn approval(&self, row: Row, checks: &mut Checks) {
        if !self.evidence.owner_request_open {
            checks.missing.push(Gap::new(
                QUOIN,
                "M02-OwnerApprovalRequested",
                "exact current open request unverified",
            ));
            return;
        }
        let adverse = matches!(self.evidence.approval, Fact::Known(Approval::Adverse(_)));
        if adverse {
            checks.result = row == T13;
            return;
        }
        checks.result &=
            !self.state.authors.contains(&self.policy.actor) && !self.policy.current_governing;
        checks.check(&self.evidence.review_accepted, |accepted| *accepted);
        checks.check(&self.evidence.review, |review| {
            self.state.projected_review.is_some()
                && review.is_some()
                && *review == self.state.review
                && review.as_ref().is_some_and(|review| {
                    !self.state.authors.contains(&review.reviewer)
                        && review.reviewer != self.policy.actor
                })
        });
        checks.check(&self.evidence.findings, |findings| {
            findings.as_ref().is_some_and(Vec::is_empty)
        });
        checks.check(&self.evidence.approval, |result| {
            matches!(result, Approval::Allowed(_))
        });
        if row == T13 && checks.missing.is_empty() {
            checks.result = !checks.result;
        }
    }

    fn retirement(&self, row: Row, checks: &mut Checks) {
        let disposition = match self.input {
            Input::Retirement(request) if matches!(row, T16a | T17a) => &request.disposition,
            Input::Prepared(receipt) if matches!(row, T16 | T17) => {
                if self.state.preparation.as_ref() != Some(receipt) {
                    checks.missing.push(Gap::new(
                        QUOIN,
                        "M02-RetirementPrepared",
                        "exact stored receipt unverified",
                    ));
                    return;
                }
                &receipt.disposition
            }
            _ => {
                checks.result = false;
                return;
            }
        };
        let successor = matches!(disposition, Retirement::Successor(_));
        if successor != matches!(row, T16a | T16) {
            checks.result = false;
            return;
        }
        if successor {
            checks.check(&self.evidence.successor, |value| *value);
        }
        if matches!(row, T16 | T17) {
            checks.check(&self.evidence.ready_cases, |_| true);
        } else {
            checks.result &= self.state.preparation.is_none();
        }
    }
}

#[implements("FR-311-AC-5")]
pub(crate) fn transition(
    state: &RevisionState,
    event: &Envelope<Object>,
    input: &Input,
    evidence: &Evidence,
    policy: &Policy,
) -> Result<Transition, Rejection> {
    let selection = Selection {
        state,
        event,
        input,
        evidence,
        policy,
    };
    let mut missing = Vec::new();
    let mut matched = Vec::new();
    let mut false_guards = Vec::new();
    for rule in RULES.iter().filter(|rule| {
        rule.source == state.phase && rule.kind == event.event_kind && rule.actor == policy.role
    }) {
        let checks = selection.evaluate(rule.row);
        if !checks.missing.is_empty() {
            missing.push(GuardGap {
                row: rule.row,
                guard: rule.guard.into(),
                on_unknown: rule.on_unknown,
                evidence: checks.missing,
            });
        } else if checks.result {
            matched.push(rule);
        } else {
            false_guards.push(rule.guard.into());
        }
    }
    if !missing.is_empty() {
        return Err(Rejection::Unknown { missing });
    }

    match matched.as_slice() {
        [rule] => selection.apply(rule),
        [] if matches!(state.phase, Approved | Superseded | Withdrawn)
            && !policy.pending_obligations
            && !policy.registered_wait =>
        {
            Err(Rejection::Terminal)
        }
        [] if policy.registered_wait => Err(Rejection::Waiting),
        [] if !false_guards.is_empty() => Err(Rejection::Blocked {
            guards: false_guards,
        }),
        [] => Err(Rejection::NoApplicableTransition {
            phase: state.phase,
            actor: policy.role,
            trigger: event.event_kind,
            model: super::model::MODEL.into(),
        }),
        _ => Err(Rejection::Ambiguous {
            rows: matched.iter().map(|rule| rule.row).collect(),
        }),
    }
}

impl Selection<'_> {
    fn apply(&self, rule: &Rule) -> Result<Transition, Rejection> {
        let mut state = self.state.clone();
        state.version = state
            .version
            .checked_add(1)
            .ok_or_else(|| Rejection::Blocked {
                guards: vec!["revision version exhausted".into()],
            })?;
        state.phase = rule.target;
        let mut decision = Decision {
            row: rule.row,
            source_version: self.state.version,
            target_version: state.version,
            next: rule.target,
            permitted_effects: Vec::new(),
            emitted_events: Vec::new(),
            evidence: self.evidence.references.clone(),
            owner_proof: self.evidence.owner_proof.clone(),
            diagnostics: Vec::new(),
        };
        match rule.row {
            T01 => {
                if let Input::Declaration(declaration) = self.input {
                    state.declaration = Some(self.event.event_id.clone());
                    state.requirements.clone_from(&declaration.requirements);
                }
            }
            T03 => {
                if let Some(validation) = self.evidence.validation.as_ref() {
                    decision.diagnostics.clone_from(&validation.diagnostics);
                }
            }
            T05 | T06 => state.submission = Some(self.event.event_id.clone()),
            T07 => {
                if let Some(coverage) = self.evidence.coverage.as_ref() {
                    decision.diagnostics.clone_from(&coverage.missing);
                }
            }
            T08 | T10 | T11 => self.review_output(rule.row, &mut state, &mut decision),
            T09 => decision
                .diagnostics
                .push("reviewer authored this revision".into()),
            T12 | T13 => self.approval_output(rule.row, &mut state, &mut decision),
            T16a | T17a | T16 | T17 => self.retirement_output(&mut state, &mut decision),
            T02 | T04 | T15a | T15b | T15c | T15d | T15e | T18 => {}
        }
        Ok(Transition { decision, state })
    }

    fn review_output(&self, row: Row, state: &mut RevisionState, decision: &mut Decision) {
        match row {
            T08 => {
                if let Some(Some(review)) = self.evidence.review.as_ref() {
                    let output = self.output(E017, json!({
                        "occurred_at": self.event.occurred_at.timestamp,
                        "revision": state.revision,
                        "methods": review.methods,
                        "findings": review.findings.iter().map(|item| &item.record).collect::<Vec<_>>(),
                    }));
                    state.review = Some(review.clone());
                    state.projected_review = Some(output.event.event_id.clone());
                    decision.emitted_events.push(output);
                }
            }
            T10 => {
                if let (Some(review), Some(projected), Some(Some(required))) = (
                    &state.review,
                    &state.projected_review,
                    self.evidence.findings.as_ref(),
                ) {
                    let mut output = self.output(Kind::E019, json!({
                        "occurred_at": self.policy.occurred_at.timestamp,
                        "revision": state.revision,
                        "required_changes": required.iter().map(|item| &item.record).collect::<Vec<_>>(),
                    }));
                    output.event.producer = Reviewer;
                    output.event.producer_identity = review.reviewer.clone();
                    state.changes = Some(Changes {
                        review: review.clone(),
                        projected: projected.clone(),
                        requested: output.event.event_id.clone(),
                        required: required.clone(),
                    });
                    decision.emitted_events.push(output);
                }
            }
            T11 => {
                state.changes = None;
                state.submission = state.resubmission.take();
            }
            _ => {}
        }
    }

    fn approval_output(&self, row: Row, state: &mut RevisionState, decision: &mut Decision) {
        if row == T12 {
            if let Some(Approval::Allowed(evidence)) = self.evidence.approval.as_ref() {
                let output = self.output(
                    Kind::E018,
                    json!({
                        "occurred_at": self.policy.occurred_at.timestamp,
                        "revision": state.revision,
                        "acceptance_evidence": evidence.iter().flatten().collect::<Vec<_>>(),
                    }),
                );
                state.governing_event = Some(output.event.event_id.clone());
                decision
                    .permitted_effects
                    .push(Effect::PublishGoverningRevision);
                decision.emitted_events.push(output);
            }
            return;
        }
        if let Some(Approval::Denied(reasons) | Approval::Adverse(reasons)) =
            self.evidence.approval.as_ref()
        {
            decision.diagnostics.extend(reasons.iter().cloned());
        }
        if self.policy.current_governing {
            decision
                .diagnostics
                .push("specification already has a governing revision".into());
        }
        if self.state.authors.contains(&self.policy.actor) {
            decision
                .diagnostics
                .push("approver authored this revision".into());
        }
        if decision.diagnostics.is_empty() {
            decision
                .diagnostics
                .push("current independent review or finding closure failed".into());
        }
    }

    fn retirement_output(&self, state: &mut RevisionState, decision: &mut Decision) {
        match self.input {
            Input::Retirement(request) => {
                let prepared = Prepared {
                    owner_retirement_request_id: request.owner_retirement_request_id.clone(),
                    retirement_receipt_id: self.policy.next_id.clone(),
                    retirement_event_identity: EventId {
                        issuer: QUOIN.into(),
                        event_id: self.policy.retirement_id.clone(),
                    },
                    revision: state.revision.clone(),
                    disposition: request.disposition.clone(),
                    occurred_at: self.policy.occurred_at.timestamp.clone(),
                };
                let mut output = self.output(Kind::RetirementPrepared, json!(prepared));
                output.local_receipt = true;
                state.preparation = Some(prepared);
                decision.emitted_events.push(output);
            }
            Input::Prepared(prepared) => {
                let mut output = self.output(
                    Kind::E020,
                    json!({
                        "occurred_at": self.policy.occurred_at.timestamp,
                        "revision": prepared.revision,
                        "disposition": prepared.disposition,
                    }),
                );
                output.event.event_id = prepared.retirement_event_identity.clone();
                state.retirement = Some(prepared.retirement_event_identity.clone());
                decision.emitted_events.push(output);
                if let Some(cases) = self.evidence.ready_cases.as_ref() {
                    for (case, id) in cases.iter().zip(&self.policy.case_ids) {
                        let mut request = self.output(
                            Kind::ReadinessEvaluationRequested,
                            json!({
                                "occurred_at": self.policy.occurred_at.timestamp,
                                "original_cause": prepared.retirement_event_identity,
                                "case": case.case,
                                "case_revision": case.case_revision,
                                "governing_plan_revision": case.governing_plan_revision,
                            }),
                        );
                        request.event.event_id.event_id.clone_from(id);
                        request.event.case_revision = Some(case.case_revision.clone());
                        request.event.causation_event_id =
                            Some(prepared.retirement_event_identity.clone());
                        decision.emitted_events.push(request);
                    }
                }
            }
            _ => {}
        }
    }

    fn output(&self, event_kind: Kind, payload: serde_json::Value) -> Output {
        let event = self.event;
        let occurred_at = if event_kind == E017 {
            event.occurred_at.clone()
        } else {
            self.policy.occurred_at.clone()
        };
        Output {
            event: Envelope {
                event_id: EventId {
                    issuer: QUOIN.into(),
                    event_id: self.policy.next_id.clone(),
                },
                event_kind,
                schema_version: "1".into(),
                producer: self.policy.role,
                producer_identity: self.policy.actor.clone(),
                subject_kind: event.subject_kind.clone(),
                subject_id: event.subject_id.clone(),
                subject_revision: event.subject_revision.clone(),
                occurred_at,
                observed_at: self.policy.observed_at.clone(),
                authority_reference: event.authority_reference.clone(),
                model_revision: super::model::Coordinate {
                    subject: Reference {
                        kind: "model_revision".into(),
                        issuer: QUOIN.into(),
                        issued_id: "M02".into(),
                    },
                    revision: super::model::MODEL.into(),
                },
                correlation_id: event.correlation_id.clone(),
                causation_event_id: Some(event.event_id.clone()),
                evidence_references: self.evidence.references.clone(),
                program_revision: event.program_revision.clone(),
                case_revision: None,
                assignment_epoch: None,
                session_generation: None,
                provider_generation: None,
                effect_intent_id: None,
                payload,
            },
            local_receipt: false,
        }
    }
}

#[cfg(test)]
#[path = "reducer_tests.rs"]
mod tests;
