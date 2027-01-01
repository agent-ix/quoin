---
id: M02-OwnerApprovalRequested
title: "M02 machine-local owner approval request"
type: event
object: event
relationships:
  - type: uses_envelope
    target: ix://agent-ix/dev-team/factory-event-envelope
---
# M02-OwnerApprovalRequested

This machine-local, idempotent command requests an owner decision for one
exact Quoin specification revision. It is not a numbered catalogue event.

## Properties

| Field | Type | Multiplicity | Constraints |
|---|---|---|---|
| occurred_at | Timestamp | 1..1 | |
| owner_approval_request_id | UUID | 1..1 | |
| specification_revision | JsonObject | 1..1 | |
| requested_by | JsonObject | 1..1 | |

## Schema

```json
{
  "type": "object",
  "required": ["occurred_at", "owner_approval_request_id", "specification_revision", "requested_by"],
  "properties": {
    "occurred_at": { "type": "string", "format": "date-time" },
    "owner_approval_request_id": { "type": "string", "format": "uuid" },
    "specification_revision": { "type": "object", "description": "SpecRevision logical value; the owning declaration supplies its codec." },
    "requested_by": { "type": "object", "description": "Principal logical value; the owning declaration supplies its codec." }
  },
  "additionalProperties": false
}
```
