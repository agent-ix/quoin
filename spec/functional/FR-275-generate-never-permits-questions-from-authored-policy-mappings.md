---
id: FR-275
title: "Generate never-permits questions from authored authorization-policy mappings"
type: FR
relationships:
  - target: "ix://agent-ix/spec-objects-security/FR-054"
    type: depends_on
---

# FR-275: Generate never-permits questions from authored authorization-policy mappings

## Description

Quoin SHALL generate one symbolic never-permits question for each directly
mapped role, watched asset, and permission verb for which the person-authored
model contains no direct grant.

## Inputs

- One authorization-policy record with its additive `cedar_entities` mapping.
- Directly governed roles and permissions, mapped assets, and each asset's
  authored data-classification links and regulated categories.
- A watched-category set, defaulting to `health`.
- Authored requirement or acceptance-criterion trace ids linked to the policy.

## Outputs

- One closed question-set document with schema
  `authorization-policy-analysis-question-set/v1` for the PLAT-1548 runner.
- One generated Cedar policy file per question, with one permit statement and
  a question reference used as `--policies2`.
- A generated JSON Schema from generic `AuthorizationPolicyQuestionSet`
  TypeSpec on `@agent-ix/semantic-core`; generated schema is authoritative and
  no hand-written schema JSON is maintained.

## Behavior

- An asset is watched when it references a `data_classification` whose
  authored `regulated_categories` intersects the watched-category set.
- For every mapped role `R`, watched mapped asset `A`, and mapped permission
  verb `V`, the generator SHALL examine permissions granted directly by `R`.
  If none has `resource: A` and `verb: V`, it SHALL emit id
  `never-permits:<role id>:<verb>:<asset id>`.
- Role inheritance is not followed. A permission reached only through a
  role-to-role `references` link does not count as a direct grant.
- Each emitted question uses kind `never_permits`, principal type from
  `cedar_entities.principal_type`, the action UID mapped for `V`, the resource
  type mapped for `A`, and the authorization-policy's application policy file
  as `policies1`. `policies2` is one generated line:
  `permit(principal in <role EntityUID>, action == <Action UID>, resource is
  <resource type>);`.
- Each question's `traces` contains only authored requirement and
  acceptance-criterion ids that link to the authorization-policy. Quoin SHALL
  infer no trace from a role, asset, title, or Cedar source.
- An unknown mapped role, asset, or verb is a typed refusal naming the key. A
  watched asset without a `cedar_entities.resources` mapping is a typed
  `unmapped_watched_asset` refusal and is never silently skipped.
- An asset without a watched category match emits no question. A direct
  matching permission granted to a role suppresses the corresponding
  never-permits question.
- Questions are sorted by id. The same valid model and watched set yield
  byte-identical question-set and generated-policy files.
- Quoin reads records through `quoin-quire`; it SHALL not parse Cedar policy
  source, infer a grant from code, or implement symbolic analysis.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-275-AC-1 | Given clinician and billing roles, a view-record permission for the patient-record asset granted only to clinician, and a health classification, the generator emits exactly `never-permits:ROLE-billing:view:ASSET-patient-record`. | Test |
| FR-275-AC-2 | The question names the mapped principal type, action UID, resource type, policy path, and authored trace ids; its `policies2` file contains exactly the documented one-line permit. | Test |
| FR-275-AC-3 | A financial-only asset emits no question for watched categories `[health]` and emits a question for `[health, financial]`. | Test |
| FR-275-AC-4 | An unmapped watched asset, missing role/asset/verb record, or malformed mapping returns a typed refusal naming the cause and writes no question set. | Test |
| FR-275-AC-5 | A grant reached only through a role-to-role `references` link does not suppress a question; a direct matching grant does. | Test |
| FR-275-AC-6 | Two runs on the same model and watched set yield byte-identical question-set bytes and generated policy files in stable id order. | Test |
| FR-275-AC-7 | Inspection finds no parsed Cedar source, inferred grant, or inferred trace id in the generator. | Inspection |

## Dependencies

- **Upstream**: spec-objects-security FR-054 and its additive
  `cedar_entities` contract; the PLAT-1441 regulated-category field.
- **Downstream**: Engineering Assurance FR-114 consumes the question set and
  runs each primitive through Cedar symbolic analysis.
