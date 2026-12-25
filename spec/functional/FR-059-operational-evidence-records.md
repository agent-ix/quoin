---
id: FR-059
title: "Operational evidence record family"
type: FR
object: data_schema
relationships:
  - target: "ix://agent-ix/quoin/US-016"
    type: "implements"
  - target: "ix://agent-ix/quoin/FR-044"
    type: "extends"
---

# FR-059: Operational evidence record family

## Description

An operational evidence record SHALL conform to the versioned JSON Schema below
so that standing control capabilities and control exercises remain distinct,
engine-independent, and traceable to deployed scope, timing, outcome, governance,
raw evidence, and the unchanged FR-044 producer tuple.

Quoin SHALL ship this exact schema as
`schemas/operational-evidence-v1.schema.json`, import it as the runtime validator
contract, and export the same schema object through the package measurement seam.

Every record SHALL carry a `strength` naming the kind of support it is (FR-022,
Engineering Assurance's `ClaimStrength`, PLAT-972): operational evidence records
how a control stood or operated in a deployed scope — a standing capability, or
one exercise of it, even a deliberate one such as a rollback drill — and never a
check over a selected set of cases, so this family's `strength` is fixed at
`observed` and the schema closes the field to that one value with `const`. `strength` is imported from Engineering Assurance's own
vocabulary — this schema declares no local enum for it — and, because the type
itself implements neither `Ord` nor `PartialOrd`, no report SHALL rank, compare,
or aggregate one record's strength against another's.

## Properties

| Field          | Type       | Multiplicity | Constraints                                                                                                                                                  |
| -------------- | ---------- | ------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| schema_version | Integer    | 1..1         |                                                                                                                                                              |
| record_type    | String     | 1..1         | enumValues: operational_evidence                                                                                                                             |
| record_id      | String     | 1..1         | minLength: 1, maxLength: 128                                                                                                                                 |
| observed_at    | Timestamp  | 1..1         |                                                                                                                                                              |
| record_shape   | String     | 1..1         | enumValues: standing_capability\|exercise                                                                                                                    |
| control_kind   | String     | 1..1         | enumValues: release\|feature_flag\|canary_deployment\|shadow_deployment\|rollback\|kill_switch\|human_override\|appeal\|abstention\|safe_fallback\|reporting |
| subject        | JsonObject | 1..1         |                                                                                                                                                              |
| producer       | JsonObject | 1..1         |                                                                                                                                                              |
| strength       | String     | 1..1         | enumValues: observed                                                                                                                                         |
| scope          | JsonObject | 1..1         |                                                                                                                                                              |
| capability     | JsonObject | 0..1         |                                                                                                                                                              |
| exercise       | JsonObject | 0..1         |                                                                                                                                                              |
| owner          | String     | 1..1         | minLength: 1                                                                                                                                                 |
| gaps           | String     | 0..*         |                                                                                                                                                              |
| actions        | String     | 1..*         |                                                                                                                                                              |
| raw_evidence   | JsonObject | 1..*         |                                                                                                                                                              |

The table declares the record's top-level fields and their cardinality. Which keys are required, which values may be null, and the cross-field rules are stated only by the schema below, which is the full contract.

## Schema

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "$id": "https://agent-ix.github.io/quoin/schemas/operational-evidence-v1.schema.json",
  "title": "OperationalEvidenceV1",
  "type": "object",
  "required": [
    "schema_version",
    "record_type",
    "record_id",
    "observed_at",
    "record_shape",
    "control_kind",
    "subject",
    "producer",
    "strength",
    "scope",
    "owner",
    "gaps",
    "actions",
    "raw_evidence"
  ],
  "properties": {
    "schema_version": { "const": 1 },
    "record_type": { "const": "operational_evidence" },
    "record_id": { "$ref": "#/$defs/identity" },
    "observed_at": { "type": "string", "format": "date-time" },
    "record_shape": {
      "type": "string",
      "enum": ["standing_capability", "exercise"]
    },
    "control_kind": {
      "type": "string",
      "enum": [
        "release",
        "feature_flag",
        "canary_deployment",
        "shadow_deployment",
        "rollback",
        "kill_switch",
        "human_override",
        "appeal",
        "abstention",
        "safe_fallback",
        "reporting"
      ]
    },
    "subject": {
      "type": "object",
      "required": ["id"],
      "properties": {
        "id": { "$ref": "#/$defs/identity" }
      },
      "additionalProperties": false
    },
    "producer": {
      "type": "object",
      "required": [
        "tool_identity",
        "tool_version",
        "configuration_ref",
        "environment",
        "definition_version"
      ],
      "properties": {
        "tool_identity": { "type": "string", "minLength": 1 },
        "tool_version": { "$ref": "#/$defs/immutable_version" },
        "configuration_ref": { "type": "string", "minLength": 1 },
        "environment": {
          "type": "object",
          "minProperties": 1,
          "additionalProperties": {
            "anyOf": [
              { "type": "string" },
              { "type": "number" },
              { "type": "boolean" },
              { "type": "null" }
            ]
          }
        },
        "definition_version": { "type": "string", "minLength": 1 }
      },
      "additionalProperties": false
    },
    "strength": {
      "const": "observed"
    },
    "scope": {
      "type": "object",
      "required": ["service", "environment", "population"],
      "properties": {
        "service": { "$ref": "#/$defs/identity" },
        "environment": { "type": "string", "minLength": 1 },
        "population": { "type": "string", "minLength": 1 }
      },
      "additionalProperties": false
    },
    "capability": {
      "type": "object",
      "required": [
        "control_id",
        "status",
        "surface",
        "authorized_roles",
        "coverage",
        "limitations",
        "supported_transitions",
        "clock_support"
      ],
      "properties": {
        "control_id": { "$ref": "#/$defs/identity" },
        "status": {
          "type": "string",
          "enum": ["available", "unavailable", "unknown", "not_applicable"]
        },
        "surface": { "type": "string", "minLength": 1 },
        "authorized_roles": {
          "type": "array",
          "minItems": 1,
          "items": { "type": "string", "minLength": 1 }
        },
        "coverage": { "type": "string", "minLength": 1 },
        "limitations": {
          "type": "array",
          "items": { "type": "string", "minLength": 1 }
        },
        "supported_transitions": {
          "type": "array",
          "minItems": 1,
          "items": { "type": "string", "minLength": 1 }
        },
        "clock_support": {
          "type": "object",
          "required": ["supported"],
          "properties": {
            "supported": { "type": "boolean" },
            "start_event": { "type": "string", "minLength": 1 },
            "completion_event": { "type": "string", "minLength": 1 },
            "deadline_seconds": { "type": "integer", "minimum": 1 }
          },
          "allOf": [
            {
              "if": {
                "properties": { "supported": { "const": true } },
                "required": ["supported"]
              },
              "then": {
                "required": [
                  "start_event",
                  "completion_event",
                  "deadline_seconds"
                ]
              },
              "else": {
                "not": {
                  "anyOf": [
                    { "required": ["start_event"] },
                    { "required": ["completion_event"] },
                    { "required": ["deadline_seconds"] }
                  ]
                }
              }
            }
          ],
          "additionalProperties": false
        }
      },
      "additionalProperties": false
    },
    "exercise": {
      "type": "object",
      "required": [
        "control_id",
        "mode",
        "started_at",
        "completed_at",
        "actor",
        "trigger",
        "outcome",
        "state_before",
        "state_after",
        "observations",
        "clock"
      ],
      "properties": {
        "control_id": { "$ref": "#/$defs/identity" },
        "capability_record_id": { "$ref": "#/$defs/identity" },
        "mode": { "type": "string", "enum": ["actual", "drill"] },
        "started_at": { "type": "string", "format": "date-time" },
        "completed_at": { "type": "string", "format": "date-time" },
        "actor": { "type": "string", "minLength": 1 },
        "trigger": { "type": "string", "minLength": 1 },
        "outcome": {
          "type": "string",
          "enum": ["succeeded", "failed", "partial", "aborted"]
        },
        "state_before": { "type": "object" },
        "state_after": { "type": "object" },
        "observations": {
          "type": "array",
          "minItems": 1,
          "items": { "type": "string", "minLength": 1 }
        },
        "clock": { "$ref": "#/$defs/clock" }
      },
      "additionalProperties": false
    },
    "owner": { "type": "string", "minLength": 1 },
    "gaps": {
      "type": "array",
      "items": { "type": "string", "minLength": 1 }
    },
    "actions": {
      "type": "array",
      "minItems": 1,
      "items": { "type": "string", "minLength": 1 }
    },
    "raw_evidence": {
      "type": "array",
      "minItems": 1,
      "items": {
        "type": "object",
        "required": ["path", "media_type"],
        "properties": {
          "path": { "type": "string", "minLength": 1 },
          "media_type": { "type": "string", "minLength": 1 }
        },
        "additionalProperties": false
      }
    }
  },
  "allOf": [
    {
      "oneOf": [
        {
          "type": "object",
          "properties": {
            "record_shape": { "const": "standing_capability" },
            "capability": {}
          },
          "required": ["record_shape", "capability"],
          "not": {
            "type": "object",
            "properties": { "exercise": {} },
            "required": ["exercise"]
          }
        },
        {
          "type": "object",
          "properties": {
            "record_shape": { "const": "exercise" },
            "exercise": {}
          },
          "required": ["record_shape", "exercise"],
          "not": {
            "type": "object",
            "properties": { "capability": {} },
            "required": ["capability"]
          }
        }
      ]
    }
  ],
  "$defs": {
    "identity": {
      "type": "string",
      "pattern": "^[A-Za-z0-9][A-Za-z0-9._:/-]{0,127}$"
    },
    "immutable_version": {
      "type": "string",
      "pattern": "^(v?[0-9]+[.][0-9]+[.][0-9]+([-+][0-9A-Za-z.-]+)?)$"
    },
    "clock": {
      "type": "object",
      "required": ["applicability", "status"],
      "properties": {
        "applicability": {
          "type": "string",
          "enum": ["operational_with_clock", "not_applicable"]
        },
        "started_at": { "type": "string", "format": "date-time" },
        "deadline_at": { "type": "string", "format": "date-time" },
        "completed_at": { "type": "string", "format": "date-time" },
        "status": {
          "type": "string",
          "enum": ["not_applicable", "open", "met", "missed"]
        }
      },
      "allOf": [
        {
          "if": {
            "type": "object",
            "properties": {
              "applicability": { "const": "operational_with_clock" }
            },
            "required": ["applicability"]
          },
          "then": {
            "properties": {
              "started_at": { "type": "string", "format": "date-time" },
              "deadline_at": { "type": "string", "format": "date-time" },
              "status": { "enum": ["open", "met", "missed"] }
            },
            "required": ["started_at", "deadline_at"]
          },
          "else": {
            "properties": { "status": { "const": "not_applicable" } }
          }
        }
      ],
      "additionalProperties": false
    }
  },
  "additionalProperties": false
}
```

## Cross-record and temporal integrity

- `observed_at` SHALL be no earlier than an exercise's `completed_at`.
- Exercise `completed_at` SHALL be no earlier than `started_at`.
- For an `operational_with_clock` value, `started_at` SHALL be no later than
  `deadline_at`; any `completed_at` SHALL be no earlier than `started_at`.
- Clock status `met` SHALL require a clock completion no later than the deadline.
  Status `missed` SHALL require a completion after the deadline or no completion
  when `observed_at` is after the deadline. Status `open` SHALL require no clock
  completion and an `observed_at` no later than the deadline. A declared gap
  SHALL NOT override the status deterministically derived from these timestamps.
- A `not_applicable` clock SHALL carry no start, deadline, or completion timestamp.
- When `capability_record_id` is present, it SHALL resolve to a standing-capability
  record with the same control id, control kind, subject, and deployed scope.
- Every raw-evidence path SHALL be a normalized relative path within the evidence
  store. Absolute paths, parent traversal, and paths that resolve outside the
  evidence store SHALL be refused.
- A raw-evidence reference carries its path and media type, and no digest or size. This
  version of the record therefore cannot show that a raw-evidence file is unchanged, and
  the report makes no claim from it ([FR-060](./FR-060-operational-evidence-intake-report.md)).
  A record that supports a claim uses version 3, which holds a digest for each raw-evidence
  file (FR-252).

Version 2 of this schema, with general control kinds, a system-of-record source and supported records, and version 3,
with a digest for each raw-evidence file, are specified in [FR-252](./FR-252-operational-evidence-v2.md); this version
is unchanged by them, and Quoin still reads it.

## Acceptance Criteria

| ID | Criteria | Verification |
| --- | --- | --- |
| FR-059-AC-1 | The envelope requires version, record and subject identities, observation timestamp, deployed scope, shape, control kind, governance fields, raw evidence, and every unchanged FR-044 producer-tuple field. | Test |
| FR-059-AC-2 | The control vocabulary admits releases, flags, canary and shadow deployment, rollback and kill, override and appeal, abstention and fallback, reporting. | Test |
| FR-059-AC-3 | A standing-capability record requires its control surface, availability state, authorized roles, coverage, limitations, supported transitions, and an explicit clock-support choice; supported clocks require start event, completion event, and positive deadline, while unsupported clocks exclude them. | Test |
| FR-059-AC-4 | An exercise record requires actual-or-drill mode, ordered start and completion timestamps, actor, trigger, outcome, before/after state, at least one observation, and clock applicability. | Test |
| FR-059-AC-5 | Exactly one shape payload is present: standing capability excludes exercise data, and exercise excludes capability data. | Test |
| FR-059-AC-6 | An `operational_with_clock` exercise requires ordered start and deadline timestamps and a status consistent with completion and immutable observation time; a not-applicable clock requires `not_applicable` status and no clock timestamps. | Test |
| FR-059-AC-7 | Withdrawn: a version pin recorded a typed `(kind, identity, revision)` and required a matching pin for each `*_pin` control. A recorded revision is a pin; the pins, the `*_pin` control kinds and the `configuration` member are removed with their duplicate and kind-match checks, with no replacement contract (id not reused). | Withdrawn |
| FR-059-AC-8 | Succeeded, failed, partial, and aborted exercises all validate as retained outcomes. | Test |
| FR-059-AC-9 | Gaps, owner, actions, and at least one safe raw-evidence reference with media type are retained; invalid capability links and undeclared fields are refused. | Test |
| FR-059-AC-10 | Every record carries `strength`, closed to Engineering Assurance's `observed` claim strength (FR-022); a record with no `strength` is refused, not defaulted. | Test |

## Dependencies

- **Upstream**: [US-016](../usecase/US-016-assess-operational-controls.md)
  states the practitioner need; [FR-044](./FR-044-plan-governed-measurements.md)
  defines producer provenance and the governed reporting boundary.
- **Downstream**: [FR-060](./FR-060-operational-evidence-intake-report.md)
  governs persistence, clocked obligation discharge, and report interpretation.
