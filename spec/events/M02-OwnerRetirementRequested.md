---
id: M02-OwnerRetirementRequested
title: "M02 machine-local owner retirement request"
type: event
object: event
relationships:
  - type: uses_envelope
    target: ix://agent-ix/dev-team/factory-event-envelope
---
# M02-OwnerRetirementRequested

This machine-local, idempotent command requests retirement of one exact
Approved Quoin specification revision. It is not a numbered catalogue event.

## Properties

| Field | Type | Multiplicity | Constraints |
|---|---|---|---|
| occurred_at | Timestamp | 1..1 | |
| owner_retirement_request_id | UUID | 1..1 | |
| revision | JsonObject | 1..1 | |
| disposition | JsonObject | 1..1 | |
| requested_by | JsonObject | 1..1 | |

## Schema

```json
{
  "type": "object",
  "required": ["occurred_at", "owner_retirement_request_id", "revision", "disposition", "requested_by"],
  "properties": {
    "occurred_at": { "type": "string", "format": "date-time" },
    "owner_retirement_request_id": { "type": "string", "format": "uuid" },
    "revision": { "type": "object", "description": "SpecRevision logical value; the owning declaration supplies its codec." },
    "disposition": {
      "type": "object",
      "oneOf": [
        { "required": ["successor"], "properties": { "successor": { "type": "object", "description": "SpecRef logical value; the owning declaration supplies its codec." } }, "additionalProperties": false },
        { "required": ["withdrawn"], "properties": { "withdrawn": { "type": "object", "description": "Reason logical value; the owning declaration supplies its codec." } }, "additionalProperties": false }
      ]
    },
    "requested_by": { "type": "object", "description": "Principal logical value; the owning declaration supplies its codec." }
  },
  "additionalProperties": false
}
```
