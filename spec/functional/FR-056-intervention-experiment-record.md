---
id: FR-056
title: "Intervention-experiment evidence record"
type: FR
object: data_schema
relationships:
  - target: "ix://agent-ix/quoin/US-015"
    type: "implements"
  - target: "ix://agent-ix/quoin/FR-044"
    type: "extends"
---

# FR-056: Intervention-experiment evidence record

## Description

An intervention-experiment evidence record SHALL conform to the versioned JSON
Schema below so that its design, observations, attribution limits, governance, and
producer provenance remain engine-independent and independently auditable.

Every record SHALL carry a `strength` naming the kind of support it is (FR-022,
Engineering Assurance's `ClaimStrength`, PLAT-972): an intervention experiment is
a deliberate, controlled exercise over a selected set of cases, so this family's
`strength` is fixed at `tested` and the schema closes the field to that one value
with `const`. `strength` is imported from Engineering Assurance's own
vocabulary — this schema declares no local enum for it — and, because the type
itself implements neither `Ord` nor `PartialOrd`, no report SHALL rank, compare,
or aggregate one record's strength against another's.

## Properties

| Field             | Type       | Multiplicity | Constraints                                 |
| ----------------- | ---------- | ------------ | ------------------------------------------- |
| schema_version    | Integer    | 1..1         |                                             |
| record_type       | String     | 1..1         | enumValues: intervention_experiment         |
| record_id         | String     | 1..1         | minLength: 1, maxLength: 128                |
| observed_at       | Timestamp  | 1..1         |                                             |
| subject           | JsonObject | 1..1         |                                             |
| producer          | JsonObject | 1..1         |                                             |
| design            | JsonObject | 1..1         |                                             |
| baseline          | JsonObject | 1..1         |                                             |
| treatments        | JsonObject | 1..*         |                                             |
| changed_variables | JsonObject | 1..*         |                                             |
| held_constant     | JsonObject | 0..*         |                                             |
| measured_effects  | JsonObject | 0..*         |                                             |
| interactions      | JsonObject | 0..*         |                                             |
| confounders       | JsonObject | 0..*         |                                             |
| status            | String     | 1..1         | enumValues: completed\|failed\|inconclusive |
| strength          | String     | 1..1         | enumValues: tested                          |
| conclusion        | JsonObject | 1..1         |                                             |
| gaps              | String     | 0..*         |                                             |
| owner             | String     | 1..1         | minLength: 1                                |
| actions           | String     | 1..*         |                                             |
| raw_evidence      | JsonObject | 1..*         |                                             |

The table declares the record's top-level fields and their cardinality. Which keys are required, which values may be null, and the cross-field rules are stated only by the schema below, which is the full contract.

## Schema

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "$id": "https://agent-ix.github.io/quoin/schemas/intervention-experiment-v1.schema.json",
  "title": "InterventionExperimentEvidenceV1",
  "type": "object",
  "required": [
    "schema_version",
    "record_type",
    "record_id",
    "observed_at",
    "subject",
    "producer",
    "design",
    "baseline",
    "treatments",
    "changed_variables",
    "held_constant",
    "measured_effects",
    "interactions",
    "confounders",
    "status",
    "strength",
    "conclusion",
    "gaps",
    "owner",
    "actions",
    "raw_evidence"
  ],
  "properties": {
    "schema_version": { "const": 1 },
    "record_type": { "const": "intervention_experiment" },
    "record_id": { "$ref": "#/$defs/identity" },
    "observed_at": { "type": "string", "format": "date-time" },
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
    "design": {
      "type": "object",
      "required": ["kind", "repetitions", "assignment", "sampling_conditions"],
      "properties": {
        "kind": {
          "type": "string",
          "enum": ["repeated", "randomized", "factorial"]
        },
        "repetitions": { "type": "integer", "minimum": 1 },
        "assignment": {
          "type": "object",
          "required": ["method"],
          "properties": {
            "method": {
              "type": "string",
              "enum": [
                "not_applicable",
                "deterministic",
                "randomized",
                "blocked_randomized"
              ]
            },
            "seed": { "type": "string", "minLength": 1 }
          },
          "allOf": [
            {
              "if": {
                "properties": {
                  "method": { "enum": ["randomized", "blocked_randomized"] }
                },
                "required": ["method"]
              },
              "then": { "required": ["seed"] }
            }
          ],
          "additionalProperties": false
        },
        "sampling_conditions": {
          "type": "array",
          "minItems": 1,
          "items": { "type": "string", "minLength": 1 }
        }
      },
      "allOf": [
        {
          "if": {
            "properties": { "kind": { "const": "randomized" } },
            "required": ["kind"]
          },
          "then": {
            "properties": {
              "assignment": {
                "properties": {
                  "method": {
                    "enum": ["randomized", "blocked_randomized"]
                  }
                }
              }
            }
          }
        }
      ],
      "additionalProperties": false
    },
    "baseline": { "$ref": "#/$defs/arm" },
    "treatments": {
      "type": "array",
      "minItems": 1,
      "items": { "$ref": "#/$defs/arm" }
    },
    "changed_variables": {
      "type": "array",
      "minItems": 1,
      "items": { "$ref": "#/$defs/changed_variable" }
    },
    "held_constant": {
      "type": "array",
      "items": { "$ref": "#/$defs/held_variable" }
    },
    "measured_effects": {
      "type": "array",
      "items": {
        "type": "object",
        "required": [
          "treatment_id",
          "metric",
          "baseline_value",
          "treatment_value",
          "effect",
          "unit"
        ],
        "properties": {
          "treatment_id": { "$ref": "#/$defs/identity" },
          "metric": { "$ref": "#/$defs/identity" },
          "baseline_value": {
            "anyOf": [
              { "type": "number" },
              { "type": "string" },
              { "type": "boolean" },
              { "type": "null" }
            ]
          },
          "treatment_value": {
            "anyOf": [
              { "type": "number" },
              { "type": "string" },
              { "type": "boolean" },
              { "type": "null" }
            ]
          },
          "effect": {
            "anyOf": [
              { "type": "number" },
              { "type": "string" },
              { "type": "null" }
            ]
          },
          "unit": { "type": "string", "minLength": 1 }
        },
        "additionalProperties": false
      }
    },
    "interactions": {
      "type": "array",
      "items": { "$ref": "#/$defs/qualified_observation" }
    },
    "confounders": {
      "type": "array",
      "items": { "$ref": "#/$defs/qualified_observation" }
    },
    "status": {
      "type": "string",
      "enum": ["completed", "failed", "inconclusive"]
    },
    "strength": {
      "const": "tested"
    },
    "conclusion": {
      "type": "object",
      "required": ["kind", "statement", "attribution_confidence"],
      "properties": {
        "kind": {
          "type": "string",
          "enum": [
            "causal_effect_established",
            "no_effect_observed",
            "cause_not_established"
          ]
        },
        "statement": { "type": "string", "minLength": 1 },
        "attribution_confidence": {
          "type": "string",
          "enum": ["none", "low", "moderate", "high"]
        }
      },
      "additionalProperties": false
    },
    "gaps": {
      "type": "array",
      "items": { "type": "string", "minLength": 1 }
    },
    "owner": { "type": "string", "minLength": 1 },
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
      "if": {
        "type": "object",
        "properties": {
          "status": { "enum": ["failed", "inconclusive"] }
        },
        "required": ["status"]
      },
      "then": {
        "properties": {
          "conclusion": {
            "type": "object",
            "properties": { "kind": { "const": "cause_not_established" } },
            "required": ["kind"]
          }
        }
      }
    },
    {
      "if": {
        "type": "object",
        "properties": {
          "conclusion": {
            "type": "object",
            "properties": { "kind": { "const": "causal_effect_established" } },
            "required": ["kind"]
          }
        },
        "required": ["conclusion"]
      },
      "then": {
        "properties": {
          "baseline": {
            "type": "object",
            "properties": { "sample_size": { "minimum": 1 } }
          },
          "treatments": {
            "type": "array",
            "items": {
              "type": "object",
              "properties": { "sample_size": { "minimum": 1 } }
            }
          },
          "measured_effects": {
            "type": "array",
            "minItems": 1,
            "items": {
              "type": "object",
              "properties": {
                "baseline_value": { "not": { "type": "null" } },
                "treatment_value": { "not": { "type": "null" } },
                "effect": { "not": { "type": "null" } }
              }
            }
          },
          "interactions": {
            "type": "array",
            "items": {
              "type": "object",
              "properties": {
                "disposition": { "enum": ["controlled", "not_applicable"] }
              }
            }
          },
          "confounders": {
            "type": "array",
            "items": {
              "type": "object",
              "properties": {
                "disposition": { "enum": ["controlled", "not_applicable"] }
              }
            }
          },
          "conclusion": {
            "type": "object",
            "properties": {
              "attribution_confidence": {
                "enum": ["low", "moderate", "high"]
              }
            }
          }
        }
      }
    },
    {
      "if": {
        "type": "object",
        "properties": {
          "conclusion": {
            "type": "object",
            "properties": { "kind": { "const": "no_effect_observed" } },
            "required": ["kind"]
          }
        },
        "required": ["conclusion"]
      },
      "then": {
        "properties": {
          "baseline": {
            "type": "object",
            "properties": { "sample_size": { "minimum": 1 } }
          },
          "treatments": {
            "type": "array",
            "items": {
              "type": "object",
              "properties": { "sample_size": { "minimum": 1 } }
            }
          },
          "measured_effects": {
            "type": "array",
            "minItems": 1,
            "items": {
              "type": "object",
              "properties": {
                "baseline_value": { "not": { "type": "null" } },
                "treatment_value": { "not": { "type": "null" } }
              }
            }
          }
        }
      }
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
    "arm": {
      "type": "object",
      "required": ["id", "population", "sample_size", "configuration"],
      "properties": {
        "id": { "$ref": "#/$defs/identity" },
        "population": { "type": "string", "minLength": 1 },
        "sample_size": { "type": "integer", "minimum": 0 },
        "configuration": { "type": "object" }
      },
      "additionalProperties": false
    },
    "changed_variable": {
      "type": "object",
      "required": ["name", "treatment_id", "baseline_value", "treatment_value"],
      "properties": {
        "name": { "type": "string", "minLength": 1 },
        "treatment_id": { "$ref": "#/$defs/identity" },
        "baseline_value": {},
        "treatment_value": {}
      },
      "additionalProperties": false
    },
    "held_variable": {
      "type": "object",
      "required": ["name", "value"],
      "properties": {
        "name": { "type": "string", "minLength": 1 },
        "value": {}
      },
      "additionalProperties": false
    },
    "qualified_observation": {
      "type": "object",
      "required": ["description", "disposition"],
      "properties": {
        "description": { "type": "string", "minLength": 1 },
        "disposition": {
          "type": "string",
          "enum": ["controlled", "uncontrolled", "unknown", "not_applicable"]
        }
      },
      "additionalProperties": false
    }
  },
  "additionalProperties": false
}
```

## Cross-record integrity

- The baseline id and every treatment id SHALL be unique within the record.
- Every `changed_variables[].treatment_id` and
  `measured_effects[].treatment_id` SHALL resolve to exactly one treatment in the
  same record.
- Each `(treatment_id, name)` changed-variable key and each
  `(treatment_id, metric)` measured-effect key SHALL occur at most once.
- Every raw-evidence path SHALL be a normalized relative path within the evidence
  store. Absolute paths, parent traversal, and paths that resolve outside the
  evidence store SHALL be refused.
- A `causal_effect_established` conclusion SHALL be refused when any interaction
  or confounder is `uncontrolled` or `unknown`.

## Version 2: a digest for each raw-evidence file

A version-1 raw-evidence reference holds no digest, so the report cannot show that a file is
unchanged ([FR-057](./FR-057-intervention-experiment-intake-report.md)). Quoin SHALL ship
`schemas/intervention-experiment-v2.schema.json`: the schema above with `schema_version`
fixed at `2`, and a required `digest` on each `raw_evidence` entry, with `algorithm`
`sha256` or `sha512` and its lowercase hex `value` of the matching length. It is the
digest of the exact bytes of that file. A version-2 record SHALL NOT name one path twice.
Version 1 is released and its entries refuse any undeclared member, so the digest is a new
version. As for operational evidence ([FR-252](./FR-252-operational-evidence-v2.md)), the
digest binds the claim to the bytes it rests on and is compared with the file each time a
report is built; it records no revision, pin or manifest. Quoin validates a candidate whose
`schema_version` is `2` against version 2, and every other candidate against version 1.
Quoin's own producer writes version 2. Version 1 stays readable and unchanged.

## Acceptance Criteria

| ID | Criteria | Verification |
| --- | --- | --- |
| FR-056-AC-1 | The schema requires version, record type and identity, observation timestamp, subject identity, and the unchanged FR-044 producer tuple. | Test |
| FR-056-AC-2 | The producer tuple rejects a missing field, a mutable tool version, an empty environment, and an empty configuration reference. | Test |
| FR-056-AC-3 | Repeated, randomized, and factorial designs require a positive repetition count, assignment method, and non-empty sampling conditions; randomized assignment requires a reproducible seed. | Test |
| FR-056-AC-4 | Every record carries one uniquely identified baseline, one or more uniquely identified treatments, treatment-linked changed variables, and an explicit list of held-constant variables. | Test |
| FR-056-AC-5 | Measured effects preserve treatment identity, baseline value, treatment value, effect, metric identity, and unit without replacing a missing value with zero or permitting duplicate treatment/metric keys. | Test |
| FR-056-AC-6 | Interactions and confounders remain separate collections whose entries distinguish controlled, uncontrolled, unknown, and not-applicable dispositions. | Test |
| FR-056-AC-7 | Completed, failed, and inconclusive statuses validate; failed and inconclusive records require the first-class `cause_not_established` conclusion. | Test |
| FR-056-AC-8 | A causal-effect conclusion requires positive baseline and treatment samples, at least one non-null measured effect, non-`none` attribution confidence, and no uncontrolled or unknown interaction or confounder; a no-effect conclusion requires positive samples and an observed comparison. | Test |
| FR-056-AC-9 | Gaps, owner, actions, and at least one raw-evidence reference with media type are retained; unsafe paths and undeclared fields are refused. | Test |
| FR-056-AC-10 | Every record carries `strength`, closed to Engineering Assurance's `tested` claim strength (FR-022); a record with no `strength` is refused, not defaulted. | Test |
| FR-056-AC-11 | A version-2 record with a digest on each raw-evidence entry validates and its typed record keeps each digest; a version-2 entry without a digest, a version-2 record that names one path twice, and a version-1 entry with a digest are refused. | Test |

## Dependencies

- **Upstream**: [US-015](../usecase/US-015-assess-intervention-experiments.md)
  states the practitioner need; [FR-044](./FR-044-plan-governed-measurements.md)
  defines the producer tuple and governed evidence-store boundary.
- **Downstream**: [FR-057](./FR-057-intervention-experiment-intake-report.md)
  governs validation, persistence, and report interpretation of this record.
