---
id: M70-DepthRequest
title: "Assessment depth proposal request"
type: event
object: event
relationships:
  - type: uses_envelope
    target: ix://agent-ix/dev-team/factory-event-envelope
---

# [M70-DepthRequest] Assessment depth proposal request

The pre-publication request names an original operation, exact Proposed plan and revision, and intended depth scope. The declared depth proposer may supply a proposed classification. Quoin independently looks up the mandatory risk inputs for the frozen subject and current governing policy. A missing or unavailable input under a known applicable policy permits only the local unverified-risk refusal in M70-T05. A classification supplied by the caller cannot fill the owning risk record. A qualified original E280 still uses its unchanged wire schema and the T04 guard.

## Properties

| Field | Type | Multiplicity | Constraints |
|---|---|---|---|
| occurred_at | Timestamp | 1..1 | |
| plan | JsonObject | 1..1 | |
| expected_revision | String | 1..1 | minLength: 1 |
| original_operation | JsonObject | 1..1 | |
| proposed_scope | JsonObject | 1..1 | |
| proposed_risk | JsonObject | 0..1 | |

## Schema

```json
{
  "type": "object",
  "required": ["occurred_at", "plan", "expected_revision", "original_operation", "proposed_scope"],
  "properties": {
    "occurred_at": { "type": "string", "format": "date-time" },
    "plan": { "type": "object", "minProperties": 1 },
    "expected_revision": { "type": "string", "minLength": 1 },
    "original_operation": { "type": "object", "minProperties": 1 },
    "proposed_scope": { "type": "object", "minProperties": 1 },
    "proposed_risk": { "type": "object", "minProperties": 1 }
  },
  "additionalProperties": false
}
```
