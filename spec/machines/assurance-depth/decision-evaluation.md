---
id: M70-DecisionEvaluation
title: "Protected assessment decision evaluation"
type: event
object: event
relationships:
  - type: uses_envelope
    target: ix://agent-ix/dev-team/factory-event-envelope
---
# [M70-DecisionEvaluation] Protected assessment decision evaluation

A scoped assessment capability requests one held, accepted, rejected or superseded decision for the exact plan revision. The plan controller verifies the original request, expected plan version, governing policy, pinned subject and appropriate current proof. This local input never supplies accepted method evidence. Event identity is stable across interruption and recovery of the same protected operation. A completed decision writes its immutable evidence cut and original E283 publication identity in the same commit. An accepted request that selects T17 instead writes only the [local refusal](assessment-refusal.md), which names uncovered methods and records no publication. An authorized superseded request joined to original M02/M45 retirement can [capture the first pending retirement](pending-retirement.md) before settlement. Capture fences fresh effects without E283. Separate finalization requires the owning duty and custody cut. Exact redelivery returns the original recorded progress or result.

## Properties

| Field | Type | Multiplicity | Constraints |
|---|---|---|---|
| occurred_at | Timestamp | 1..1 | |
| plan | JsonObject | 1..1 | |
| expected_revision | String | 1..1 | |
| decision_kind | String | 1..1 | |
| governing_authority | JsonObject | 1..1 | |
| original_operation | JsonObject | 1..1 | |
| decision_evidence | JsonObject | 1..1 | |

The `plan` reference resolves the exact immutable [assessment plan](assessment-plan.md).

## Schema

```json
{
  "type": "object",
  "required": [
    "occurred_at",
    "plan",
    "expected_revision",
    "decision_kind",
    "governing_authority",
    "original_operation",
    "decision_evidence"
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
    "expected_revision": {
      "type": "string",
      "minLength": 1
    },
    "decision_kind": {
      "type": "string",
      "enum": [
        "held",
        "accepted",
        "rejected",
        "superseded",
        "coverage_check"
      ]
    },
    "governing_authority": {
      "type": "object",
      "minProperties": 1
    },
    "original_operation": {
      "type": "object",
      "minProperties": 1
    },
    "decision_evidence": {
      "type": "object",
      "minProperties": 1
    }
  },
  "additionalProperties": false
}
```
