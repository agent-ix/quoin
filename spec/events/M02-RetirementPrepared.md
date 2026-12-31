---
id: M02-RetirementPrepared
title: "M02 durable retirement preparation receipt"
type: event
object: event
relationships:
  - type: uses_envelope
    target: ix://agent-ix/dev-team/factory-event-envelope
---
# M02-RetirementPrepared

This noncanonical, machine-local durable receipt records preparation for a
single retirement command. It does not change the Approved state and is not
the canonical E020 retirement fact.

## Properties

| Field | Type | Multiplicity | Constraints |
|---|---|---|---|
| owner_retirement_request_id | UUID | 1..1 | |
| retirement_receipt_id | UUID | 1..1 | |
| retirement_event_identity | JsonObject | 1..1 | |
| revision | JsonObject | 1..1 | |
| disposition | JsonObject | 1..1 | |
| occurred_at | Timestamp | 1..1 | |

## Schema

```json
{
  "type": "object",
  "required": ["owner_retirement_request_id", "retirement_receipt_id", "retirement_event_identity", "revision", "disposition", "occurred_at"],
  "properties": {
    "owner_retirement_request_id": { "type": "string", "format": "uuid" },
    "retirement_receipt_id": { "type": "string", "format": "uuid" },
    "retirement_event_identity": {
      "type": "object",
      "required": ["issuer", "event_id"],
      "properties": {
        "issuer": { "const": "ix://agent-ix/quoin" },
        "event_id": { "type": "string", "format": "uuid" }
      },
      "additionalProperties": false
    },
    "revision": { "type": "object", "description": "SpecRevision logical value; the owning declaration supplies its codec." },
    "disposition": {
      "type": "object",
      "oneOf": [
        { "required": ["successor"], "properties": { "successor": { "type": "object", "description": "SpecRef logical value; the owning declaration supplies its codec." } }, "additionalProperties": false },
        { "required": ["withdrawn"], "properties": { "withdrawn": { "type": "object", "description": "Reason logical value; the owning declaration supplies its codec." } }, "additionalProperties": false }
      ]
    },
    "occurred_at": { "type": "string", "format": "date-time" }
  },
  "additionalProperties": false
}
```
