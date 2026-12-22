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

Quoin SHALL generate a bounded, deterministic Cedar question-set from one
person-authored authorization-policy record and its `cedar_entities` mapping.

## Inputs

- One authorization-policy record with its additive `cedar_entities` mapping,
  referenced policy and schema files, and any explicit question-trace bindings.
- Directly governed roles and permissions, mapped assets, and each asset's
  authored data-classification links and regulated categories.
- Authored `QuestionTraceBinding` records keyed to exact role, asset, and
  permission-verb tuples. This generic TypeSpec model is part of the additive
  AuthorizationPolicy contract; policy-wide `traces_to` links are not
  question traces.
- A watched-category set, defaulting to `[health]`, and output directory.

## Outputs

- `quoin policy-analysis generate --policy-record <repo-relative-path>
  --output-dir <repo-relative-directory> [--watch <category> ...]` emits a
  closed `authorization-policy-analysis-question-set/v1` document named
  `question-set.json` and generated policy files beneath the output directory.
  No `--watch` defaults to `[health]`; repeated `--watch` values are deduplicated
  and sorted.
- On success, stdout is exactly one line
  `question_set=question-set.json status=<ready|no_work> questions=<count>
  generated_policy_files=<count>` and exit status 0. A refusal emits the
  existing typed Quoin CLI error naming its code and offending field/value,
  exits non-zero, and writes no output files.
- The question set has exactly these top-level fields: `schema`, `status`,
  `policy_path`, `schema_path`, `source_policy_path`, `source_schema_path`,
  `environments`, `questions`, and `change_impact_bindings`. `schema` is the
  protocol id; `status` is
  `ready` or `no_work`; all paths are normalized relative paths with `/`
  separators and no `.` or `..` component.
- `environments` is the sorted, unique list of
  `{principal_type, action, resource_type}` request environments from the
  authored mappings. `questions` is a closed tagged union. A
  `never_permits` question has exactly `id`, `kind`, `role_id`, `asset_id`,
  `verb`, `request_env`, `policies2_path`, and `traces`. An `action_closed`
  question has exactly `id`, `kind`, `request_env`, and `traces`. Quoin's
  generator emits `never_permits`; the same versioned wire type also admits
  producer-owned `action_closed` questions. The common `policy_path` supplies
  the application policy; `schema_path` supplies the schema.
  `policies2_path` names the never-permits question's generated policy beneath
  the output directory. `policy_path` and `schema_path` name exact staged copies at
  `inputs/application.cedar` and `inputs/schema.cedarschema` or
  `inputs/schema.cedarschema.json`; `source_policy_path` and
  `source_schema_path` name the original repository-relative paths used by
  change-impact. There are no unknown properties.
- `change_impact_bindings` is a sorted array of closed objects with exactly
  `principal_type`, `action`, `resource_type`, and non-empty `trace_ids`. Each
  tuple is unique. It is populated only from an authored `QuestionTraceBinding`
  using the environment key form; role/asset/verb question bindings do not
  populate it. An absent binding produces an empty array.
- The generic TypeSpec model `AuthorizationPolicyQuestionSet` on
  `@agent-ix/semantic-core` defines the closed protocol
  `authorization-policy-analysis-question-set/v1`. Its generated JSON Schema
  is authoritative. Quoin and Engineering Assurance consume this same model
  and schema; neither maintains hand-written schema JSON or a private wire
  variant.
- `QuestionTraceBinding` is a generic semantic-core TypeSpec model with
  non-empty `trace_ids` and exactly one complete key form: `role_id`, `asset_id`,
  `verb`; or `principal_type`, `action`, `resource_type`. No fields from both
  forms may occur together. The additive AuthorizationPolicy field
  `question_trace_bindings` is an array of these bindings. Duplicate keys in
  either form are typed `duplicate_question_trace_binding` refusals; a missing
  exact key yields no trace ids. The generated schema, not hand-written JSON,
  defines the closed wire type.

## Behavior

- An asset is watched when it references a `data_classification` whose
  authored `regulated_categories` intersects the watched-category set.
- For every mapped role `R`, watched mapped asset `A`, and mapped permission
  verb `V`, the generator SHALL examine permissions granted directly by `R`.
  It resolves a current permission through its single `acts_on` target or the
  legacy `resource` field. A declaration containing both forms is refused as
  `ambiguous_permission_resource`, even when both name the same asset; one
  declaration must select exactly one representation. If neither form
  identifies an asset, generation is refused. If no direct permission
  identifies `A` with verb `V`, it emits id
  `never-permits:<role id>:<verb>:<asset id>`.
- Role inheritance is not followed. A permission reached only through a
  role-to-role `references` link does not count as a direct grant.
- Cedar role EntityUIDs are exclusive identities in this analysis mapping: one
  mapped role may own each EntityUID. If two distinct role ids map to the same
  EntityUID, generation is refused as `duplicate_role_entity_uid` before any
  output, because their separately authored grants would become
  indistinguishable in the generated Cedar policy.
- Cedar action EntityUIDs are also exclusive across permission verbs. If two
  distinct verbs map to the same action UID, generation is refused as
  `duplicate_action_entity_uid` before output because the Cedar policy cannot
  distinguish their separately authored grants.
- Each emitted question uses kind `never_permits`, principal type from
  `cedar_entities.principal_type`, the action UID mapped for `V`, the resource
  type mapped for `A`, and the authorization-policy's application policy file
  as `policies1`. The generated permit uses the role's EntityUID, mapped action
  UID, and mapped resource type, in this exact form:
  `permit(principal in <role EntityUID>, action == <Action UID>, resource is
  <resource type>);`. A resource type SHALL identify at most one
  mapped asset in the complete record. If two assets share a resource type,
  generation is refused as `duplicate_resource_type`; it does not emit a
  permit that could cover another asset.
- Each question's `traces` contains only ids from an explicit
  `QuestionTraceBinding` whose role, asset, and verb exactly match the question.
  An absent binding yields `[]`. Policy-wide links are never copied to every
  question. The object-spec amendment to FR-054 defines this generic binding
  on the existing AuthorizationPolicy; until that amendment lands, no object
  PR is opened from this PR.
- `change_impact_bindings` contains only bindings whose exact key form is
  `(principal_type, action, resource_type)`. A never-permits binding on the
  same tuple cannot become a change-impact binding. The current object-spec
  amendment is pending the overlapping spec-objects-security PR #111; this
  generator-spec contract does not authorize changing FR-054 before that
  overlap is resolved.
- For this analysis, each mapped Cedar resource type is authored as the
  identity of one mapped asset. The generator refuses a second asset mapped to
  the same resource type; it never widens a question to another asset's type.
- An unknown mapped role, asset, or verb is a typed refusal naming the key. A
  watched asset without a `cedar_entities.resources` mapping is a typed
  `unmapped_watched_asset` refusal and is never silently skipped.
- An asset without a watched category match emits no question. A direct
  matching permission granted to a role suppresses the corresponding
  never-permits question.
- The generator admits at most 256 questions and creates at most 259 files:
  one question set, two exact staged input copies, and one generated policy
  per question. It calculates these totals before writing anything. A larger selection returns typed
  `question_budget_exceeded` with the required count and no output files.
- If the selection yields no questions, Quoin emits a question set with
  `status: no_work`, empty `questions`, and the mapped `environments`, plus the
  exact staged policy and schema copies, but no generated policy files. It
  does not launch Cedar and does not create a pass. A normal analyzer
  invocation refuses `no_work` with typed `cedar_analysis_no_questions`; the FR-116
  change-impact mode may consume its mapped environments and source paths.
- Questions and environments are sorted by stable identifier and tuple order.
  Each question's trace ids are sorted and unique.
  Generated policy paths are `policies/000001.cedar` through
  `policies/000256.cedar` in question-id order. The same valid model and watched
  set yield byte-identical files. Output is atomic: an invalid mapping,
  over-budget set, or write failure leaves no partial question set or policy
  files.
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
| FR-275-AC-8 | `quoin policy-analysis generate` writes the exact closed protocol fields and normalized relative paths; Engineering Assurance consumes the emitted file unchanged, and traversal, missing, non-regular, or duplicate question-trace bindings are refused with a typed diagnostic naming the field/value and no partial files. | Test |
| FR-275-AC-9 | Current `acts_on` grants and legacy `resource` grants each suppress the exact matching question when present alone; a declaration containing both forms refuses; two assets mapped to the same Cedar resource type are refused before any file is written. | Test |
| FR-275-AC-10 | A 256-question selection writes 259 total files (set, two staged inputs, 256 policy files); a 257-question selection returns `question_budget_exceeded` with no partial files. | Test |
| FR-275-AC-11 | A selection with no never-permits questions emits stdout `question_set=question-set.json status=no_work questions=0 generated_policy_files=0` and a set with empty `questions`, mapped `environments`, and no generated policy files; the normal analyzer returns `cedar_analysis_no_questions` before launch and creates no passing result. | Test |
| FR-275-AC-12 | A policy-wide trace link is not inherited by generated questions. Exact question bindings supply only their own trace ids; in a same-policy pair with one `holds` and one `does_not_hold`, only the explicitly bound question carries the criterion id. | Test |
| FR-275-AC-13 | The clinician/billing fixture passes the emitted question-set bytes unchanged to the real FR-114 runner: clinician-only application access yields `holds` for the generated billing question; adding the billing grant yields `does_not_hold` with the exact generated question id and retained counterexample. | Test |
| FR-275-AC-14 | An `acts_on` permission and a legacy `resource` permission each produce the same exact direct-grant suppression; a declaration with both fields, duplicate trace-binding tuple, duplicate mapped resource type, duplicate role EntityUID, or duplicate action EntityUID is refused without output. | Test |
| FR-275-AC-15 | An authored exact `(principal_type, action, resource_type)` binding appears only in `change_impact_bindings`; ordinary role/asset/verb bindings never transfer. Duplicate environment-key bindings refuse before writing, and absence produces an empty array. | Test |

## Dependencies

- **Upstream**: spec-objects-security FR-054, its additive `cedar_entities`
  contract and pending `QuestionTraceBinding` amendment; the PLAT-1441
  regulated-category field.
- **Downstream**: Engineering Assurance FR-114 consumes the question set and
  runs each primitive through Cedar symbolic analysis.
