---
id: M70
title: "Assurance depth and design assessment"
type: state_machine
object: state_machine
relationships:
  - type: consumes
    target: ix://agent-ix/quoin/E280
  - type: consumes
    target: ix://agent-ix/quoin/M70-DepthRequest
  - type: consumes
    target: ix://agent-ix/quoin/E281
  - type: consumes
    target: ix://agent-ix/quoin/E501
  - type: consumes
    target: ix://agent-ix/quoin/E282
  - type: consumes
    target: ix://agent-ix/quoin/M70-DecisionEvaluation
  - type: consumes
    target: ix://agent-ix/ix-board/E192
  - type: consumes
    target: ix://agent-ix/ix-board/E193
  - type: consumes
    target: ix://agent-ix/ix-board/E195
  - type: consumes
    target: ix://agent-ix/quoin/M70-ScopedReadback
  - type: consumes
    target: ix://agent-ix/quoin/E019
  - type: consumes
    target: ix://agent-ix/ix-board/E196
  - type: consumes
    target: ix://agent-ix/quoin/E018
  - type: consumes
    target: ix://agent-ix/dev-team/E319
  - type: consumes
    target: ix://agent-ix/dev-team/E189
  - type: raises
    target: ix://agent-ix/quoin/E283
  - type: references
    target: ix://agent-ix/quoin/M70AssessmentPlan
  - type: references
    target: ix://agent-ix/quoin/M70AssessmentRefusal
  - type: references
    target: ix://agent-ix/quoin/M70EvidenceDutyHandoff
  - type: references
    target: ix://agent-ix/quoin/M70PendingRetirement
  - type: references
    target: ix://agent-ix/quoin/M70-current-use-readback
  - type: references
    target: ix://agent-ix/quoin/qualification-disposition
  - type: references
    target: ix://agent-ix/quoin/M70-preapproval-withdrawal-readback
  - type: references
    target: ix://agent-ix/quoin/E331
  - type: references
    target: ix://agent-ix/dev-team/E318
  - type: references
    target: ix://agent-ix/dev-team/E512
operating_contract:
  owner: ix://agent-ix/quoin/M70
  subject: ix://agent-ix/quoin/M70AssessmentPlan
  common_contract: ix://agent-ix/dev-team/FR-020
  common_revision: aba3ce767b18eb268c1bbbb18876d9297d0da7a9
  initial_state: Proposed
  terminal_states: [Accepted, Rejected, Superseded]
  actors:
    - id: depth_proposer
      authority: ix://agent-ix/quoin/M70AssuranceDepthPolicy
    - id: independent_reviewer
      authority: ix://agent-ix/quoin/M70AssuranceDepthPolicy
    - id: evidence_producer
      authority: ix://agent-ix/quoin/M70AssessmentEvidence
    - id: assessment_decider
      authority: ix://agent-ix/quoin/M70AssuranceDepthPolicy
    - id: design_review_reader
      authority: ix://agent-ix/quoin/E019
    - id: finding_reader
      authority: ix://agent-ix/ix-board/M46
    - id: source_reader
      authority: ix://agent-ix/quoin/M70-ScopedReadback
    - id: review_reader
      authority: ix://agent-ix/ix-board/M45
    - id: approval_reader
      authority: ix://agent-ix/quoin/E018
    - id: qualification_reader
      authority: ix://agent-ix/dev-team/E319
  transitions:
    - id: M70-T04
      operation: applyT04
      event: ix://agent-ix/quoin/E280
      actor: depth_proposer
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M70-T05
      operation: refuseT05
      event: ix://agent-ix/quoin/M70-DepthRequest
      actor: depth_proposer
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M70-T06
      operation: applyT06
      event: ix://agent-ix/quoin/E281
      actor: independent_reviewer
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M70-T07
      operation: applyT07
      event: ix://agent-ix/quoin/E501
      actor: independent_reviewer
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M70-T08-Agreed
      operation: applyT08Agreed
      event: ix://agent-ix/quoin/E282
      actor: evidence_producer
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M70-T08-Gathering
      operation: applyT08Gathering
      event: ix://agent-ix/quoin/E282
      actor: evidence_producer
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M70-T08-Enough
      operation: applyT08Enough
      event: ix://agent-ix/quoin/E282
      actor: evidence_producer
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M70-T09-Agreed
      operation: applyT09Agreed
      event: ix://agent-ix/quoin/E282
      actor: evidence_producer
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M70-T09-Gathering
      operation: applyT09Gathering
      event: ix://agent-ix/quoin/E282
      actor: evidence_producer
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M70-T09-Enough
      operation: applyT09Enough
      event: ix://agent-ix/quoin/E282
      actor: evidence_producer
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M70-T12
      operation: applyT12
      event: ix://agent-ix/quoin/M70-DecisionEvaluation
      actor: assessment_decider
      guard_mode: clause
      permitted_effects: []
      emitted_events: [ix://agent-ix/quoin/E283]
    - id: M70-T13
      operation: applyT13
      event: ix://agent-ix/quoin/E282
      actor: evidence_producer
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M70-T14-Gathering
      operation: applyT14Gathering
      event: ix://agent-ix/quoin/E280
      actor: depth_proposer
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M70-T14-Held
      operation: applyT14Held
      event: ix://agent-ix/quoin/E280
      actor: depth_proposer
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M70-T14-Enough
      operation: applyT14Enough
      event: ix://agent-ix/quoin/E280
      actor: depth_proposer
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M70-T15
      operation: applyT15
      event: ix://agent-ix/quoin/M70-DecisionEvaluation
      actor: assessment_decider
      guard_mode: clause
      permitted_effects: []
      emitted_events: [ix://agent-ix/quoin/E283]
    - id: M70-T16-Enough
      operation: applyT16Enough
      event: ix://agent-ix/quoin/M70-DecisionEvaluation
      actor: assessment_decider
      guard_mode: clause
      permitted_effects: []
      emitted_events: [ix://agent-ix/quoin/E283]
    - id: M70-T16-Gathering
      operation: applyT16Gathering
      event: ix://agent-ix/quoin/M70-DecisionEvaluation
      actor: assessment_decider
      guard_mode: clause
      permitted_effects: []
      emitted_events: [ix://agent-ix/quoin/E283]
    - id: M70-T17-Gathering
      operation: refuseT17Gathering
      event: ix://agent-ix/quoin/M70-DecisionEvaluation
      actor: assessment_decider
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M70-T17-Held
      operation: refuseT17Held
      event: ix://agent-ix/quoin/M70-DecisionEvaluation
      actor: assessment_decider
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M70-T18-E192-Gathering
      operation: applyT18E192Gathering
      event: ix://agent-ix/ix-board/E192
      actor: finding_reader
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M70-T18-E192-Held
      operation: applyT18E192Held
      event: ix://agent-ix/ix-board/E192
      actor: finding_reader
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M70-T18-E192-Enough
      operation: applyT18E192Enough
      event: ix://agent-ix/ix-board/E192
      actor: finding_reader
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M70-T18-E193-Gathering
      operation: applyT18E193Gathering
      event: ix://agent-ix/ix-board/E193
      actor: finding_reader
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M70-T18-E193-Held
      operation: applyT18E193Held
      event: ix://agent-ix/ix-board/E193
      actor: finding_reader
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M70-T18-E193-Enough
      operation: applyT18E193Enough
      event: ix://agent-ix/ix-board/E193
      actor: finding_reader
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M70-T18-E195-Gathering
      operation: applyT18E195Gathering
      event: ix://agent-ix/ix-board/E195
      actor: finding_reader
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M70-T18-E195-Held
      operation: applyT18E195Held
      event: ix://agent-ix/ix-board/E195
      actor: finding_reader
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M70-T18-E195-Enough
      operation: applyT18E195Enough
      event: ix://agent-ix/ix-board/E195
      actor: finding_reader
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M70-T18-Readback-Gathering
      operation: applyT18ReadbackGathering
      event: ix://agent-ix/quoin/M70-ScopedReadback
      actor: source_reader
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M70-T18-Readback-Held
      operation: applyT18ReadbackHeld
      event: ix://agent-ix/quoin/M70-ScopedReadback
      actor: source_reader
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M70-T18-Readback-Enough
      operation: applyT18ReadbackEnough
      event: ix://agent-ix/quoin/M70-ScopedReadback
      actor: source_reader
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M70-T19-Gathering
      operation: applyT19Gathering
      event: ix://agent-ix/quoin/E019
      actor: design_review_reader
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M70-T19-Held
      operation: applyT19Held
      event: ix://agent-ix/quoin/E019
      actor: design_review_reader
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M70-T19-Enough
      operation: applyT19Enough
      event: ix://agent-ix/quoin/E019
      actor: design_review_reader
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M70-T20-Design-Proposed
      operation: captureT20DesignProposed
      event: ix://agent-ix/quoin/M70-ScopedReadback
      actor: source_reader
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M70-T20-Design-Chosen
      operation: captureT20DesignChosen
      event: ix://agent-ix/quoin/M70-ScopedReadback
      actor: source_reader
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M70-T20-Design-Agreed
      operation: captureT20DesignAgreed
      event: ix://agent-ix/quoin/M70-ScopedReadback
      actor: source_reader
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M70-T20-Design-Gathering
      operation: captureT20DesignGathering
      event: ix://agent-ix/quoin/M70-ScopedReadback
      actor: source_reader
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M70-T20-Design-Held
      operation: captureT20DesignHeld
      event: ix://agent-ix/quoin/M70-ScopedReadback
      actor: source_reader
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M70-T20-Design-Enough
      operation: captureT20DesignEnough
      event: ix://agent-ix/quoin/M70-ScopedReadback
      actor: source_reader
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M70-T20-Review-Proposed
      operation: captureT20ReviewProposed
      event: ix://agent-ix/ix-board/E196
      actor: review_reader
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M70-T20-Review-Chosen
      operation: captureT20ReviewChosen
      event: ix://agent-ix/ix-board/E196
      actor: review_reader
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M70-T20-Review-Agreed
      operation: captureT20ReviewAgreed
      event: ix://agent-ix/ix-board/E196
      actor: review_reader
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M70-T20-Review-Gathering
      operation: captureT20ReviewGathering
      event: ix://agent-ix/ix-board/E196
      actor: review_reader
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M70-T20-Review-Held
      operation: captureT20ReviewHeld
      event: ix://agent-ix/ix-board/E196
      actor: review_reader
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M70-T20-Review-Enough
      operation: captureT20ReviewEnough
      event: ix://agent-ix/ix-board/E196
      actor: review_reader
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M70-T21
      operation: applyT21
      event: ix://agent-ix/quoin/E018
      actor: approval_reader
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M70-T22-Proposed
      operation: captureT22Proposed
      event: ix://agent-ix/quoin/M70-DecisionEvaluation
      actor: assessment_decider
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M70-T22-Chosen
      operation: captureT22Chosen
      event: ix://agent-ix/quoin/M70-DecisionEvaluation
      actor: assessment_decider
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M70-T22-Agreed
      operation: captureT22Agreed
      event: ix://agent-ix/quoin/M70-DecisionEvaluation
      actor: assessment_decider
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M70-T22-Gathering
      operation: captureT22Gathering
      event: ix://agent-ix/quoin/M70-DecisionEvaluation
      actor: assessment_decider
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M70-T22-Held
      operation: captureT22Held
      event: ix://agent-ix/quoin/M70-DecisionEvaluation
      actor: assessment_decider
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M70-T22-Enough
      operation: captureT22Enough
      event: ix://agent-ix/quoin/M70-DecisionEvaluation
      actor: assessment_decider
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M70-Retirement-Progress
      operation: recordRetirementProgress
      event: ix://agent-ix/quoin/M70-ScopedReadback
      actor: source_reader
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M70-Retirement-Finalize
      operation: finalizeRetirement
      event: ix://agent-ix/quoin/M70-ScopedReadback
      actor: source_reader
      guard_mode: clause
      permitted_effects: []
      emitted_events: [ix://agent-ix/quoin/E283]
    - id: M70-T25-Agreed
      operation: applyT25Agreed
      event: ix://agent-ix/quoin/E282
      actor: evidence_producer
      guard_mode: clause
      permitted_effects: []
      emitted_events: [ix://agent-ix/quoin/E283]
    - id: M70-T25-Gathering
      operation: applyT25Gathering
      event: ix://agent-ix/quoin/E282
      actor: evidence_producer
      guard_mode: clause
      permitted_effects: []
      emitted_events: [ix://agent-ix/quoin/E283]
    - id: M70-T25-Held
      operation: applyT25Held
      event: ix://agent-ix/quoin/E282
      actor: evidence_producer
      guard_mode: clause
      permitted_effects: []
      emitted_events: [ix://agent-ix/quoin/E283]
    - id: M70-T25-Enough
      operation: applyT25Enough
      event: ix://agent-ix/quoin/E282
      actor: evidence_producer
      guard_mode: clause
      permitted_effects: []
      emitted_events: [ix://agent-ix/quoin/E283]
    - id: M70-T26
      operation: applyT26
      event: ix://agent-ix/quoin/E282
      actor: evidence_producer
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M70-T27-Agreed
      operation: applyT27Agreed
      event: ix://agent-ix/quoin/E282
      actor: evidence_producer
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M70-T27-Gathering
      operation: applyT27Gathering
      event: ix://agent-ix/quoin/E282
      actor: evidence_producer
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M70-T27-Held
      operation: applyT27Held
      event: ix://agent-ix/quoin/E282
      actor: evidence_producer
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M70-T27-Enough
      operation: applyT27Enough
      event: ix://agent-ix/quoin/E282
      actor: evidence_producer
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M70-T28
      operation: applyT28
      event: ix://agent-ix/quoin/M70-DecisionEvaluation
      actor: assessment_decider
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M70-T29-Agreed
      operation: applyT29Agreed
      event: ix://agent-ix/dev-team/E319
      actor: qualification_reader
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M70-T29-Gathering
      operation: applyT29Gathering
      event: ix://agent-ix/dev-team/E319
      actor: qualification_reader
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M70-T29-Held
      operation: applyT29Held
      event: ix://agent-ix/dev-team/E319
      actor: qualification_reader
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
    - id: M70-T29-Enough
      operation: applyT29Enough
      event: ix://agent-ix/dev-team/E319
      actor: qualification_reader
      guard_mode: clause
      permitted_effects: []
      emitted_events: []
  guards:
    - clause: DepthCurrent
      evidence:
        - fact: ix://agent-ix/quoin/M70AssuranceDepthPolicy
          authority: ix://agent-ix/quoin/M70
      on_unknown: refuse
    - clause: RiskUnverified
      evidence:
        - fact: ix://agent-ix/quoin/M70-DepthRequest
          authority: ix://agent-ix/quoin/M70
        - fact: ix://agent-ix/quoin/M70AssuranceDepthPolicy
          authority: ix://agent-ix/quoin/M70
      on_unknown: refuse
    - clause: DepthAgreement
      evidence:
        - fact: ix://agent-ix/quoin/M70AssuranceDepthPolicy
          authority: ix://agent-ix/quoin/M70
      on_unknown: refuse
    - clause: DepthDispute
      evidence:
        - fact: ix://agent-ix/quoin/M70AssuranceDepthPolicy
          authority: ix://agent-ix/quoin/M70
      on_unknown: refuse
    - clause: BoundFailure
      evidence:
        - fact: ix://agent-ix/quoin/M70AssessmentEvidence
          authority: ix://agent-ix/quoin/M70
      on_unknown: wait-for-evidence
    - clause: EligibleComplete
      evidence:
        - fact: ix://agent-ix/quoin/M70AssessmentEvidence
          authority: ix://agent-ix/quoin/M70
      on_unknown: wait-for-evidence
    - clause: EligiblePartial
      evidence:
        - fact: ix://agent-ix/quoin/M70AssessmentEvidence
          authority: ix://agent-ix/quoin/M70
      on_unknown: wait-for-evidence
    - clause: HeldEligibleComplete
      evidence:
        - fact: ix://agent-ix/quoin/M70AssessmentEvidence
          authority: ix://agent-ix/quoin/M70
      on_unknown: wait-for-evidence
    - clause: HeldEligiblePartial
      evidence:
        - fact: ix://agent-ix/quoin/M70AssessmentEvidence
          authority: ix://agent-ix/quoin/M70
      on_unknown: wait-for-evidence
    - clause: InsufficientOrStillHeld
      evidence:
        - fact: ix://agent-ix/quoin/M70AssessmentEvidence
          authority: ix://agent-ix/quoin/M70
      on_unknown: wait-for-evidence
    - clause: HoldRequested
      evidence:
        - fact: ix://agent-ix/quoin/M70AssessmentPlan
          authority: ix://agent-ix/quoin/M70
      on_unknown: refuse
    - clause: DesignChanges
      evidence:
        - fact: ix://agent-ix/quoin/E019
          authority: ix://agent-ix/quoin/E019
      on_unknown: wait-for-evidence
    - clause: DecideAccepted
      evidence:
        - fact: ix://agent-ix/quoin/M70AssessmentPlan
          authority: ix://agent-ix/quoin/M70
      on_unknown: wait-for-evidence
    - clause: DecideRejected
      evidence:
        - fact: ix://agent-ix/quoin/M70AssessmentPlan
          authority: ix://agent-ix/quoin/M70
      on_unknown: wait-for-evidence
    - clause: DecideIncomplete
      evidence:
        - fact: ix://agent-ix/quoin/M70AssessmentPlan
          authority: ix://agent-ix/quoin/M70
        - fact: ix://agent-ix/quoin/M70AssessmentEvidence
          authority: ix://agent-ix/quoin/M70
      on_unknown: wait-for-evidence
    - clause: DecisionSupersedes
      evidence:
        - fact: ix://agent-ix/quoin/M70AssessmentPlan
          authority: ix://agent-ix/quoin/M70
      on_unknown: wait-for-evidence
    - clause: OriginalRetirement
      evidence:
        - fact: ix://agent-ix/quoin/M70-ScopedReadback
          authority: ix://agent-ix/quoin/M70
      on_unknown: wait-for-evidence
    - clause: OriginalReviewSupersedes
      evidence:
        - fact: ix://agent-ix/ix-board/E196
          authority: ix://agent-ix/ix-board/M45
      on_unknown: wait-for-evidence
    - clause: RetirementProgress
      evidence:
        - fact: ix://agent-ix/quoin/M70PendingRetirement
          authority: ix://agent-ix/quoin/M70
        - fact: ix://agent-ix/quoin/M70-ScopedReadback
          authority: ix://agent-ix/quoin/M70
      on_unknown: wait-for-evidence
    - clause: RetirementSettled
      evidence:
        - fact: ix://agent-ix/quoin/M70PendingRetirement
          authority: ix://agent-ix/quoin/M70
        - fact: ix://agent-ix/quoin/M70EvidenceDutyHandoff
          authority: ix://agent-ix/ix-board/M68
        - fact: ix://agent-ix/quoin/M70EvidenceDutyHandoff
          authority: ix://agent-ix/ix-board/M31
      on_unknown: wait-for-evidence
    - clause: SourceObservation
      evidence:
        - fact: ix://agent-ix/quoin/M70-ScopedReadback
          authority: ix://agent-ix/quoin/M70
      on_unknown: wait-for-evidence
    - clause: BoardFindingObservation
      evidence:
        - fact: ix://agent-ix/quoin/M70AssessmentPlan
          authority: ix://agent-ix/ix-board/M46
      on_unknown: wait-for-evidence
    - clause: QualificationObservation
      evidence:
        - fact: ix://agent-ix/dev-team/E319
          authority: ix://agent-ix/dev-team/E319
      on_unknown: wait-for-evidence
    - clause: GroundedApprovalObservation
      evidence:
        - fact: ix://agent-ix/quoin/E018
          authority: ix://agent-ix/quoin/E018
      on_unknown: wait-for-evidence
    - clause: VerifiedEmptyCoverage
      evidence:
        - fact: ix://agent-ix/quoin/M70AssuranceDepthPolicy
          authority: ix://agent-ix/quoin/M70
      on_unknown: wait-for-evidence
  clocks: []
---
# [M70] Assurance depth and design assessment

Quoin owns one immutable assessment-plan identity and revision for one frozen specification, design or pull-request subject. The qualification context pins the exact model and implementation revisions, and a batch pins the entire frozen member scope. Proposed is the initial state. Accepted, Rejected and Superseded are terminal for this plan revision.

```mermaid
stateDiagram-v2
    [*] --> Proposed
    Proposed --> Chosen
    Chosen --> Agreed
    Chosen --> Proposed
    Agreed --> Enough
    Gathering --> Enough
    Agreed --> Gathering
    Enough --> Gathering
    Gathering --> Held
    Held --> Enough
    Gathering --> Chosen
    Held --> Chosen
    Enough --> Chosen
    Enough --> Accepted
    Enough --> Rejected
    Gathering --> Rejected
    Enough --> Held
    Proposed --> RetirePending
    Chosen --> RetirePending
    Agreed --> RetirePending
    Gathering --> RetirePending
    Held --> RetirePending
    Enough --> RetirePending
    RetirePending --> Superseded
    Agreed --> Rejected
    Held --> Rejected
    Held --> Gathering
    Accepted --> [*]
    Rejected --> [*]
    Superseded --> [*]
```

## Properties

| Field | Type | Multiplicity | Constraints |
|---|---|---|---|
| depthCurrent | Boolean | 1..1 | |
| riskUnverified | Boolean | 1..1 | |
| depthAgreement | Boolean | 1..1 | |
| depthDispute | Boolean | 1..1 | |
| boundFailure | Boolean | 1..1 | |
| eligibleComplete | Boolean | 1..1 | |
| eligiblePartial | Boolean | 1..1 | |
| heldEligibleComplete | Boolean | 1..1 | |
| heldEligiblePartial | Boolean | 1..1 | |
| insufficientOrStillHeld | Boolean | 1..1 | |
| holdRequested | Boolean | 1..1 | |
| designChanges | Boolean | 1..1 | |
| decideAccepted | Boolean | 1..1 | |
| decideRejected | Boolean | 1..1 | |
| decideIncomplete | Boolean | 1..1 | |
| decisionSupersedes | Boolean | 1..1 | |
| originalRetirement | Boolean | 1..1 | |
| originalReviewSupersedes | Boolean | 1..1 | |
| retirementProgress | Boolean | 1..1 | |
| retirementSettled | Boolean | 1..1 | |
| sourceObservation | Boolean | 1..1 | |
| boardFindingObservation | Boolean | 1..1 | |
| designReviewedObservation | Boolean | 1..1 | |
| qualificationObservation | Boolean | 1..1 | |
| groundedApprovalObservation | Boolean | 1..1 | |
| verifiedEmptyCoverage | Boolean | 1..1 | |

These fields are the selector's verified predicates for one immutable plan and evidence cut. They are populated by the qualified probes below. The evaluator preserves Unknown as an evidence-selection result rather than defaulting a missing observation to false. Declared actor bindings express current scoped capabilities and original source authority. A deployed role label is not an authorization grant.

## Invariants

### DepthCurrent

Validate exact subject pins, scoped proposed depth capability, eligible current frozen risk, and coverage of every mandatory method in the original policy. For a successor, the proposal identifies the exact predecessor. No unknown or stale predicate authorizes a write.

```filament
self.depthCurrent = true
```

### RiskUnverified

Verify the authenticated original local depth request, declared proposer authority, exact current Proposed plan and subject, and applicable governing policy revision. Independently read the original risk sources required by that policy. A specifically identified missing or unavailable input establishes this diagnostic. Known current risk cannot select it. An unresolved requester, plan or policy selects only the common refusal. A validated risk class cannot be inferred from the request or from absence.

```filament
self.riskUnverified = true
```

### DepthAgreement

The original E281 names the same current depth and plan revision, with an authenticated independent capability, no shared authorship or proposer identity, and exact agreement proof. A qualified owner exception identifies the alternate independent authorizer and its own exact scope. Compare the current protected plan version and absence of pending retirement before writing either agreement or its method requests.

```filament
self.depthAgreement = true
```

### DepthDispute

The original E501 names the same current plan revision, a verified authorized independent reviewer and a recorded reason. It preserves previous evidence and confers no agreement.

```filament
self.depthDispute = true
```

### BoundFailure

Read M70's [classification projection](assessment-evidence.md) of the authenticated original E282 at its exact version, required method, current plan revision and subject pins. An attributable ordinary review or proof for the exact ordinary method, under legacy version 1 or the version 2 `review_proof` arm, makes this guard verified false without an E319 or E318 read. An unknown version, method or binding leaves classification unknown.

For a qualification method, the legacy decoder reads its original bound E319 under the v1 rules. The v2 qualification arm requires original terminal E319 and its [verified recorded basis](assessment-evidence.md). A sealed Failed E318 cut with a verified in-scope ordinary mismatch makes the adverse guard true; unknown overall coverage cannot weaken that proof. Verified nonadverse qualification dispositions, including exact interruption-only Inconclusive, make this guard false. Without an in-scope mismatch, a complete verified outside set is insufficient and unknown row applicability holds. An inconsistent or unverifiable owner join supplies no classified guard result.

```filament
self.boundFailure = true
```

### EligibleComplete

Require the explicit verified no-adverse verdict on the same incoming cut before evaluating receipt eligibility or coverage. A proved adverse mismatch makes this guard false regardless of unknown later predicates. Require an eligible accepted original receipt before reading aggregate coverage. A verified insufficient result, including interruption-only Inconclusive, makes the guard false. Version 2 qualification credit requires original exact Passed, authenticated comparator proof and verified sufficient fit for this method. Stored qualified evidence plus this eligible incoming item covers all required methods before persistence.

```filament
self.eligibleComplete = true
```

### EligiblePartial

Require the same explicit verified no-adverse verdict and independent incoming receipt eligibility as EligibleComplete. A proved adverse mismatch or verified insufficient receipt makes this guard false even when the completeness cut is unreadable. Stored qualified evidence plus the eligible incoming item is affirmatively incomplete on the same cut.

```filament
self.eligiblePartial = true
```

### HeldEligibleComplete

Require verified no-adverse and accepted incoming receipt eligibility before reading the other EligibleComplete predicates and independent clearance of the exact recorded hold. A proved adverse mismatch or verified insufficient receipt makes this guard false even when hold clearance is unreadable.

```filament
self.heldEligibleComplete = true
```

### HeldEligiblePartial

Require verified no-adverse and accepted incoming receipt eligibility before reading the other EligiblePartial predicates and independent clearance of the exact recorded hold. A proved adverse mismatch or verified insufficient receipt makes this guard false even when hold clearance is unreadable.

```filament
self.heldEligiblePartial = true
```

### InsufficientOrStillHeld

Require explicit verified no-adverse on the same cut before any insufficiency or held assessment. A proved adverse mismatch makes the guard false, including when the overall mismatch or hold cut is incomplete. A verified insufficient original result selects the diagnostic without consulting unrelated coverage or hold-clearance predicates. An otherwise eligible receipt can select this guard when its independently verified resume condition remains incomplete. Version 2 Failed is insufficient only when the entire attributable mismatch set verifies outside the required method. A verified Inconclusive on either qualified basis and a proved inadequate Passed fit are also insufficient. An unresolved applicability, interruption basis or supplier join selects no diagnostic. Preserve the original receipt for exact recovery without granting method coverage.

```filament
self.insufficientOrStillHeld = true
```

### HoldRequested

The event is the original held decision request by a declared assessment capability at the exact current plan revision. The cause and resume condition are recorded and attributable. The original protected decision has not been applied.

```filament
self.holdRequested = true
```

### DesignChanges

Original authorized E019 names the current exact specification revision and its `required_changes`, joined independently to this plan. Its receipt has not already been applied as the current hold. Use those changes as the recorded cause. New eligible evidence can resume this plan only when it independently resolves the recorded changes in the same scope and passes the pinned applicability and sufficiency checks. A qualified new subject revision starts its own exact plan and never lifts the predecessor hold for fresh use.

```filament
self.designChanges = true
```

### DecideAccepted

The original decision request selects accepted for the exact current plan, with declared decision authority independent of authorship, valid independent agreement and current verified closed scope of findings. Stored qualified evidence alone covers all current required methods, and each required qualification verifies Passed and its applicable version's method eligibility. A current adverse qualification vetoes acceptance even when other methods passed. Unknown applicable qualification proof leaves acceptance held. A verified original subject retirement fences fresh plan effects while duty and effect readbacks are pending. The decision event adds no evidence.

```filament
self.decideAccepted = true
```

### DecideRejected

The original decision request selects rejected for the exact current plan, with declared independent decision authority and an authoritative rejection basis from a deciding finding or a verified adverse qualification under its original version. The decision is reserved once to this original operation.

```filament
self.decideRejected = true
```

### DecideIncomplete

Authenticate the exact accepted-decision request for the current Gathering or Held plan, the independent decision capability and current pinned method set. On the authoritative complete cut, compare stored accepted evidence alone and identify a nonempty exact list of uncovered required methods. Verified Inconclusive and a verified insufficient fit cannot cover a required qualification. A current verified adverse qualification follows D-125. An unreadable cut, unknown required-method fit, undecided method requirement, unverified authority or empty deficit supplies no T17 result. The request cannot carry method evidence into the comparison.

```filament
self.decideIncomplete = true
```

### DecisionSupersedes

A scoped independent superseded decision request names this exact current plan and a verified subject withdrawal or replacement from its authoritative owner. Under the same plan-version compare, verify this first original candidate and capture [pending retirement](pending-retirement.md). No M68 or M31 terminal receipt is required at capture.

```filament
self.decisionSupersedes = true
```

### OriginalRetirement

The exact local subject_retirement readback independently authenticates original authorized M02 E020 or pre-approval E331 for this exact current specification/subject revision and pins, original source identity/content/occurrence and replacement/withdrawal reason. E331 follows this existing T20 source_reader/captureT20Design* route, not T22/assessment_decider. A foreign/stale source has no current authority. Compare the same protected plan version to promptly capture [pending retirement](pending-retirement.md) as the first candidate without terminal M68/M31 proof. An already captured valid winner remains unchanged; retain its actual E331-to-winner/scope coverage for the [owner readback](preapproval-withdrawal-readback.md).

```filament
self.originalRetirement = true
```

### OriginalReviewSupersedes

The original verified review-superseded receipt names this exact bound review and subject head or frozen batch member set, and carries the authoritative replacement or withdrawal. Compare the same protected plan version to capture [pending retirement](pending-retirement.md) as the first candidate.

```filament
self.originalReviewSupersedes = true
```

### RetirementProgress

An original local `retirement_progress` readback binds the exact first captured candidate, frozen cut and current protected plan version. Verify an attributable original owning duty, effect or historical evidence record at that scope. Missing or unrelated readback has no source authority. The operation awards no current plan evidence, records no new settlement request and does not resolve the terminal guard.

```filament
self.retirementProgress = true
```

### RetirementSettled

An original local `retirement_settlement` readback resolves the exact first captured candidate and unchanged frozen keys. At the current protected compare, independently verify complete M68 owning duty disposition and the applicable original protected-effect settlement or durable M31 custody. An unknown or foreign proof, changed revision or already committed result cannot finalize a new decision.

```filament
self.retirementSettled = true
```

### SourceObservation

Observe original attributable E017, E191, E194 or the associated duty in the current topic and plan scope, or preserve its precise historical reference. For a one-shot overdue observation, verify the original M68 deadline disposition and exact admitted key, duty, clock pin and expiry winner. For a separately configured scheduled watch, verify original Scheduler E248 and independently join the exact M68 duty, registration and watch on the same pinned cut. A stale original remains historical. Missing or conflicting proof supplies no current observation. This observation excludes creation or retirement and supplies no E282 evidence or protected decision.

```filament
self.sourceObservation = true
```

### BoardFindingObservation

The original Board finding event is authentic and relates to the pinned review, head and current finding scope. The local projection is a finding readback, not E282 evidence or an independent assurance outcome.

```filament
self.boardFindingObservation = true
```

### QualificationObservation

The owner record is a verified E319 for this exact original run, plan, subject, model and implementation pins. Preserve the original record for versioned E282 readback. For v2, independently resolve its recorded E318 or qualifying E512 basis against the exact method. Only the original sealed comparison can support credit or adverse use. Preserve original publication identities and issue no replacement E282. The E319 observation alone grants neither credit nor a decision.

```filament
self.qualificationObservation = true
```

### GroundedApprovalObservation

Authenticate the original M02 approval, for the exact design subject pinned by this accepted plan's historical record. Preserve the original readback without asserting current downstream approval eligibility.

```filament
self.groundedApprovalObservation = true
```

### VerifiedEmptyCoverage

An original coverage-check evaluation identifies the exact current Agreed plan and stored independent agreement. The authoritative current policy affirmatively establishes an empty required-method set. Missing policy or qualification applicability cannot stand for emptiness.

```filament
self.verifiedEmptyCoverage = true
```

## Operations

### applyT04

M70-T04 records the verified original E280 under `depth_proposer`. Record the original selected depth for the current plan. The local record update supplies no external effect authority.

Pre: DepthCurrent

### refuseT05

M70-T05 records one local [unverified-risk refusal](assessment-refusal.md) for the original authorized attempt, naming the missing risk input and its owner. The plan remains Proposed. It records neither a chosen classification nor any E280 or E283 publication.

Pre: RiskUnverified

### applyT06

M70-T06 records the verified original E281 under `independent_reviewer`. The same commit freezes the agreed method set and durably records one [handoff request](evidence-duty-handoff.md) for each required method. A timed request can qualify for M68's one-shot admission under the protected plan fence. An untimed intent remains local. M68 owns admission, assignment and settlement and retains its original receipts. The local write grants no external effect authority.

Pre: DepthAgreement

### applyT07

M70-T07 records the verified original E501 under `independent_reviewer`. Record the original objection and reopen depth selection. The local record update supplies no external effect authority.

Pre: DepthDispute

### applyT08Agreed

M70-T08-Agreed records the verified original E282 under `evidence_producer`. Append eligible original evidence and record complete current coverage. The local record update supplies no external effect authority.

Pre: EligibleComplete

### applyT08Gathering

M70-T08-Gathering records the verified original E282 under `evidence_producer`. Append eligible original evidence and record complete current coverage. The local record update supplies no external effect authority.

Pre: EligibleComplete

### applyT08Enough

M70-T08-Enough records the verified original E282 under `evidence_producer`. Append eligible original evidence and record complete current coverage. The local record update supplies no external effect authority.

Pre: EligibleComplete

### applyT09Agreed

M70-T09-Agreed records the verified original E282 under `evidence_producer`. Append eligible original evidence and retain the outstanding method set. The local record update supplies no external effect authority.

Pre: EligiblePartial

### applyT09Gathering

M70-T09-Gathering records the verified original E282 under `evidence_producer`. Append eligible original evidence and retain the outstanding method set. The local record update supplies no external effect authority.

Pre: EligiblePartial

### applyT09Enough

M70-T09-Enough records the verified original E282 under `evidence_producer`. Append eligible original evidence and retain the outstanding method set. The local record update supplies no external effect authority.

Pre: EligiblePartial

### applyT12

M70-T12 records the verified original M70-DecisionEvaluation under `assessment_decider`. Record the exact hold and resume condition, with one original held decision. The owning local compare-and-write journals the original E283 outbox identity in the same commit.

Pre: HoldRequested

### applyT13

M70-T13 records the verified original E282 under `evidence_producer`. Append eligible original evidence and resume when the exact hold clears and coverage is complete. The local record update supplies no external effect authority.

Pre: HeldEligibleComplete

### applyT14Gathering

M70-T14-Gathering records the verified original E280 under `depth_proposer`. Compare the current revision and install the successor depth revision. Prior evidence remains attributable history. New agreement is required. The local record update supplies no external effect authority.

Pre: DepthCurrent

### applyT14Held

M70-T14-Held records the verified original E280 under `depth_proposer`. Compare the current revision and install the successor depth revision. Prior evidence remains attributable history. New agreement is required. The local record update supplies no external effect authority.

Pre: DepthCurrent

### applyT14Enough

M70-T14-Enough records the verified original E280 under `depth_proposer`. Compare the current revision and install the successor depth revision. Prior evidence remains attributable history. New agreement is required. The local record update supplies no external effect authority.

Pre: DepthCurrent

### applyT15

M70-T15 records the verified original M70-DecisionEvaluation under `assessment_decider`. Commit the independently authorized exact acceptance and its original publication. The owning local compare-and-write journals the original E283 outbox identity in the same commit.

Pre: DecideAccepted

### applyT16Enough

M70-T16-Enough records the verified original M70-DecisionEvaluation under `assessment_decider`. Commit the deciding finding or failed qualification and the original rejection. The owning local compare-and-write journals the original E283 outbox identity in the same commit.

Pre: DecideRejected

### applyT16Gathering

M70-T16-Gathering records the verified original M70-DecisionEvaluation under `assessment_decider`. Commit the deciding finding or failed qualification and the original rejection. The owning local compare-and-write journals the original E283 outbox identity in the same commit.

Pre: DecideRejected

### refuseT17Gathering

M70-T17-Gathering records one local [incomplete-evidence refusal](assessment-refusal.md) for the original authorized acceptance request. Report the exact uncovered required method references from the stored-only comparison and retain Gathering and the original evidence.

Pre: DecideIncomplete

### refuseT17Held

M70-T17-Held records the same scoped refusal while retaining Held, its exact hold and the original evidence. The refusal provides no resume, accepted or rejected decision, or E283.

Pre: DecideIncomplete

### applyT18E192Gathering

M70-T18-E192-Gathering records the verified original E192 under `finding_reader`. Read the attributable finding state for the exact review and subject. The local record update supplies no external effect authority.

Pre: BoardFindingObservation

### applyT18E192Held

M70-T18-E192-Held records the verified original E192 under `finding_reader`. Read the attributable finding state for the exact review and subject. The local record update supplies no external effect authority.

Pre: BoardFindingObservation

### applyT18E192Enough

M70-T18-E192-Enough records the verified original E192 under `finding_reader`. Read the attributable finding state for the exact review and subject. The local record update supplies no external effect authority.

Pre: BoardFindingObservation

### applyT18E193Gathering

M70-T18-E193-Gathering records the verified original E193 under `finding_reader`. Read the attributable finding state for the exact review and subject. The local record update supplies no external effect authority.

Pre: BoardFindingObservation

### applyT18E193Held

M70-T18-E193-Held records the verified original E193 under `finding_reader`. Read the attributable finding state for the exact review and subject. The local record update supplies no external effect authority.

Pre: BoardFindingObservation

### applyT18E193Enough

M70-T18-E193-Enough records the verified original E193 under `finding_reader`. Read the attributable finding state for the exact review and subject. The local record update supplies no external effect authority.

Pre: BoardFindingObservation

### applyT18E195Gathering

M70-T18-E195-Gathering records the verified original E195 under `finding_reader`. Read the attributable finding state for the exact review and subject. The local record update supplies no external effect authority.

Pre: BoardFindingObservation

### applyT18E195Held

M70-T18-E195-Held records the verified original E195 under `finding_reader`. Read the attributable finding state for the exact review and subject. The local record update supplies no external effect authority.

Pre: BoardFindingObservation

### applyT18E195Enough

M70-T18-E195-Enough records the verified original E195 under `finding_reader`. Read the attributable finding state for the exact review and subject. The local record update supplies no external effect authority.

Pre: BoardFindingObservation

### applyT18ReadbackGathering

M70-T18-Readback-Gathering records the verified original M70-ScopedReadback under `source_reader`. Retain original E017, E191, E194 or duty evidence without granting coverage or a new subscription. The local record update supplies no external effect authority.

Pre: SourceObservation

### applyT18ReadbackHeld

M70-T18-Readback-Held records the verified original M70-ScopedReadback under `source_reader`. Retain original E017, E191, E194 or duty evidence without granting coverage or a new subscription. The local record update supplies no external effect authority.

Pre: SourceObservation

### applyT18ReadbackEnough

M70-T18-Readback-Enough records the verified original M70-ScopedReadback under `source_reader`. Retain original E017, E191, E194 or duty evidence without granting coverage or a new subscription. The local record update supplies no external effect authority.

Pre: SourceObservation

### applyT19Gathering

M70-T19-Gathering records the verified original E019 under `design_review_reader`. Record the original required-change hold with its exact resume predicate. The local record update supplies no external effect authority.

Pre: DesignChanges

### applyT19Held

M70-T19-Held records the verified original E019 under `design_review_reader`. Record the original required-change hold with its exact resume predicate. The local record update supplies no external effect authority.

Pre: DesignChanges

### applyT19Enough

M70-T19-Enough records the verified original E019 under `design_review_reader`. Record the original required-change hold with its exact resume predicate. The local record update supplies no external effect authority.

Pre: DesignChanges

### captureT20DesignProposed

M70-T20-Design-Proposed captures the verified original M02 E020 or E331 subject_retirement through M70-ScopedReadback under `source_reader`. Commit [pending retirement](pending-retirement.md), the frozen request cut and original settlement requests in the same protected write. Capture emits no E283.

Pre: OriginalRetirement

### captureT20DesignChosen

M70-T20-Design-Chosen captures the verified original M02 E020 or E331 subject_retirement through M70-ScopedReadback under `source_reader`. Commit [pending retirement](pending-retirement.md), the frozen request cut and original settlement requests in the same protected write. Capture emits no E283.

Pre: OriginalRetirement

### captureT20DesignAgreed

M70-T20-Design-Agreed captures the verified original M02 E020 or E331 subject_retirement through M70-ScopedReadback under `source_reader`. Commit [pending retirement](pending-retirement.md), the frozen request cut and original settlement requests in the same protected write. Capture emits no E283.

Pre: OriginalRetirement

### captureT20DesignGathering

M70-T20-Design-Gathering captures the verified original M02 E020 or E331 subject_retirement through M70-ScopedReadback under `source_reader`. Commit [pending retirement](pending-retirement.md), the frozen request cut and original settlement requests in the same protected write. Capture emits no E283.

Pre: OriginalRetirement

### captureT20DesignHeld

M70-T20-Design-Held captures the verified original M02 E020 or E331 subject_retirement through M70-ScopedReadback under `source_reader`. Commit [pending retirement](pending-retirement.md), the frozen request cut and original settlement requests in the same protected write. Capture emits no E283.

Pre: OriginalRetirement

### captureT20DesignEnough

M70-T20-Design-Enough captures the verified original M02 E020 or E331 subject_retirement through M70-ScopedReadback under `source_reader`. Commit [pending retirement](pending-retirement.md), the frozen request cut and original settlement requests in the same protected write. Capture emits no E283.

Pre: OriginalRetirement

### captureT20ReviewProposed

M70-T20-Review-Proposed captures the verified original E196 under `review_reader`. Commit [pending retirement](pending-retirement.md), the frozen request cut and original settlement requests in the same protected write. Capture emits no E283.

Pre: OriginalReviewSupersedes

### captureT20ReviewChosen

M70-T20-Review-Chosen captures the verified original E196 under `review_reader`. Commit [pending retirement](pending-retirement.md), the frozen request cut and original settlement requests in the same protected write. Capture emits no E283.

Pre: OriginalReviewSupersedes

### captureT20ReviewAgreed

M70-T20-Review-Agreed captures the verified original E196 under `review_reader`. Commit [pending retirement](pending-retirement.md), the frozen request cut and original settlement requests in the same protected write. Capture emits no E283.

Pre: OriginalReviewSupersedes

### captureT20ReviewGathering

M70-T20-Review-Gathering captures the verified original E196 under `review_reader`. Commit [pending retirement](pending-retirement.md), the frozen request cut and original settlement requests in the same protected write. Capture emits no E283.

Pre: OriginalReviewSupersedes

### captureT20ReviewHeld

M70-T20-Review-Held captures the verified original E196 under `review_reader`. Commit [pending retirement](pending-retirement.md), the frozen request cut and original settlement requests in the same protected write. Capture emits no E283.

Pre: OriginalReviewSupersedes

### captureT20ReviewEnough

M70-T20-Review-Enough captures the verified original E196 under `review_reader`. Commit [pending retirement](pending-retirement.md), the frozen request cut and original settlement requests in the same protected write. Capture emits no E283.

Pre: OriginalReviewSupersedes

### applyT21

M70-T21 records the verified original E018 under `approval_reader`. Read back the original M02 approval as a downstream fact. The local record update supplies no external effect authority.

Pre: GroundedApprovalObservation

### captureT22Proposed

M70-T22-Proposed captures the verified original M70-DecisionEvaluation under `assessment_decider`. Commit [pending retirement](pending-retirement.md), the frozen request cut and original settlement requests in the same protected write. Capture emits no E283.

Pre: DecisionSupersedes

### captureT22Chosen

M70-T22-Chosen captures the verified original M70-DecisionEvaluation under `assessment_decider`. Commit [pending retirement](pending-retirement.md), the frozen request cut and original settlement requests in the same protected write. Capture emits no E283.

Pre: DecisionSupersedes

### captureT22Agreed

M70-T22-Agreed captures the verified original M70-DecisionEvaluation under `assessment_decider`. Commit [pending retirement](pending-retirement.md), the frozen request cut and original settlement requests in the same protected write. Capture emits no E283.

Pre: DecisionSupersedes

### captureT22Gathering

M70-T22-Gathering captures the verified original M70-DecisionEvaluation under `assessment_decider`. Commit [pending retirement](pending-retirement.md), the frozen request cut and original settlement requests in the same protected write. Capture emits no E283.

Pre: DecisionSupersedes

### captureT22Held

M70-T22-Held captures the verified original M70-DecisionEvaluation under `assessment_decider`. Commit [pending retirement](pending-retirement.md), the frozen request cut and original settlement requests in the same protected write. Capture emits no E283.

Pre: DecisionSupersedes

### captureT22Enough

M70-T22-Enough captures the verified original M70-DecisionEvaluation under `assessment_decider`. Commit [pending retirement](pending-retirement.md), the frozen request cut and original settlement requests in the same protected write. Capture emits no E283.

Pre: DecisionSupersedes

### recordRetirementProgress

Record the independently attributable same-cut owner disposition or historical source. Keep the first original retirement, frozen keys, settlement request identities and RetirePending unchanged.

Pre: RetirementProgress

### finalizeRetirement

After complete owning settlement, use the first captured candidate as the cause and atomically record one original Superseded decision with its E283 outbox identity. Preserve original late evidence and custody. Exact replay recovers the original result.

Pre: RetirementSettled

### applyT25Agreed

M70-T25-Agreed records the verified original E282 under `evidence_producer`. Record the exact adverse M76 result and original rejection. Do not grant method credit. The owning local compare-and-write journals the original E283 outbox identity in the same commit.

Pre: BoundFailure

### applyT25Gathering

M70-T25-Gathering records the verified original E282 under `evidence_producer`. Record the exact adverse M76 result and original rejection. Do not grant method credit. The owning local compare-and-write journals the original E283 outbox identity in the same commit.

Pre: BoundFailure

### applyT25Held

M70-T25-Held records the verified original E282 under `evidence_producer`. Record the exact adverse M76 result and original rejection. Do not grant method credit. The owning local compare-and-write journals the original E283 outbox identity in the same commit.

Pre: BoundFailure

### applyT25Enough

M70-T25-Enough records the verified original E282 under `evidence_producer`. Record the exact adverse M76 result and original rejection. Do not grant method credit. The owning local compare-and-write journals the original E283 outbox identity in the same commit.

Pre: BoundFailure

### applyT26

M70-T26 records the verified original E282 under `evidence_producer`. Append the eligible incoming item after verified hold clearance; evidence remains incomplete. The local record update supplies no external effect authority.

Pre: HeldEligiblePartial

### applyT27Agreed

M70-T27-Agreed records the verified original E282 under `evidence_producer`. Retain the scoped original reason without granting method credit. The local record update supplies no external effect authority.

Pre: InsufficientOrStillHeld

### applyT27Gathering

M70-T27-Gathering records the verified original E282 under `evidence_producer`. Retain the scoped original reason without granting method credit. The local record update supplies no external effect authority.

Pre: InsufficientOrStillHeld

### applyT27Held

M70-T27-Held records the verified original E282 under `evidence_producer`. Retain the scoped original reason without granting method credit. The local record update supplies no external effect authority.

Pre: InsufficientOrStillHeld

### applyT27Enough

M70-T27-Enough records the verified original E282 under `evidence_producer`. Retain the scoped original reason without granting method credit. The local record update supplies no external effect authority.

Pre: InsufficientOrStillHeld

### applyT28

M70-T28 records the verified original M70-DecisionEvaluation under `assessment_decider`. Record complete coverage of the affirmatively empty required-method set. The local record update supplies no external effect authority.

Pre: VerifiedEmptyCoverage

### applyT29Agreed

M70-T29-Agreed records the verified original E319 under `qualification_reader`. Read the attributable qualification receipt without reissuing it or assigning method credit. The local record update supplies no external effect authority.

Pre: QualificationObservation

### applyT29Gathering

M70-T29-Gathering records the verified original E319 under `qualification_reader`. Read the attributable qualification receipt without reissuing it or assigning method credit. The local record update supplies no external effect authority.

Pre: QualificationObservation

### applyT29Held

M70-T29-Held records the verified original E319 under `qualification_reader`. Read the attributable qualification receipt without reissuing it or assigning method credit. The local record update supplies no external effect authority.

Pre: QualificationObservation

### applyT29Enough

M70-T29-Enough records the verified original E319 under `qualification_reader`. Read the attributable qualification receipt without reissuing it or assigning method credit. The local record update supplies no external effect authority.

Pre: QualificationObservation

## States

| State | Description |
|---|---|
| Proposed | An exact subject and new plan revision are indexed. |
| Chosen | The original authorized depth selection awaits independent agreement. |
| Agreed | The current choice has independent agreement. |
| Gathering | Current eligible method evidence is incomplete. |
| Held | Named hold and explicit resume condition are recorded. |
| Enough | Current exact required-method coverage has been established; authorized decision is pending. |
| RetirePending | The first verified retirement is fenced. The frozen duty and effect cut awaits independently verified owning settlement. |
| Accepted | The exact plan has an original accepted finding and evidence decision. |
| Rejected | The original rejection and its adverse or deciding evidence are recorded. |
| Superseded | The exact withdrawn or replaced subject cannot authorize a new effect. |

## Transitions

| From | To | Trigger | Guard | Emits |
|---|---|---|---|---|
| Proposed | Chosen | applyT04 | DepthCurrent | |
| Proposed | Proposed | refuseT05 | RiskUnverified | |
| Chosen | Agreed | applyT06 | DepthAgreement | |
| Chosen | Proposed | applyT07 | DepthDispute | |
| Agreed | Enough | applyT08Agreed | EligibleComplete | |
| Gathering | Enough | applyT08Gathering | EligibleComplete | |
| Enough | Enough | applyT08Enough | EligibleComplete | |
| Agreed | Gathering | applyT09Agreed | EligiblePartial | |
| Gathering | Gathering | applyT09Gathering | EligiblePartial | |
| Enough | Gathering | applyT09Enough | EligiblePartial | |
| Gathering | Held | applyT12 | HoldRequested | |
| Held | Enough | applyT13 | HeldEligibleComplete | |
| Gathering | Chosen | applyT14Gathering | DepthCurrent | |
| Held | Chosen | applyT14Held | DepthCurrent | |
| Enough | Chosen | applyT14Enough | DepthCurrent | |
| Enough | Accepted | applyT15 | DecideAccepted | |
| Enough | Rejected | applyT16Enough | DecideRejected | |
| Gathering | Rejected | applyT16Gathering | DecideRejected | |
| Gathering | Gathering | refuseT17Gathering | DecideIncomplete | |
| Held | Held | refuseT17Held | DecideIncomplete | |
| Gathering | Gathering | applyT18E192Gathering | BoardFindingObservation | |
| Held | Held | applyT18E192Held | BoardFindingObservation | |
| Enough | Enough | applyT18E192Enough | BoardFindingObservation | |
| Gathering | Gathering | applyT18E193Gathering | BoardFindingObservation | |
| Held | Held | applyT18E193Held | BoardFindingObservation | |
| Enough | Enough | applyT18E193Enough | BoardFindingObservation | |
| Gathering | Gathering | applyT18E195Gathering | BoardFindingObservation | |
| Held | Held | applyT18E195Held | BoardFindingObservation | |
| Enough | Enough | applyT18E195Enough | BoardFindingObservation | |
| Gathering | Gathering | applyT18ReadbackGathering | SourceObservation | |
| Held | Held | applyT18ReadbackHeld | SourceObservation | |
| Enough | Enough | applyT18ReadbackEnough | SourceObservation | |
| Gathering | Held | applyT19Gathering | DesignChanges | |
| Held | Held | applyT19Held | DesignChanges | |
| Enough | Held | applyT19Enough | DesignChanges | |
| Proposed | RetirePending | captureT20DesignProposed | OriginalRetirement | |
| Chosen | RetirePending | captureT20DesignChosen | OriginalRetirement | |
| Agreed | RetirePending | captureT20DesignAgreed | OriginalRetirement | |
| Gathering | RetirePending | captureT20DesignGathering | OriginalRetirement | |
| Held | RetirePending | captureT20DesignHeld | OriginalRetirement | |
| Enough | RetirePending | captureT20DesignEnough | OriginalRetirement | |
| Proposed | RetirePending | captureT20ReviewProposed | OriginalReviewSupersedes | |
| Chosen | RetirePending | captureT20ReviewChosen | OriginalReviewSupersedes | |
| Agreed | RetirePending | captureT20ReviewAgreed | OriginalReviewSupersedes | |
| Gathering | RetirePending | captureT20ReviewGathering | OriginalReviewSupersedes | |
| Held | RetirePending | captureT20ReviewHeld | OriginalReviewSupersedes | |
| Enough | RetirePending | captureT20ReviewEnough | OriginalReviewSupersedes | |
| Accepted | Accepted | applyT21 | GroundedApprovalObservation | |
| Proposed | RetirePending | captureT22Proposed | DecisionSupersedes | |
| Chosen | RetirePending | captureT22Chosen | DecisionSupersedes | |
| Agreed | RetirePending | captureT22Agreed | DecisionSupersedes | |
| Gathering | RetirePending | captureT22Gathering | DecisionSupersedes | |
| Held | RetirePending | captureT22Held | DecisionSupersedes | |
| Enough | RetirePending | captureT22Enough | DecisionSupersedes | |
| RetirePending | RetirePending | recordRetirementProgress | RetirementProgress | |
| RetirePending | Superseded | finalizeRetirement | RetirementSettled | |
| Agreed | Rejected | applyT25Agreed | BoundFailure | |
| Gathering | Rejected | applyT25Gathering | BoundFailure | |
| Held | Rejected | applyT25Held | BoundFailure | |
| Enough | Rejected | applyT25Enough | BoundFailure | |
| Held | Gathering | applyT26 | HeldEligiblePartial | |
| Agreed | Agreed | applyT27Agreed | InsufficientOrStillHeld | |
| Gathering | Gathering | applyT27Gathering | InsufficientOrStillHeld | |
| Held | Held | applyT27Held | InsufficientOrStillHeld | |
| Enough | Enough | applyT27Enough | InsufficientOrStillHeld | |
| Agreed | Enough | applyT28 | VerifiedEmptyCoverage | |
| Agreed | Agreed | applyT29Agreed | QualificationObservation | |
| Gathering | Gathering | applyT29Gathering | QualificationObservation | |
| Held | Held | applyT29Held | QualificationObservation | |
| Enough | Enough | applyT29Enough | QualificationObservation | |

## Operating Rules

### Initial admission and decision ownership

1. M70-T01 and T02 are a creation boundary. Their one-live-plan admission index and protected creation compare also check the same-specification/revision withdrawal/no-match fence defined by the [E331 owner readback](preapproval-withdrawal-readback.md). Complete no-match lookup and its durable negative fence commit under this very boundary; every prepared/queued/delayed/alias admission rechecks it. Missing/partial/in-flight coverage yields unknown, not final absence. Retained negative fences survive pruning/replay. No new plan is fabricated for that arm. Begin from the original authenticated Quoin M02 E015 or E016 through local plan-admission readback, or from the shared E189 through its authorized request route. Resolve the exact frozen subject, pins and original proof. Under the one-live-plan index, compare that scope and allocate the original plan id and revision in Proposed. M70-T03 returns the durable same-event result. A separately authenticated caller entitled to the exact indexed scope receives the existing live plan id with the duplicate refusal. A conflicting or unreadable scope supplies neither another plan id nor a new admission. For an E189 batch, read the full M43 frozen member set and check its exact original anchor. A shared head alone cannot identify the subject.
2. E280, E281, E282 and E501 are original named submissions or evidence from the declared issuer. This machine preserves those identities and never republishes them. The M70 protected decision evaluation writes one original E283 for each scoped committed held, accepted, rejected or superseded decision. Required local disposition, evidence and outbox identity share one protected compare-and-write.
3. D-114 supplies the [declared capability policy](assurance-depth-policy.md). Authoritative policy binds mandatory methods and risk rules. The reviewer agreeing or disputing the exact proposal is independent of its proposer and every author. An owner exception is an original independently authorized record with exact scope and revision. It cannot bypass D-125 or make self-approval authoritative.
4. The [plan](assessment-plan.md) stores exact [eligible evidence](assessment-evidence.md). Resolve the original authenticated E282 version, plan and method pins and every original producer reference on one cut. For v2 qualification, independently bind original E319 to its sealed E318 or original E512 winning interruption proof. An exact in-scope mismatch on a qualified E282 selects T25 even with unrelated unknown coverage. The corresponding no-adverse prerequisite evaluates false for every competing E282 branch under FR-020. A verified outside mismatch set is diagnostic; unknown applicability without an in-scope mismatch holds classification. Passes require verified fit. Verified interruption-only Inconclusive selects insufficient diagnostic T27, with all competing guards false for the same incoming receipt. No owning evidence creates an E282. The after-append candidate set is calculated before persistence and committed under the same compare. E283 acceptance reads the stored accepted set alone. T28 requires an explicitly empty approved method set.
5. T14 retains predecessor evidence and duty keys with their original revision. Its successor uses distinct method requests after independent agreement. Any original duty or effect remains with its original owner until verified settlement. Successor evidence must be newly qualified for the exact plan revision, including independent original receipts where applicable. It cannot be rematched by method alone. A matching Failed result blocks current M02 design approval and M45 review or M47 merge use. If it arrives after the historical Accepted commit, the downstream current authoritative readback rejects new use for that exact scope and reports the divergence. The historical accepted decision remains attributable to its original cut. An already committed provider effect keeps its original settlement path.
6. T18 corroboration never awards evidence coverage. The authorized local [scoped readback](scoped-readback.md) keeps exact E191 and E194 provenance and does not declare them as M70 subscriptions. Original E017 uses the same owning readback, while direct allowed original finding events update the pertinent observation. Check applicability against M02, M45 or M46 as appropriate. An exact E019 may hold the current plan without asserting M76 outcome. Original E020 through exact M02 retirement readback or direct E196 qualifies capture only with the original same-scope withdrawal or successor evidence. Downstream E018 from M02 is original approval; it supplies no new M70 approval or output.
7. T23 handles duplicate event id, scope mismatch, stale expected revision or concurrent winner before selecting or appending. Same immutable source identity and content return the original recorded result. Conflicting identity, foreign pins or stale revision refuse without effects. Only final provider or evidence readback settles an interrupted original action. Compare before retrying the original decision lookup; perform no second protected decision when original application remains unknown. T24 terminal plans return the original result and refuse new plan effects. Explicit withdrawal and supersession settle only the original active plan. Reopening a historical plan requires a separately identified successor.
8. Every fresh plan mutation compares the current protected version, active phase and absence of a pending-retirement fence in the same write. T06 journals per-method [M68 handoff requests](evidence-duty-handoff.md) only under that compare. An owning adapter admitting fresh duty creation must verify the same fence and plan version in its admission boundary. T20 and T22 [capture the first retirement](pending-retirement.md), freeze the cut and record settlement requests before waiting for owning proof. While RetirePending, authorize only matching owner settlement and historical readback, replay and finalization. A current exact D-125 failure blocks fresh use in every ordering. If T25 committed first, retain the original Rejected decision. If capture committed first, read that failure as historical adverse evidence without a second decision. Finalization requires the exact first candidate, every original M68 duty disposition and independently qualified protected-effect custody.
9. T05 and T17 persist the local request refusal and its evidence cut for exact original replay. Neither refusal changes assessment state, awards method credit or creates a public event. Fresh current evidence is evaluated only for a separately authorized request.

### Clocks and the no-evidence boundary

The [duration policy](assurance-depth-policy.md) declares optional agreement and per-method durations, with no numeric values or defaults in the current owner record. M68 owns the one-shot method deadline when a timed request is admitted. Its qualified local expiry disposition is read against the original admission and clock fence. Separately configured Scheduler watches retain the original E248, job, deadline and missing proof kind and use the existing independent watch and duty joins. M70 records a qualified observation without changing assessment state or publishing an event. An unset duration leaves the plan transition eligible and arms no clock. Only the actual owning terminal disposition retires its registered clock. The [bounded watch witness](m70-overdue-readback.fsl) checks the Scheduler route; the [duty witness](m70-refusal-and-duty.fsl) checks the one-shot route and retirement.

### T3 §9 keep, change and removal

| Existing surface | Disposition in this machine |
|---|---|
| T3 §9.1 KB assurance depth, ticket-to-release, coordinator risk and lifecycle notes | Keep as human descriptions and audit inputs. Remove KB/prose as an operative method, timer or authority source. |
| T3 §9.2 reviewer and method-selection guidance | Keep independent review expertise. Change self-described methods and acceptance to exact policy, attributed depth decisions, and the agreement readback. |
| Quoin declared specification review, gap analysis, evidence store, change-assurance and role independence records | Keep as independent method and source-receipt mechanisms. Change aggregation to require original exact plan, subject, candidate, and method pins. Do not replace evidence-store receipts with transition claims. |
| T3 §9.6 Runtime proof, design constraints, evidence and qualification replay | Keep the owning evidence and its original validation limits. Replace independent assessment or approval conclusions with the attributed exact result read by this transition suite. |
| T3 §9.7 ix-flow phase and gate engine | Keep the owning M71/M72 run and gate decisions. Only independently qualified method evidence affects M70. |

### T3 register and evaluation

T01/T02 are the initial creation boundary. T03/T23/T24 define admission, replay and terminal refusals. T05 names unavailable risk inputs, and T17 names the affirmatively uncovered required methods from the stored-only cut. This specification uses E501 as the declared independent dispute; E190 is reviewer dispatch, outside the assessment subscription. E191 and E194 are qualified readbacks. The original E319 readback, T28 empty coverage path and T29 attribution row make source duties explicit. Accepted downstream use additionally resolves the single [current-use cut](current-use-readback.md) with [qualification disposition](qualification-disposition.md); an old accepted E283 or unrelated pass grants no current approval. T20 also receives original E331 through the existing source_reader subject_retirement boundary; its complete no-match and actual matched first-winner settlement are defined in [the owner readback](preapproval-withdrawal-readback.md). T22's independent decision request, guard, actor and original capture remain unchanged. T09 also permits fresh re-evaluation of Enough when current coverage definitively became incomplete. The existing M70 state vocabulary and D-125 outcome semantics are preserved.

Reachability witnesses are Proposed (creation), Chosen (T04), Agreed (T06), Gathering (T09), Held (T12 or T19), Enough (T08 or T28), Accepted (T15), Rejected (T25), RetirePending (T20 or T22 capture), and Superseded (finalization with owning duty and effect readback). Every nonterminal reaches a terminal with the corresponding verified evidence. The [refusal and duty witness](m70-refusal-and-duty.fsl) covers agreement and retirement order. The [E282 version and fit witness](m70-e282-fit.fsl) and [run request](m70-e282-fit.run.json) exercise adverse precedence, outside and unknown fit, version and proof binding, and replay. These finite paths do not assume that a provider eventually answers.

The focused [current-use and original E331 owner-interface evidence](m70-current-use-withdrawal-checks.md) retains ordered current cuts, required qualification, same-admission negative fencing and actual first-candidate M68/M31 settlement, with stale-cut, absent-run and retirement mutants. It preserves T20 source-reader and independent T22 decision routes and establishes no installed-provider or human acceptance.

### Did I fully develop this?

The artifact defines ten states, 70 bound transition operations, 25 named predicates, and the exact creation, refusal, replay and terminal interpretation. D-114 and D-125 are applied. The two elapsed durations are owner-controlled unset parameters. M02 emits the original E015, E016, E017 and E020 according to the shared catalogue. M70 uses exact M02 owning readback and carries no direct subscriptions for those four sibling declarations. Scheduler, M68 and M76 retain their respective overdue publication, duty and qualification authorities.
