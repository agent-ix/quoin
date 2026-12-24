---
id: FR-266
title: "Identify the shared synthetic wind scenario and evidence sources"
type: FR
object: data_schema
relationships:
  - target: "ix://agent-ix/quoin/US-016"
    type: implements
  - target: "ix://agent-ix/quoin/FR-059"
    type: references
---

# FR-266: Identify the shared synthetic wind scenario and evidence sources

## Description

When a consumer loads the wind reference scenario, it SHALL resolve a
versioned, offline set of synthetic identities, source records and cases
according to this contract. PLAT-2472 publishes the immutable fixture that
implements the contract. [FR-267](./FR-267-wind-reference-replay.md) specifies
decisions and audience projections.

## Inputs

### Manifest and record bounds

The manifest and normalized record file are UTF-8 JSON. All listed fields are
required unless marked optional. Objects are closed, null and duplicate object
keys are invalid, and IDs are case-sensitive. The same field rules apply to
embedded objects. Record variants admit only the common fields and the fields
of the declared kind.

| Type | Wire value |
| --- | --- |
| Local ID | ASCII matching `^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$` |
| Digest | Existing release, build or configuration identity, encoded as `sha256:` followed by 64 lowercase hexadecimal digits |
| Instant | Valid Gregorian UTC whole-second timestamp `YYYY-MM-DDTHH:MM:SSZ`, years 0001–9999, seconds 00–59 |
| Interval | Object with `from` and `until` instants, with `from < until`. Contains the start and excludes the end. |
| Relative path | Up to 256 ASCII bytes, slash-separated local ID segments. A segment of `.` or `..`, a symlink, or a resolution outside the bundle root is invalid. |
| Reference list | Array of 0–256 distinct IDs of the stated kind, unless the field requires a positive count. `row_issue_ids` allows up to 4,096. |
| Text label | Nonempty UTF-8 string up to 256 bytes, free of control characters |

The manifest has at most 64 KiB and these fields.

| Field | Wire value |
| --- | --- |
| `schema_version` | Integer `1` |
| `scenario_id` | Local ID `wind-reference` |
| `fixture_revision` | Integer 1–2147483647. Revision 1 defines the cases below. |
| `synthetic` | Boolean `true` |
| `records` | Relative path to the normalized record file |
| `artifacts` | 0–256 entries, each with local `id`, `path`, and `audience` of `operator`, `shared`, or `public` |
| `cases` | 1–64 entries, each with local `case_id`, case `domain` of `t7`, `fleet_rollout`, `fleet_advisory`, or `brake_example`, `as_of` and `known_at` instants, nonempty `input_ids` of normalized records, nonempty `expected_decision_ids`, `audit_requests`, and optional `operator_approval`. |

`audit_requests` is an array of 0–256 objects with `decision_id`, `site_id`,
`equipment_id` and `interval`. A request names one expected decision and its
subject. Each decision has at most one request and the interval's `until`
is at or before the case `known_at`. Use an empty array if the case has no
action audit. The request is independent of the presence of action exports.

`operator_approval` is an object with `repository_bundle_artifact_id` and
`allowed_signers_artifact_id`. Both IDs resolve to distinct `operator` artifacts
selected by the operator's case author. The first identifies a local Git bundle
carrying the annotated approval tag and its objects. The second identifies the
operator's separately provisioned OpenSSH allowed-signers file. Neither is
selected by a supplier package or a review row. Only cases evaluating signed
local acceptance need this binding.

Record files contain a single array of 1–4,096 records. The record file and
each artifact have a limit of 8 MiB and the total manifest-referenced input has
a limit of 64 MiB. IDs are unique in each manifest namespace. Case and record
list order has no semantic effect. The same file path may be named once
within the manifest, including the records path.

Each record has local `record_id`, enum `kind`, local `source_id`, local
`artifact_id`, and `known_at`. This instant captures when the named source
record became available for replay. The artifact is the local source export or
synthetic record that supports the row. Authority depends on the registered
source. The signed export and approval contracts own authenticated content
binding. [IT-004](../integration/IT-004-customer-journey-acceptance.md) owns
registry evidence reporting.

### Normalized records and authority

Each space-separated field list below describes one JSON object variant. Fields
ending in `_id` are local IDs referring to the named entity, typed record or
manifest entry. Fields ending in `_ids` are reference lists. The sole
`supersedes_id` in any kind, where present below, is optional and references a
prior record of that kind for the same subject. It requires a strictly later
`known_at`. A chain has at most 32 links and one successor per record.

| Kind | Additional fields and values | Authority |
| --- | --- | --- |
| `organisation` | `organisation_id`, `role` = `operator` or `supplier`, `label` | Scenario manifest steward |
| `site` | `site_id`, operator `organisation_id`, `domain` = `t7` or `fleet`, `label` | Operator asset register |
| `equipment` | `site_id`, `equipment_id`, `label` | Operator asset register |
| `alias` | `site_id`, `equipment_id`, `mapping_source_id`, local `alias`, `interval` | Operator asset register, for the named export source |
| `actor` | `actor_id`, `organisation_id`, `role` = `approver`, `group_admin`, `supplier_diagnostician`, `issuer`, `operator_reviewer`, or `independent_reviewer` | Scenario manifest steward |
| `release` | `release_id`, supplier `organisation_id`, `issuer_actor_id`, local `version`, `build_digest`, `tested_config_digest`, nonempty `requirements` of local IDs, `component_version` as a local ID, `package_artifact_id` | Supplier release package |
| `baseline` | `site_id`, `equipment_id`, `expected_release_id`, `interval`, `approval_id`, optional `supersedes_id` | Operator approved baseline |
| `approval` | Approver `actor_id`, `site_id`, `equipment_id`, `action`, `interval`, optional `release_id`, optional `grantee_role`. `approve_installation` requires a release and omits `grantee_role`. Other actions omit the release and require `grantee_role` = `supplier_diagnostician`, `group_admin`, `approver`, `operator_reviewer`, or `independent_reviewer`. | Operator approvals |
| `grant` | `site_id`, `equipment_id`, `group_id`, administrator `admin_actor_id`, `action`, `interval`, `approval_ids`, `snapshot_id` | Configured access export |
| `membership` | `site_id`, local `group_id`, `actor_id`, administrator `admin_actor_id`, `interval`, `snapshot_id` | Configured access export |
| `installation` | `snapshot_id`, `site_id`, `equipment_id`, local `instance_id`, `installed_digest`, `config_digest`, `effective_at`, `transition` = `install`, `replace`, `rollback`, or `observe`, optional `previous_instance_id` | Operator installation export |
| `snapshot` | `dataset` = `access`, `inventory`, `actions`, or `brake_samples`, `site_id`, nonempty site-scoped `equipment_ids`, `observed_at`, positive integer `expected_count` 1–4,096, integer `seen_count` 0–4,096, `completeness` = `full` or `partial`, `row_issue_ids`, optional `validation_artifact_id`. `coverage` interval required for `actions` and `brake_samples`, forbidden for `access` and `inventory`. | Registered export source for the dataset |
| `row_issue` | `snapshot_id`, `site_id`, optional `equipment_id` when identifiable, `source_row_key` (text label), `reason` = `rejected` or `conflicting` | Registered export source for the dataset, through its normalizer |
| `action_event` | `snapshot_id`, `site_id`, `equipment_id`, `actor_id`, `action`, `occurred_at`, `event` = `attempted`, `denied`, or `executed`, local `attempt_id`. Optional `recipient` for an executed read only, one of `HISTORIAN` or `SUPPLIER-ANALYTICS`. | Action or telemetry audit export |
| `advisory` | `advisory_id`, supplier `organisation_id`, issuer `actor_id`, `affected_release_ids`, `awareness_at`, `mitigation_owner_id`, optional `corrective_release_id`, optional `supersedes_id` | Supplier advisory |
| `advisory_clock` | `advisory_record_id`, `incident_id`, `reviewer_actor_id`, `reviewed_at`, `applicability` = `applicable`, `excluded`, or `undecided`, `source_pack_id`, `source_pack_revision` (text label), `source_pack_artifact_id`, `receipt_ids`. The common `artifact_id` names the reviewed incident record. | Operator incident review |
| `clock_receipt` | `incident_id`, `stage_id` = `early_warning`, `sent_at`, `recipient` = `LOCAL-STUB` | Local recipient stub |
| `clock_result` | `case_id`, `clock_record_id`, `advisory_record_id`, `incident_id`, `source_pack_id`, `source_pack_revision` (text label), `awareness_at`, `as_of`, `case_known_at`, `receipt_ids`, and `stages`. The common `artifact_id` names the committed supplied clock result. | Scenario manifest steward |
| `review` | `actor_id`, `site_id`, `equipment_id`, `release_id`, `snapshot_ids`, `requirement_ids`, `result` = `retested` or `accepted`, `reviewed_at`, optional `approval_tag` (local ID). The actor is an operator reviewer, both lists are nonempty, and requirement IDs are drawn from the named release. `approval_tag` is required for `accepted` and forbidden for `retested`. | Operator retest or acceptance record |
| `monitor_capture` | `snapshot_id`, local `rule_id`, local `rule_revision`, `request_artifact_id`, `input_artifact_id`, `output_artifact_id`, local `tool_version`, `mode` = `simulated`, `recorded`, or `live_local` | Simulator for synthetic samples or Filament driver for captured tool output |

The action vocabulary is `read_vibration`, `read_brake_diagnostics`,
`change_settings`, `dispatch`, `approve_installation`. A
`previous_instance_id` is required for replacement and rollback and is forbidden
on install and observe. Each transition other than `observe` starts a distinct
instance. Per equipment key, take admitted transitions in ascending
`effective_at` order at the case cutoff. The first transition is `install`.
Each replacement or rollback must point to the immediately preceding instance.
Rollback restores a release previously installed at that equipment. Different
transitions at the same effective instant, a second `install` or an incorrect
predecessor are a conflict and give no current installation. An observation names the effective instance at its
observation time and keeps the build identity of that instance. For each installation,
`effective_at <= snapshot.observed_at <= known_at`. Snapshot children share
the snapshot's dataset, source and site, fall within its equipment scope, and
are known by its `known_at`. An event falls within the snapshot's coverage and
at or before its observation time. A denial or execution references a prior or
simultaneous attempt for the same actor, action, and equipment. A denied
attempt and an executed attempt are mutually exclusive for one `attempt_id`.
An issue, approval or review artifact binds the same identifiers as its
normalized record. Its registered issuer must hold the required role in the
organisation that controls the recorded site or release. The release and
configuration digests are domain identifiers used for installed-to-tested joins.
The scenario loader opens local files through the manifest paths.

For each snapshot with a claimed full export, the normalization path SHALL
compare the case-supplied validation result with the source export. The
`validation_artifact_id` names that result. It has `snapshot_id`,
`expected_count`, `seen_count` and `row_issue_ids`, matching the snapshot.
It must account for every rejected or conflicting row, including rows whose
equipment could not be resolved. A known issue belongs to its equipment scope.
An issue with unresolved equipment applies to the entire snapshot scope.
An absent validation result, unequal binding or missing listed issue prevents
confirmation of completeness and yields `coverage_unverified` for that scope.
An issue in scope makes the snapshot partial even when the counts are equal.

The fixture authority registry is fixed in revision 1. Source IDs `SCENARIO`,
`ASSETS`, `RELEASES`, `BASELINE`, `APPROVALS`, `ACCESS`,
`INVENTORY-A`, `INVENTORY-B`, `AUDIT`, `ADVISORIES`, `REVIEWS`,
`SIMULATOR`, and `FILAMENT` identify the corresponding authorities in
the table. `ACCESS` owns access snapshots, the two inventory sources own
inventory snapshots, `AUDIT` owns action snapshots, and `SIMULATOR` owns
brake sample snapshots. `FILAMENT` owns captured real tool output
(`recorded` and `live_local`). A simulated verdict has source `SIMULATOR`.
`INCIDENTS` owns reviewed advisory clock cases and `LOCAL-STUB` owns local
clock receipt records. A receipt belongs to the named incident, is available
by its own `known_at`, and has `sent_at <= known_at`.
`SCENARIO` supplies `clock_result`. In revision 1, `stages` contains exactly one
object with `stage_id: early_warning`, `due_at`, `status` = `due`, `overdue`,
`sent_on_time`, or `sent_late`, and optional `receipt_id`. The receipt ID is
required for a sent stage and forbidden for an unsent stage. The results are
synthetic observations supplied for offline replay.
Every input is synthetic, including inputs to a real local tool.

### Revision 1 identifiers

| Identity | Stable ID and scope |
| --- | --- |
| Operator and supplier | `NORTH-OP` (North Reach Wind), `MERE-SUP` (Mere Turbine Works) |
| Actors | `OP-APPROVER`, `OP-GROUP-ADMIN`, `VENDOR`, `SUP-ISSUER`, `OP-REVIEWER`, `INDEP-REVIEWER` respectively have the six roles above. The diagnostician and issuer belong to the supplier, the others to the operator. The independent reviewer is distinct from the approver, issuer and operator reviewer. |
| Original maintenance identity | Site `LEGACY`, equipment `T7`, corpus member `example/wind`. Original query subjects are `ix://example/wind/T7`, `ix://example/wind/T7-VIBRATION` and `ix://example/wind/T7-COMMAND`. The group IDs are `DIAGNOSTICS` and `RESIDUAL-DIAGNOSTICS`. |
| Fleet equipment | `NORTH/T-01`, `NORTH/T-02`, `SOUTH/T-03`, `SOUTH/T-04`. These are tuples of site and equipment IDs. |
| Supplier releases | `FW-1` version `1.0.0`, `FW-2` version `1.1.0`, `FW-3` version `1.1.1`. All are synthetic. |
| Fleet change | `REQ-BRAKE-VIEW` changes read-only brake diagnostics in `FW-2`. Its tested condition excludes supplier `change_settings` and `dispatch` grants. `FW-3` retains this requirement with a corrective component release. |
| Fleet advisory and monitor example | `ADV-FW-2` affects only `FW-2`. `BRAKE-SAMPLE` revision `1` is the optional Filament sample rule. |

### Names of the people

The records of revision 1 give each person only an actor code. The file
`tests/fixtures/wind-reference/names.json` stands beside `v1`, not inside it,
and gives each actor code of the revision exactly one name, job and company.
It states the digest of the revision that it names: the SHA-256 of one line
`<SHA-256 of the file>  <path in v1>` for each file, in path order. A page of
the walkthrough `docs/examples/wind-farm-maintenance-window` shows a person by
name and job, and by code only where it quotes a record.

## Schema

`WindScenarioV1` defines the manifest, with the normalized record file at
`#/$defs/records` and the validation artifact at `#/$defs/snapshot_validation`.
The identity, provenance, conditional fields, size and temporal rules above
also apply. A publisher can implement them outside schema validation.

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "$id": "https://agent-ix.github.io/quoin/schemas/wind-scenario-v1.schema.json",
  "title": "WindScenarioV1",
  "type": "object",
  "properties": {
    "schema_version": {"const":1},
    "scenario_id": {"const":"wind-reference"},
    "fixture_revision": {"type":"integer","minimum":1,"maximum":2147483647},
    "synthetic": {"const":true},
    "records": {"$ref":"#/$defs/path"},
    "artifacts": {
      "type": "array",
      "items": {"$ref":"#/$defs/artifact"},
      "minItems": 0,
      "maxItems": 256,
      "uniqueItems": true
    },
    "cases": {
      "type": "array",
      "items": {"$ref":"#/$defs/case"},
      "minItems": 1,
      "maxItems": 64,
      "uniqueItems": true
    }
  },
  "required": ["schema_version","scenario_id","fixture_revision","synthetic","records","artifacts","cases"],
  "additionalProperties": false,
  "$defs": {
    "local_id": {"type":"string","maxLength":64,"pattern":"^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$"},
    "instant": {
      "type": "string",
      "maxLength": 20,
      "pattern": "^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}Z$",
      "format": "date-time"
    },
    "interval": {
      "type": "object",
      "properties": {"from":{"$ref":"#/$defs/instant"},"until":{"$ref":"#/$defs/instant"}},
      "required": ["from","until"],
      "additionalProperties": false
    },
    "label": {
      "type": "string",
      "maxLength": 256,
      "pattern": "^[^\\u0000-\\u001f\\u007f-\\u009f]+$",
      "minLength": 1
    },
    "ids": {
      "type": "array",
      "items": {"$ref":"#/$defs/local_id"},
      "minItems": 0,
      "maxItems": 256,
      "uniqueItems": true
    },
    "nonempty_ids": {
      "type": "array",
      "items": {"$ref":"#/$defs/local_id"},
      "minItems": 1,
      "maxItems": 256,
      "uniqueItems": true
    },
    "path": {
      "type": "string",
      "maxLength": 256,
      "pattern": "^[A-Za-z0-9][A-Za-z0-9._-]*(/[A-Za-z0-9][A-Za-z0-9._-]*)*$"
    },
    "digest": {"type":"string","maxLength":71,"pattern":"^sha256:[0-9a-f]{64}$"},
    "action": {
      "enum": [
        "read_vibration",
        "read_brake_diagnostics",
        "change_settings",
        "dispatch",
        "approve_installation"
      ]
    },
    "issue_ids": {
      "type": "array",
      "items": {"$ref":"#/$defs/local_id"},
      "minItems": 0,
      "maxItems": 4096,
      "uniqueItems": true
    },
    "artifact": {
      "type": "object",
      "properties": {
        "id": {"$ref":"#/$defs/local_id"},
        "path": {"$ref":"#/$defs/path"},
        "audience": {"enum":["operator","shared","public"]}
      },
      "required": ["id","path","audience"],
      "additionalProperties": false
    },
    "case": {
      "type": "object",
      "properties": {
        "case_id": {"$ref":"#/$defs/local_id"},
        "domain": {"enum":["t7","fleet_rollout","fleet_advisory","brake_example"]},
        "as_of": {"$ref":"#/$defs/instant"},
        "known_at": {"$ref":"#/$defs/instant"},
        "input_ids": {"$ref":"#/$defs/nonempty_ids"},
        "expected_decision_ids": {"$ref":"#/$defs/nonempty_ids"},
        "audit_requests": {
          "type": "array",
          "maxItems": 256,
          "items": {"$ref":"#/$defs/audit_request"}
        },
        "operator_approval": {"$ref":"#/$defs/operator_approval"}
      },
      "required": ["case_id","domain","as_of","known_at","input_ids","expected_decision_ids","audit_requests"],
      "additionalProperties": false
    },
    "audit_request": {
      "type": "object",
      "properties": {
        "decision_id": {"$ref":"#/$defs/local_id"},
        "site_id": {"$ref":"#/$defs/local_id"},
        "equipment_id": {"$ref":"#/$defs/local_id"},
        "interval": {"$ref":"#/$defs/interval"}
      },
      "required": ["decision_id","site_id","equipment_id","interval"],
      "additionalProperties": false
    },
    "operator_approval": {
      "type": "object",
      "properties": {
        "repository_bundle_artifact_id": {"$ref":"#/$defs/local_id"},
        "allowed_signers_artifact_id": {"$ref":"#/$defs/local_id"}
      },
      "required": ["repository_bundle_artifact_id","allowed_signers_artifact_id"],
      "additionalProperties": false
    },
    "snapshot_validation": {
      "type": "object",
      "properties": {
        "snapshot_id": {"$ref":"#/$defs/local_id"},
        "expected_count": {"type":"integer","minimum":1,"maximum":4096},
        "seen_count": {"type":"integer","minimum":0,"maximum":4096},
        "row_issue_ids": {"$ref":"#/$defs/issue_ids"}
      },
      "required": ["snapshot_id","expected_count","seen_count","row_issue_ids"],
      "additionalProperties": false
    },
    "organisation": {
      "type": "object",
      "properties": {
        "kind": {"const":"organisation"},
        "record_id": {"$ref":"#/$defs/local_id"},
        "source_id": {"$ref":"#/$defs/local_id"},
        "artifact_id": {"$ref":"#/$defs/local_id"},
        "known_at": {"$ref":"#/$defs/instant"},
        "organisation_id": {"$ref":"#/$defs/local_id"},
        "role": {"enum":["operator","supplier"]},
        "label": {"$ref":"#/$defs/label"}
      },
      "required": ["kind","record_id","source_id","artifact_id","known_at","organisation_id","role","label"],
      "additionalProperties": false
    },
    "site": {
      "type": "object",
      "properties": {
        "kind": {"const":"site"},
        "record_id": {"$ref":"#/$defs/local_id"},
        "source_id": {"$ref":"#/$defs/local_id"},
        "artifact_id": {"$ref":"#/$defs/local_id"},
        "known_at": {"$ref":"#/$defs/instant"},
        "site_id": {"$ref":"#/$defs/local_id"},
        "organisation_id": {"$ref":"#/$defs/local_id"},
        "domain": {"enum":["t7","fleet"]},
        "label": {"$ref":"#/$defs/label"}
      },
      "required": [
        "kind",
        "record_id",
        "source_id",
        "artifact_id",
        "known_at",
        "site_id",
        "organisation_id",
        "domain",
        "label"
      ],
      "additionalProperties": false
    },
    "equipment": {
      "type": "object",
      "properties": {
        "kind": {"const":"equipment"},
        "record_id": {"$ref":"#/$defs/local_id"},
        "source_id": {"$ref":"#/$defs/local_id"},
        "artifact_id": {"$ref":"#/$defs/local_id"},
        "known_at": {"$ref":"#/$defs/instant"},
        "site_id": {"$ref":"#/$defs/local_id"},
        "equipment_id": {"$ref":"#/$defs/local_id"},
        "label": {"$ref":"#/$defs/label"}
      },
      "required": ["kind","record_id","source_id","artifact_id","known_at","site_id","equipment_id","label"],
      "additionalProperties": false
    },
    "alias": {
      "type": "object",
      "properties": {
        "kind": {"const":"alias"},
        "record_id": {"$ref":"#/$defs/local_id"},
        "source_id": {"$ref":"#/$defs/local_id"},
        "artifact_id": {"$ref":"#/$defs/local_id"},
        "known_at": {"$ref":"#/$defs/instant"},
        "site_id": {"$ref":"#/$defs/local_id"},
        "equipment_id": {"$ref":"#/$defs/local_id"},
        "mapping_source_id": {"$ref":"#/$defs/local_id"},
        "alias": {"$ref":"#/$defs/local_id"},
        "interval": {"$ref":"#/$defs/interval"}
      },
      "required": [
        "kind",
        "record_id",
        "source_id",
        "artifact_id",
        "known_at",
        "site_id",
        "equipment_id",
        "mapping_source_id",
        "alias",
        "interval"
      ],
      "additionalProperties": false
    },
    "actor": {
      "type": "object",
      "properties": {
        "kind": {"const":"actor"},
        "record_id": {"$ref":"#/$defs/local_id"},
        "source_id": {"$ref":"#/$defs/local_id"},
        "artifact_id": {"$ref":"#/$defs/local_id"},
        "known_at": {"$ref":"#/$defs/instant"},
        "actor_id": {"$ref":"#/$defs/local_id"},
        "organisation_id": {"$ref":"#/$defs/local_id"},
        "role": {
          "enum": [
            "approver",
            "group_admin",
            "supplier_diagnostician",
            "issuer",
            "operator_reviewer",
            "independent_reviewer"
          ]
        }
      },
      "required": ["kind","record_id","source_id","artifact_id","known_at","actor_id","organisation_id","role"],
      "additionalProperties": false
    },
    "release": {
      "type": "object",
      "properties": {
        "kind": {"const":"release"},
        "record_id": {"$ref":"#/$defs/local_id"},
        "source_id": {"$ref":"#/$defs/local_id"},
        "artifact_id": {"$ref":"#/$defs/local_id"},
        "known_at": {"$ref":"#/$defs/instant"},
        "release_id": {"$ref":"#/$defs/local_id"},
        "organisation_id": {"$ref":"#/$defs/local_id"},
        "issuer_actor_id": {"$ref":"#/$defs/local_id"},
        "version": {"$ref":"#/$defs/local_id"},
        "component_version": {"$ref":"#/$defs/local_id"},
        "package_artifact_id": {"$ref":"#/$defs/local_id"},
        "build_digest": {"$ref":"#/$defs/digest"},
        "tested_config_digest": {"$ref":"#/$defs/digest"},
        "requirements": {"$ref":"#/$defs/nonempty_ids"}
      },
      "required": [
        "kind",
        "record_id",
        "source_id",
        "artifact_id",
        "known_at",
        "release_id",
        "organisation_id",
        "issuer_actor_id",
        "version",
        "component_version",
        "package_artifact_id",
        "build_digest",
        "tested_config_digest",
        "requirements"
      ],
      "additionalProperties": false
    },
    "baseline": {
      "type": "object",
      "properties": {
        "kind": {"const":"baseline"},
        "record_id": {"$ref":"#/$defs/local_id"},
        "source_id": {"$ref":"#/$defs/local_id"},
        "artifact_id": {"$ref":"#/$defs/local_id"},
        "known_at": {"$ref":"#/$defs/instant"},
        "site_id": {"$ref":"#/$defs/local_id"},
        "equipment_id": {"$ref":"#/$defs/local_id"},
        "expected_release_id": {"$ref":"#/$defs/local_id"},
        "approval_id": {"$ref":"#/$defs/local_id"},
        "supersedes_id": {"$ref":"#/$defs/local_id"},
        "interval": {"$ref":"#/$defs/interval"}
      },
      "required": [
        "kind",
        "record_id",
        "source_id",
        "artifact_id",
        "known_at",
        "site_id",
        "equipment_id",
        "expected_release_id",
        "approval_id",
        "interval"
      ],
      "additionalProperties": false
    },
    "approval": {
      "type": "object",
      "properties": {
        "kind": {"const":"approval"},
        "record_id": {"$ref":"#/$defs/local_id"},
        "source_id": {"$ref":"#/$defs/local_id"},
        "artifact_id": {"$ref":"#/$defs/local_id"},
        "known_at": {"$ref":"#/$defs/instant"},
        "actor_id": {"$ref":"#/$defs/local_id"},
        "site_id": {"$ref":"#/$defs/local_id"},
        "equipment_id": {"$ref":"#/$defs/local_id"},
        "release_id": {"$ref":"#/$defs/local_id"},
        "action": {"$ref":"#/$defs/action"},
        "interval": {"$ref":"#/$defs/interval"},
        "grantee_role": {
          "enum": [
            "supplier_diagnostician",
            "group_admin",
            "approver",
            "operator_reviewer",
            "independent_reviewer"
          ]
        }
      },
      "required": [
        "kind",
        "record_id",
        "source_id",
        "artifact_id",
        "known_at",
        "actor_id",
        "site_id",
        "equipment_id",
        "action",
        "interval"
      ],
      "additionalProperties": false
    },
    "grant": {
      "type": "object",
      "properties": {
        "kind": {"const":"grant"},
        "record_id": {"$ref":"#/$defs/local_id"},
        "source_id": {"$ref":"#/$defs/local_id"},
        "artifact_id": {"$ref":"#/$defs/local_id"},
        "known_at": {"$ref":"#/$defs/instant"},
        "site_id": {"$ref":"#/$defs/local_id"},
        "equipment_id": {"$ref":"#/$defs/local_id"},
        "group_id": {"$ref":"#/$defs/local_id"},
        "admin_actor_id": {"$ref":"#/$defs/local_id"},
        "snapshot_id": {"$ref":"#/$defs/local_id"},
        "action": {"$ref":"#/$defs/action"},
        "interval": {"$ref":"#/$defs/interval"},
        "approval_ids": {"$ref":"#/$defs/ids"}
      },
      "required": [
        "kind",
        "record_id",
        "source_id",
        "artifact_id",
        "known_at",
        "site_id",
        "equipment_id",
        "group_id",
        "admin_actor_id",
        "snapshot_id",
        "action",
        "interval",
        "approval_ids"
      ],
      "additionalProperties": false
    },
    "membership": {
      "type": "object",
      "properties": {
        "kind": {"const":"membership"},
        "record_id": {"$ref":"#/$defs/local_id"},
        "source_id": {"$ref":"#/$defs/local_id"},
        "artifact_id": {"$ref":"#/$defs/local_id"},
        "known_at": {"$ref":"#/$defs/instant"},
        "site_id": {"$ref":"#/$defs/local_id"},
        "group_id": {"$ref":"#/$defs/local_id"},
        "actor_id": {"$ref":"#/$defs/local_id"},
        "admin_actor_id": {"$ref":"#/$defs/local_id"},
        "snapshot_id": {"$ref":"#/$defs/local_id"},
        "interval": {"$ref":"#/$defs/interval"}
      },
      "required": [
        "kind",
        "record_id",
        "source_id",
        "artifact_id",
        "known_at",
        "site_id",
        "group_id",
        "actor_id",
        "admin_actor_id",
        "snapshot_id",
        "interval"
      ],
      "additionalProperties": false
    },
    "installation": {
      "type": "object",
      "properties": {
        "kind": {"const":"installation"},
        "record_id": {"$ref":"#/$defs/local_id"},
        "source_id": {"$ref":"#/$defs/local_id"},
        "artifact_id": {"$ref":"#/$defs/local_id"},
        "known_at": {"$ref":"#/$defs/instant"},
        "snapshot_id": {"$ref":"#/$defs/local_id"},
        "site_id": {"$ref":"#/$defs/local_id"},
        "equipment_id": {"$ref":"#/$defs/local_id"},
        "instance_id": {"$ref":"#/$defs/local_id"},
        "previous_instance_id": {"$ref":"#/$defs/local_id"},
        "installed_digest": {"$ref":"#/$defs/digest"},
        "config_digest": {"$ref":"#/$defs/digest"},
        "effective_at": {"$ref":"#/$defs/instant"},
        "transition": {"enum":["install","replace","rollback","observe"]}
      },
      "required": [
        "kind",
        "record_id",
        "source_id",
        "artifact_id",
        "known_at",
        "snapshot_id",
        "site_id",
        "equipment_id",
        "instance_id",
        "installed_digest",
        "config_digest",
        "effective_at",
        "transition"
      ],
      "additionalProperties": false
    },
    "snapshot": {
      "type": "object",
      "properties": {
        "kind": {"const":"snapshot"},
        "record_id": {"$ref":"#/$defs/local_id"},
        "source_id": {"$ref":"#/$defs/local_id"},
        "artifact_id": {"$ref":"#/$defs/local_id"},
        "known_at": {"$ref":"#/$defs/instant"},
        "dataset": {"enum":["access","inventory","actions","brake_samples"]},
        "site_id": {"$ref":"#/$defs/local_id"},
        "equipment_ids": {"$ref":"#/$defs/nonempty_ids"},
        "observed_at": {"$ref":"#/$defs/instant"},
        "expected_count": {"type":"integer","minimum":1,"maximum":4096},
        "seen_count": {"type":"integer","minimum":0,"maximum":4096},
        "completeness": {"enum":["full","partial"]},
        "row_issue_ids": {"$ref":"#/$defs/issue_ids"},
        "validation_artifact_id": {"$ref":"#/$defs/local_id"},
        "coverage": {"$ref":"#/$defs/interval"}
      },
      "required": [
        "kind",
        "record_id",
        "source_id",
        "artifact_id",
        "known_at",
        "dataset",
        "site_id",
        "equipment_ids",
        "observed_at",
        "expected_count",
        "seen_count",
        "completeness",
        "row_issue_ids"
      ],
      "additionalProperties": false
    },
    "row_issue": {
      "type": "object",
      "properties": {
        "kind": {"const":"row_issue"},
        "record_id": {"$ref":"#/$defs/local_id"},
        "source_id": {"$ref":"#/$defs/local_id"},
        "artifact_id": {"$ref":"#/$defs/local_id"},
        "known_at": {"$ref":"#/$defs/instant"},
        "snapshot_id": {"$ref":"#/$defs/local_id"},
        "site_id": {"$ref":"#/$defs/local_id"},
        "equipment_id": {"$ref":"#/$defs/local_id"},
        "source_row_key": {"$ref":"#/$defs/label"},
        "reason": {"enum":["rejected","conflicting"]}
      },
      "required": [
        "kind",
        "record_id",
        "source_id",
        "artifact_id",
        "known_at",
        "snapshot_id",
        "site_id",
        "source_row_key",
        "reason"
      ],
      "additionalProperties": false
    },
    "action_event": {
      "type": "object",
      "properties": {
        "kind": {"const":"action_event"},
        "record_id": {"$ref":"#/$defs/local_id"},
        "source_id": {"$ref":"#/$defs/local_id"},
        "artifact_id": {"$ref":"#/$defs/local_id"},
        "known_at": {"$ref":"#/$defs/instant"},
        "snapshot_id": {"$ref":"#/$defs/local_id"},
        "site_id": {"$ref":"#/$defs/local_id"},
        "equipment_id": {"$ref":"#/$defs/local_id"},
        "actor_id": {"$ref":"#/$defs/local_id"},
        "attempt_id": {"$ref":"#/$defs/local_id"},
        "action": {"$ref":"#/$defs/action"},
        "occurred_at": {"$ref":"#/$defs/instant"},
        "event": {"enum":["attempted","denied","executed"]},
        "recipient": {"enum":["HISTORIAN","SUPPLIER-ANALYTICS"]}
      },
      "required": [
        "kind",
        "record_id",
        "source_id",
        "artifact_id",
        "known_at",
        "snapshot_id",
        "site_id",
        "equipment_id",
        "actor_id",
        "attempt_id",
        "action",
        "occurred_at",
        "event"
      ],
      "additionalProperties": false
    },
    "advisory": {
      "type": "object",
      "properties": {
        "kind": {"const":"advisory"},
        "record_id": {"$ref":"#/$defs/local_id"},
        "source_id": {"$ref":"#/$defs/local_id"},
        "artifact_id": {"$ref":"#/$defs/local_id"},
        "known_at": {"$ref":"#/$defs/instant"},
        "advisory_id": {"$ref":"#/$defs/local_id"},
        "organisation_id": {"$ref":"#/$defs/local_id"},
        "actor_id": {"$ref":"#/$defs/local_id"},
        "mitigation_owner_id": {"$ref":"#/$defs/local_id"},
        "corrective_release_id": {"$ref":"#/$defs/local_id"},
        "supersedes_id": {"$ref":"#/$defs/local_id"},
        "affected_release_ids": {"$ref":"#/$defs/ids"},
        "awareness_at": {"$ref":"#/$defs/instant"}
      },
      "required": [
        "kind",
        "record_id",
        "source_id",
        "artifact_id",
        "known_at",
        "advisory_id",
        "organisation_id",
        "actor_id",
        "mitigation_owner_id",
        "affected_release_ids",
        "awareness_at"
      ],
      "additionalProperties": false
    },
    "advisory_clock": {
      "type": "object",
      "properties": {
        "kind": {"const":"advisory_clock"},
        "record_id": {"$ref":"#/$defs/local_id"},
        "source_id": {"$ref":"#/$defs/local_id"},
        "artifact_id": {"$ref":"#/$defs/local_id"},
        "known_at": {"$ref":"#/$defs/instant"},
        "advisory_record_id": {"$ref":"#/$defs/local_id"},
        "incident_id": {"$ref":"#/$defs/local_id"},
        "reviewer_actor_id": {"$ref":"#/$defs/local_id"},
        "source_pack_id": {"$ref":"#/$defs/local_id"},
        "source_pack_artifact_id": {"$ref":"#/$defs/local_id"},
        "reviewed_at": {"$ref":"#/$defs/instant"},
        "applicability": {"enum":["applicable","excluded","undecided"]},
        "source_pack_revision": {"$ref":"#/$defs/label"},
        "receipt_ids": {"$ref":"#/$defs/ids"}
      },
      "required": [
        "kind",
        "record_id",
        "source_id",
        "artifact_id",
        "known_at",
        "advisory_record_id",
        "incident_id",
        "reviewer_actor_id",
        "source_pack_id",
        "source_pack_artifact_id",
        "reviewed_at",
        "applicability",
        "source_pack_revision",
        "receipt_ids"
      ],
      "additionalProperties": false
    },
    "clock_receipt": {
      "type": "object",
      "properties": {
        "kind": {"const":"clock_receipt"},
        "record_id": {"$ref":"#/$defs/local_id"},
        "source_id": {"$ref":"#/$defs/local_id"},
        "artifact_id": {"$ref":"#/$defs/local_id"},
        "known_at": {"$ref":"#/$defs/instant"},
        "incident_id": {"$ref":"#/$defs/local_id"},
        "stage_id": {"const":"early_warning"},
        "sent_at": {"$ref":"#/$defs/instant"},
        "recipient": {"const":"LOCAL-STUB"}
      },
      "required": [
        "kind",
        "record_id",
        "source_id",
        "artifact_id",
        "known_at",
        "incident_id",
        "stage_id",
        "sent_at",
        "recipient"
      ],
      "additionalProperties": false
    },
    "clock_result": {
      "type": "object",
      "properties": {
        "kind": {"const":"clock_result"},
        "record_id": {"$ref":"#/$defs/local_id"},
        "source_id": {"$ref":"#/$defs/local_id"},
        "artifact_id": {"$ref":"#/$defs/local_id"},
        "known_at": {"$ref":"#/$defs/instant"},
        "case_id": {"$ref":"#/$defs/local_id"},
        "clock_record_id": {"$ref":"#/$defs/local_id"},
        "advisory_record_id": {"$ref":"#/$defs/local_id"},
        "incident_id": {"$ref":"#/$defs/local_id"},
        "source_pack_id": {"$ref":"#/$defs/local_id"},
        "source_pack_revision": {"$ref":"#/$defs/label"},
        "awareness_at": {"$ref":"#/$defs/instant"},
        "as_of": {"$ref":"#/$defs/instant"},
        "case_known_at": {"$ref":"#/$defs/instant"},
        "receipt_ids": {"$ref":"#/$defs/ids"},
        "stages": {"type":"array","minItems":1,"maxItems":1,"items":{"$ref":"#/$defs/clock_stage"}}
      },
      "required": [
        "kind", "record_id", "source_id", "artifact_id", "known_at", "case_id",
        "clock_record_id", "advisory_record_id", "incident_id", "source_pack_id",
        "source_pack_revision", "awareness_at", "as_of", "case_known_at", "receipt_ids", "stages"
      ],
      "additionalProperties": false
    },
    "clock_stage": {
      "type": "object",
      "properties": {
        "stage_id": {"const":"early_warning"},
        "due_at": {"$ref":"#/$defs/instant"},
        "status": {"enum":["due","overdue","sent_on_time","sent_late"]},
        "receipt_id": {"$ref":"#/$defs/local_id"}
      },
      "required": ["stage_id","due_at","status"],
      "additionalProperties": false
    },
    "review": {
      "type": "object",
      "properties": {
        "kind": {"const":"review"},
        "record_id": {"$ref":"#/$defs/local_id"},
        "source_id": {"$ref":"#/$defs/local_id"},
        "artifact_id": {"$ref":"#/$defs/local_id"},
        "known_at": {"$ref":"#/$defs/instant"},
        "actor_id": {"$ref":"#/$defs/local_id"},
        "site_id": {"$ref":"#/$defs/local_id"},
        "equipment_id": {"$ref":"#/$defs/local_id"},
        "release_id": {"$ref":"#/$defs/local_id"},
        "approval_tag": {"$ref":"#/$defs/local_id"},
        "snapshot_ids": {"$ref":"#/$defs/nonempty_ids"},
        "requirement_ids": {"$ref":"#/$defs/nonempty_ids"},
        "result": {"enum":["retested","accepted"]},
        "reviewed_at": {"$ref":"#/$defs/instant"}
      },
      "required": [
        "kind",
        "record_id",
        "source_id",
        "artifact_id",
        "known_at",
        "actor_id",
        "site_id",
        "equipment_id",
        "release_id",
        "snapshot_ids",
        "requirement_ids",
        "result",
        "reviewed_at"
      ],
      "additionalProperties": false
    },
    "monitor_capture": {
      "type": "object",
      "properties": {
        "kind": {"const":"monitor_capture"},
        "record_id": {"$ref":"#/$defs/local_id"},
        "source_id": {"$ref":"#/$defs/local_id"},
        "artifact_id": {"$ref":"#/$defs/local_id"},
        "known_at": {"$ref":"#/$defs/instant"},
        "snapshot_id": {"$ref":"#/$defs/local_id"},
        "rule_id": {"$ref":"#/$defs/local_id"},
        "rule_revision": {"$ref":"#/$defs/local_id"},
        "request_artifact_id": {"$ref":"#/$defs/local_id"},
        "input_artifact_id": {"$ref":"#/$defs/local_id"},
        "output_artifact_id": {"$ref":"#/$defs/local_id"},
        "tool_version": {"$ref":"#/$defs/local_id"},
        "mode": {"enum":["simulated","recorded","live_local"]}
      },
      "required": [
        "kind",
        "record_id",
        "source_id",
        "artifact_id",
        "known_at",
        "snapshot_id",
        "rule_id",
        "rule_revision",
        "request_artifact_id",
        "input_artifact_id",
        "output_artifact_id",
        "tool_version",
        "mode"
      ],
      "additionalProperties": false
    },
    "records": {
      "type": "array",
      "items": {
        "oneOf": [
          {"$ref":"#/$defs/organisation"},
          {"$ref":"#/$defs/site"},
          {"$ref":"#/$defs/equipment"},
          {"$ref":"#/$defs/alias"},
          {"$ref":"#/$defs/actor"},
          {"$ref":"#/$defs/release"},
          {"$ref":"#/$defs/baseline"},
          {"$ref":"#/$defs/approval"},
          {"$ref":"#/$defs/grant"},
          {"$ref":"#/$defs/membership"},
          {"$ref":"#/$defs/installation"},
          {"$ref":"#/$defs/snapshot"},
          {"$ref":"#/$defs/row_issue"},
          {"$ref":"#/$defs/action_event"},
          {"$ref":"#/$defs/advisory"},
          {"$ref":"#/$defs/advisory_clock"},
          {"$ref":"#/$defs/clock_receipt"},
          {"$ref":"#/$defs/clock_result"},
          {"$ref":"#/$defs/review"},
          {"$ref":"#/$defs/monitor_capture"}
        ]
      },
      "minItems": 1,
      "maxItems": 4096,
      "uniqueItems": true
    }
  }
}
```

## Behavior

The fixture loader SHALL identify equipment by the tuple of operator, site and
equipment ID. An input with an external alias resolves only through one active
mapping for the tuple of registered source, site and alias at its observation
instant. Display names can repeat. An absent mapping yields
`identity_unresolved`. Conflicting mappings, an explicit ID that disagrees
with its mapping, and any proposed mapping between `LEGACY/T7` and a fleet
unit yield `identity_conflict`. Import retains the source and rejection reason
and withholds the typed join.

What a program does with a repeated, invalid or unsupported input belongs to
that program. A valid bundle can contain partial source
exports and records of rejected source rows. The PLAT-2473 normalization
adapter retains the raw export and its row rejections. The typed case
uses the corresponding partial snapshot and omits the rejected join.

## Acceptance Criteria

| ID | Criteria | Verification |
| --- | --- | --- |
| FR-266-AC-1 | The revision 1 bundle resolves the two organisations, all six actor roles, three release IDs, legacy site and four fleet units with the exact identities above and opens the cited local artifacts. | Test |
| FR-266-AC-2 | A repeated display label resolves through source, site and alias together. Missing, conflicting and cross-domain aliases report the specified failure and produce no joined equipment row. | Test |
| FR-266-AC-3 | Withdrawn: Quoin no longer states this. The statement belongs to the program that writes the page (id not reused). | Withdrawn |
| FR-266-AC-4 | Withdrawn: Quoin no longer states this. The statement belongs to the program that writes the page (id not reused). | Withdrawn |
| FR-266-AC-5 | Withdrawn: Quoin no longer states this. The statement belongs to the program that writes the page (id not reused). | Withdrawn |
| FR-266-AC-6 | The schema accepts an approval for the role `supplier_diagnostician` and for each role that an actor of the operator has: `group_admin`, `approver`, `operator_reviewer` and `independent_reviewer`. It refuses the role `issuer`, an unknown role and a value that is no text. | Test |
| FR-266-AC-7 | `names.json` gives each actor code of revision 1, and no other code, exactly one name, job and company, the company being the label of the actor's organisation. No two codes share a name. The files of `v1` have the digest that `names.json` states. | Test |
| FR-266-AC-8 | For each walkthrough page, a check reports a person code that `names.json` does not name, a code whose name the page does not show, and a code that stands beside another name or another person's job: before it with a comma or an opening parenthesis, also through Markdown or HTML markup, or in a cell of the same table row. | Test |

> **CR note (2026-12-22, PLAT-2744):** FR-266-AC-3, FR-266-AC-4 and
> FR-266-AC-5 are withdrawn, with the rules that only they stated. They said
> what a program does with an input of the fixture. Quoin publishes the fixture
> and checks its form, and no Quoin code did what they said.
> [Dossier FR-306](ix://agent-ix/dossier/FR-306) now states them for its pages.
>
> The schema accepted one `grantee_role`, `supplier_diagnostician`. It now also
> accepts the four roles of the operator, so that access of the operator's own
> crew can name its approval ([FR-267](./FR-267-wind-reference-replay.md)).
> Each record that was valid before is still valid.

## Dependencies

- [US-016](../usecase/US-016-assess-operational-controls.md) defines the
  practitioner need. [FR-059](./FR-059-operational-evidence-records.md) owns
  operational evidence envelopes. The synthetic scenario records carry no
  operational evidence strength and use a separate manifest discriminator.
- [FR-267](./FR-267-wind-reference-replay.md) consumes these records.
  [IT-006](../integration/IT-006-wind-reference-offline-replay.md) specifies
  integration acceptance.
