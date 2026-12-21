---
id: FR-248
title: "Publish the workflow engine contract for record events and agent steps"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/FR-247"
    type: "references"
---

# FR-248: Publish the workflow engine contract for record events and agent steps

## Description

Tracked by Linear PLAT-2368. Workflow engines (n8n first, then Workato, Power
Automate and ServiceNow) integrate through one published contract: the record
events they receive, and the agent-step trigger they call. Quoin SHALL publish
that contract as an OpenAPI 3.1 document, with a JSON Schema for the record
events envelope and a Swagger 2.0 export of the trigger for engines that import
only Swagger 2.0.

The flow's state, rules and signatures stay in the repository's records and CI
checks. The contract carries events and starts agent steps; it has no
operation that approves, signs or closes a record.

## Inputs

- The record events envelope produced by FR-247.
- The agent-step trigger: a GitHub `workflow_dispatch` of the repository's
  agent-step workflow, with the inputs `step`, `subject`, `tracker_url` and
  `request_id`.

## Outputs

- `spec/integration/workflow-engine/openapi.yaml`: OpenAPI 3.1. A `webhooks`
  entry `recordEvents` whose body is the envelope, delivered with an
  `X-Quoin-Signature` header holding `sha256=` and the HMAC-SHA256 of the body
  under a secret shared with the engine. A path for the agent-step trigger on
  the GitHub API, authenticated with a bearer token.
- `spec/integration/workflow-engine/record-events.schema.json`: JSON Schema
  2020-12 of the envelope.
- `spec/integration/workflow-engine/swagger2.yaml`: Swagger 2.0 export of the
  trigger and the envelope definitions.

## Behavior

- The envelope SHALL carry `schema` set to `quoin.record-events/v1`. A
  change that removes or retypes a field, or changes a field's meaning,
  SHALL use a new major version; adding an optional field SHALL NOT.
- No schema in the contract SHALL use `oneOf`, `anyOf` or `allOf`, and every
  value SHALL have one type, so ServiceNow's spoke generator and Power
  Automate's importer can read it.
- The contract SHALL define no operation that approves, signs, closes or
  deletes a record.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-248-AC-1 | The OpenAPI document parses as OpenAPI 3.1, declares the `recordEvents` webhook with the envelope schema and the signature header, and declares the agent-step trigger with bearer authentication. | Test |
| FR-248-AC-2 | The JSON Schema in the OpenAPI document, the standalone JSON Schema and the Swagger 2.0 definitions describe the same envelope fields with the same types and required lists. | Test |
| FR-248-AC-3 | No schema in any of the three files uses `oneOf`, `anyOf` or `allOf`, or a type list. | Test |
| FR-248-AC-4 | The envelope carries the schema version `quoin.record-events/v1`. | Test |
| FR-248-AC-5 | No operation in the OpenAPI or Swagger document approves, signs, closes or deletes a record. | Inspection |
