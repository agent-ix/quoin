---
id: M70-ScopedReadback
title: "Exact assessment source readback"
type: event
object: event
relationships:
  - type: uses_envelope
    target: ix://agent-ix/dev-team/factory-event-envelope
---
# [M70-ScopedReadback] Exact assessment source readback

An assessment reader compares an independently observed original Board, Quoin, qualification or duty record at the immutable subject and original current context. Candidate-only E191 and E194 and controlled M02 E015/E016/E017/E020/E331 readbacks enter through this boundary. It preserves original issuer and revision and creates no numbered subscription. Review progress and deadline observation do not supply E282 evidence. `assessment_effect` routes a single verified source intent and distinguishes ordinary observations from founding M02 admission or an original subject-retirement decision.

An overdue `owning_duty_observation` for a one-shot preserves the original Board M68 local deadline disposition in `source`. Independently read the same original method key, request and admission, current exact duty revision, original clock instance and deadline, and the owning proof of expiry against its terminal fence. Join the plan, subject, method and active duty on one `evidence_cut`. An unadmitted request or bare overdue label supplies no proof.

For a separately configured Scheduler watch, `source` retains the original E248 envelope, job, deadline and missing proof kind. The `evidence_cut` carries separately attributable readbacks of the current M68 duty revision, configured registration and watch. They must join the same job and deadline, the required proof kind, and the pinned original duty, watch and assessment scope. The two source routes are exclusive. A verified superseded instance stays historical. An unreadable or mismatched join supplies no current overdue observation. Exact replay retains the original occurrence and authorizes no new duty or assessment effect.

An exact `subject_retirement` supplies the authoritative M02 candidate for [protected early capture](pending-retirement.md). It identifies the same frozen subject, source cause, expected plan version, and authorized successor or withdrawal. In RetirePending, `retirement_progress` preserves original M68 duty dispositions, attributable M31 custody or effect proofs, and any independently attributed historical evidence for the frozen scope. It cannot add method credit or admit a new request. An exact `retirement_settlement` resolves the first captured candidate, frozen [same-plan request cut](evidence-duty-handoff.md), relevant owner proofs and owning index completeness. Only that qualified joint cut can finalize the original supersession.

For E331, source resolves the original authenticated Quoin event/issuer/content, occurrence, exact specification/revision and authorized withdrawal reason; the canonical event id remains distinct from lookup/plan/settlement ids. The exact matching-plan source reader uses existing T20 captureT20Design*/OriginalRetirement, never an assessment-decider request or T22 impersonation. Retain the [E331 owner readback](preapproval-withdrawal-readback.md) and its actual first-winner binding through progress/finalization. Capture is prompt without terminal duty/effect proof; M02's matched positive route waits for the qualified original settlement receipt. Another valid first candidate cannot be replaced or re-journaled.

A complete no-matching-live-plan result is the separate owner lookup/negative-fence arm of that value object, not a fabricated M70-ScopedReadback with a plan. Its complete index cut and durable same-specification/revision fence serialize with the very admission boundary for E015/E016/delayed source creation; all queued/alias admissions recheck it. Incomplete or in-flight coverage stays unknown. Accepted/Rejected/Superseded references remain terminal history, while current withdrawal still denies prospective accepted use.

For version 2 E282 qualification, [method-fit readback](assessment-evidence.md) independently attributes original terminal M76 E319 and its exact recorded basis. Read the bound sealed E318 and compare its rows and cases against the exact method scope. For interruption-only Inconclusive, instead verify original E512, the same-run winning journal admission and its fence, and authoritative absence of an eligible original comparison. Preserve original issuer identities and bytes, including stale evidence as history. This boundary uses owning reads without direct E318 or E512 subscriptions or a new E282 occurrence.

## Properties

| Field | Type | Multiplicity | Constraints |
|---|---|---|---|
| occurred_at | Timestamp | 1..1 | |
| plan | JsonObject | 1..1 | |
| source | JsonObject | 1..1 | |
| evidence_cut | JsonObject | 1..1 | |
| assessment_effect | String | 1..1 | |

The `plan` names the exact [assessment-plan scope](assessment-plan.md). At first M02 admission this carries the exact proposed plan subject and pins plus the original unique lookup. It never fabricates an existing plan id or approval receipt.

## Schema

```json
{
  "type": "object",
  "required": [
    "occurred_at",
    "plan",
    "source",
    "evidence_cut",
    "assessment_effect"
  ],
  "properties": {
    "occurred_at": {
      "type": "string",
      "format": "date-time"
    },
    "plan": {
      "type": "object",
      "minProperties": 1
    },
    "source": {
      "type": "object",
      "minProperties": 1
    },
    "evidence_cut": {
      "type": "object",
      "minProperties": 1
    },
    "assessment_effect": {
      "type": "string",
      "enum": [
        "m02_plan_admission",
        "current_scope_observation",
        "historical_scope_observation",
        "owning_duty_observation",
        "subject_retirement",
        "retirement_progress",
        "retirement_settlement"
      ]
    }
  },
  "additionalProperties": false
}
```
