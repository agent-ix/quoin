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
  - type: depends_on
    target: ix://agent-ix/dev-team/E189
  - type: depends_on
    target: ix://agent-ix/ix-board/M04
  - type: depends_on
    target: ix://agent-ix/ix-board/M14
  - type: depends_on
    target: ix://agent-ix/ix-board/M45
  - type: depends_on
    target: ix://agent-ix/ix-board/M46
  - type: depends_on
    target: ix://agent-ix/quoin/M70
  - type: raises
    target: ix://agent-ix/quoin/E018
  - type: raises
    target: ix://agent-ix/quoin/E019
  - type: raises
    target: ix://agent-ix/quoin/E020
operating_contract:
  owner: ix://agent-ix/quoin
  subject: ix://agent-ix/quoin/specification
  common_contract: ix://agent-ix/dev-team/FR-020
  common_revision: aba3ce767b18eb268c1bbbb18876d9297d0da7a9
  initial_state: Draft
  terminal_states: [Approved, Superseded, Withdrawn]
  clocks: []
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
  transitions:
    - { id: M02-T01, operation: declare, event: ix://agent-ix/quoin/E015, actor: spec_steward, guard_mode: clause, permitted_effects: [], emitted_events: [] }
    - { id: M02-T02, operation: specify, event: ix://agent-ix/quoin/E015, actor: planner, guard_mode: clause, permitted_effects: [], emitted_events: [] }
    - { id: M02-T03, operation: reject_invalid, event: ix://agent-ix/quoin/E015, actor: spec_steward, guard_mode: clause, permitted_effects: [], emitted_events: [] }
    - { id: M02-T04, operation: start_design, event: ix://agent-ix/quoin/E322, actor: designer, guard_mode: clause, permitted_effects: [], emitted_events: [] }
    - { id: M02-T05, operation: submit_specified, event: ix://agent-ix/quoin/E016, actor: designer, guard_mode: clause, permitted_effects: [], emitted_events: [] }
    - { id: M02-T06, operation: submit_designed, event: ix://agent-ix/quoin/E016, actor: designer, guard_mode: clause, permitted_effects: [], emitted_events: [] }
    - { id: M02-T07, operation: refuse_incomplete, event: ix://agent-ix/quoin/E016, actor: designer, guard_mode: clause, permitted_effects: [], emitted_events: [] }
    - { id: M02-T08, operation: record_review, event: ix://agent-ix/quoin/E017, actor: reviewer, guard_mode: clause, permitted_effects: [], emitted_events: [] }
    - { id: M02-T09, operation: refuse_self_review, event: ix://agent-ix/quoin/E017, actor: reviewer, guard_mode: clause, permitted_effects: [], emitted_events: [] }
    - { id: M02-T10, operation: request_changes, event: ix://agent-ix/quoin/E017, actor: reviewer, guard_mode: clause, permitted_effects: [], emitted_events: [ix://agent-ix/quoin/E019] }
    - { id: M02-T11, operation: resubmit_changes, event: ix://agent-ix/quoin/E016, actor: designer, guard_mode: clause, permitted_effects: [], emitted_events: [] }
    - { id: M02-T12, operation: approve, event: ix://agent-ix/quoin/E017, actor: owner, guard_mode: clause, permitted_effects: [ix://agent-ix/quoin/publish-governing-revision], emitted_events: [ix://agent-ix/quoin/E018] }
    - { id: M02-T13, operation: refuse_approval, event: ix://agent-ix/quoin/E017, actor: owner, guard_mode: clause, permitted_effects: [], emitted_events: [] }
    - { id: M02-T15a, operation: withdraw_draft, event: ix://agent-ix/quoin/E331, actor: owner, guard_mode: clause, permitted_effects: [], emitted_events: [] }
    - { id: M02-T15b, operation: withdraw_specified, event: ix://agent-ix/quoin/E331, actor: owner, guard_mode: clause, permitted_effects: [], emitted_events: [] }
    - { id: M02-T15c, operation: withdraw_design, event: ix://agent-ix/quoin/E331, actor: owner, guard_mode: clause, permitted_effects: [], emitted_events: [] }
    - { id: M02-T15d, operation: withdraw_review, event: ix://agent-ix/quoin/E331, actor: owner, guard_mode: clause, permitted_effects: [], emitted_events: [] }
    - { id: M02-T15e, operation: withdraw_changes, event: ix://agent-ix/quoin/E331, actor: owner, guard_mode: clause, permitted_effects: [], emitted_events: [] }
    - { id: M02-T16, operation: retire_with_successor, event: ix://agent-ix/quoin/E020, actor: owner, guard_mode: clause, permitted_effects: [], emitted_events: [ix://agent-ix/quoin/E020] }
    - { id: M02-T17, operation: retire_without_successor, event: ix://agent-ix/quoin/E020, actor: owner, guard_mode: clause, permitted_effects: [], emitted_events: [ix://agent-ix/quoin/E020] }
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
        - { fact: ix://agent-ix/quoin/qualification-disposition, authority: ix://agent-ix/quoin/M70 }
        - { fact: ix://agent-ix/quoin/M76-qualification-run, authority: ix://agent-ix/quoin/M76 }
        - { fact: ix://agent-ix/ix-board/M45-review-record, authority: ix://agent-ix/ix-board }
        - { fact: ix://agent-ix/quoin/specification-revision-authors, authority: ix://agent-ix/quoin }
        - { fact: ix://agent-ix/quoin/verified-actor-principal, authority: ix://agent-ix/quoin }
      on_unknown: wait-for-evidence
    - clause: ApprovalEvidenceAccepted
      evidence:
        - { fact: ix://agent-ix/quoin/M70-plan, authority: ix://agent-ix/quoin }
        - { fact: ix://agent-ix/quoin/qualification-disposition, authority: ix://agent-ix/quoin/M70 }
        - { fact: ix://agent-ix/quoin/M76-qualification-run, authority: ix://agent-ix/quoin/M76 }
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
    - clause: SpecifiedRevisionReadyForReview
      evidence: [{ fact: ix://agent-ix/quoin/design-coverage, authority: ix://agent-ix/quoin }]
      on_unknown: wait-for-evidence
    - clause: RetireAsSuperseded
      evidence: [{ fact: ix://agent-ix/quoin/successor-specification, authority: ix://agent-ix/quoin }]
      on_unknown: wait-for-evidence
    - clause: RetireAsWithdrawn
      evidence: [{ fact: ix://agent-ix/quoin/specification-owner-authority, authority: ix://agent-ix/quoin/design-owner-authority }]
      on_unknown: refuse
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
| owner_approval_request_id | UUID | 0..1 | |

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
and owner_approval_request_id != ""
and immutable_owner_approval_request.id = owner_approval_request_id
and immutable_owner_approval_request.specification_id = specification_id
and immutable_owner_approval_request.revision = revision
and immutable_owner_approval_request.status = "open"
and current_M70_decision.result = "accepted"
and current_M70_decision.plan_id = current_M70_plan.plan_id
and current_M70_decision.plan_revision = current_M70_plan.plan_revision
and current_M70_decision.subject = current_M70_plan.subject
and current_M70_plan.subject = specification_id + "@" + revision
and current_M70_plan.subject_revision = revision
and current_M70_plan.pending_retirement is absent
and present(current_M70_plan.subject_pins)
and current_M70_use_cut.accepted_decision = current_M70_decision
and current_M70_use_cut.governing_policy = current_M70_plan.governing_policy
and current_M70_use_cut.findings_record = current_M70_plan.current_findings_record
and current_M70_use_cut.is_complete = true
and current_M70_use_cut.plan_id = current_M70_plan.plan_id
and current_M70_use_cut.plan_revision = current_M70_plan.plan_revision
and current_M70_use_cut.subject = current_M70_plan.subject
and current_M70_use_cut.includes_all_applicable_E282 = true
and not exists(current_M70_use_cut.applicable_E282, E282.qualification_run.result = "failed")
and qualification_disposition.plan_id = current_M70_plan.plan_id
and qualification_disposition.plan_revision = current_M70_plan.plan_revision
and qualification_disposition.subject = current_M70_plan.subject
and qualification_disposition.subject_pins = current_M70_plan.subject_pins
and set(current_M70_plan.required_methods) = set(current_M70_plan.current_evidence.required_method)
and all(current_M70_plan.current_evidence, disposition = "resolved" and len(evidence_references) >= 1 and producer_receipt != "")
and all(current_M70_plan.current_evidence, all(evidence_references, accepted_for(current_M70_plan.plan_id, current_M70_plan.plan_revision, current_M70_plan.subject, current_M70_plan.subject_revision, current_M70_plan.subject_pins, required_method, producer_receipt)))
and current_M45_review.result = "accepted"
and current_M45_review.id != ""
and current_M45_review.revision = revision
and E017.revision = current_specification_revision
and set(E017.methods) = set(current_M45_review.methods)
and E017.findings = current_M45_review.findings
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
and ((qualification_disposition.status = "required" and current_M76_run = latest_applicable_M76_run(current_M70_plan.plan_id, current_M70_plan.plan_revision, current_M70_plan.subject, current_M70_plan.subject_revision, current_M70_plan.subject_pins) and qualification_run_matches_pins(current_M76_run, current_M70_plan.subject_pins) and current_M76_run.result = "passed") or (qualification_disposition.status = "not_required" and not qualification_method_required(current_M70_plan.required_methods)))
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
and E017.revision = current_specification_revision
and set(E017.methods) = set(current_M45_review.methods)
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
and E019.revision = current_specification_revision
and E019.required_changes = required_changes
and E016.design_revision = current_specification_revision
and change_request_sender_id = current_M45_review.reviewer_id
and change_request_review_id = current_M45_review.id
and current_M45_review.specification_id = specification_id
and current_M45_review.subject = specification_id + "@" + revision
and current_M45_review.revision = revision
and current_M46_verification.complete = true
and current_M46_verification.specification_id = specification_id
and current_M46_verification.revision = revision
and all(required_changes, current_finding_disposition(finding.id).status = "answered")
and all(required_changes, current_finding_disposition(finding.id).specification_id = specification_id)
and all(required_changes, current_finding_disposition(finding.id).revision = revision)
```

### RequiredChangesMatchE019
```filament
open_blocking_findings > 0
and current_M45_review.result = "accepted"
and current_M45_review.id = review_record_id
and current_M45_review.specification_id = specification_id
and current_M45_review.subject = specification_id + "@" + revision
and current_M45_review.revision = revision
and E017.revision = current_specification_revision
and set(E017.methods) = set(current_M45_review.methods)
and E017.findings = current_M45_review.findings
and verified_actor_principal.id = current_M45_review.reviewer_id
and current_M46_original_findings.complete = true
and current_M46_original_findings.review_id = current_M45_review.id
and current_M46_original_findings.specification_id = specification_id
and current_M46_original_findings.revision = revision
and len(current_M46_original_findings.blocking_findings) > 0
and all(current_M46_original_findings.blocking_findings, finding.blocking = true and finding.revision = revision)
and E019.revision = current_specification_revision
and E019.required_changes = ordered(current_M46_original_findings.blocking_findings)
```

### RetirementHasSuccessor
```filament
E020.revision = current_specification_revision
and present(E020.disposition.successor)
and absent(E020.disposition.withdrawn)
and successor_is_approved = true
and E020.disposition.successor = approved_successor.specification
and approved_successor.revision = successor_revision
```

### RetirementHasNoSuccessor
```filament
E020.revision = current_specification_revision
and present(E020.disposition.withdrawn)
and absent(E020.disposition.successor)
and E020.disposition.withdrawn != ""
```

### OwnerMayRetireWithoutSuccessor
```filament
owner_authorized = true
and E020.revision = current_specification_revision
and present(E020.disposition.withdrawn)
and absent(E020.disposition.successor)
and E020.disposition.withdrawn != ""
```

### RetireAsSuperseded
```filament
RetirementHasSuccessor
```

### RetireAsWithdrawn
```filament
RetirementHasNoSuccessor and OwnerMayRetireWithoutSuccessor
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
M02 creates a scoped review request through Board to the code lead; the code
lead through Board owns the E189 publication. M02 emits no E189. The qualified
M45 admission receipt and its later disposition drive review duty and settlement.

### submit_designed
Submit completed design work for independent review.
M02 creates a scoped review request through Board to the code lead; the code
lead through Board owns the E189 publication. M02 emits no E189. The qualified
M45 admission receipt and its later disposition drive review duty and settlement.

### refuse_incomplete
Refuse submission and name missing governing machines or boundary contracts.

### record_review
Consume the original exact M45 review receipt/readback for this revision,
including its reviewer, method set, findings and review identity. M45 owns
E191; M02 records the qualified owner receipt and emits no E191.

### refuse_self_review
Refuse an assessment when reviewer authored the revision.

### request_changes
Use the qualified current M45 review receipt and complete M46 original finding
receipts for this exact revision. When blocking findings remain open, M02
records one canonical E019 changes-request outcome containing the exact
`SpecRevision` and ordered original findings. E192 remains M46-owned; M02 does
not emit it. Bind the E019 sender to the verified M45 reviewer and persist the
exact review id in `change_request_review_id`. Those original finding records
become the outstanding changes for this revision.

### resubmit_changes
After E016 resubmission, make a scoped verification request through Board to
M46 for every exact outstanding finding. M46 owns verification-request and
finding dispositions; M02 does not emit E194. Resume only after the complete
M46 owner readback verifies every exact E019 finding id as answered for this
same specification revision.

### approve
Require an immutable owner approval request for this exact specification
revision and the independent complete current M70/M76 use cut. Read M70's
current plan and accepted E283 decision together with its current governing
policy, subject pins, finding record and complete evidence cut; resolve the
latest applicable M76 run and any later applicable adverse E282. The plan-scoped
qualification disposition must be `required` with a matching Passed run, or
`not_required` because the exact current M70 plan excludes that method. One
protected publish commits the governing revision and emits exactly one
canonical E018 with that revision and `acceptance_evidence` equal to the ordered
concatenation of each current M70 evidence record's `evidence_references`,
preserving both outer record order and inner reference order. A retry or
replay of an already committed E018 returns its original receipt without
another provider write or event. Historical accepted E283 or an earlier
passing M76 run alone does not authorize current approval.

### refuse_approval
Refuse approval when any approval guard is false.

### withdraw_draft
Consume the exact owner E331 pre-approval withdrawal. If M45 has an open review,
request its exact supersession from M45 and consume its original E196 readback;
M02 does not emit E196. If this E331 matches an already-open M70 plan, classify
it as the original pre-approval withdrawal readback for M70's first-candidate
retirement/settlement path. M70 owns that settlement; this is not E020 and is
not an M02-issued E196.

### withdraw_specified
Apply the same E331/M45/M70 owner-readback routing as `withdraw_draft` to this
exact Specified revision. M02 emits no E196.

### withdraw_design
Apply the same E331/M45/M70 owner-readback routing as `withdraw_draft` to this
exact UnderDesign revision. M02 emits no E196.

### withdraw_review
Apply the same E331/M45/M70 owner-readback routing as `withdraw_draft` to this
exact UnderReview revision. M45 owns the exact review supersession receipt;
M02 emits no E196.

### withdraw_changes
Apply the same E331/M45/M70 owner-readback routing as `withdraw_draft` to this
exact ChangesRequested revision. M02 emits no E196.

### retire_with_successor
Commit the owner-authorized retirement of this exact Approved revision using
the E020 `successor:SpecRef` choice arm and preserve its Quoin retirement
receipt. Retain the original E020 event identity as the cause for the exact
affected Board case, `case_revision`, and `governing_plan_revision` in the
Board-owned M04 route. That ingress is not declared for this E020 cause in the
current Board contract, so M02 does not issue a readiness request or E329. M04
must first declare and qualify the route, including a current Ready case and
failed governing-design prerequisite.

### retire_without_successor
Commit the owner-authorized retirement of this exact Approved revision using
the E020 `withdrawn:Reason` choice arm and preserve its Quoin retirement
receipt. Retain the original E020 event identity as the cause for the exact
affected Board case, `case_revision`, and `governing_plan_revision` in the
Board-owned M04 route. That ingress is not declared for this E020 cause in the
current Board contract, so M02 does not issue a readiness request or E329. M04
must first declare and qualify the route, including a current Ready case and
failed governing-design prerequisite.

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
| M02-T05 | submit_specified | — |
| M02-T06 | submit_designed | — |
| M02-T07 | refuse_incomplete | — |
| M02-T08 | record_review | — |
| M02-T09 | refuse_self_review | — |
| M02-T10 | request_changes | ix://agent-ix/quoin/E019 |
| M02-T11 | resubmit_changes | — |
| M02-T12 | approve | ix://agent-ix/quoin/E018 |
| M02-T13 | refuse_approval | — |
| M02-T15a | withdraw_draft | — |
| M02-T15b | withdraw_specified | — |
| M02-T15c | withdraw_design | — |
| M02-T15d | withdraw_review | — |
| M02-T15e | withdraw_changes | — |
| M02-T16 | retire_with_successor | ix://agent-ix/quoin/E020 |
| M02-T17 | retire_without_successor | ix://agent-ix/quoin/E020 |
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
Every nonterminal state has an exit as listed above. E015, E016, E017, E020,
E322 and E331 are consumed; M02 emits its E018 approval, E019 changes-request,
and E020 retirement outcomes. E189 is emitted by the code lead through Board
after M02's scoped review request. M45 owns E191/E196 receipts and M46 owns
E192/E194 finding work; M02 requests those owner operations and reads their
original evidence instead of issuing foreign events. E085 remains an M14 clock
event and is not consumed or emitted by M02. An E331 matching an open M70 plan
is the pre-approval withdrawal readback for M70's own first-candidate
settlement. M04's E020-to-affected-case ingress is an unresolved Board-owned
dependency: until M04 declares it, M02 does not request readiness reassessment
or emit E329. `ix://agent-ix/ix-board/E044` is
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
