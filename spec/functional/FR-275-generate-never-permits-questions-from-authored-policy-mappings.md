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
- Authored `AuthorizationPolicyTraceBinding` records keyed to exact role,
  asset, and permission-verb tuples, or to exact principal-type, action, and
  resource-type tuples. They are part of the AuthorizationPolicy contract;
  policy-wide `traces_to` links are not question traces.
- A watched-category set, defaulting to `[health]`, and output directory.
- The current directory is the repository root. Records are read below its
  document root `spec/`; the policy record is one of them.
- The identity `<org>/<repo>` of this repository, read from the `origin` remote
  in its git configuration.
- The regulated-category vocabulary: the values that the loaded module's
  contract for `data_classification` allows in `regulated_categories`.

## Outputs

- `quoin policy-analysis generate --policy-record <repo-relative-path>
  --output-dir <repo-relative-directory> [--watch <category> ...]` emits a
  closed `authorization-policy-analysis-question-set/v1` document named
  `question-set.json` and generated policy files beneath the output directory.
  No `--watch` defaults to `[health]`; repeated `--watch` values are deduplicated
  and sorted. Each `--watch` names one category of the regulated-category
  vocabulary. Any other value, a comma-separated list included, is refused as
  `unknown_watched_category`, which lists the allowed values.
- On success, stdout is exactly one line
  `question_set=question-set.json status=<ready|no_work> questions=<count>
  generated_policy_files=<count>` and exit status 0. A refusal emits the
  existing typed Quoin CLI error naming its code and offending field/value,
  exits non-zero, and writes no output files.
- On success, stderr holds one Quoin diagnostic for each asset or link that
  Behavior says is named there. It is empty when there is none. Stdout and the
  exit status do not change.
- The question set has exactly these top-level fields: `schema`, `status`,
  `policy_path`, `schema_path`, `source_policy_path`, `source_schema_path`,
  `environments`, `change_impact_bindings`, and `questions`. `schema` is the
  protocol id; `status` is `ready` or `no_work`; all paths are normalized
  relative paths with `/` separators and no `.` or `..` component.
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
- `change_impact_bindings` is a required, sorted array of closed objects with
  exactly `principal_type`, `action`, `resource_type`, and non-empty sorted
  unique `trace_ids`. Each environment tuple appears at most once. It contains
  only explicitly authored exact-environment trace bindings; never-permits
  question bindings do not populate it. No matching binding emits an empty
  array. Its source is the exact-environment key form of
  `AuthorizationPolicy.question_trace_bindings`, defined by
  spec-objects-security FR-054. Quoin does not infer these traces.
- The two wire models, `AuthorizationPolicyQuestionSet` and
  `AuthorizationPolicyAnalysisResult`, are defined in Engineering Assurance's
  TypeSpec (`typespec/authorization-policy-analysis.tsp`), not in
  `@agent-ix/semantic-core` itself. The first defines the closed protocol
  `authorization-policy-analysis-question-set/v1`. Its generated JSON Schema
  is authoritative, including the required `change_impact_bindings` array.
  Quoin uses the Rust type and reader that Engineering Assurance publishes for
  this model; it maintains no hand-written schema JSON or private wire variant.
- `AuthorizationPolicyTraceBinding` is the closed record model declared in
  spec-objects-security FR-054. The `AuthorizationPolicy` field is an array of
  bindings with exactly one complete environment key and non-empty unique
  `trace_ids`. A duplicate role/asset/verb tuple or a duplicate
  principal-type/action/resource-type tuple is a typed
  `duplicate_question_trace_binding` refusal; an absent exact tuple yields no
  trace ids.

## Behavior

- Whatever could remove a question SHALL be a typed refusal or a diagnostic on
  stderr. It is never silent.
- A reference resolves only to a record of this repository. A qualified id is
  exactly `ix://<org>/<repo>/<id>`, and its `<org>/<repo>` SHALL equal the
  identity of this repository, compared without regard to ASCII case. An id
  without `ix://` belongs to this repository. This holds for grants, `acts_on`,
  `resource`, an asset's references and governed records. A link to another
  repository is refused as `unresolved_reference`, also when this repository
  holds a record with the same last part. The refusal names the
  `<org>/<repo>` that was compared and says that it comes from the git `origin`
  remote.
- A repository without an `origin` remote that names an `<org>/<repo>` cannot
  resolve a qualified id. Each one is refused as `unresolved_reference`, and
  the refusal gives this reason.
- The `relationships` of a record that decides a question are a list of
  mappings, each with a text `target` and, if present, a text `type`; an entry
  without `type` is a `references` link. Any other shape is refused as
  `invalid_record`. This holds for the policy record, the mapped roles, and
  every permission and asset record, mapped or not.
- The policy record SHALL have both `type: authorization_policy` and
  `object: authorization_policy`. Any other value of either field is refused
  as `not_an_authorization_policy`, naming the field and its value. Quire
  resolves the semantic record of a document from `object` alone, so a record
  with another `type` still carries the policy fields there; those fields do
  not make it a policy declaration.
- A record whose `object` is `authorization_policy`, `role`, `permission`,
  `asset` or `data_classification` and whose `type` is not the same is refused
  as `mismatched_record_type`, naming the file and both values. A misspelled
  `type` would otherwise leave the record out unseen.
- An asset is watched when it references a `data_classification` whose
  authored `regulated_categories` intersects the watched-category set. The
  contract and the links of every asset record are checked before this is
  decided. A link from an asset to a `data_classification` with a type other
  than `references` is refused as `invalid_record`.
- A mapped asset without a `references` link to a `data_classification` is
  refused as `unclassified_mapped_asset`.
- A permission on a watched asset whose verb has no `cedar_entities.actions`
  mapping is refused as `unmapped_permission_verb`, granted or not. Every
  permission record is read for this, so each must name its one asset.
- A role that the policy record links to and that has no `cedar_entities.roles`
  mapping is refused as `unmapped_governed_role`.
- These are not refused. Stderr names the role or asset and why nothing is asked
  about it:
  - `unmapped_role`: a role record that the policy neither maps nor links to,
    with or without a grant;
  - `unclassified_asset`: an unmapped asset without a `references` link to a
    `data_classification`;
  - `unwatched_asset`: an asset of which no classification has a watched
    regulated category. The diagnostic lists the categories it has, or says
    that it has none;
  - `unresolved_asset_link`: an asset's link of another type whose target is not
    a record of this repository, because that type could be a misspelled
    `references`.
- For every mapped role `R`, watched mapped asset `A`, and mapped permission
  verb `V`, the generator SHALL examine permissions granted directly by `R`.
  It resolves a current permission through its single `acts_on` target or the
  legacy `resource` field. A declaration containing both forms is refused as
  `ambiguous_permission_resource`, even when both name the same asset; one
  declaration must select exactly one representation. If neither form
  identifies an asset, generation is refused. If no direct permission
  identifies `A` with verb `V`, it emits id
  `never-permits:<role id>:<verb>:<asset id>`.
- A direct grant, a permission's asset, a governed record, or an asset
  reference whose target record is not in the repository is refused as
  `unresolved_reference`, because it could name a matching permission, an
  unmapped role or a watched classification.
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
  UID, and mapped resource type. A granting role is another mapped role with a
  direct authored grant for the same verb and asset. The file is one line, in
  this exact form, where `<R>` is the asked role's EntityUID and `<G>` a
  granting role's EntityUID:
  `permit(principal in <R>, action == <Action UID>, resource is
  <resource type>) unless { principal in <G> && !(<R> in <G>) };`.
  There is one exclusion `principal in <G> && !(<R> in <G>)` per granting role,
  joined with ` || ` in role-id order. With no granting role there is no
  `unless` part: `permit(principal in <R>, action == <Action UID>, resource is
  <resource type>);`. A role that grants the same access but has no
  `cedar_entities.roles` entry has no Cedar name, so it adds no exclusion; the
  question is then stricter, never weaker.
- `holds` for such a question means: this role gives no access to a person who
  holds none of the granting roles separately. It covers only entities that
  fit the schema. The last term of an exclusion keeps the question open when
  the asked role is itself nested in the granting role. If the schema lets
  roles nest, a policy that relies on roles can therefore not be proven, and
  the counterexample shows the nesting. That is intended.
- A resource type SHALL identify at most one
  mapped asset in the complete record. If two assets share a resource type,
  generation is refused as `duplicate_resource_type`; it does not emit a
  permit that could cover another asset.
- Each question's `traces` contains only ids from an explicit
  `AuthorizationPolicyTraceBinding` whose role, asset, and verb exactly match
  the question.
  An absent binding yields `[]`. Policy-wide links are never copied to every
  question.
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
  files. The output directory SHALL be absent or empty before the run; one that
  holds anything is refused as `output_directory_not_empty` and stays
  unchanged.
- A Markdown file that can be a damaged record by the rule of
  [FR-268](./FR-268-effective-access.md) could be any record that decides a
  question. It is refused as `unreadable_record`, naming the file.
- Quoin reads records through `quoin-quire`; it SHALL not parse Cedar policy
  source, infer a grant from code, or implement symbolic analysis.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-275-AC-1 | Given clinician and billing roles, a view-record permission for the patient-record asset granted only to clinician, and a health classification, the generator emits exactly `never-permits:ROLE-billing:view:ASSET-patient-record`. | Test |
| FR-275-AC-2 | The question names the mapped principal type, action UID, resource type, policy path, and authored trace ids; its `policies2` file contains exactly the documented one-line permit: one exclusion per directly granting role, joined with ` \|\| ` in role-id order, and no `unless` part when no role has a direct grant. | Test |
| FR-275-AC-3 | A financial-only asset emits no question for watched categories `[health]` and emits a question for `[health, financial]`. | Test |
| FR-275-AC-4 | An unmapped watched asset, missing role/asset/verb record, or malformed mapping returns a typed refusal naming the cause and writes no question set. | Test |
| FR-275-AC-5 | A grant reached only through a role-to-role `references` link does not suppress a question; a direct matching grant does. | Test |
| FR-275-AC-6 | Two runs on the same model and watched set yield byte-identical question-set bytes and generated policy files in stable id order. | Test |
| FR-275-AC-7 | Inspection finds no parsed Cedar source, inferred grant, or inferred trace id in the generator. | Inspection |
| FR-275-AC-8 | `quoin policy-analysis generate` writes the exact closed protocol fields and normalized relative paths; Engineering Assurance consumes the emitted file unchanged, and traversal, missing, non-regular, or duplicate question-trace bindings are refused with a typed diagnostic naming the field/value and no partial files. A non-empty output directory is refused and stays unchanged. | Test |
| FR-275-AC-9 | Current `acts_on` grants and legacy `resource` grants each suppress the exact matching question when present alone; a declaration containing both forms refuses; two assets mapped to the same Cedar resource type are refused before any file is written. | Test |
| FR-275-AC-10 | A 256-question selection writes 259 total files (set, two staged inputs, 256 policy files); a 257-question selection returns `question_budget_exceeded` with no partial files. | Test |
| FR-275-AC-11 | A selection with no never-permits questions emits stdout `question_set=question-set.json status=no_work questions=0 generated_policy_files=0` and a set with empty `questions`, mapped `environments`, and no generated policy files; the normal analyzer returns `cedar_analysis_no_questions` before launch and creates no passing result. | Test |
| FR-275-AC-12 | A policy-wide trace link is not inherited by generated questions. Exact question bindings supply only their own trace ids; in a same-policy pair with one `holds` and one `does_not_hold`, only the explicitly bound question carries the criterion id. | Test |
| FR-275-AC-13 | The clinician/billing fixture passes the emitted question-set bytes unchanged to the real Engineering Assurance FR-117 runner: clinician-only application access yields `holds` for the generated billing question; adding the billing grant yields `does_not_hold` with the exact generated question id and retained counterexample. With a schema that lets roles nest, the clinician-only question yields `does_not_hold`; a policy that also permits a role without an authored grant yields `does_not_hold`. | Test |
| FR-275-AC-14 | An `acts_on` permission and a legacy `resource` permission each produce the same exact direct-grant suppression; a declaration with both fields, duplicate trace-binding tuple, duplicate mapped resource type, duplicate role EntityUID, or duplicate action EntityUID is refused without output. | Test |
| FR-275-AC-15 | Every question set contains `change_impact_bindings`; exact-environment bindings are sorted with sorted unique trace ids and duplicate environment tuples are refused. With no authored source binding, the field is `[]`; never-permits question traces are not copied into it. | Test |
| FR-275-AC-16 | A record whose `type` is not `authorization_policy`, such as `type: role` with `object: authorization_policy` and all policy fields, and a record whose `object` is not `authorization_policy` are each refused with a diagnostic naming the field and its value, and no file is written. | Test |
| FR-275-AC-17 | A grant, `acts_on`, `resource`, asset reference or governed record that names `ix://<other org>/<other repo>/<id>` is refused as `unresolved_reference` although this repository holds `<id>`. With two asked roles, of which one has such a grant, no set is written that treats that role as granting. The same id under this repository's own `<org>/<repo>` resolves. The refusal names the compared `<org>/<repo>` and the git `origin` remote as its source. Without such a remote every qualified id is refused, and the refusal says so. | Test |
| FR-275-AC-18 | On an unmapped asset, `relationships` that is a mapping instead of a list, an entry without `target`, a `target` that is a list, and a link of another type to a `data_classification` are each refused as `invalid_record` naming the asset. | Test |
| FR-275-AC-19 | `--watch helth`, `--watch health,financial`, and `--watch health --watch finacial` are each refused as `unknown_watched_category` with the value and the allowed values. These come from the loaded module's contract: with a module that allows another value, that value is accepted. | Test |
| FR-275-AC-20 | An unmapped verb of a permission on a watched asset, an unmapped role that the policy governs, and a mapped asset without a classification link are each refused, naming the verb, role or asset. | Test |
| FR-275-AC-21 | An unmapped asset without a classification link, an asset of which no classification has a watched category, and an asset link of another type that does not resolve are each named on stderr with their code. The command succeeds, and stdout is the one specified line. | Test |
| FR-275-AC-22 | For each of the five record types, a record with that `object` and a misspelled `type`, such as `assett` or `permision`, is refused as `mismatched_record_type`, naming the file and both values. | Test |
| FR-275-AC-23 | A role record that the policy neither maps nor links to is named on stderr as `unmapped_role`, one diagnostic per role, with and without a grant. The command succeeds. | Test |
| FR-275-AC-24 | A permission record cut off to 0, 1, 2 or 3 bytes, or in the middle, is refused as `unreadable_record` naming the file. | Test |
| FR-275-AC-25 | For the wind turbine policy and the same policy with `dispatch` also permitted to the supplier, one command runs the real analyzer on the questions generated from each text and on the change between the two, and keeps the results with a run record that names the SHA-256 digest of both policy texts, the schema and each result, and the versions of Engineering Assurance, Cedar and cvc5. A check without a solver refuses the kept run when a policy, schema or result differs from its digest, when the earlier and later policy are exchanged, and when a tool version is missing or differs from the named one. The access report of the later text shows that a user in role `supplier` may send `dispatch` to a turbine, which the earlier text refused. | Test |

## Dependencies

- **Upstream**: spec-objects-security
  [FR-054](ix://agent-ix/spec-objects-security/FR-054), its additive `cedar_entities`
  and `AuthorizationPolicyTraceBinding` contract; the PLAT-1441
  regulated-category field.
- **Downstream**: Engineering Assurance FR-117 consumes the question set and
  runs each primitive through Cedar symbolic analysis.
