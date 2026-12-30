---
id: M02
title: "Specification and Design Approval"
type: state_machine
object: state_machine
relationships:
  - type: consumes
    target: ix://agent-ix/quoin/E015
  - type: consumes
    target: ix://agent-ix/quoin/E016
  - type: consumes
    target: ix://agent-ix/quoin/E017
  - type: consumes
    target: ix://agent-ix/quoin/E018
  - type: consumes
    target: ix://agent-ix/quoin/E019
  - type: consumes
    target: ix://agent-ix/quoin/E020
  - type: consumes
    target: ix://agent-ix/quoin/E322
  - type: consumes
    target: ix://agent-ix/quoin/E331
  - type: raises
    target: ix://agent-ix/dev-team/E189
  - type: raises
    target: ix://agent-ix/ix-board/E191
  - type: raises
    target: ix://agent-ix/ix-board/E192
  - type: raises
    target: ix://agent-ix/ix-board/E194
  - type: consumes
    target: ix://agent-ix/ix-board/E085
  - type: raises
    target: ix://agent-ix/ix-board/E196
  - type: raises
    target: ix://agent-ix/ix-board/M04-ReadinessEvaluationRequested
operating_contract:
  owner: ix://agent-ix/quoin
  subject: ix://agent-ix/quoin/specification
  common_contract: ix://agent-ix/dev-team/FR-020
  common_revision: aba3ce767b18eb268c1bbbb18876d9297d0da7a9
  initial_state: Draft
  terminal_states: [Approved, Superseded, Withdrawn]
  actors:
    - id: spec_steward
      authority: ix://agent-ix/quoin/spec-steward
    - id: planner
      authority: ix://agent-ix/dev-team/planner
    - id: designer
      authority: ix://agent-ix/quoin/designer
    - id: reviewer
      authority: ix://agent-ix/quoin/design-reviewer
    - id: owner
      authority: ix://agent-ix/quoin/design-owner-authority
    - id: board_clock
      authority: ix://agent-ix/ix-board
  transitions:
    - { id: M02-T01, operation: declare, event: ix://agent-ix/quoin/E015, actor: spec_steward, guard_mode: clause, permitted_effects: [], emitted_events: [] }
    - { id: M02-T02, operation: specify, event: ix://agent-ix/quoin/E015, actor: planner, guard_mode: clause, permitted_effects: [], emitted_events: [] }
    - { id: M02-T03, operation: reject_invalid, event: ix://agent-ix/quoin/E015, actor: spec_steward, guard_mode: clause, permitted_effects: [], emitted_events: [] }
    - { id: M02-T04, operation: start_design, event: ix://agent-ix/quoin/E322, actor: designer, guard_mode: clause, permitted_effects: [], emitted_events: [] }
    - { id: M02-T05, operation: submit_specified, event: ix://agent-ix/quoin/E016, actor: designer, guard_mode: clause, permitted_effects: [], emitted_events: [ix://agent-ix/dev-team/E189] }
    - { id: M02-T06, operation: submit_designed, event: ix://agent-ix/quoin/E016, actor: designer, guard_mode: clause, permitted_effects: [], emitted_events: [ix://agent-ix/dev-team/E189] }
    - { id: M02-T07, operation: refuse_incomplete, event: ix://agent-ix/quoin/E016, actor: designer, guard_mode: clause, permitted_effects: [], emitted_events: [] }
    - { id: M02-T08, operation: record_review, event: ix://agent-ix/quoin/E017, actor: reviewer, guard_mode: clause, permitted_effects: [], emitted_events: [ix://agent-ix/ix-board/E191] }
    - { id: M02-T09, operation: refuse_self_review, event: ix://agent-ix/quoin/E017, actor: reviewer, guard_mode: clause, permitted_effects: [], emitted_events: [] }
    - { id: M02-T10, operation: request_changes, event: ix://agent-ix/quoin/E019, actor: reviewer, guard_mode: clause, permitted_effects: [], emitted_events: [ix://agent-ix/ix-board/E192] }
    - { id: M02-T11, operation: resubmit_changes, event: ix://agent-ix/quoin/E016, actor: designer, guard_mode: clause, permitted_effects: [], emitted_events: [ix://agent-ix/ix-board/E194] }
    - { id: M02-T12, operation: approve, event: ix://agent-ix/quoin/E018, actor: owner, guard_mode: clause, permitted_effects: [ix://agent-ix/quoin/publish-governing-revision], emitted_events: [] }
    - { id: M02-T13, operation: refuse_approval, event: ix://agent-ix/quoin/E018, actor: owner, guard_mode: clause, permitted_effects: [], emitted_events: [] }
    - { id: M02-T14, operation: open_review_obligation, event: ix://agent-ix/ix-board/E085, actor: board_clock, guard_mode: clause, permitted_effects: [], emitted_events: [] }
    - { id: M02-T15a, operation: withdraw_draft, event: ix://agent-ix/quoin/E331, actor: owner, guard_mode: clause, permitted_effects: [], emitted_events: [ix://agent-ix/ix-board/E196] }
    - { id: M02-T15b, operation: withdraw_specified, event: ix://agent-ix/quoin/E331, actor: owner, guard_mode: clause, permitted_effects: [], emitted_events: [ix://agent-ix/ix-board/E196] }
    - { id: M02-T15c, operation: withdraw_design, event: ix://agent-ix/quoin/E331, actor: owner, guard_mode: clause, permitted_effects: [], emitted_events: [ix://agent-ix/ix-board/E196] }
    - { id: M02-T15d, operation: withdraw_review, event: ix://agent-ix/quoin/E331, actor: owner, guard_mode: clause, permitted_effects: [], emitted_events: [ix://agent-ix/ix-board/E196] }
    - { id: M02-T15e, operation: withdraw_changes, event: ix://agent-ix/quoin/E331, actor: owner, guard_mode: clause, permitted_effects: [], emitted_events: [ix://agent-ix/ix-board/E196] }
    - { id: M02-T16, operation: retire_with_successor, event: ix://agent-ix/quoin/E020, actor: owner, guard_mode: clause, permitted_effects: [], emitted_events: [ix://agent-ix/ix-board/M04-ReadinessEvaluationRequested] }
    - { id: M02-T17, operation: retire_without_successor, event: ix://agent-ix/quoin/E020, actor: owner, guard_mode: clause, permitted_effects: [], emitted_events: [ix://agent-ix/ix-board/M04-ReadinessEvaluationRequested] }
    - { id: M02-T18, operation: revise_approved, event: ix://agent-ix/quoin/E015, actor: spec_steward, guard_mode: unconditional, permitted_effects: [], emitted_events: [] }
  guards:
    - clause: AuthorMayDeclare
      evidence: [{ fact: ix://agent-ix/quoin/spec-authority, authority: ix://agent-ix/quoin/design-owner-authority }]
      on_unknown: refuse
    - clause: AuthorMayDeclareValidRevision
      evidence:
        - { fact: ix://agent-ix/quoin/spec-authority, authority: ix://agent-ix/quoin/design-owner-authority }
        - { fact: ix://agent-ix/quoin/quire-validation, authority: ix://agent-ix/quoin }
      on_unknown: wait-for-evidence
    - clause: DeclarationIsValid
      evidence: [{ fact: ix://agent-ix/quoin/quire-validation, authority: ix://agent-ix/quoin }]
      on_unknown: wait-for-evidence
    - clause: DeclarationIsInvalid
      evidence: [{ fact: ix://agent-ix/quoin/quire-validation, authority: ix://agent-ix/quoin }]
      on_unknown: wait-for-evidence
    - clause: DesignerAuthorized
      evidence: [{ fact: ix://agent-ix/quoin/designer-authority, authority: ix://agent-ix/quoin/design-owner-authority }]
      on_unknown: refuse
    - clause: SpecificationOwnerAuthorized
      evidence: [{ fact: ix://agent-ix/quoin/specification-owner-authority, authority: ix://agent-ix/quoin/design-owner-authority }]
      on_unknown: refuse
    - clause: DesignNotReadyForReview
      evidence: [{ fact: ix://agent-ix/quoin/design-coverage, authority: ix://agent-ix/quoin }]
      on_unknown: wait-for-evidence
    - clause: RequiredScopeAndRequirements
      evidence: [{ fact: ix://agent-ix/quoin/specification, authority: ix://agent-ix/quoin }]
      on_unknown: wait-for-evidence
    - clause: SpecificationMayBeSpecified
      evidence:
        - { fact: ix://agent-ix/quoin/specification, authority: ix://agent-ix/quoin }
        - { fact: ix://agent-ix/quoin/quire-validation, authority: ix://agent-ix/quoin }
      on_unknown: wait-for-evidence
    - clause: DesignReadyForReview
      evidence: [{ fact: ix://agent-ix/quoin/design-coverage, authority: ix://agent-ix/quoin }]
      on_unknown: wait-for-evidence
    - clause: NoFurtherDesignRequired
      evidence: [{ fact: ix://agent-ix/quoin/design-coverage, authority: ix://agent-ix/quoin }]
      on_unknown: wait-for-evidence
    - clause: ReviewIsSelfAuthored
      evidence:
        - { fact: ix://agent-ix/quoin/specification-revision-authors, authority: ix://agent-ix/quoin }
        - { fact: ix://agent-ix/quoin/verified-actor-principal, authority: ix://agent-ix/quoin }
      on_unknown: wait-for-evidence
    - clause: ReviewIsIndependentAndCurrent
      evidence:
        - { fact: ix://agent-ix/ix-board/M45-review-record, authority: ix://agent-ix/ix-board }
        - { fact: ix://agent-ix/quoin/specification-revision-authors, authority: ix://agent-ix/quoin }
        - { fact: ix://agent-ix/quoin/verified-actor-principal, authority: ix://agent-ix/quoin }
      on_unknown: wait-for-evidence
    - clause: BlockingFindingsResolved
      evidence: [{ fact: ix://agent-ix/dev-team/finding-disposition, authority: ix://agent-ix/dev-team }]
      on_unknown: wait-for-evidence
    - clause: BlockingFindingOpen
      evidence: [{ fact: ix://agent-ix/dev-team/finding-disposition, authority: ix://agent-ix/dev-team }]
      on_unknown: wait-for-evidence
    - clause: RequiredChangesMatchE019
      evidence:
        - { fact: ix://agent-ix/ix-board/M45-review-record, authority: ix://agent-ix/ix-board }
        - { fact: ix://agent-ix/dev-team/finding-disposition, authority: ix://agent-ix/dev-team }
        - { fact: ix://agent-ix/quoin/verified-actor-principal, authority: ix://agent-ix/quoin }
      on_unknown: wait-for-evidence
    - clause: FindingsAnswered
      evidence:
        - { fact: ix://agent-ix/dev-team/finding-disposition, authority: ix://agent-ix/dev-team }
        - { fact: ix://agent-ix/ix-board/M45-review-record, authority: ix://agent-ix/ix-board }
      on_unknown: wait-for-evidence
    - clause: ApprovalEvidenceRejected
      evidence:
        - { fact: ix://agent-ix/quoin/M70-plan, authority: ix://agent-ix/quoin }
        - { fact: ix://agent-ix/quoin/qualification-disposition, authority: ix://agent-ix/quoin }
        - { fact: ix://agent-ix/ix-board/M45-review-record, authority: ix://agent-ix/ix-board }
        - { fact: ix://agent-ix/quoin/specification-revision-authors, authority: ix://agent-ix/quoin }
        - { fact: ix://agent-ix/quoin/verified-actor-principal, authority: ix://agent-ix/quoin }
      on_unknown: wait-for-evidence
    - clause: ApprovalEvidenceAccepted
      evidence:
        - { fact: ix://agent-ix/quoin/M70-plan, authority: ix://agent-ix/quoin }
        - { fact: ix://agent-ix/quoin/qualification-disposition, authority: ix://agent-ix/quoin }
        - { fact: ix://agent-ix/ix-board/M45-review-record, authority: ix://agent-ix/ix-board }
        - { fact: ix://agent-ix/quoin/specification-revision-authors, authority: ix://agent-ix/quoin }
        - { fact: ix://agent-ix/quoin/design-owner-authority, authority: ix://agent-ix/quoin }
        - { fact: ix://agent-ix/quoin/verified-actor-principal, authority: ix://agent-ix/quoin }
      on_unknown: wait-for-evidence
    - clause: RetirementHasSuccessor
      evidence: [{ fact: ix://agent-ix/quoin/successor-specification, authority: ix://agent-ix/quoin }]
      on_unknown: wait-for-evidence
    - clause: RetirementHasNoSuccessor
      evidence: [{ fact: ix://agent-ix/quoin/successor-specification, authority: ix://agent-ix/quoin }]
      on_unknown: wait-for-evidence
    - clause: OwnerMayRetireWithoutSuccessor
      evidence:
        - { fact: ix://agent-ix/quoin/specification-owner-authority, authority: ix://agent-ix/quoin/design-owner-authority }
        - { fact: ix://agent-ix/quoin/successor-specification, authority: ix://agent-ix/quoin }
      on_unknown: refuse
    - clause: ReviewDeadlineExpired
      evidence: [{ fact: ix://agent-ix/ix-board/E085, authority: ix://agent-ix/ix-board }]
      on_unknown: wait-for-evidence
    - clause: SpecifiedRevisionReadyForReview
      evidence: [{ fact: ix://agent-ix/quoin/design-coverage, authority: ix://agent-ix/quoin }]
      on_unknown: wait-for-evidence
    - clause: RetireAsSuperseded
      evidence: [{ fact: ix://agent-ix/quoin/successor-specification, authority: ix://agent-ix/quoin }]
      on_unknown: wait-for-evidence
    - clause: RetireAsWithdrawn
      evidence: [{ fact: ix://agent-ix/quoin/specification-owner-authority, authority: ix://agent-ix/quoin/design-owner-authority }]
      on_unknown: refuse
  clocks:
    - id: design_review_due
      authority: ix://agent-ix/ix-board
      starts_on: ix://agent-ix/quoin/E016
      expires_as: ix://agent-ix/ix-board/E085
      duration_rule: ix://agent-ix/quoin/design-review-deadline-parameter
      cancel_on: [ix://agent-ix/quoin/E017, ix://agent-ix/quoin/E018, ix://agent-ix/quoin/E019, ix://agent-ix/quoin/E331]
---
# M02 · Specification and design approval

One revision of a specification or design is reviewed and either approved as
the governing revision, superseded by an approved successor, or withdrawn.
Approval remains governing until retirement. A later edit creates a new Draft
revision; it does not mutate the approved revision.

## Properties

| Field | Type | Multiplicity | Constraints |
|---|---|---|---|
| specification_id | String | 1..1 | |
| revision | String | 1..1 | |
| validation_result | String | 0..1 | |
| validation_receipt_id | String | 0..1 | |
| author_id | String | 1..1 | |
| revision_author_ids | String | 1..* | |
| owner_authorized | Boolean | 1..1 | |
| designer_authorized | Boolean | 1..1 | |
| design_incomplete | Boolean | 1..1 | |
| no_further_design_work | Boolean | 0..1 | |
| reviewer_id | String | 0..1 | |
| approver_id | String | 0..1 | |
| scope_bounded | Boolean | 1..1 | |
| requirements_identified | Boolean | 1..1 | |
| governing_machines_declared | Boolean | 1..1 | |
| contracts_identified | Boolean | 1..1 | |
| review_revision | String | 0..1 | |
| open_blocking_findings | Integer | 1..1 | |
| open_findings_answered | Boolean | 1..1 | |
| actor_is_authorized | Boolean | 1..1 | |
| successor_is_approved | Boolean | 1..1 | |
| review_record_id | UUID | 0..1 | |
| finding_ids | String | 0..* | |
| required_changes | JsonObject | 0..* ordered | |
| required_changes_revision | String | 0..1 | |
| change_request_sender_id | String | 0..1 | |
| change_request_review_id | UUID | 0..1 | |
| answered_finding_ids | String | 0..* | |
| E018_revision | JsonObject | 0..1 | |
| E018_acceptance_evidence | JsonObject | 0..* ordered | |
| review_deadline_expired | Boolean | 0..1 | |
| successor_revision | String | 0..1 | |

## Invariants

### OneGoverningRevision
```filament
count(specification.approved_revisions) <= 1
```

### DeclarationIsValid
```filament
validation_result = "valid" and validation_receipt_id != ""
```

### DeclarationIsInvalid
```filament
validation_result = "invalid" and validation_receipt_id != ""
```

### NoSelfReviewOrApproval
```filament
 reviewer_id != author_id and approver_id != author_id
```

### ApprovalEvidenceAccepted
```filament
open_blocking_findings = 0
and approver_id = verified_actor_principal.id
and current_M70_plan.status = "accepted"
and E018.revision = current_specification_revision
and current_M70_plan.subject = specification_id + "@" + revision
and current_M70_plan.model_revision != ""
and current_M70_plan.source_revision != ""
and qualification_disposition.plan_id = current_M70_plan.id
and qualification_disposition.plan_revision = current_M70_plan.revision
and qualification_disposition.model_revision = current_M70_plan.model_revision
and qualification_disposition.source_revision = current_M70_plan.source_revision
and set(current_M70_plan.required_methods) = set(current_M70_plan.current_evidence.required_method)
and all(current_M70_plan.current_evidence, disposition = "resolved" and len(evidence_references) >= 1 and producer_receipt != "")
and all(current_M70_plan.current_evidence, all(evidence_references, accepted_for(current_M70_plan.id, current_M70_plan.revision, current_M70_plan.subject, current_specification_revision, current_M70_plan.model_revision, current_M70_plan.source_revision, required_method, producer_receipt)))
and E018.acceptance_evidence = ordered_concat(current_M70_plan.current_evidence.evidence_references)
and current_M45_review.result = "accepted"
and current_M45_review.id != ""
and current_M45_review.revision = revision
and current_M45_review.specification_id = specification_id
and current_M45_review.subject = specification_id + "@" + revision
and set(revision_author_ids) = set(current_specification_revision.author_ids)
and author_id in current_specification_revision.author_ids
and current_specification_revision.specification_id = specification_id
and current_specification_revision.revision = revision
and all(revision_author_ids, current_M45_review.reviewer_id != each)
and current_M45_review.reviewer_id != approver_id
and all(revision_author_ids, approver_id != each)
and owner_authorized = true
and ((current_M70_plan.conformance_requirement = true and qualification_disposition.status = "required" and current_M76_run.subject = current_M70_plan.subject and current_M76_run.specification_revision = current_specification_revision.revision and current_M76_run.plan_id = current_M70_plan.id and current_M76_run.plan_revision = current_M70_plan.revision and current_M76_run.model_revision = current_M70_plan.model_revision and current_M76_run.source_revision = current_M70_plan.source_revision and current_M76_run.result = "passed") or (current_M70_plan.conformance_requirement = false and qualification_disposition.status = "not_required"))
```

### AuthorMayDeclare
```filament
actor_is_authorized = true
```

### AuthorMayDeclareValidRevision
```filament
actor_is_authorized = true
and validation_result = "valid"
and validation_receipt_id != ""
```

### DesignerAuthorized
```filament
designer_authorized = true
```

### SpecificationOwnerAuthorized
```filament
owner_authorized = true
```

### DesignNotReadyForReview
```filament
not DesignReadyForReview
```

### RequiredScopeAndRequirements
```filament
scope_bounded = true and requirements_identified = true
```

### SpecificationMayBeSpecified
```filament
scope_bounded = true
and requirements_identified = true
and validation_result = "valid"
and validation_receipt_id != ""
```

### NoFurtherDesignRequired
```filament
no_further_design_work = true
```

### SpecifiedRevisionReadyForReview
```filament
no_further_design_work = true
and governing_machines_declared = true
and contracts_identified = true
```

### DesignReadyForReview
```filament
governing_machines_declared = true
and contracts_identified = true
```

T3 §5.1:144–145 defines T06/T07 from governing-machine and contract coverage.
T07 is the logical complement of this complete predicate; `design_incomplete`
does not override those two declared coverage facts.

### ReviewIsIndependentAndCurrent
```filament
author_id in revision_author_ids
and set(revision_author_ids) = set(current_specification_revision.author_ids)
and current_specification_revision.specification_id = specification_id
and current_specification_revision.revision = revision
and all(revision_author_ids, reviewer_id != each)
and reviewer_id = current_M45_review.reviewer_id
and reviewer_id = verified_actor_principal.id
and review_revision = revision
and review_id = current_M45_review.id
and review_record_id = current_M45_review.id
and current_M45_review.revision = revision
and current_M45_review.specification_id = specification_id
and current_M45_review.subject = specification_id + "@" + revision
and review_record_id != ""
```

### ReviewIsSelfAuthored
```filament
set(revision_author_ids) = set(current_specification_revision.author_ids)
and current_specification_revision.specification_id = specification_id
and current_specification_revision.revision = revision
and any(current_specification_revision.author_ids, verified_actor_principal.id = each)
```

### ApprovalEvidenceRejected
```filament
not ApprovalEvidenceAccepted
```

### BlockingFindingsResolved
```filament
open_blocking_findings = 0
```

### BlockingFindingOpen
```filament
open_blocking_findings > 0
```

### FindingsAnswered
```filament
open_findings_answered = true
and required_changes_revision = revision
and set(required_changes.id) = set(answered_finding_ids)
and E016.design_revision = revision
and change_request_sender_id = current_M45_review.reviewer_id
and change_request_review_id = current_M45_review.id
and current_M45_review.specification_id = specification_id
and current_M45_review.subject = specification_id + "@" + revision
and current_M45_review.revision = revision
and all(required_changes, current_finding_disposition(finding.id).status = "answered")
and all(required_changes, current_finding_disposition(finding.id).specification_id = specification_id)
and all(required_changes, current_finding_disposition(finding.id).revision = revision)
```

### RequiredChangesMatchE019
```filament
open_blocking_findings > 0
and E019.revision = current_specification_revision
and E019.required_changes = ordered(current_M45_review.blocking_findings)
and current_M45_review.specification_id = specification_id
and current_M45_review.subject = specification_id + "@" + revision
and current_M45_review.revision = revision
and verified_actor_principal.id = current_M45_review.reviewer_id
and all(E019.required_changes, finding.blocking = true and finding.revision = revision)
```

### ReviewDeadlineExpired
```filament
review_deadline_expired = true
```

### RetirementHasSuccessor
```filament
successor_is_approved = true
```

### RetirementHasNoSuccessor
```filament
disposition = "withdrawn" and successor_revision is absent and reason != ""
```

### OwnerMayRetireWithoutSuccessor
```filament
owner_authorized = true and disposition = "withdrawn" and successor_revision is absent and reason != ""
```

### RetireAsSuperseded
```filament
disposition = "superseded" and successor_revision != "" and successor_is_approved = true and reason is absent
```

### RetireAsWithdrawn
```filament
disposition = "withdrawn" and successor_revision is absent and reason != "" and owner_authorized = true
```

## Operations

### declare
Create an immutable new revision in Draft.

### specify
Record scope and stable requirement identities after strict Quire validation.

### reject_invalid
Refuse the requested declaration with validation findings; leave Draft.

### start_design
Begin design work on the specified revision.

### submit_specified
Submit a revision for independent review only when the design coverage assessment says no further design work is required.

### submit_designed
Submit completed design work for independent review.

### refuse_incomplete
Refuse submission and name missing governing machines or boundary contracts.

### record_review
Record the exact M45 review of the exact revision, with a distinct reviewer identity and one evidence item for each selected review method.

### refuse_self_review
Refuse an assessment when reviewer authored the revision.

### request_changes
Consume the canonical E019 outcome with its exact `SpecRevision` and ordered
`Finding` records from the current M45 review when at least one blocking finding
is open. Do not republish E019. Emit only the M02-specific indexed E192
downstream review notification. The verified M45 reviewer is the E019 envelope
sender; persist that sender in `change_request_sender_id` and the exact review
id in `change_request_review_id`. Those exact records become the outstanding
changes for this revision.

### resubmit_changes
Resume only after every exact E019 finding id is answered for the same
specification revision; then submit that revision for independent verification.

### approve
Consume canonical E018's exact `SpecRevision` and ordered
`acceptance_evidence` payload as the approval outcome; do not republish E018.
Publish the governing revision as the permitted effect. Require the current
accepted M70 plan and its accepted evidence records for that revision, the exact
current M45 review and an authorized approver independent of every author.
Require a positive M76 run pinned to the same plan, model, source and
specification revision only when M70 marks qualification required.

### refuse_approval
Refuse approval when any approval guard is false.

### open_review_obligation
Open ObtainReview only when the ix-board clock emits E085 for the configured design-review deadline. The duration remains a declared unset configuration parameter; this machine invents no deadline value.

### withdraw_draft
Withdraw a Draft revision with owner and reason.

### withdraw_specified
Withdraw a Specified revision with owner and reason.

### withdraw_design
Withdraw an UnderDesign revision with owner and reason.

### withdraw_review
Withdraw an UnderReview revision with owner and reason.

### withdraw_changes
Withdraw a ChangesRequested revision with owner and reason.

### retire_with_successor
Consume the exact Quoin E020 retirement receipt for this Approved revision and
its approved successor. Route reassessment of the exact affected Board case to
the existing `M04-ReadinessEvaluationRequested` contract. Set `occurred_at`
from the original receipt and `original_cause` to the issuer-qualified E020
identity; populate `case`, `case_revision`, and `governing_plan_revision` from
the current protected M04 affected-case and governing-plan lookup. M02 records
no readiness outcome and does not emit E329; the M04 planning controller owns
that decision and output.

### retire_without_successor
Consume the exact Quoin E020 retirement receipt for this Approved revision and
owner-authorized withdrawal. Route reassessment of the exact affected Board
case to the existing `M04-ReadinessEvaluationRequested` contract. Set
`occurred_at` from the original receipt and `original_cause` to the
issuer-qualified E020 identity; populate `case`, `case_revision`, and
`governing_plan_revision` from the current protected M04 affected-case and
governing-plan lookup. M02 records no readiness outcome and does not emit E329;
the M04 planning controller owns that decision and output.

### revise_approved
Create a new Draft revision while the current Approved revision remains governing.

## States

| State | Description |
|---|---|
| Draft | New revision; not yet validated |
| Specified | Scope and requirements are declared and Quire-valid |
| UnderDesign | Design work is in progress |
| UnderReview | Independent exact-revision assessment is pending or recorded |
| ChangesRequested | Blocking findings require response and verification |
| Approved | Governing revision; terminal for this revision |
| Superseded | Approved revision replaced by an approved successor |
| Withdrawn | Revision retired without becoming or remaining governing |

## Transitions

| From | To | Trigger | Guard | Emits |
|---|---|---|---|---|
| Draft | Draft | declare | AuthorMayDeclareValidRevision | |
| Draft | Specified | specify | SpecificationMayBeSpecified | |
| Draft | Draft | reject_invalid | DeclarationIsInvalid | |
| Specified | UnderDesign | start_design | DesignerAuthorized | |
| Specified | UnderReview | submit_specified | SpecifiedRevisionReadyForReview | |
| UnderDesign | UnderReview | submit_designed | DesignReadyForReview | |
| UnderDesign | UnderDesign | refuse_incomplete | DesignNotReadyForReview | |
| UnderReview | UnderReview | record_review | ReviewIsIndependentAndCurrent | |
| UnderReview | UnderReview | refuse_self_review | ReviewIsSelfAuthored | |
| UnderReview | ChangesRequested | request_changes | RequiredChangesMatchE019 | |
| ChangesRequested | UnderReview | resubmit_changes | FindingsAnswered | |
| UnderReview | Approved | approve | ApprovalEvidenceAccepted | |
| UnderReview | UnderReview | refuse_approval | ApprovalEvidenceRejected | |
| UnderReview | UnderReview | open_review_obligation | ReviewDeadlineExpired | |
| Draft | Withdrawn | withdraw_draft | SpecificationOwnerAuthorized | |
| Specified | Withdrawn | withdraw_specified | SpecificationOwnerAuthorized | |
| UnderDesign | Withdrawn | withdraw_design | SpecificationOwnerAuthorized | |
| UnderReview | Withdrawn | withdraw_review | SpecificationOwnerAuthorized | |
| ChangesRequested | Withdrawn | withdraw_changes | SpecificationOwnerAuthorized | |
| Approved | Superseded | retire_with_successor | RetireAsSuperseded | |
| Approved | Withdrawn | retire_without_successor | RetireAsWithdrawn | |
| Approved | Approved | revise_approved | | |

## Output bindings

Each transition has at most one canonical Quoin event and at most one indexed
cross-repository event output. These rows are authoritative for the transition
output binding; the legacy `Emits` column above remains empty by contract.

| Transition | Operation | Output events |
|---|---|---|
| M02-T01 | declare | — |
| M02-T02 | specify | — |
| M02-T03 | reject_invalid | — |
| M02-T04 | start_design | — |
| M02-T05 | submit_specified | ix://agent-ix/dev-team/E189 |
| M02-T06 | submit_designed | ix://agent-ix/dev-team/E189 |
| M02-T07 | refuse_incomplete | — |
| M02-T08 | record_review | ix://agent-ix/ix-board/E191 |
| M02-T09 | refuse_self_review | — |
| M02-T10 | request_changes | ix://agent-ix/ix-board/E192 |
| M02-T11 | resubmit_changes | ix://agent-ix/ix-board/E194 |
| M02-T12 | approve | — |
| M02-T13 | refuse_approval | — |
| M02-T14 | open_review_obligation | — |
| M02-T15a | withdraw_draft | ix://agent-ix/ix-board/E196 |
| M02-T15b | withdraw_specified | ix://agent-ix/ix-board/E196 |
| M02-T15c | withdraw_design | ix://agent-ix/ix-board/E196 |
| M02-T15d | withdraw_review | ix://agent-ix/ix-board/E196 |
| M02-T15e | withdraw_changes | ix://agent-ix/ix-board/E196 |
| M02-T16 | retire_with_successor | ix://agent-ix/ix-board/M04-ReadinessEvaluationRequested |
| M02-T17 | retire_without_successor | ix://agent-ix/ix-board/M04-ReadinessEvaluationRequested |
| M02-T18 | revise_approved | — |

## Operating rules

- A guard with unavailable evidence refuses or waits as declared; missing
  evidence cannot authorize a transition.
- Stale or differently assigned review evidence cannot satisfy review guards.
- Duplicate events are idempotent only for identical issuer, event identity,
  revision, and payload: the duplicate is a no-op and emits no event. Conflicting
  reuse is refused with no state change or output; the source is reconciled
  before retry.
- A provider timeout does not advance state or authorize an output retry. The
  original operation is read back first; retry occurs only when the provider
  proves its effect absent.
- Interruption preserves the exact revision and assessment identities; recovery
  leaves the state unchanged and resumes only after current authority, revision,
  and evidence are read back. Owner cancellation uses E331 before approval and
  E020 after approval; no timeout or interruption is treated as cancellation.
- Every nonterminal state has an exit: Draft (specify/withdraw), Specified
  (design/submit/withdraw), UnderDesign (submit/withdraw), UnderReview
  (changes/approve/withdraw), ChangesRequested (resubmit/withdraw).

## Existing code and T3 §9 mapping

Quoin `specify`, `spec-review`, and `design-gate` workflows remain as tools and
entry points. No existing transition machine is identified for replacement:
keep these capabilities, change their implementation to use M02, and delete
any future duplicate lifecycle logic only after compile-graph confirmation.

## Quoin assessment and known checks

State paths are enumerated above. The review-due duration remains a declared
unset parameter; no deadline is invented. The type module source is
`spec-objects-business` at revision `e8dc67c2`. D-017 fixes the canonical
home in Quoin. D-018 is provisional, owner-overridable authority for Peter until
delegation, and does not bypass independence or evidence checks.

## Checks

Reachability: Draft is initial. Specified is reached by Draft → Specified;
UnderDesign by Specified → UnderDesign; UnderReview by either submission or
changes resubmission; ChangesRequested by UnderReview → ChangesRequested;
Approved by UnderReview → Approved; Superseded by Approved → Superseded;
Withdrawn by withdrawal from each pre-approval state or Approved → Withdrawn.
Every nonterminal state has an exit as listed above. Events E015, E016, E017,
E018, E019, E020, E322 and E331 are consumed or used. E018 and E019 are
canonical Quoin input outcomes and are not republished. E020 remains M02's
Quoin retirement receipt and is the original cause in each exact M04 readiness
request. E189 is a linked dev-team output; E191, E192, E194 and E196 are
indexed ix-board output links. M02 routes retirement reassessment through
`M04-ReadinessEvaluationRequested`; M04 alone emits E329 for a verified Ready
case loss. E085 is an
ix-board clock event consumed by this machine. `ix://agent-ix/ix-board/E044` is
retained as an indexed external identity only: its canonical `change.blocked`
event is emitted by M06 and is not an M02 output. The external declarations may
remain unpublished; their references are not locally stubbed.

## Completion and remaining evidence

The Quire scoped validation and state reachability check are recorded in
`reviews/swm-1555-m02-validation-receipt.md`. Strict corpus resolution
still lacks canonical ix-board declarations for E191, E192, E194 and E196. The
fresh Quoin review workflow is validated with its human acceptance pending; an
independent M45 design review and the actual positive M70/M76 evidence remain
runtime approval obligations. T3 §12.6 does not list M02 for FSL; no FSL
property is invented.
